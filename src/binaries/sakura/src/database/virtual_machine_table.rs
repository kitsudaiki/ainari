// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use std::net::Ipv4Addr;

use chrono::{DateTime, Utc};
use diesel::dsl::count_star;
use diesel::prelude::*;
use uuid::Uuid;

use crate::database::db_handle;

use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::DiskType;
use ainari_common::enums;
use ainari_common::objects::*;
use ainari_common::sync::MutexExt;

// Define the schema for the virtual_machines table
table! {
    virtual_machines (uuid) {
        uuid -> Varchar,
        name -> Varchar,
        vm_state -> Varchar,
        number_of_cores -> Integer,
        memory_size -> BigInt,
        disk_size -> BigInt,
        disk_type -> Varchar,
        volume_uuid -> Nullable<Varchar>,
        image_uuid -> Varchar,
        public_key_uuid -> Varchar,
        network_uuid -> Varchar,
        internal_ip -> Varchar,
        root_disk_path -> Nullable<Varchar>,
        seed_path -> Varchar,
        tap_name -> Varchar,
        mac_address -> Varchar,
        owner_id -> Varchar,
        project_id -> Varchar,
        created_at -> Varchar,
        created_by -> Varchar,
        updated_at -> Varchar,
        updated_by -> Varchar,
    }
}

/// Represents a single entry in the virtual_machines table
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = virtual_machines)]
pub struct VirtualMachineEntry {
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub uuid: Uuid,
    pub name: String,
    /// Power-state of the virtual_machine, see `VirtualMachineState`
    pub vm_state: String,
    pub number_of_cores: i32,
    pub memory_size: i64,
    /// Size of the local root-disk in GiB, 0 for a volume
    pub disk_size: i64,
    /// Kind of the root-disk of the virtual_machine (see `DiskType`)
    pub disk_type: String,
    /// Volume, which is the root-disk, if `disk_type` is `VOLUME`
    #[diesel(serialize_as = DbOptUuid, deserialize_as = DbOptUuid)]
    pub volume_uuid: Option<Uuid>,
    /// Image, which was installed as root-disk. It is the nil-UUID, if the virtual_machine boots
    /// from a volume, which was already used before.
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub image_uuid: Uuid,
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub public_key_uuid: Uuid,
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub network_uuid: Uuid,
    #[diesel(serialize_as = DbIpv4Addr, deserialize_as = DbIpv4Addr)]
    pub internal_ip: Ipv4Addr,
    pub root_disk_path: Option<String>,
    pub seed_path: String,
    pub tap_name: String,
    pub mac_address: String,
    pub owner_id: String,
    pub project_id: String,
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

impl VirtualMachineEntry {
    /// Returns the kind of the root-disk of the virtual_machine.
    ///
    /// # Returns
    /// * `Ok(DiskType)` - The kind of the root-disk
    /// * `Err(String)` - The database contains an unknown value
    pub fn disk_type(&self) -> Result<DiskType, String> {
        self.disk_type.parse()
    }
}

/// Allowed values of the `vm_state` column of a virtual_machine
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VirtualMachineState {
    /// The virtual_machine is reserved on this host, but not created yet
    Reserved,
    /// The task, which creates the virtual_machine, is queued or in progress
    Created,
    /// The virtual_machine is booted
    Running,
    /// The virtual_machine was powered off
    Stopped,
    /// The root-disk of the virtual_machine is reset to a snapshot
    Restoring,
    /// The virtual_machine is moved to another host. On the source it is shut down and frozen,
    /// until the target took it over, on the target it is not started yet.
    Migrating,
    /// Something blocks the start of the virtual_machine
    Error,
}

impl VirtualMachineState {
    /// Value of the state, like it is stored in the database
    pub fn as_str(&self) -> &'static str {
        match self {
            VirtualMachineState::Reserved => "RESERVED",
            VirtualMachineState::Created => "CREATED",
            VirtualMachineState::Running => "RUNNING",
            VirtualMachineState::Stopped => "STOPPED",
            VirtualMachineState::Restoring => "RESTORING",
            VirtualMachineState::Migrating => "MIGRATING",
            VirtualMachineState::Error => "ERROR",
        }
    }
}

