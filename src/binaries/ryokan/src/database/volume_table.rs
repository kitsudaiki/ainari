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

//! Volumes, which are stored in the storage-backend of an onsen-host and attached by the
//! sakura-hosts as disk of a virtual_machine.
//!
//! Every change of the state of a volume is a single update, which only matches, if the volume is
//! in one of the expected states. So the check and the change can't be interrupted by another
//! request, and for example two virtual_machines can never attach the same volume.

use chrono::{DateTime, Utc};
use diesel::dsl::count_star;
use diesel::prelude::*;
use uuid::Uuid;

use crate::database::backup_table::StatusChange;
use crate::database::db_handle;
use crate::database::host_table;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::VolumeStatus;

use ainari_common::database::DbConnection;
use ainari_common::enums;
use ainari_common::objects::*;

// Define the schema
table! {
    volumes (uuid) {
        uuid -> Varchar,
        backend_id -> Varchar,
        name -> Varchar,
        host_uuid -> Varchar,
        backend_type -> Varchar,
        size -> BigInt,
        secret_uuid -> Varchar,
        is_initialized -> Bool,
        is_snapshot -> Bool,
        volume_status -> Varchar,
        attached_vm_uuid -> Nullable<Varchar>,
        attached_host_uuid -> Nullable<Varchar>,
        migration_host_uuid -> Nullable<Varchar>,
        restore_host_uuid -> Nullable<Varchar>,
        restore_backend_id -> Nullable<Varchar>,
        restore_secret_uuid -> Nullable<Varchar>,
        restore_snapshot_uuid -> Nullable<Varchar>,
        owner_id -> Varchar,
        project_id -> Varchar,
        created_at -> Varchar,
        created_by -> Varchar,
        updated_at -> Varchar,
        updated_by -> Varchar,
    }
}

/// Represents a volume entry in the database.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = volumes)]
pub struct VolumeEntry {
    /// UUID of the volume, which stays the same for the whole life of the volume
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub uuid: Uuid,
    /// Name of the volume in the storage-backend of the onsen, which changes with a restore
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub backend_id: Uuid,
    /// Name of the volume, which was given by the user
    pub name: String,
    /// Onsen-host, in whose storage-backend the volume is stored
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub host_uuid: Uuid,
    /// Type of the storage-backend of the onsen-host at the creation of the volume
    pub backend_type: String,
    /// Size of the volume in GiB
    pub size: i64,
    /// Secret in the omamori, which is the passphrase of the encryption of the volume
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub secret_uuid: Uuid,
    /// True, if the volume was already formatted by a sakura-host
    pub is_initialized: bool,
    /// True, if the volume is a snapshot of the root-disk of a virtual_machine
    pub is_snapshot: bool,
    /// State of the volume (see `VolumeStatus`)
    pub volume_status: String,
    /// Virtual_machine, which uses the volume
    #[diesel(serialize_as = DbOptUuid, deserialize_as = DbOptUuid)]
    pub attached_vm_uuid: Option<Uuid>,
    /// Sakura-host, on which the volume is open
    #[diesel(serialize_as = DbOptUuid, deserialize_as = DbOptUuid)]
    pub attached_host_uuid: Option<Uuid>,
    /// Target sakura-host during a live migration
    #[diesel(serialize_as = DbOptUuid, deserialize_as = DbOptUuid)]
    pub migration_host_uuid: Option<Uuid>,
    /// Onsen-host of the copy of a snapshot during a restore
    #[diesel(serialize_as = DbOptUuid, deserialize_as = DbOptUuid)]
    pub restore_host_uuid: Option<Uuid>,
    /// Name of the copy of a snapshot in the storage-backend during a restore
    #[diesel(serialize_as = DbOptUuid, deserialize_as = DbOptUuid)]
    pub restore_backend_id: Option<Uuid>,
    /// Secret of the copy of a snapshot during a restore
    #[diesel(serialize_as = DbOptUuid, deserialize_as = DbOptUuid)]
    pub restore_secret_uuid: Option<Uuid>,
    /// Snapshot-volume, which is restored right now
    #[diesel(serialize_as = DbOptUuid, deserialize_as = DbOptUuid)]
    pub restore_snapshot_uuid: Option<Uuid>,
    /// ID of the user who owns this volume
    pub owner_id: String,
    /// ID of the project this volume belongs to
    pub project_id: String,
    /// Timestamp when the volume was created
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub created_at: DateTime<Utc>,
    /// ID of the user who created the volume
    pub created_by: String,
    /// Timestamp when the volume was last updated
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub updated_at: DateTime<Utc>,
    /// ID of the user who last updated the volume
    pub updated_by: String,
}

/// Limits of the quota of a project for its volumes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VolumeLimits {
    /// Maximum number of volumes, including the snapshot-volumes
    pub max_volume: i64,
    /// Maximum size of all volumes together in GiB
    pub max_volume_size: i64,
}

/// Result of adding a new volume.
#[derive(Debug, PartialEq)]
pub enum VolumeAddResult {
    /// The volume was added
    Added,
    /// The onsen-host doesn't exist, doesn't support volumes or is a backup-target
    NoVolumeHost,
    /// The project already has the maximum number of volumes
    TooManyVolumes,
    /// The volume would exceed the maximum size of all volumes of the project
    SizeExceeded,
}

