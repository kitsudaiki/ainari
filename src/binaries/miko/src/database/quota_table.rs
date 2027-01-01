// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use chrono::{DateTime, Utc};
use diesel::prelude::*;
use diesel::result::DatabaseErrorKind;

use crate::database::db_handle;

use ainari_api_structs::exports::QuotaExport;
use ainari_api_structs::user_context::UserContext;
use ainari_common::enums;
use ainari_common::objects::*;

// Define the schema for the quotas table
// This table stores quota information for projects including maximum limits
// for various resources.
table! {
    quotas (id) {
        id -> Varchar,
        max_virtual_machine -> Integer,
        max_image -> Integer,
        max_secret -> Integer,
        max_network -> Integer,
        max_floating_ip -> Integer,
        max_volume -> Integer,
        max_volume_size -> Integer,
        max_object -> Integer,
        max_object_size -> Integer,
        created_at -> Varchar,
        created_by -> Varchar,
        updated_at -> Varchar,
        updated_by -> Varchar,
    }
}

/// Represents a quota entry in the database.
///
/// This struct contains information about resource limits for a project. The `id` is the ID of
/// the project
/// including maximum allowed virtual_machines, images, snapshots, secrets, and task queues.
/// It also tracks the creation and update information.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = quotas)]
pub struct QuotaEntry {
    pub id: String,
    pub max_virtual_machine: i32,
    pub max_image: i32,
    pub max_secret: i32,
    pub max_network: i32,
    pub max_floating_ip: i32,
    /// Maximum number of volumes, including the snapshot-volumes
    pub max_volume: i32,
    /// Maximum size of all volumes together in GiB
    pub max_volume_size: i32,
    /// Maximum number of objects (files and directories) in the object store
    pub max_object: i32,
    /// Maximum size of all files of the object store together in GiB
    pub max_object_size: i32,
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

impl QuotaEntry {
    /// Returns the limits of the quota without the metadata of the entry.
    ///
    /// # Returns
    ///
    /// The limits of the quota.
    pub fn limits(&self) -> QuotaExport {
        QuotaExport {
            max_virtual_machine: self.max_virtual_machine,
            max_image: self.max_image,
            max_secret: self.max_secret,
            max_network: self.max_network,
            max_floating_ip: self.max_floating_ip,
            max_volume: self.max_volume,
            max_volume_size: self.max_volume_size,
            max_object: self.max_object,
            max_object_size: self.max_object_size,
        }
    }
}

/// Adds a new quota entry to the database.
///
/// This function creates a new quota entry with the provided parameters.
/// It checks if the user is an admin and if a quota already exists for the project ID.
///
/// # Arguments
/// * `project_id` - The ID of the project to create the quota for
/// * `limits` - The limits of the new quota
/// * `context` - The user context containing authentication information
///
/// # Returns
/// - `Ok(usize)` with the number of rows affected if successful
/// - An error if the user is not an admin, if the quota already exists, or if the insertion fails
pub fn add_new_quota(
    project_id: &String,
    limits: &QuotaExport,
    context: &UserContext,
) -> QueryResult<usize> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::permission_denied_error());
    }

    if context.is_admin != true.to_string() {
        return Err(diesel::result::Error::DatabaseError(
            DatabaseErrorKind::CheckViolation,
            Box::new("Permission denied.".to_string()),
        ));
    }

    // check if quota already exists in the database
    if get_quota(project_id, context).is_ok() {
        return Err(diesel::result::Error::DatabaseError(
            DatabaseErrorKind::UniqueViolation,
            Box::new(format!(
                "Quota of project with ID '{project_id}' already exist."
            )),
        ));
    };

    let quota = QuotaEntry {
        id: project_id.clone(),
        max_virtual_machine: limits.max_virtual_machine,
        max_image: limits.max_image,
        max_secret: limits.max_secret,
        max_network: limits.max_network,
        max_floating_ip: limits.max_floating_ip,
        max_volume: limits.max_volume,
        max_volume_size: limits.max_volume_size,
        max_object: limits.max_object,
        max_object_size: limits.max_object_size,
        created_at: Utc::now(),
        created_by: context.user_id.clone(),
        updated_at: Utc::now(),
        updated_by: context.user_id.clone(),
    };

    add_quota(quota.clone())
}

/// Adds a quota entry to the database.
///
/// This function inserts a quota entry into the database.
/// It requires an active database connection.
///
/// # Arguments
/// * `quota` - The quota entry to insert
///
/// # Returns
/// - `Ok(usize)` with the number of rows affected if successful
/// - An error if the insertion fails
pub fn add_quota(quota: QuotaEntry) -> QueryResult<usize> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::quotas::dsl::*;

    diesel::insert_into(quotas)
        .values(quota)
        .execute(&mut *conn)
}