impl std::fmt::Display for VirtualMachineState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Values of a new virtual_machine, which are provided by the caller of `add_new_virtual_machine`
#[derive(Debug, Clone)]
pub struct NewVirtualMachine {
    /// Unique identifier for the new virtual_machine
    pub uuid: Uuid,
    /// Name for the new virtual_machine
    pub name: String,
    /// Number of cpu-cores of the new virtual_machine
    pub number_of_cores: i32,
    /// Amount of memory in bytes of the new virtual_machine
    pub memory_size: i64,
    /// Size of the local root-disk in GiB of the new virtual_machine, 0 for a volume
    pub disk_size: i64,
    /// Kind of the root-disk of the new virtual_machine
    pub disk_type: DiskType,
    /// Unique identifier of the image of the new virtual_machine
    pub image_uuid: Uuid,
    /// Unique identifier of the public-key of the new virtual_machine
    pub public_key_uuid: Uuid,
    /// Unique identifier of the network of the new virtual_machine
    pub network_uuid: Uuid,
    /// Internal address of the new virtual_machine
    pub internal_ip: Ipv4Addr,
    /// Optional path to the root-disk-image of the new virtual_machine
    pub root_disk_path: Option<String>,
    /// Path to the cloud-init seed-image of the new virtual_machine
    pub seed_path: String,
    /// Name of the TAP-device of the new virtual_machine
    pub tap_name: String,
    /// MAC-address of the network-interface of the new virtual_machine
    pub mac_address: String,
}

/// Adds a new virtual_machine to the database with the provided information
///
/// # Arguments
/// * `new_virtual_machine` - Values of the new virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(usize)` with the number of rows inserted on success
/// * `Err` with an appropriate error on failure
pub fn add_new_virtual_machine(
    new_virtual_machine: NewVirtualMachine,
    context: &UserContext,
) -> QueryResult<usize> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::permission_denied_error());
    }

    // Create the new virtual_machine entry
    let virtual_machine = VirtualMachineEntry {
        uuid: new_virtual_machine.uuid,
        name: new_virtual_machine.name,
        vm_state: VirtualMachineState::Reserved.to_string(),
        number_of_cores: new_virtual_machine.number_of_cores,
        memory_size: new_virtual_machine.memory_size,
        disk_size: new_virtual_machine.disk_size,
        disk_type: new_virtual_machine.disk_type.to_string(),
        volume_uuid: None,
        image_uuid: new_virtual_machine.image_uuid,
        public_key_uuid: new_virtual_machine.public_key_uuid,
        network_uuid: new_virtual_machine.network_uuid,
        internal_ip: new_virtual_machine.internal_ip,
        root_disk_path: new_virtual_machine.root_disk_path,
        seed_path: new_virtual_machine.seed_path,
        tap_name: new_virtual_machine.tap_name,
        mac_address: new_virtual_machine.mac_address,
        owner_id: context.user_id.clone(),
        project_id: context.project_id.clone(),
        created_at: Utc::now(),
        created_by: context.user_id.clone(),
        updated_at: Utc::now(),
        updated_by: context.user_id.clone(),
    };

    // Insert the virtual_machine into the database
    add_virtual_machine(virtual_machine)
}

/// Adds a virtual_machine entry to the database
///
/// # Arguments
/// * `virtual_machine` - The virtual_machine entry to insert
///
/// # Returns
/// * `Ok(usize)` with the number of rows inserted on success
/// * `Err` with an appropriate error on failure
pub fn add_virtual_machine(virtual_machine: VirtualMachineEntry) -> QueryResult<usize> {
    let mut conn = db_handle::DB_CONN.lock_or_recover();
    use self::virtual_machines::dsl::*;
    diesel::insert_into(virtual_machines)
        .values(virtual_machine)
        .execute(&mut *conn)
}