/// Result of the start of a resize of a volume.
#[derive(Debug, PartialEq)]
pub enum VolumeResizeResult {
    /// The volume is `RESIZING` now. It contains the volume with its old size.
    Started(Box<VolumeEntry>),
    /// The volume is not `AVAILABLE`, for example because it is attached
    WrongStatus,
    /// The volume is a snapshot, which never changes
    IsSnapshot,
    /// The new size is not bigger than the current size
    NotBigger,
    /// The new size would exceed the maximum size of all volumes of the project
    SizeExceeded,
}

/// Creates a new volume entry with the state `CREATING`.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the new volume
/// * `backend_id` - Name of the volume in the storage-backend of the onsen
/// * `volume_name` - The name of the volume
/// * `host_uuid` - Onsen-host, which stores the volume
/// * `backend_type` - Type of the storage-backend of the onsen-host
/// * `size` - Size of the volume in GiB
/// * `secret_uuid` - Secret, which is the passphrase of the encryption of the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `VolumeEntry` - The new entry, which is not stored yet
#[allow(clippy::too_many_arguments)]
pub fn new_volume_entry(
    volume_uuid: &Uuid,
    backend_id: &Uuid,
    volume_name: &str,
    host_uuid: &Uuid,
    backend_type: &str,
    size: i64,
    secret_uuid: &Uuid,
    context: &UserContext,
) -> VolumeEntry {
    VolumeEntry {
        uuid: *volume_uuid,
        backend_id: *backend_id,
        name: volume_name.to_owned(),
        host_uuid: *host_uuid,
        backend_type: backend_type.to_owned(),
        size,
        secret_uuid: *secret_uuid,
        is_initialized: false,
        is_snapshot: false,
        volume_status: VolumeStatus::Creating.to_string(),
        attached_vm_uuid: None,
        attached_host_uuid: None,
        migration_host_uuid: None,
        restore_host_uuid: None,
        restore_backend_id: None,
        restore_secret_uuid: None,
        restore_snapshot_uuid: None,
        owner_id: context.user_id.clone(),
        project_id: context.project_id.clone(),
        created_at: Utc::now(),
        created_by: context.user_id.clone(),
        updated_at: Utc::now(),
        updated_by: context.user_id.clone(),
    }
}

/// Adds a volume to the database, if it fits into the quota of its project.
///
/// The quota and the onsen-host are checked within the same transaction like the insert, so two
/// requests at the same time can't exceed the quota together and the host can't be marked as
/// backup-target in between.
///
/// # Arguments
/// * `volume` - The volume to add
/// * `limits` - The limits of the quota of the project of the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<VolumeAddResult>` - If the volume was added, or why not
pub fn add_volume(
    volume: VolumeEntry,
    limits: &VolumeLimits,
    context: &UserContext,
) -> QueryResult<VolumeAddResult> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::permission_denied_error());
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    conn.transaction(|conn| {
        if !host_table::is_volume_host(conn, &volume.host_uuid)? {
            return Ok(VolumeAddResult::NoVolumeHost);
        }

        let sizes = sizes_of_project(conn, &volume.project_id)?;
        if sizes.len() as i64 >= limits.max_volume {
            return Ok(VolumeAddResult::TooManyVolumes);
        }
        if sizes.iter().sum::<i64>() + volume.size > limits.max_volume_size {
            return Ok(VolumeAddResult::SizeExceeded);
        }

        diesel::insert_into(volumes).values(volume).execute(conn)?;
        Ok(VolumeAddResult::Added)
    })
}

/// Lists the sizes of all volumes of a project.
///
/// The sizes are summed up by the caller, because the type of the sum differs between the
/// databases.
///
/// # Arguments
/// * `conn` - The locked database-connection
/// * `project` - The ID of the project
///
/// # Returns
/// * `QueryResult<Vec<i64>>` - The sizes of the volumes in GiB
fn sizes_of_project(conn: &mut DbConnection, project: &str) -> QueryResult<Vec<i64>> {
    use self::volumes::dsl::*;

    volumes
        .filter(project_id.eq(project))
        .select(size)
        .load::<i64>(conn)
}

/// Retrieves a volume from the database.
///
/// Users only get the volumes of their own project, admins get all volumes.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume to retrieve
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<VolumeEntry, enums::DbError>` - The requested volume or an error
pub fn get_volume(
    volume_uuid: &Uuid,
    context: &UserContext,
) -> Result<VolumeEntry, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    let mut query = volumes
        .filter(uuid.eq(volume_uuid.to_string()))
        .into_boxed();
    if context.is_admin != true.to_string() {
        query = query.filter(project_id.eq(context.project_id.clone()));
    }

    match query
        .select(VolumeEntry::as_select())
        .first::<VolumeEntry>(&mut *conn)
    {
        Ok(volume) => Ok(volume),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Lists all volumes accessible to the user.
///
/// # Arguments
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<Vec<VolumeEntry>>` - The volumes of the project, or all volumes for an admin
pub fn list_volumes(context: &UserContext) -> QueryResult<Vec<VolumeEntry>> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    let mut query = volumes.into_boxed();
    if context.is_admin != true.to_string() {
        query = query.filter(project_id.eq(context.project_id.clone()));
    }

    query.select(VolumeEntry::as_select()).load(&mut *conn)
}