/// Retrieves a quota entry from the database for a specific project.
///
/// This function queries the database for a quota entry
/// associated with the provided project ID.
///
/// # Arguments
/// * `project_id` - The ID of the project to retrieve the quota for
/// * `_` - The user context (unused, but kept for consistency with the other tables)
///
/// # Returns
/// - `Ok(QuotaEntry)` if the quota is found
/// - `enums::DbError::NotFound` if the quota is not found
/// - `enums::DbError::InternalError` if an error occurs while querying the database
pub fn get_quota(project_id: &String, _: &UserContext) -> Result<QuotaEntry, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::quotas::dsl::*;
    match quotas
        .filter(id.eq(project_id))
        .select(QuotaEntry::as_select())
        .first::<QuotaEntry>(&mut *conn)
    {
        Ok(quota) => Ok(quota),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Lists all quota entries in the database.
///
/// This function retrieves all quota entries.
/// Only admin users can access this function.
///
/// # Arguments
/// * `context` - The user context containing authentication information
///
/// # Returns
/// - `Ok(Vec<QuotaEntry>)` with all quota entries if successful
/// - An error if the query fails
pub fn list_quotas(context: &UserContext) -> QueryResult<Vec<QuotaEntry>> {
    if context.is_admin != true.to_string() {
        let dummy: QueryResult<Vec<QuotaEntry>> = Ok(vec![]);
        return dummy;
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::quotas::dsl::*;
    quotas.select(QuotaEntry::as_select()).load(&mut *conn)
}

/// Updates an existing quota entry in the database.
///
/// This function modifies the resource limits for an existing quota entry.
/// Only admin users can access this function.
///
/// # Arguments
/// * `project_id` - The ID of the project to update the quota for
/// * `limits` - The new limits of the quota
/// * `context` - The user context containing authentication information
///
/// # Returns
/// - `Ok(())` if the quota was updated successfully
/// - `enums::DbError::NotFound` if the quota is not found
/// - `enums::DbError::InternalError` if an error occurs while updating the database
pub fn set_quota(
    project_id: &String,
    limits: &QuotaExport,
    context: &UserContext,
) -> Result<(), enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    if context.is_admin != true.to_string() {
        return Err(enums::DbError::NotFound);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::quotas::dsl::*;

    match diesel::update(quotas.filter(id.eq(project_id.to_string())))
        .set((
            max_virtual_machine.eq(limits.max_virtual_machine),
            max_image.eq(limits.max_image),
            max_secret.eq(limits.max_secret),
            max_network.eq(limits.max_network),
            max_floating_ip.eq(limits.max_floating_ip),
            max_volume.eq(limits.max_volume),
            max_volume_size.eq(limits.max_volume_size),
            max_object.eq(limits.max_object),
            max_object_size.eq(limits.max_object_size),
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

/// Deletes a quota entry from the database.
///
/// Only admin users can access this function.
///
/// # Arguments
/// * `project_id` - The ID of the project to delete the quota for
/// * `context` - The user context containing authentication information
///
/// # Returns
/// - `Ok(())` if the quota was deleted successfully
/// - `enums::DbError::NotFound` if the quota is not found
/// - `enums::DbError::InternalError` if an error occurs while updating the database
pub fn delete_quota(project_id: &String, context: &UserContext) -> Result<(), enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    if context.is_admin != true.to_string() {
        return Err(enums::DbError::NotFound);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::quotas::dsl::*;
    match diesel::delete(quotas.filter(id.eq(project_id))).execute(&mut *conn) {
        Ok(_) => Ok(()),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Permanently deletes a quota entry from the database.
///
/// This function removes a quota entry from the database completely.
/// Only admin users can access this function.
///
/// # Arguments
/// * `project_id` - The ID of the project to permanently delete the quota for
/// * `context` - The user context containing authentication information
pub fn hard_delete_quota(project_id: &String, context: &UserContext) {
    if context.is_admin != true.to_string() {
        return;
    }

    use self::quotas::dsl::*;
    let mut conn = db_handle::DB_CONN.lock();
    let _ = diesel::delete(quotas.filter(id.eq(project_id.to_string()))).execute(&mut *conn);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_common::enums::ProjectRole;
    use serial_test::serial;

    fn hard_delete_quota(user_id: &String) {
        use self::quotas::dsl::*;
        let mut conn = db_handle::DB_CONN.lock();
        let _ = diesel::delete(quotas.filter(id.eq(user_id))).execute(&mut *conn);
    }

    #[test]
    #[serial]
    fn test_add_get_quota() {
        let project_id = "test-project-1".to_string();
        let owner_id = "test-quota-1".to_string();
        let context = UserContext {
            token: "".to_string(),
            user_id: owner_id.clone(),
            project_id: project_id.clone(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        let quota = QuotaEntry {
            id: owner_id.clone(),
            max_virtual_machine: 42,
            max_image: 43,
            max_secret: 45,
            max_network: 50,
            max_floating_ip: 51,
            max_volume: 52,
            max_volume_size: 53,
            max_object: 54,
            max_object_size: 55,
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_quota(&quota.id);

        add_quota(quota.clone()).unwrap();
        if let Ok(retrieved_quota) = get_quota(&owner_id, &context) {
            assert_eq!(retrieved_quota.id, quota.id);
            assert_eq!(
                retrieved_quota.max_virtual_machine,
                quota.max_virtual_machine
            );
            assert_eq!(retrieved_quota.max_image, quota.max_image);
            assert_eq!(retrieved_quota.max_secret, quota.max_secret);
            assert_eq!(retrieved_quota.max_volume, quota.max_volume);
            assert_eq!(retrieved_quota.max_volume_size, quota.max_volume_size);
            assert_eq!(retrieved_quota.max_object, quota.max_object);
            assert_eq!(retrieved_quota.max_object_size, quota.max_object_size);
            assert_eq!(retrieved_quota.created_by, quota.created_by);
            assert_eq!(retrieved_quota.updated_by, quota.updated_by);
        };

        let _ = delete_quota(&quota.id, &context);
    }

    #[test]
    #[serial]
    fn test_set_quota() {
        let project_id = "test-project-1".to_string();
        let owner_id = "test-quota-1".to_string();
        let context = UserContext {
            token: "".to_string(),
            user_id: owner_id.clone(),
            project_id: project_id.clone(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        let quota = QuotaEntry {
            id: owner_id.clone(),
            max_virtual_machine: 42,
            max_image: 43,
            max_secret: 45,
            max_network: 50,
            max_floating_ip: 51,
            max_volume: 52,
            max_volume_size: 53,
            max_object: 54,
            max_object_size: 55,
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_quota(&quota.id);

        add_quota(quota.clone()).unwrap();

        let new_limits = QuotaExport {
            max_virtual_machine: 52,
            max_image: 53,
            max_secret: 55,
            max_network: 57,
            max_floating_ip: 58,
            max_volume: 59,
            max_volume_size: 1000,
            max_object: 1001,
            max_object_size: 1002,
        };

        // set new quota
        assert!(set_quota(&owner_id, &new_limits, &context).is_ok());

        if let Ok(retrieved_quota) = get_quota(&owner_id, &context) {
            assert_eq!(retrieved_quota.id, quota.id);
            assert_eq!(retrieved_quota.limits(), new_limits);
            assert_eq!(retrieved_quota.created_by, quota.created_by);
            assert_eq!(retrieved_quota.updated_by, quota.updated_by);
        };

        let _ = delete_quota(&quota.id, &context);
    }

    #[test]
    #[serial]
    fn test_list_quotas() {
        let project_id = "test-project-1".to_string();
        let owner_id1 = "test-quota-2".to_string();
        let owner_id2 = "test-quota-3".to_string();
        let context = UserContext {
            token: "".to_string(),
            user_id: owner_id1.clone(),
            project_id: project_id.clone(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        let user1 = QuotaEntry {
            id: owner_id1.clone(),
            max_virtual_machine: 42,
            max_image: 43,
            max_secret: 45,
            max_network: 50,
            max_floating_ip: 51,
            max_volume: 52,
            max_volume_size: 53,
            max_object: 54,
            max_object_size: 55,
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        let user2 = QuotaEntry {
            id: owner_id2.clone(),
            max_virtual_machine: 42,
            max_image: 43,
            max_secret: 45,
            max_network: 50,
            max_floating_ip: 51,
            max_volume: 52,
            max_volume_size: 53,
            max_object: 54,
            max_object_size: 55,
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_quota(&user1.id);
        hard_delete_quota(&user2.id);

        add_quota(user1.clone()).unwrap();
        add_quota(user2.clone()).unwrap();
        assert!(delete_quota(&user2.id, &context).is_ok());

        let quotas = list_quotas(&context).unwrap();
        assert_eq!(quotas.len(), 1);

        let _ = delete_quota(&user1.id, &context);
        let _ = delete_quota(&user2.id, &context);
    }

    #[test]
    #[serial]
    fn test_delete_quota() {
        let project_id = "test-project-1".to_string();
        let owner_id = "test-quota-4".to_string();
        let context = UserContext {
            token: "".to_string(),
            user_id: owner_id.clone(),
            project_id: project_id.clone(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        let quota = QuotaEntry {
            id: owner_id.clone(),
            max_virtual_machine: 42,
            max_image: 43,
            max_secret: 45,
            max_network: 50,
            max_floating_ip: 51,
            max_volume: 52,
            max_volume_size: 53,
            max_object: 54,
            max_object_size: 55,
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_quota(&quota.id);

        add_quota(quota).unwrap();
        let _ = delete_quota(&owner_id, &context);
        let result = get_quota(&owner_id, &context);
        assert!(result.is_err());
    }
}