/// Retrieves a specific virtual_machine from the database
///
/// # Arguments
/// * `virtual_machine_uuid` - Unique identifier of the virtual_machine to retrieve
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(VirtualMachineEntry)` with the virtual_machine on success
/// * `Err(enums::DbError)` with an appropriate error on failure
pub fn get_virtual_machine(
    virtual_machine_uuid: &Uuid,
    context: &UserContext,
) -> Result<VirtualMachineEntry, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock_or_recover();
    use self::virtual_machines::dsl::*;

    // Build the query with appropriate filters based on user permissions
    let mut query = virtual_machines
        .filter(uuid.eq(virtual_machine_uuid.to_string()))
        .into_boxed();

    // Apply project and ownership filters for non-admin users
    if context.is_admin != true.to_string() {
        query = query.filter(project_id.eq(context.project_id.clone()));
    }

    // Execute the query and return the result
    match query
        .select(VirtualMachineEntry::as_select())
        .first::<VirtualMachineEntry>(&mut *conn)
    {
        Ok(virtual_machine) => Ok(virtual_machine),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Lists all active virtual_machines of the host without any filter by user or project.
///
/// It is used to report the virtual_machines of the host to hanami, when the host registers.
///
/// # Returns
/// * `Ok(Vec<VirtualMachineEntry>)` with the list of active virtual_machines on success
/// * `Err` with an appropriate error on failure
pub fn list_all_virtual_machines() -> QueryResult<Vec<VirtualMachineEntry>> {
    let mut conn = db_handle::DB_CONN.lock_or_recover();
    use self::virtual_machines::dsl::*;

    virtual_machines
        .select(VirtualMachineEntry::as_select())
        .load(&mut *conn)
}

/// Lists all active virtual_machines from the database, applying appropriate filters based on user permissions
///
/// # Arguments
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(Vec<VirtualMachineEntry>)` with the list of virtual_machines on success
/// * `Err` with an appropriate error on failure
pub fn list_virtual_machines(context: &UserContext) -> QueryResult<Vec<VirtualMachineEntry>> {
    let mut conn = db_handle::DB_CONN.lock_or_recover();
    use self::virtual_machines::dsl::*;

    // Build the query with appropriate filters based on user permissions
    let mut query = virtual_machines.into_boxed();

    // Apply project and ownership filters for non-admin users
    if context.is_admin != true.to_string() {
        query = query.filter(project_id.eq(context.project_id.clone()));
    }

    // Execute the query and return the results
    query
        .select(VirtualMachineEntry::as_select())
        .load(&mut *conn)
}