/// Counts the volumes of the user within the project of the context.
///
/// # Arguments
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `QueryResult<i64>` - The number of volumes of the user
pub fn count_volumes(context: &UserContext) -> QueryResult<i64> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    volumes
        .filter(project_id.eq(context.project_id.clone()))
        .filter(owner_id.eq(context.user_id.clone()))
        .select(count_star())
        .first::<i64>(&mut *conn)
}

/// Counts the volumes of a whole project.
///
/// # Arguments
/// * `project` - The ID of the project
///
/// # Returns
/// * `QueryResult<i64>` - The number of volumes of the project
pub fn count_volumes_of_project(project: &str) -> QueryResult<i64> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    volumes
        .filter(project_id.eq(project))
        .select(count_star())
        .first::<i64>(&mut *conn)
}

/// Counts the volumes, which are stored on an onsen-host, including the copies of a running
/// restore.
///
/// It takes the already locked connection, so it can be used within the transaction of another
/// table.
///
/// # Arguments
/// * `conn` - The locked database-connection
/// * `host` - UUID of the onsen-host
///
/// # Returns
/// * `QueryResult<i64>` - The number of volumes on the host
pub fn count_volumes_on_host(conn: &mut DbConnection, host: &Uuid) -> QueryResult<i64> {
    use self::volumes::dsl::*;

    let host = host.to_string();
    volumes
        .filter(host_uuid.eq(&host).or(restore_host_uuid.eq(&host)))
        .select(count_star())
        .first::<i64>(conn)
}