/// Sets the image, the public-key and the volume of a reserved virtual_machine
///
/// A virtual_machine is reserved without an image, a public-key and a volume. They are chosen,
/// when the virtual_machine is really created, and are stored here, so the task, which creates it,
/// can read them from the database.
///
/// # Arguments
/// * `virtual_machine_uuid` - Unique identifier of the virtual_machine to update
/// * `new_image_uuid` - Unique identifier of the image of the virtual_machine, the nil-UUID for a
///   volume, which was already used before
/// * `new_public_key_uuid` - Unique identifier of the public-key of the virtual_machine
/// * `new_volume_uuid` - Volume, which is the root-disk, or None for a local root-disk
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(())` on success
/// * `Err(enums::DbError)` with an appropriate error on failure
pub fn set_virtual_machine_image(
    virtual_machine_uuid: &Uuid,
    new_image_uuid: &Uuid,
    new_public_key_uuid: &Uuid,
    new_volume_uuid: Option<&Uuid>,
    context: &UserContext,
) -> Result<(), enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    // First verify that the virtual_machine exists and the user has permission to update it
    get_virtual_machine(virtual_machine_uuid, context)?;

    let mut conn = db_handle::DB_CONN.lock_or_recover();
    use self::virtual_machines::dsl::*;

    match diesel::update(virtual_machines.filter(uuid.eq(virtual_machine_uuid.to_string())))
        .set((
            image_uuid.eq(new_image_uuid.to_string()),
            public_key_uuid.eq(new_public_key_uuid.to_string()),
            volume_uuid.eq(new_volume_uuid.map(Uuid::to_string)),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(&mut *conn)
    {
        Ok(_) => Ok(()),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Updates the image, public-key, seed-image and root-disk of an existing virtual_machine
///
/// # Arguments
/// * `virtual_machine_uuid` - Unique identifier of the virtual_machine to update
/// * `new_image_uuid` - Unique identifier of the new image of the virtual_machine
/// * `new_public_key_uuid` - Unique identifier of the new public-key of the virtual_machine
/// * `new_seed_path` - New path to the cloud-init seed-image of the virtual_machine
/// * `new_root_disk_path` - New optional path to the root-disk-image of the virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(())` on success
/// * `Err(enums::DbError)` with an appropriate error on failure
pub fn update_virtual_machine(
    virtual_machine_uuid: &Uuid,
    new_image_uuid: &Uuid,
    new_public_key_uuid: &Uuid,
    new_seed_path: &str,
    new_root_disk_path: Option<String>,
    context: &UserContext,
) -> Result<(), enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    // First verify that the virtual_machine exists and the user has permission to update it
    get_virtual_machine(virtual_machine_uuid, context)?;

    let mut conn = db_handle::DB_CONN.lock_or_recover();
    use self::virtual_machines::dsl::*;

    // Update the values and set the update timestamp and user
    match diesel::update(virtual_machines.filter(uuid.eq(virtual_machine_uuid.to_string())))
        .set((
            image_uuid.eq(new_image_uuid.to_string()),
            public_key_uuid.eq(new_public_key_uuid.to_string()),
            seed_path.eq(new_seed_path),
            root_disk_path.eq(new_root_disk_path),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(&mut *conn)
    {
        Ok(_) => Ok(()),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Updates the power-state of an existing virtual_machine
///
/// # Arguments
/// * `virtual_machine_uuid` - Unique identifier of the virtual_machine to update
/// * `new_vm_state` - New state of the virtual_machine
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(())` on success
/// * `Err(enums::DbError)` with an appropriate error on failure
pub fn update_virtual_machine_state(
    virtual_machine_uuid: &Uuid,
    new_vm_state: &VirtualMachineState,
    context: &UserContext,
) -> Result<(), enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    // First verify that the virtual_machine exists and the user has permission to update it
    get_virtual_machine(virtual_machine_uuid, context)?;

    let mut conn = db_handle::DB_CONN.lock_or_recover();
    use self::virtual_machines::dsl::*;

    match diesel::update(virtual_machines.filter(uuid.eq(virtual_machine_uuid.to_string())))
        .set((
            vm_state.eq(new_vm_state.as_str()),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(&mut *conn)
    {
        Ok(_) => Ok(()),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Deletes a specific virtual_machine from the database
///
/// # Arguments
/// * `virtual_machine_uuid` - Unique identifier of the virtual_machine to delete
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(())` on success
/// * `Err(enums::DbError)` with an appropriate error on failure
pub fn delete_virtual_machine(
    virtual_machine_uuid: &Uuid,
    context: &UserContext,
) -> Result<(), enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    // First verify that the virtual_machine exists and the user has permission to delete it
    get_virtual_machine(virtual_machine_uuid, context)?;

    let mut conn = db_handle::DB_CONN.lock_or_recover();
    use self::virtual_machines::dsl::*;

    match diesel::delete(virtual_machines.filter(uuid.eq(virtual_machine_uuid.to_string())))
        .execute(&mut *conn)
    {
        Ok(_) => Ok(()),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Removes a virtual_machine from the database without a permission-check
///
/// Unlike `delete_virtual_machine`, it needs no user context. It is used for a virtual_machine,
/// which was migrated to another host or whose migration to this host failed, so it can be
/// migrated back to this host later with its UUID.
///
/// # Arguments
/// * `virtual_machine_uuid` - Unique identifier of the virtual_machine to remove
///
/// # Returns
/// * `Ok(())` on success, also if there was no entry
/// * `Err(enums::DbError)` if the database failed
pub fn remove_virtual_machine(virtual_machine_uuid: &Uuid) -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock_or_recover();
    use self::virtual_machines::dsl::*;

    diesel::delete(virtual_machines.filter(uuid.eq(virtual_machine_uuid.to_string())))
        .execute(&mut *conn)
        .map(|_| ())
        .map_err(|e| {
            log::error!("Database-error: {e:?}");
            enums::DbError::InternalError
        })
}

/// Checks, if a virtual_machine with the UUID exists on this host.
///
/// It is used to check, if a predefined UUID is still free, before a virtual_machine with this
/// UUID is reserved.
///
/// # Arguments
///
/// * `virtual_machine_uuid` - The UUID of the virtual_machine
///
/// # Returns
///
/// A QueryResult containing true, if the UUID is used by a virtual_machine
pub fn virtual_machine_exists(virtual_machine_uuid: &Uuid) -> QueryResult<bool> {
    let mut conn = db_handle::DB_CONN.lock_or_recover();
    use self::virtual_machines::dsl::*;

    virtual_machines
        .filter(uuid.eq(virtual_machine_uuid.to_string()))
        .select(count_star())
        .first::<i64>(&mut *conn)
        .map(|count| count > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_common::enums::ProjectRole;
    use serial_test::serial;

    fn hard_delete_virtual_machine(virtual_machine_uuid: &Uuid) {
        let _ = remove_virtual_machine(virtual_machine_uuid);
    }

    #[test]
    #[serial]
    fn test_add_get_virtual_machine() {
        let uuid1 = Uuid::new_v4();

        let project_id = "test-project".to_string();
        let owner_id = "test-user".to_string();
        let context = UserContext {
            token: "".to_string(),
            user_id: owner_id.clone(),
            project_id: project_id.clone(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        let virtual_machine = VirtualMachineEntry {
            uuid: uuid1,
            name: "Alice".to_string(),
            vm_state: VirtualMachineState::Reserved.to_string(),
            number_of_cores: 2,
            memory_size: 4096,
            disk_size: 10,
            disk_type: "LOCAL".to_string(),
            volume_uuid: None,
            image_uuid: Uuid::new_v4(),
            public_key_uuid: Uuid::new_v4(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(192, 168, 100, 2),
            root_disk_path: Some("/tmp/ubuntu-24.04.raw".to_string()),
            seed_path: "/tmp/seed.iso".to_string(),
            tap_name: "tap-vm".to_string(),
            mac_address: "02:00:00:00:00:42".to_string(),
            owner_id: owner_id.clone(),
            project_id: project_id.clone(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_virtual_machine(&uuid1);

        add_virtual_machine(virtual_machine.clone()).unwrap();
        match get_virtual_machine(&uuid1, &context) {
            Ok(retrieved_virtual_machine) => {
                assert_eq!(retrieved_virtual_machine.uuid, virtual_machine.uuid);
                assert_eq!(retrieved_virtual_machine.name, virtual_machine.name);
                assert_eq!(retrieved_virtual_machine.vm_state, virtual_machine.vm_state);
                assert_eq!(
                    retrieved_virtual_machine.number_of_cores,
                    virtual_machine.number_of_cores
                );
                assert_eq!(
                    retrieved_virtual_machine.memory_size,
                    virtual_machine.memory_size
                );
                assert_eq!(
                    retrieved_virtual_machine.disk_size,
                    virtual_machine.disk_size
                );
                assert_eq!(
                    retrieved_virtual_machine.image_uuid,
                    virtual_machine.image_uuid
                );
                assert_eq!(
                    retrieved_virtual_machine.public_key_uuid,
                    virtual_machine.public_key_uuid
                );
                assert_eq!(
                    retrieved_virtual_machine.network_uuid,
                    virtual_machine.network_uuid
                );
                assert_eq!(
                    retrieved_virtual_machine.internal_ip,
                    virtual_machine.internal_ip
                );
                assert_eq!(
                    retrieved_virtual_machine.root_disk_path,
                    virtual_machine.root_disk_path
                );
                assert_eq!(
                    retrieved_virtual_machine.seed_path,
                    virtual_machine.seed_path
                );
                assert_eq!(retrieved_virtual_machine.tap_name, virtual_machine.tap_name);
                assert_eq!(
                    retrieved_virtual_machine.mac_address,
                    virtual_machine.mac_address
                );
                assert_eq!(retrieved_virtual_machine.owner_id, virtual_machine.owner_id);
                assert_eq!(
                    retrieved_virtual_machine.project_id,
                    virtual_machine.project_id
                );
                assert_eq!(
                    retrieved_virtual_machine.created_by,
                    virtual_machine.created_by
                );
                assert_eq!(
                    retrieved_virtual_machine.updated_by,
                    virtual_machine.updated_by
                );
            }
            Err(_) => {
                assert_eq!(true, false);
            }
        };

        hard_delete_virtual_machine(&uuid1);
    }

    #[test]
    #[serial]
    fn test_list_virtual_machines() {
        let uuid1 = Uuid::new_v4();
        let uuid2 = Uuid::new_v4();

        let project_id = "test-project".to_string();
        let owner_id = "test-user".to_string();
        let context = UserContext {
            token: "".to_string(),
            user_id: owner_id.clone(),
            project_id: project_id.clone(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        let virtual_machine1 = VirtualMachineEntry {
            uuid: uuid1,
            name: "Alice".to_string(),
            vm_state: VirtualMachineState::Reserved.to_string(),
            number_of_cores: 2,
            memory_size: 4096,
            disk_size: 10,
            disk_type: "LOCAL".to_string(),
            volume_uuid: None,
            image_uuid: Uuid::new_v4(),
            public_key_uuid: Uuid::new_v4(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(192, 168, 100, 2),
            root_disk_path: Some("/tmp/ubuntu-24.04.raw".to_string()),
            seed_path: "/tmp/seed.iso".to_string(),
            tap_name: "tap-vm".to_string(),
            mac_address: "02:00:00:00:00:42".to_string(),
            owner_id: owner_id.clone(),
            project_id: project_id.clone(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        let virtual_machine2 = VirtualMachineEntry {
            uuid: uuid2,
            name: "Bob".to_string(),
            vm_state: VirtualMachineState::Reserved.to_string(),
            number_of_cores: 2,
            memory_size: 4096,
            disk_size: 10,
            disk_type: "LOCAL".to_string(),
            volume_uuid: None,
            image_uuid: Uuid::new_v4(),
            public_key_uuid: Uuid::new_v4(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(192, 168, 100, 2),
            root_disk_path: Some("/tmp/ubuntu-24.04.raw".to_string()),
            seed_path: "/tmp/seed.iso".to_string(),
            tap_name: "tap-vm".to_string(),
            mac_address: "02:00:00:00:00:42".to_string(),
            owner_id: owner_id.clone(),
            project_id: project_id.clone(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_virtual_machine(&uuid1);
        hard_delete_virtual_machine(&uuid2);

        add_virtual_machine(virtual_machine1).unwrap();
        add_virtual_machine(virtual_machine2).unwrap();
        // a deleted virtual_machine is not listed anymore
        assert!(delete_virtual_machine(&uuid2, &context).is_ok());
        let virtual_machines = list_virtual_machines(&context).unwrap();
        assert_eq!(virtual_machines.len(), 1);
        hard_delete_virtual_machine(&uuid1);
        hard_delete_virtual_machine(&uuid2);
    }

    #[test]
    #[serial]
    fn test_delete_virtual_machine() {
        let uuid1 = Uuid::new_v4();

        let project_id = "test-project".to_string();
        let owner_id = "test-user".to_string();
        let context = UserContext {
            token: "".to_string(),
            user_id: owner_id.clone(),
            project_id: project_id.clone(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        let virtual_machine = VirtualMachineEntry {
            uuid: uuid1,
            name: "Alice".to_string(),
            vm_state: VirtualMachineState::Reserved.to_string(),
            number_of_cores: 2,
            memory_size: 4096,
            disk_size: 10,
            disk_type: "LOCAL".to_string(),
            volume_uuid: None,
            image_uuid: Uuid::new_v4(),
            public_key_uuid: Uuid::new_v4(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(192, 168, 100, 2),
            root_disk_path: Some("/tmp/ubuntu-24.04.raw".to_string()),
            seed_path: "/tmp/seed.iso".to_string(),
            tap_name: "tap-vm".to_string(),
            mac_address: "02:00:00:00:00:42".to_string(),
            owner_id: owner_id.clone(),
            project_id: project_id.clone(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_virtual_machine(&uuid1);

        add_virtual_machine(virtual_machine).unwrap();
        let _ = delete_virtual_machine(&uuid1, &context);
        let result = get_virtual_machine(&uuid1, &context);
        assert!(result.is_err());

        hard_delete_virtual_machine(&uuid1);
    }

    #[test]
    #[serial]
    fn test_remove_virtual_machine() {
        let uuid1 = Uuid::new_v4();
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user".to_string(),
            project_id: "test-project".to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        let new_virtual_machine = || NewVirtualMachine {
            uuid: uuid1,
            name: "Alice".to_string(),
            number_of_cores: 2,
            memory_size: 4096,
            disk_size: 10,
            disk_type: DiskType::Local,
            image_uuid: Uuid::new_v4(),
            public_key_uuid: Uuid::new_v4(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(192, 168, 100, 2),
            root_disk_path: None,
            seed_path: "".to_string(),
            tap_name: "tap-vm".to_string(),
            mac_address: "02:00:00:00:00:42".to_string(),
        };

        add_new_virtual_machine(new_virtual_machine(), &context).unwrap();
        // the uuid is unique
        assert!(add_new_virtual_machine(new_virtual_machine(), &context).is_err());

        // a removed virtual_machine is not reported to hanami anymore ...
        assert!(remove_virtual_machine(&uuid1).is_ok());
        let existing = list_all_virtual_machines().unwrap();
        assert!(existing.iter().all(|entry| entry.uuid != uuid1));

        // ... and its uuid can be used again, for example by a migration back to this host
        add_new_virtual_machine(new_virtual_machine(), &context).unwrap();
        assert!(get_virtual_machine(&uuid1, &context).is_ok());

        // removing a virtual_machine, which doesn't exist, is not an error
        assert!(remove_virtual_machine(&uuid1).is_ok());
        assert!(remove_virtual_machine(&uuid1).is_ok());
    }

    #[test]
    #[serial]
    fn test_delete_frees_the_uuid() {
        let uuid1 = Uuid::new_v4();
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user".to_string(),
            project_id: "test-project".to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        let entry = || VirtualMachineEntry {
            uuid: uuid1,
            name: "Alice".to_string(),
            vm_state: VirtualMachineState::Migrating.to_string(),
            number_of_cores: 2,
            memory_size: 4096,
            disk_size: 10,
            disk_type: "LOCAL".to_string(),
            volume_uuid: None,
            image_uuid: Uuid::new_v4(),
            public_key_uuid: Uuid::new_v4(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(192, 168, 100, 2),
            root_disk_path: None,
            seed_path: "".to_string(),
            tap_name: "tap-vm".to_string(),
            mac_address: "02:00:00:00:00:42".to_string(),
            owner_id: "test-user".to_string(),
            project_id: "test-project".to_string(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_virtual_machine(&uuid1);

        // an existing virtual_machine blocks its uuid
        add_virtual_machine(entry()).unwrap();
        assert!(virtual_machine_exists(&uuid1).unwrap());
        assert!(matches!(
            add_virtual_machine(entry()),
            Err(diesel::result::Error::DatabaseError(
                diesel::result::DatabaseErrorKind::UniqueViolation,
                _
            ))
        ));

        // the deletion removes the entry, so the uuid can be used again, for example by the
        // migration of a virtual_machine, which was restored onto another host
        assert!(delete_virtual_machine(&uuid1, &context).is_ok());
        assert!(!virtual_machine_exists(&uuid1).unwrap());
        add_virtual_machine(entry()).unwrap();

        hard_delete_virtual_machine(&uuid1);
    }

    #[test]
    #[serial]
    fn test_update_virtual_machine_state() {
        let uuid1 = Uuid::new_v4();

        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user".to_string(),
            project_id: "test-project".to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        hard_delete_virtual_machine(&uuid1);

        let new_virtual_machine = NewVirtualMachine {
            uuid: uuid1,
            name: "Alice".to_string(),
            number_of_cores: 2,
            memory_size: 4096,
            disk_size: 10,
            disk_type: DiskType::Local,
            image_uuid: Uuid::nil(),
            public_key_uuid: Uuid::nil(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(192, 168, 100, 2),
            root_disk_path: None,
            seed_path: "".to_string(),
            tap_name: "tap-vm".to_string(),
            mac_address: "02:00:00:00:00:42".to_string(),
        };
        add_new_virtual_machine(new_virtual_machine, &context).unwrap();

        // a new virtual_machine starts as reserved
        let virtual_machine = get_virtual_machine(&uuid1, &context)
            .ok()
            .expect("virtual_machine not found");
        assert_eq!(virtual_machine.vm_state, "RESERVED");

        update_virtual_machine_state(&uuid1, &VirtualMachineState::Stopped, &context)
            .ok()
            .expect("failed to update state");
        let virtual_machine = get_virtual_machine(&uuid1, &context)
            .ok()
            .expect("virtual_machine not found");
        assert_eq!(virtual_machine.vm_state, "STOPPED");

        // an unknown virtual_machine can not be updated
        let result =
            update_virtual_machine_state(&Uuid::new_v4(), &VirtualMachineState::Running, &context);
        assert!(matches!(result, Err(enums::DbError::NotFound)));

        hard_delete_virtual_machine(&uuid1);
    }

    #[test]
    #[serial]
    fn test_virtual_machines_permissions() {
        let uuid1 = Uuid::new_v4();
        let uuid2 = Uuid::new_v4();
        let uuid3 = Uuid::new_v4();

        let virtual_machine1 = VirtualMachineEntry {
            uuid: uuid1,
            name: "Alice".to_string(),
            vm_state: VirtualMachineState::Reserved.to_string(),
            number_of_cores: 1,
            memory_size: 1024,
            disk_size: 10,
            disk_type: "LOCAL".to_string(),
            volume_uuid: None,
            image_uuid: Uuid::new_v4(),
            public_key_uuid: Uuid::new_v4(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(192, 168, 100, 2),
            root_disk_path: Some("/tmp/ubuntu-24.04.raw".to_string()),
            seed_path: "/tmp/seed.iso".to_string(),
            tap_name: "tap-vm".to_string(),
            mac_address: "02:00:00:00:00:42".to_string(),
            owner_id: "test-user-42".to_string(),
            project_id: "test_permissions_1".to_string(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        let virtual_machine2 = VirtualMachineEntry {
            uuid: uuid2,
            name: "Bob".to_string(),
            vm_state: VirtualMachineState::Reserved.to_string(),
            number_of_cores: 1,
            memory_size: 1024,
            disk_size: 10,
            disk_type: "LOCAL".to_string(),
            volume_uuid: None,
            image_uuid: Uuid::new_v4(),
            public_key_uuid: Uuid::new_v4(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(192, 168, 100, 2),
            root_disk_path: Some("/tmp/ubuntu-24.04.raw".to_string()),
            seed_path: "/tmp/seed.iso".to_string(),
            tap_name: "tap-vm".to_string(),
            mac_address: "02:00:00:00:00:42".to_string(),
            owner_id: "test-user-43".to_string(),
            project_id: "test_permissions_1".to_string(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        let virtual_machine3 = VirtualMachineEntry {
            uuid: uuid3,
            name: "Poi".to_string(),
            vm_state: VirtualMachineState::Reserved.to_string(),
            number_of_cores: 1,
            memory_size: 1024,
            disk_size: 10,
            disk_type: "LOCAL".to_string(),
            volume_uuid: None,
            image_uuid: Uuid::new_v4(),
            public_key_uuid: Uuid::new_v4(),
            network_uuid: Uuid::new_v4(),
            internal_ip: Ipv4Addr::new(192, 168, 100, 2),
            root_disk_path: Some("/tmp/ubuntu-24.04.raw".to_string()),
            seed_path: "/tmp/seed.iso".to_string(),
            tap_name: "tap-vm".to_string(),
            mac_address: "02:00:00:00:00:42".to_string(),
            owner_id: "test-user-44".to_string(),
            project_id: "test_permissions_2".to_string(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_virtual_machine(&uuid1);
        hard_delete_virtual_machine(&uuid2);
        hard_delete_virtual_machine(&uuid3);

        add_virtual_machine(virtual_machine1).unwrap();
        add_virtual_machine(virtual_machine2).unwrap();
        add_virtual_machine(virtual_machine3).unwrap();

        // list-test normal user
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user-42".to_string(),
            project_id: "test_permissions_1".to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        let virtual_machines = list_virtual_machines(&context).unwrap();
        // members see all entries of their project, also the ones of other users
        assert_eq!(virtual_machines.len(), 2);

        // list-test project-admin
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user-42".to_string(),
            project_id: "test_permissions_1".to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Admin.to_string(),
        };
        let virtual_machines = list_virtual_machines(&context).unwrap();
        assert_eq!(virtual_machines.len(), 2);

        // list-test admin
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user-42".to_string(),
            project_id: "test_permissions_1".to_string(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        let virtual_machines = list_virtual_machines(&context).unwrap();
        assert_eq!(virtual_machines.len(), 3);

        // get-test normal user
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user-42".to_string(),
            project_id: "test_permissions_1".to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        match get_virtual_machine(&uuid1, &context) {
            Ok(retrieved_virtual_machine) => {
                assert_eq!(retrieved_virtual_machine.uuid, uuid1.clone());
            }
            Err(_) => {
                assert_eq!(true, false);
            }
        };

        // get-test normal user false uuid
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user-42".to_string(),
            project_id: "test_permissions_1".to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        if get_virtual_machine(&uuid3, &context).is_ok() {
            assert_eq!(true, false);
        };

        // delete-test normal user false uuid
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user-42".to_string(),
            project_id: "test_permissions_1".to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        if delete_virtual_machine(&uuid3, &context).is_ok() {
            assert_eq!(true, false);
        };

        hard_delete_virtual_machine(&uuid1);
        hard_delete_virtual_machine(&uuid2);
        hard_delete_virtual_machine(&uuid3);
    }
}