/// Converts the result of an update of the state of a volume.
///
/// # Arguments
/// * `result` - The number of updated rows or an error
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if no row matched the expected state
fn status_change(result: QueryResult<usize>) -> Result<StatusChange, enums::DbError> {
    match result {
        Ok(0) => Ok(StatusChange::WrongStatus),
        Ok(_) => Ok(StatusChange::Changed),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Converts a list of states into their values in the database.
fn status_values(states: &[VolumeStatus]) -> Vec<&'static str> {
    states.iter().map(VolumeStatus::as_str).collect()
}

/// Changes the state of a volume, which is in one of the expected states.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `expected` - The states, which allow the change
/// * `new_status` - The new state of the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - If the state was changed, or an error
pub fn change_volume_status(
    volume_uuid: &Uuid,
    expected: &[VolumeStatus],
    new_status: VolumeStatus,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    status_change(
        diesel::update(
            volumes.filter(
                uuid.eq(volume_uuid.to_string())
                    .and(volume_status.eq_any(status_values(expected))),
            ),
        )
        .set((
            volume_status.eq(new_status.as_str()),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(&mut *conn),
    )
}

/// Starts the deletion of a volume, which is not used by a virtual_machine.
///
/// A volume in the state `DELETING` can be deleted again, so a failed deletion can be repeated.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if the volume is in use
pub fn start_delete(
    volume_uuid: &Uuid,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    change_volume_status(
        volume_uuid,
        &[
            VolumeStatus::Available,
            VolumeStatus::Error,
            VolumeStatus::Deleting,
        ],
        VolumeStatus::Deleting,
        context,
    )
}

/// Removes a volume from the database, after it was deleted in the onsen.
///
/// Only a volume in the state `DELETING` can be removed, so a volume can't disappear from the
/// database, while it still exists in the storage-backend.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - If the volume was removed, or an error
pub fn delete_volume(
    volume_uuid: &Uuid,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    status_change(
        diesel::delete(
            volumes.filter(
                uuid.eq(volume_uuid.to_string())
                    .and(volume_status.eq(VolumeStatus::Deleting.as_str())),
            ),
        )
        .execute(&mut *conn),
    )
}

/// Starts to grow a volume, if it is `AVAILABLE` and the new size fits into the quota.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `new_size` - The new size of the volume in GiB
/// * `limits` - The limits of the quota of the project of the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<VolumeResizeResult, enums::DbError>` - If the resize was started, or why not
pub fn start_resize(
    volume_uuid: &Uuid,
    new_size: i64,
    limits: &VolumeLimits,
    context: &UserContext,
) -> Result<VolumeResizeResult, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let volume = get_volume(volume_uuid, context)?;

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    let result = conn.transaction::<_, diesel::result::Error, _>(|conn| {
        if volume.is_snapshot {
            return Ok(VolumeResizeResult::IsSnapshot);
        }
        if new_size <= volume.size {
            return Ok(VolumeResizeResult::NotBigger);
        }
        let used = sizes_of_project(conn, &volume.project_id)?
            .iter()
            .sum::<i64>();
        if used - volume.size + new_size > limits.max_volume_size {
            return Ok(VolumeResizeResult::SizeExceeded);
        }

        // the size is part of the filter, so a resize in between is not overwritten
        let changed = diesel::update(
            volumes.filter(
                uuid.eq(volume_uuid.to_string())
                    .and(size.eq(volume.size))
                    .and(volume_status.eq(VolumeStatus::Available.as_str())),
            ),
        )
        .set((
            volume_status.eq(VolumeStatus::Resizing.as_str()),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(conn)?;
        if changed == 0 {
            return Ok(VolumeResizeResult::WrongStatus);
        }
        Ok(VolumeResizeResult::Started(Box::new(volume.clone())))
    });

    result.map_err(|e| {
        log::error!("Database-error: {e:?}");
        enums::DbError::InternalError
    })
}

/// Finishes the resize of a volume, which makes it `AVAILABLE` again.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `new_size` - The new size of the volume in GiB, or None, if the resize failed and the volume
///   keeps its old size
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if the volume is not `RESIZING`
pub fn finish_resize(
    volume_uuid: &Uuid,
    new_size: Option<i64>,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    let Some(new_size) = new_size else {
        return change_volume_status(
            volume_uuid,
            &[VolumeStatus::Resizing],
            VolumeStatus::Available,
            context,
        );
    };

    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    status_change(
        diesel::update(
            volumes.filter(
                uuid.eq(volume_uuid.to_string())
                    .and(volume_status.eq(VolumeStatus::Resizing.as_str())),
            ),
        )
        .set((
            volume_status.eq(VolumeStatus::Available.as_str()),
            size.eq(new_size),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(&mut *conn),
    )
}

/// Starts the attachment of a volume to a virtual_machine.
///
/// Only an `AVAILABLE` volume of the project of the context can be attached, so a volume is
/// attached to at most one virtual_machine and a user can't attach the volume of another project.
/// A snapshot-volume is never the disk of a virtual_machine.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The virtual_machine, which uses the volume
/// * `sakura_host_uuid` - The sakura-host, which opens the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if the volume can't be attached
// used by the internal endpoints for the sakura-hosts, which follow with the attachment
#[allow(dead_code)]
pub fn try_attach(
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    sakura_host_uuid: &Uuid,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    status_change(
        diesel::update(
            volumes.filter(
                uuid.eq(volume_uuid.to_string())
                    .and(project_id.eq(context.project_id.clone()))
                    .and(is_snapshot.eq(false))
                    .and(volume_status.eq(VolumeStatus::Available.as_str())),
            ),
        )
        .set((
            volume_status.eq(VolumeStatus::Attaching.as_str()),
            attached_vm_uuid.eq(Some(vm_uuid.to_string())),
            attached_host_uuid.eq(Some(sakura_host_uuid.to_string())),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(&mut *conn),
    )
}

/// Finishes the attachment of a volume, which is the disk of the virtual_machine now.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The virtual_machine, which attached the volume
/// * `initialized` - True, if the sakura-host has formatted the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if the volume is not attached by the
///   virtual_machine
// used by the internal endpoints for the sakura-hosts, which follow with the attachment
#[allow(dead_code)]
pub fn finish_attach(
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    initialized: bool,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    let target = volumes.filter(
        uuid.eq(volume_uuid.to_string())
            .and(attached_vm_uuid.eq(vm_uuid.to_string()))
            .and(volume_status.eq(VolumeStatus::Attaching.as_str())),
    );
    // an initialized volume never becomes uninitialized again
    let result = if initialized {
        diesel::update(target)
            .set((
                volume_status.eq(VolumeStatus::InUse.as_str()),
                is_initialized.eq(true),
                updated_at.eq(Utc::now().to_rfc3339()),
                updated_by.eq(context.user_id.clone()),
            ))
            .execute(&mut *conn)
    } else {
        diesel::update(target)
            .set((
                volume_status.eq(VolumeStatus::InUse.as_str()),
                updated_at.eq(Utc::now().to_rfc3339()),
                updated_by.eq(context.user_id.clone()),
            ))
            .execute(&mut *conn)
    };
    status_change(result)
}

/// Marks a volume as initialized, after a sakura-host has formatted it.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if the volume doesn't exist
// used by the internal endpoints for the sakura-hosts, which follow with the attachment
#[allow(dead_code)]
pub fn mark_initialized(
    volume_uuid: &Uuid,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    status_change(
        diesel::update(volumes.filter(uuid.eq(volume_uuid.to_string())))
            .set((
                is_initialized.eq(true),
                updated_at.eq(Utc::now().to_rfc3339()),
                updated_by.eq(context.user_id.clone()),
            ))
            .execute(&mut *conn),
    )
}

/// Starts the detachment of a volume from its virtual_machine.
///
/// A failed attachment can be detached as well. A volume, which is migrated right now, can't be
/// detached, because it is open on two sakura-hosts.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The virtual_machine, which uses the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if the volume is not attached by the
///   virtual_machine or migrated right now
// used by the internal endpoints for the sakura-hosts, which follow with the attachment
#[allow(dead_code)]
pub fn start_detach(
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    status_change(
        diesel::update(
            volumes.filter(
                uuid.eq(volume_uuid.to_string())
                    .and(attached_vm_uuid.eq(vm_uuid.to_string()))
                    .and(migration_host_uuid.is_null())
                    .and(volume_status.eq_any(status_values(&[
                        VolumeStatus::Attaching,
                        VolumeStatus::InUse,
                        VolumeStatus::Detaching,
                    ]))),
            ),
        )
        .set((
            volume_status.eq(VolumeStatus::Detaching.as_str()),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(&mut *conn),
    )
}

/// Finishes the detachment of a volume, which is `AVAILABLE` again afterwards.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The virtual_machine, which used the volume
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if the volume is not detached by the
///   virtual_machine
// used by the internal endpoints for the sakura-hosts, which follow with the attachment
#[allow(dead_code)]
pub fn finish_detach(
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    status_change(
        diesel::update(
            volumes.filter(
                uuid.eq(volume_uuid.to_string())
                    .and(attached_vm_uuid.eq(vm_uuid.to_string()))
                    .and(volume_status.eq(VolumeStatus::Detaching.as_str())),
            ),
        )
        .set((
            volume_status.eq(VolumeStatus::Available.as_str()),
            attached_vm_uuid.eq(None::<String>),
            attached_host_uuid.eq(None::<String>),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(&mut *conn),
    )
}

/// Starts the live migration of the virtual_machine of a volume, which allows the target
/// sakura-host to open the volume as well.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The virtual_machine, which uses the volume
/// * `target_host_uuid` - The sakura-host, which runs the virtual_machine after the migration
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if the volume is not in use by the
///   virtual_machine, already migrated or the target is the current host
// used by the internal endpoints for the sakura-hosts, which follow with the attachment
#[allow(dead_code)]
pub fn start_migration(
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    target_host_uuid: &Uuid,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    status_change(
        diesel::update(
            volumes.filter(
                uuid.eq(volume_uuid.to_string())
                    .and(attached_vm_uuid.eq(vm_uuid.to_string()))
                    .and(attached_host_uuid.ne(target_host_uuid.to_string()))
                    .and(migration_host_uuid.is_null())
                    .and(volume_status.eq(VolumeStatus::InUse.as_str())),
            ),
        )
        .set((
            migration_host_uuid.eq(Some(target_host_uuid.to_string())),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(&mut *conn),
    )
}

/// Finishes a successful live migration, so the target sakura-host is the only one, which has
/// the volume open.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The migrated virtual_machine
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if no migration of the
///   virtual_machine runs
// used by the internal endpoints for the sakura-hosts, which follow with the attachment
#[allow(dead_code)]
pub fn finish_migration(
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    // the target is read first and set explicitly, because mysql and sqlite differ in the order,
    // in which the columns of an update are assigned
    let result = conn.transaction::<_, diesel::result::Error, _>(|conn| {
        let target = volumes.filter(
            uuid.eq(volume_uuid.to_string())
                .and(attached_vm_uuid.eq(vm_uuid.to_string()))
                .and(volume_status.eq(VolumeStatus::InUse.as_str())),
        );
        let Some(Some(new_host)) = target
            .clone()
            .select(migration_host_uuid)
            .first::<Option<String>>(conn)
            .optional()?
        else {
            return Ok(0);
        };
        diesel::update(target)
            .set((
                attached_host_uuid.eq(Some(new_host)),
                migration_host_uuid.eq(None::<String>),
                updated_at.eq(Utc::now().to_rfc3339()),
                updated_by.eq(context.user_id.clone()),
            ))
            .execute(conn)
    });
    status_change(result)
}

/// Aborts a failed live migration, so only the source sakura-host has the volume open again.
///
/// # Arguments
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The virtual_machine, whose migration failed
/// * `context` - The user context containing authentication information
///
/// # Returns
/// * `Result<StatusChange, enums::DbError>` - `WrongStatus`, if no migration of the
///   virtual_machine runs
// used by the internal endpoints for the sakura-hosts, which follow with the attachment
#[allow(dead_code)]
pub fn abort_migration(
    volume_uuid: &Uuid,
    vm_uuid: &Uuid,
    context: &UserContext,
) -> Result<StatusChange, enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::volumes::dsl::*;

    status_change(
        diesel::update(
            volumes.filter(
                uuid.eq(volume_uuid.to_string())
                    .and(attached_vm_uuid.eq(vm_uuid.to_string()))
                    .and(migration_host_uuid.is_not_null())
                    .and(volume_status.eq(VolumeStatus::InUse.as_str())),
            ),
        )
        .set((
            migration_host_uuid.eq(None::<String>),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(context.user_id.clone()),
        ))
        .execute(&mut *conn),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::host_table::HostEntry;
    use ainari_common::enums::ProjectRole;
    use serial_test::serial;

    const LIMITS: VolumeLimits = VolumeLimits {
        max_volume: 10,
        max_volume_size: 100,
    };

    fn ok<T>(result: Result<T, enums::DbError>) -> T {
        match result {
            Ok(value) => value,
            Err(_) => panic!("unexpected database-error"),
        }
    }

    fn context(project: &str) -> UserContext {
        UserContext {
            token: "".to_string(),
            user_id: "test-user".to_string(),
            project_id: project.to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        }
    }

    /// Adds an onsen-host, which stores volumes, unless it is a backup-target.
    fn add_host(supports_volumes: bool, is_backup_target: bool) -> Uuid {
        let host = HostEntry {
            uuid: Uuid::new_v4(),
            name: TEST_HOST_NAME.to_string(),
            address: format!("http://{}:10426", Uuid::new_v4()),
            is_backup_target,
            backend_type: "LOCAL".to_string(),
            supports_volumes,
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };
        host_table::add_host(host.clone()).unwrap();
        host.uuid
    }

    /// Name of the hosts of the tests, so they can be removed again
    const TEST_HOST_NAME: &str = "volume-test-onsen";

    fn hard_delete_volumes(project: &str) {
        use self::volumes::dsl::*;
        let mut conn = db_handle::DB_CONN.lock();
        let _ = diesel::delete(volumes.filter(project_id.eq(project))).execute(&mut *conn);
    }

    /// Removes the volumes of the project and all hosts of the tests.
    fn hard_delete_project(project: &str) {
        hard_delete_volumes(project);
        use crate::database::host_table::hosts::dsl::*;
        let mut conn = db_handle::DB_CONN.lock();
        let _ = diesel::delete(hosts.filter(name.eq(TEST_HOST_NAME))).execute(&mut *conn);
    }

    fn entry(host: &Uuid, volume_size: i64, context: &UserContext) -> VolumeEntry {
        new_volume_entry(
            &Uuid::new_v4(),
            &Uuid::new_v4(),
            "volume",
            host,
            "LOCAL",
            volume_size,
            &Uuid::new_v4(),
            context,
        )
    }

    /// Adds a volume of the given size and returns its UUID together with the result.
    fn add(host: &Uuid, volume_size: i64, context: &UserContext) -> (Uuid, VolumeAddResult) {
        let volume = entry(host, volume_size, context);
        let volume_uuid = volume.uuid;
        (volume_uuid, add_volume(volume, &LIMITS, context).unwrap())
    }

    fn set_available(volume_uuid: &Uuid, context: &UserContext) {
        let change = change_volume_status(
            volume_uuid,
            &[VolumeStatus::Creating],
            VolumeStatus::Available,
            context,
        );
        assert_eq!(ok(change), StatusChange::Changed);
    }

    /// Adds a volume with 10 GiB and makes it `AVAILABLE`.
    fn add_available(host: &Uuid, context: &UserContext) -> Uuid {
        let (volume_uuid, result) = add(host, 10, context);
        assert_eq!(result, VolumeAddResult::Added);
        set_available(&volume_uuid, context);
        volume_uuid
    }

    fn attach(volume_uuid: &Uuid, vm: &Uuid, sakura: &Uuid, context: &UserContext) {
        assert_eq!(
            ok(try_attach(volume_uuid, vm, sakura, context)),
            StatusChange::Changed
        );
    }

    #[test]
    #[serial]
    fn test_add_get_list_volume() {
        let project = "test-volume-add";
        let context = context(project);
        hard_delete_project(project);
        let host = add_host(true, false);

        let (volume_uuid, result) = add(&host, 10, &context);
        assert_eq!(result, VolumeAddResult::Added);
        let volume = ok(get_volume(&volume_uuid, &context));
        assert_eq!(volume.size, 10);
        assert_eq!(volume.volume_status, "CREATING");
        assert_eq!(volume.host_uuid, host);
        assert!(!volume.is_initialized);
        assert_eq!(list_volumes(&context).unwrap().len(), 1);
        assert_eq!(count_volumes(&context).unwrap(), 1);
        assert_eq!(count_volumes_of_project(project).unwrap(), 1);
        {
            let mut conn = db_handle::DB_CONN.lock();
            assert_eq!(count_volumes_on_host(&mut conn, &host).unwrap(), 1);
        }

        // the volume of another project is not visible
        let other = self::context("test-volume-other");
        assert!(matches!(
            get_volume(&volume_uuid, &other),
            Err(enums::DbError::NotFound)
        ));
        assert!(list_volumes(&other).unwrap().is_empty());

        hard_delete_project(project);
    }

    #[test]
    #[serial]
    fn test_add_volume_checks() {
        let project = "test-volume-checks";
        let context = context(project);
        hard_delete_project(project);

        // volumes are only stored on hosts, which support them and are no backup-targets
        let no_volumes = add_host(false, false);
        let backup_target = add_host(true, true);
        assert_eq!(
            add(&no_volumes, 10, &context).1,
            VolumeAddResult::NoVolumeHost
        );
        assert_eq!(
            add(&backup_target, 10, &context).1,
            VolumeAddResult::NoVolumeHost
        );
        assert_eq!(
            add(&Uuid::new_v4(), 10, &context).1,
            VolumeAddResult::NoVolumeHost
        );

        // the size of all volumes together is limited
        let host = add_host(true, false);
        assert_eq!(add(&host, 60, &context).1, VolumeAddResult::Added);
        assert_eq!(add(&host, 41, &context).1, VolumeAddResult::SizeExceeded);
        assert_eq!(add(&host, 40, &context).1, VolumeAddResult::Added);

        // the number of volumes is limited
        hard_delete_volumes(project);
        for _ in 0..LIMITS.max_volume {
            assert_eq!(add(&host, 1, &context).1, VolumeAddResult::Added);
        }
        assert_eq!(add(&host, 1, &context).1, VolumeAddResult::TooManyVolumes);

        hard_delete_project(project);
    }

    #[test]
    #[serial]
    fn test_delete_volume() {
        let project = "test-volume-delete";
        let context = context(project);
        hard_delete_project(project);
        let host = add_host(true, false);

        // a volume, which is still created, is not deleted
        let (volume_uuid, _) = add(&host, 10, &context);
        assert_eq!(
            ok(start_delete(&volume_uuid, &context)),
            StatusChange::WrongStatus
        );
        set_available(&volume_uuid, &context);

        // only a volume in the state DELETING is removed, the deletion can be repeated
        assert_eq!(
            ok(delete_volume(&volume_uuid, &context)),
            StatusChange::WrongStatus
        );
        assert_eq!(
            ok(start_delete(&volume_uuid, &context)),
            StatusChange::Changed
        );
        assert_eq!(
            ok(start_delete(&volume_uuid, &context)),
            StatusChange::Changed
        );
        assert_eq!(
            ok(delete_volume(&volume_uuid, &context)),
            StatusChange::Changed
        );
        assert!(matches!(
            get_volume(&volume_uuid, &context),
            Err(enums::DbError::NotFound)
        ));

        // an attached volume can't be deleted
        let volume_uuid = add_available(&host, &context);
        let vm = Uuid::new_v4();
        attach(&volume_uuid, &vm, &Uuid::new_v4(), &context);
        assert_eq!(
            ok(start_delete(&volume_uuid, &context)),
            StatusChange::WrongStatus
        );
        ok(finish_attach(&volume_uuid, &vm, false, &context));
        assert_eq!(
            ok(start_delete(&volume_uuid, &context)),
            StatusChange::WrongStatus
        );

        hard_delete_project(project);
    }

    #[test]
    #[serial]
    fn test_attach_detach() {
        let project = "test-volume-attach";
        let context = context(project);
        hard_delete_project(project);
        let host = add_host(true, false);
        let volume_uuid = add_available(&host, &context);
        let vm = Uuid::new_v4();
        let sakura = Uuid::new_v4();

        // the volume of another project can't be attached
        let other = self::context("test-volume-other");
        assert_eq!(
            ok(try_attach(&volume_uuid, &vm, &sakura, &other)),
            StatusChange::WrongStatus
        );

        attach(&volume_uuid, &vm, &sakura, &context);
        // no second virtual_machine can attach the volume
        assert_eq!(
            ok(try_attach(&volume_uuid, &Uuid::new_v4(), &sakura, &context)),
            StatusChange::WrongStatus
        );
        // only the virtual_machine, which attached the volume, can finish the attachment
        assert_eq!(
            ok(finish_attach(&volume_uuid, &Uuid::new_v4(), true, &context)),
            StatusChange::WrongStatus
        );
        assert_eq!(
            ok(finish_attach(&volume_uuid, &vm, true, &context)),
            StatusChange::Changed
        );
        let volume = ok(get_volume(&volume_uuid, &context));
        assert_eq!(volume.volume_status, "IN_USE");
        assert!(volume.is_initialized);
        assert_eq!(volume.attached_vm_uuid, Some(vm));
        assert_eq!(volume.attached_host_uuid, Some(sakura));
        assert_eq!(
            ok(try_attach(&volume_uuid, &Uuid::new_v4(), &sakura, &context)),
            StatusChange::WrongStatus
        );

        // only the virtual_machine of the volume can detach it
        assert_eq!(
            ok(start_detach(&volume_uuid, &Uuid::new_v4(), &context)),
            StatusChange::WrongStatus
        );
        assert_eq!(
            ok(finish_detach(&volume_uuid, &vm, &context)),
            StatusChange::WrongStatus
        );
        assert_eq!(
            ok(start_detach(&volume_uuid, &vm, &context)),
            StatusChange::Changed
        );
        assert_eq!(
            ok(finish_detach(&volume_uuid, &vm, &context)),
            StatusChange::Changed
        );
        let volume = ok(get_volume(&volume_uuid, &context));
        assert_eq!(volume.volume_status, "AVAILABLE");
        assert_eq!(volume.attached_vm_uuid, None);
        assert_eq!(volume.attached_host_uuid, None);
        // an initialized volume stays initialized
        assert!(volume.is_initialized);

        // a not formatted volume stays not initialized, until it is marked
        let volume_uuid = add_available(&host, &context);
        let vm = Uuid::new_v4();
        attach(&volume_uuid, &vm, &sakura, &context);
        ok(finish_attach(&volume_uuid, &vm, false, &context));
        assert!(!ok(get_volume(&volume_uuid, &context)).is_initialized);
        assert_eq!(
            ok(mark_initialized(&volume_uuid, &context)),
            StatusChange::Changed
        );
        assert!(ok(get_volume(&volume_uuid, &context)).is_initialized);

        hard_delete_project(project);
    }

    #[test]
    #[serial]
    fn test_snapshot_is_not_attached() {
        let project = "test-volume-snapshot";
        let context = context(project);
        hard_delete_project(project);
        let host = add_host(true, false);
        let mut volume = entry(&host, 10, &context);
        volume.is_snapshot = true;
        let volume_uuid = volume.uuid;
        assert_eq!(
            add_volume(volume, &LIMITS, &context).unwrap(),
            VolumeAddResult::Added
        );
        set_available(&volume_uuid, &context);

        assert_eq!(
            ok(try_attach(
                &volume_uuid,
                &Uuid::new_v4(),
                &Uuid::new_v4(),
                &context
            )),
            StatusChange::WrongStatus
        );
        assert_eq!(
            ok(start_resize(&volume_uuid, 20, &LIMITS, &context)),
            VolumeResizeResult::IsSnapshot
        );

        hard_delete_project(project);
    }

    #[test]
    #[serial]
    fn test_migration() {
        let project = "test-volume-migration";
        let context = context(project);
        hard_delete_project(project);
        let host = add_host(true, false);
        let volume_uuid = add_available(&host, &context);
        let vm = Uuid::new_v4();
        let source = Uuid::new_v4();
        let target = Uuid::new_v4();

        // a migration needs a volume in use
        assert_eq!(
            ok(start_migration(&volume_uuid, &vm, &target, &context)),
            StatusChange::WrongStatus
        );
        attach(&volume_uuid, &vm, &source, &context);
        ok(finish_attach(&volume_uuid, &vm, true, &context));

        // the target must be another host and only one migration can run at once
        assert_eq!(
            ok(start_migration(&volume_uuid, &vm, &source, &context)),
            StatusChange::WrongStatus
        );
        assert_eq!(
            ok(start_migration(&volume_uuid, &vm, &target, &context)),
            StatusChange::Changed
        );
        assert_eq!(
            ok(start_migration(
                &volume_uuid,
                &vm,
                &Uuid::new_v4(),
                &context
            )),
            StatusChange::WrongStatus
        );
        // the volume is open on two hosts, so it can't be detached
        assert_eq!(
            ok(start_detach(&volume_uuid, &vm, &context)),
            StatusChange::WrongStatus
        );

        // a failed migration keeps the source
        assert_eq!(
            ok(abort_migration(&volume_uuid, &vm, &context)),
            StatusChange::Changed
        );
        let volume = ok(get_volume(&volume_uuid, &context));
        assert_eq!(volume.attached_host_uuid, Some(source));
        assert_eq!(volume.migration_host_uuid, None);
        assert_eq!(
            ok(abort_migration(&volume_uuid, &vm, &context)),
            StatusChange::WrongStatus
        );
        assert_eq!(
            ok(finish_migration(&volume_uuid, &vm, &context)),
            StatusChange::WrongStatus
        );

        // a successful migration moves the volume to the target
        ok(start_migration(&volume_uuid, &vm, &target, &context));
        assert_eq!(
            ok(finish_migration(&volume_uuid, &vm, &context)),
            StatusChange::Changed
        );
        let volume = ok(get_volume(&volume_uuid, &context));
        assert_eq!(volume.attached_host_uuid, Some(target));
        assert_eq!(volume.migration_host_uuid, None);
        assert_eq!(volume.volume_status, "IN_USE");

        hard_delete_project(project);
    }

    #[test]
    #[serial]
    fn test_resize() {
        let project = "test-volume-resize";
        let context = context(project);
        hard_delete_project(project);
        let host = add_host(true, false);
        let volume_uuid = add_available(&host, &context);
        let resize = |new_size| ok(start_resize(&volume_uuid, new_size, &LIMITS, &context));

        // only grow and only within the quota
        assert_eq!(resize(10), VolumeResizeResult::NotBigger);
        assert_eq!(resize(5), VolumeResizeResult::NotBigger);
        assert_eq!(resize(101), VolumeResizeResult::SizeExceeded);

        let VolumeResizeResult::Started(old) = resize(100) else {
            panic!("resize was not started");
        };
        assert_eq!(old.size, 10);
        assert_eq!(
            ok(get_volume(&volume_uuid, &context)).volume_status,
            "RESIZING"
        );
        // no second resize at the same time
        assert_eq!(resize(50), VolumeResizeResult::WrongStatus);
        assert_eq!(
            ok(finish_resize(&volume_uuid, Some(100), &context)),
            StatusChange::Changed
        );
        let volume = ok(get_volume(&volume_uuid, &context));
        assert_eq!(volume.size, 100);
        assert_eq!(volume.volume_status, "AVAILABLE");

        // a failed resize keeps the old size
        hard_delete_volumes(project);
        let volume_uuid = add_available(&host, &context);
        let resize = |new_size| ok(start_resize(&volume_uuid, new_size, &LIMITS, &context));
        assert!(matches!(resize(20), VolumeResizeResult::Started(_)));
        assert_eq!(
            ok(finish_resize(&volume_uuid, None, &context)),
            StatusChange::Changed
        );
        assert_eq!(ok(get_volume(&volume_uuid, &context)).size, 10);

        // an attached volume is not resized
        attach(&volume_uuid, &Uuid::new_v4(), &Uuid::new_v4(), &context);
        assert_eq!(resize(20), VolumeResizeResult::WrongStatus);

        hard_delete_project(project);
    }

    #[test]
    #[serial]
    fn test_read_only_context() {
        let project = "test-volume-observer";
        let context = context(project);
        hard_delete_project(project);
        let host = add_host(true, false);
        let volume_uuid = add_available(&host, &context);

        let mut observer = context.clone();
        observer.project_role = ProjectRole::Observer.to_string();
        assert!(add_volume(entry(&host, 1, &observer), &LIMITS, &observer).is_err());
        assert!(matches!(
            start_delete(&volume_uuid, &observer),
            Err(enums::DbError::PermissionDenied)
        ));
        assert!(matches!(
            start_resize(&volume_uuid, 20, &LIMITS, &observer),
            Err(enums::DbError::PermissionDenied)
        ));

        hard_delete_project(project);
    }
}
