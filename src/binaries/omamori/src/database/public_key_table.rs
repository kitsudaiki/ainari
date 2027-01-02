// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use chrono::{DateTime, Utc};
use diesel::dsl::count_star;
use diesel::prelude::*;
use uuid::Uuid;

use crate::database::db_handle;

use ainari_api_structs::public_key_structs::PublicKeyType;
use ainari_api_structs::user_context::UserContext;
use ainari_common::enums;
use ainari_common::objects::*;

// Define the schema for public_keys table
table! {
    public_keys (uuid) {
        uuid -> Varchar,
        name -> Varchar,
        public_key -> Varchar,
        fingerprint -> Varchar,
        owner_id -> Varchar,
        project_id -> Varchar,
        created_at -> Varchar,
        created_by -> Varchar,
        updated_at -> Varchar,
        updated_by -> Varchar,
        key_type -> Varchar,
    }
}

/// Represents an entry in the public_keys table.
/// This struct contains all the fields required to create, query, and update public-key records.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = public_keys)]
pub struct PublicKeyEntry {
    #[diesel(serialize_as = DbUuid, deserialize_as = DbUuid)]
    pub uuid: Uuid,
    pub name: String,
    pub public_key: String,
    pub fingerprint: String,
    pub owner_id: String,
    pub project_id: String,
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
    pub key_type: String,
}

impl PublicKeyEntry {
    /// Returns the kind of the public-key.
    ///
    /// # Returns
    /// * `Ok(PublicKeyType)` - The kind of the public-key
    /// * `Err(String)` - The database contains an unknown value
    pub fn key_type(&self) -> Result<PublicKeyType, String> {
        self.key_type.parse()
    }
}

/// Adds a new public-key to the database.
///
/// This function creates a new PublicKeyEntry with the provided parameters and inserts it into the database.
/// The timestamps are set to the current time.
///
/// # Arguments
/// * `public_key_uuid` - The unique identifier for the public-key
/// * `name` - The human-readable name for the public-key
/// * `key_type` - The kind of the public-key
/// * `public_key` - The public-key itself
/// * `fingerprint` - The fingerprint of the public-key
/// * `context` - The user context containing information about the user and project
///
/// # Returns
/// A QueryResult indicating the number of rows affected
pub fn add_new_public_key(
    public_key_uuid: &Uuid,
    name: &str,
    key_type: PublicKeyType,
    public_key: &str,
    fingerprint: &str,
    context: &UserContext,
) -> QueryResult<usize> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::permission_denied_error());
    }

    let new_public_key = PublicKeyEntry {
        uuid: *public_key_uuid,
        name: name.to_string(),
        public_key: public_key.to_string(),
        fingerprint: fingerprint.to_string(),
        owner_id: context.user_id.clone(),
        project_id: context.project_id.clone(),
        created_at: Utc::now(),
        created_by: context.user_id.clone(),
        updated_at: Utc::now(),
        updated_by: context.user_id.clone(),
        key_type: key_type.to_string(),
    };

    add_public_key(new_public_key)
}

/// Adds a public-key to the database.
///
/// This is a helper function that performs the actual insertion of a PublicKeyEntry into the database.
///
/// # Arguments
/// * `entry` - The PublicKeyEntry to be inserted
///
/// # Returns
/// A QueryResult indicating the number of rows affected
pub fn add_public_key(entry: PublicKeyEntry) -> QueryResult<usize> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;
    diesel::insert_into(public_keys)
        .values(entry)
        .execute(&mut *conn)
}

/// Retrieves a public-key from the database.
///
/// This function queries the database for a public-key with the specified UUID and checks the user's permissions.
/// The query is filtered based on the user's role and project membership.
///
/// # Arguments
/// * `public_key_uuid` - The UUID of the public-key to retrieve
/// * `context` - The user context containing information about the user and their permissions
///
/// # Returns
/// A Result containing the PublicKeyEntry if found, or a DbError if not found or an error occurs
pub fn get_public_key(
    public_key_uuid: &Uuid,
    context: &UserContext,
) -> Result<PublicKeyEntry, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;

    let mut query = public_keys
        .filter(uuid.eq(public_key_uuid.to_string()))
        .into_boxed();

    // Apply permission-based filtering
    if context.is_admin != true.to_string() {
        query = query.filter(project_id.eq(context.project_id.clone()));
    }

    match query
        .select(PublicKeyEntry::as_select())
        .first::<PublicKeyEntry>(&mut *conn)
    {
        Ok(entry) => Ok(entry),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Lists all public-keys that the user has access to.
///
/// This function retrieves all public-keys and applies permission-based filtering.
/// The results are filtered based on the user's role and project membership.
///
/// # Arguments
/// * `context` - The user context containing information about the user and their permissions
/// * `filter_key_type` - Kind of the public-keys to list, or None to list the keys of all kinds
///
/// # Returns
/// A QueryResult containing a vector of PublicKeyEntry objects
pub fn list_public_keys(
    context: &UserContext,
    filter_key_type: Option<PublicKeyType>,
) -> QueryResult<Vec<PublicKeyEntry>> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;

    let mut query = public_keys.into_boxed();

    if let Some(filter_key_type) = filter_key_type {
        query = query.filter(key_type.eq(filter_key_type.to_string()));
    }

    // Apply permission-based filtering
    if context.is_admin != true.to_string() {
        query = query.filter(project_id.eq(context.project_id.clone()));
    }

    query.select(PublicKeyEntry::as_select()).load(&mut *conn)
}

/// Counts the number of public-keys of a whole project.
///
/// Unlike `count_public_keys`, the public-keys of all users of the project are counted.
///
/// # Arguments
///
/// * `project` - The ID of the project, which is counted
///
/// # Returns
///
/// A QueryResult containing the count of public-keys as an i64
pub fn count_public_keys_of_project(project: &str) -> QueryResult<i64> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;

    public_keys
        .filter(project_id.eq(project))
        .select(count_star())
        .first::<i64>(&mut *conn)
}

/// Counts the number of public-keys that the user has access to.
///
/// This function counts all public-keys and applies permission-based filtering.
/// The count is filtered based on the user's role and project membership.
///
/// # Arguments
/// * `context` - The user context containing information about the user and their permissions
///
/// # Returns
/// A QueryResult containing the count of public-keys as an i64
#[cfg(test)]
pub fn count_public_keys(context: &UserContext) -> QueryResult<i64> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;

    let mut query = public_keys.into_boxed();

    // Apply permission-based filtering
    query = query.filter(project_id.eq(context.project_id.clone()));
    query = query.filter(owner_id.eq(context.user_id.clone()));

    query.select(count_star()).first::<i64>(&mut *conn)
}

/// Lists all public_keys of a project.
///
/// Unlike the listing for the users, it is done for the project of the path and not the one of
/// the token, so an admin can export any project.
///
/// # Arguments
///
/// * `project` - The ID of the project
///
/// # Returns
///
/// A QueryResult containing the public_keys of the project
pub fn list_public_keys_of_project(project: &str) -> QueryResult<Vec<PublicKeyEntry>> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;

    public_keys
        .filter(project_id.eq(project))
        .select(PublicKeyEntry::as_select())
        .load(&mut *conn)
}

/// Searches a public-key by its UUID within all projects.
///
/// It is used to check, if the UUID is still free, before a public-key with this UUID is imported.
///
/// # Arguments
///
/// * `entry_uuid` - The UUID of the public-key
///
/// # Returns
///
/// A QueryResult containing the public-key, or None, if the UUID is not used
pub fn find_public_key(entry_uuid: &Uuid) -> QueryResult<Option<PublicKeyEntry>> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;

    public_keys
        .filter(uuid.eq(entry_uuid.to_string()))
        .select(PublicKeyEntry::as_select())
        .first::<PublicKeyEntry>(&mut *conn)
        .optional()
}

/// Adds a public-key to the database or replaces the existing entry with the same UUID.
///
/// It is used to import a public-key with its original UUID, which is the primary key of the table.
///
/// # Arguments
///
/// * `entry` - The public-key to store
///
/// # Returns
///
/// A QueryResult indicating the number of rows affected by the insert operation
pub fn put_public_key(entry: PublicKeyEntry) -> QueryResult<usize> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;

    conn.transaction(|conn| {
        diesel::delete(public_keys.filter(uuid.eq(entry.uuid.to_string()))).execute(conn)?;
        diesel::insert_into(public_keys).values(entry).execute(conn)
    })
}

/// Force deletes a public-key from the database.
///
/// This function deletes a public-key without checking permissions.
/// It's intended for system-level operations where permission checks are not required.
///
/// # Arguments
/// * `public_key_uuid` - The UUID of the public-key to delete
///
/// # Returns
/// A Result indicating success or an error
#[cfg(test)]
pub fn force_delete_public_key(public_key_uuid: &Uuid) -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;
    match diesel::delete(public_keys.filter(uuid.eq(public_key_uuid.to_string())))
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

/// Deletes a public-key from the database.
///
/// This function deletes a public-key after verifying that the user has permission to delete it.
/// It first checks if the public-key exists and if the user has the necessary permissions.
///
/// # Arguments
/// * `public_key_uuid` - The UUID of the public-key to delete
/// * `context` - The user context containing information about the user and their permissions
///
/// # Returns
/// A Result indicating success or an error
pub fn delete_public_key(
    public_key_uuid: &Uuid,
    context: &UserContext,
) -> Result<(), enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    // Verify the public-key exists and the user has permission to delete it
    get_public_key(public_key_uuid, context)?;

    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;
    match diesel::delete(public_keys.filter(uuid.eq(public_key_uuid.to_string())))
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

/// Deletes all public-keys from the database.
///
/// This function deletes all public-keys without checking permissions.
/// It's intended for system-level operations where permission checks are not required.
///
/// # Returns
/// A Result indicating success or an error
#[cfg(test)]
pub fn delete_all_public_key() -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::public_keys::dsl::*;
    match diesel::delete(public_keys).execute(&mut *conn) {
        Ok(_) => Ok(()),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_common::enums::ProjectRole;
    use serial_test::serial;

    const PUBLIC_KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAITestKeyForUnitTests test-key";
    const FINGERPRINT: &str = "SHA256:tYq0AoG5KGT1p8wLk3zXn4Rd2vB7mCsEiQxHfJuNaOw";
    const WIREGUARD_KEY: &str = "xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg=";

    fn hard_delete_public_key(public_key_uuid: &Uuid) {
        use self::public_keys::dsl::*;
        let mut conn = db_handle::DB_CONN.lock();
        let _ = diesel::delete(public_keys.filter(uuid.eq(public_key_uuid.to_string())))
            .execute(&mut *conn);
    }

    /// Builds a PublicKeyEntry for the tests with the given identity.
    fn new_entry(
        entry_uuid: &Uuid,
        entry_owner_id: &str,
        entry_project_id: &str,
    ) -> PublicKeyEntry {
        PublicKeyEntry {
            uuid: *entry_uuid,
            name: "test-public-key".to_string(),
            public_key: PUBLIC_KEY.to_string(),
            fingerprint: FINGERPRINT.to_string(),
            owner_id: entry_owner_id.to_string(),
            project_id: entry_project_id.to_string(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
            key_type: PublicKeyType::Ssh.to_string(),
        }
    }

    /// Builds a UserContext for the tests.
    fn new_context(
        user_id: &str,
        project_id: &str,
        is_admin: bool,
        project_role: ProjectRole,
    ) -> UserContext {
        UserContext {
            token: "".to_string(),
            user_id: user_id.to_string(),
            project_id: project_id.to_string(),
            is_admin: is_admin.to_string(),
            project_role: project_role.to_string(),
        }
    }

    /// Unwraps a get-result. `enums::DbError` implements neither `Debug` nor `PartialEq`,
    /// so the results can not be handled by `expect` and `assert_eq`.
    fn expect_entry(result: Result<PublicKeyEntry, enums::DbError>) -> PublicKeyEntry {
        match result {
            Ok(entry) => entry,
            Err(_) => panic!("public-key was not found"),
        }
    }

    /// Asserts that a get-result reports a missing entry.
    fn assert_not_found(result: Result<PublicKeyEntry, enums::DbError>) {
        assert!(matches!(result, Err(enums::DbError::NotFound)));
    }

    #[test]
    #[serial]
    fn test_add_get_public_key() {
        let uuid1 = Uuid::new_v4();
        let context = new_context("test-user", "test-project", false, ProjectRole::Member);

        let entry = new_entry(&uuid1, "test-user", "test-project");

        hard_delete_public_key(&uuid1);

        add_public_key(entry.clone()).unwrap();
        let retrieved = expect_entry(get_public_key(&uuid1, &context));

        assert_eq!(retrieved.uuid, entry.uuid);
        assert_eq!(retrieved.name, entry.name);
        assert_eq!(retrieved.public_key, entry.public_key);
        assert_eq!(retrieved.fingerprint, entry.fingerprint);
        assert_eq!(retrieved.owner_id, entry.owner_id);
        assert_eq!(retrieved.project_id, entry.project_id);
        assert_eq!(retrieved.created_at, entry.created_at);
        assert_eq!(retrieved.created_by, entry.created_by);
        assert_eq!(retrieved.updated_at, entry.updated_at);
        assert_eq!(retrieved.updated_by, entry.updated_by);
        assert_eq!(retrieved.key_type().unwrap(), PublicKeyType::Ssh);

        hard_delete_public_key(&uuid1);
    }

    #[test]
    #[serial]
    fn test_get_public_key_not_found() {
        let uuid1 = Uuid::new_v4();
        let context = new_context("test-user", "test-project", false, ProjectRole::Member);

        hard_delete_public_key(&uuid1);

        assert_not_found(get_public_key(&uuid1, &context));
    }

    #[test]
    #[serial]
    fn test_list_public_keys() {
        let uuid1 = Uuid::new_v4();
        let uuid2 = Uuid::new_v4();
        let context = new_context("test-user", "test-project", false, ProjectRole::Member);

        let entry1 = new_entry(&uuid1, "test-user", "test-project");
        let entry2 = new_entry(&uuid2, "test-user", "test-project");

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);

        add_public_key(entry1).unwrap();
        add_public_key(entry2).unwrap();
        assert!(force_delete_public_key(&uuid2).is_ok());

        // only the remaining entry is listed
        let entries = list_public_keys(&context, None).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].uuid, uuid1);
        assert_eq!(entries[0].public_key, PUBLIC_KEY);
        assert_eq!(entries[0].fingerprint, FINGERPRINT);

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);
    }

    #[test]
    #[serial]
    fn test_list_public_keys_by_key_type() {
        let uuid1 = Uuid::new_v4();
        let uuid2 = Uuid::new_v4();
        let context = new_context("test-user", "test-key-type", false, ProjectRole::Member);

        let entry1 = new_entry(&uuid1, "test-user", "test-key-type");
        let mut entry2 = new_entry(&uuid2, "test-user", "test-key-type");
        entry2.key_type = PublicKeyType::Wireguard.to_string();
        entry2.public_key = WIREGUARD_KEY.to_string();
        entry2.fingerprint = WIREGUARD_KEY.to_string();

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);

        add_public_key(entry1).unwrap();
        add_public_key(entry2).unwrap();

        // without filter, the keys of all kinds are listed
        assert_eq!(list_public_keys(&context, None).unwrap().len(), 2);

        let ssh_keys = list_public_keys(&context, Some(PublicKeyType::Ssh)).unwrap();
        assert_eq!(ssh_keys.len(), 1);
        assert_eq!(ssh_keys[0].uuid, uuid1);

        let wireguard_keys = list_public_keys(&context, Some(PublicKeyType::Wireguard)).unwrap();
        assert_eq!(wireguard_keys.len(), 1);
        assert_eq!(wireguard_keys[0].uuid, uuid2);
        assert_eq!(
            wireguard_keys[0].key_type().unwrap(),
            PublicKeyType::Wireguard
        );

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);
    }

    #[test]
    #[serial]
    fn test_delete_public_key() {
        let uuid1 = Uuid::new_v4();
        let context = new_context("test-user", "test-project", false, ProjectRole::Member);

        let entry = new_entry(&uuid1, "test-user", "test-project");

        hard_delete_public_key(&uuid1);

        add_public_key(entry).unwrap();
        assert!(delete_public_key(&uuid1, &context).is_ok());

        assert_not_found(get_public_key(&uuid1, &context));

        hard_delete_public_key(&uuid1);
    }

    #[test]
    #[serial]
    fn test_force_delete_public_key() {
        let uuid1 = Uuid::new_v4();
        let context = new_context("test-user", "test-project", false, ProjectRole::Member);

        // the entry belongs to another project, so only the force-delete can remove it
        let entry = new_entry(&uuid1, "other-user", "other-project");

        hard_delete_public_key(&uuid1);

        add_public_key(entry).unwrap();
        assert!(force_delete_public_key(&uuid1).is_ok());

        assert_not_found(get_public_key(&uuid1, &context));

        hard_delete_public_key(&uuid1);
    }

    #[test]
    #[serial]
    fn test_delete_all_public_key() {
        let uuid1 = Uuid::new_v4();
        let uuid2 = Uuid::new_v4();
        let context = new_context("test-user", "test-project", true, ProjectRole::Member);

        let entry1 = new_entry(&uuid1, "test-user", "test-project");
        let entry2 = new_entry(&uuid2, "other-user", "other-project");

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);

        add_public_key(entry1).unwrap();
        add_public_key(entry2).unwrap();

        assert!(delete_all_public_key().is_ok());

        assert_eq!(list_public_keys(&context, None).unwrap().len(), 0);

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);
    }

    #[test]
    #[serial]
    fn test_count_public_keys() {
        let uuid1 = Uuid::new_v4();
        let uuid2 = Uuid::new_v4();
        let uuid3 = Uuid::new_v4();
        let context = new_context("test-user", "test-project", false, ProjectRole::Member);

        let entry1 = new_entry(&uuid1, "test-user", "test-project");
        let entry2 = new_entry(&uuid2, "test-user", "test-project");
        // entries of other owners are not counted
        let entry3 = new_entry(&uuid3, "other-user", "test-project");

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);
        hard_delete_public_key(&uuid3);

        add_public_key(entry1).unwrap();
        add_public_key(entry2).unwrap();
        add_public_key(entry3).unwrap();

        assert_eq!(count_public_keys(&context).unwrap(), 2);

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);
        hard_delete_public_key(&uuid3);
    }

    #[test]
    #[serial]
    fn test_public_keys_permissions() {
        let uuid1 = Uuid::new_v4();
        let uuid2 = Uuid::new_v4();
        let uuid3 = Uuid::new_v4();

        let entry1 = new_entry(&uuid1, "test-user-42", "test_permissions_1");
        let entry2 = new_entry(&uuid2, "test-user-43", "test_permissions_1");
        let entry3 = new_entry(&uuid3, "test-user-44", "test_permissions_2");

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);
        hard_delete_public_key(&uuid3);

        add_public_key(entry1).unwrap();
        add_public_key(entry2).unwrap();
        add_public_key(entry3).unwrap();

        // list-test normal user
        let context = new_context(
            "test-user-42",
            "test_permissions_1",
            false,
            ProjectRole::Member,
        );
        // members see all entries of their project, also the ones of other users
        assert_eq!(list_public_keys(&context, None).unwrap().len(), 2);

        // list-test project-admin
        let context = new_context(
            "test-user-42",
            "test_permissions_1",
            false,
            ProjectRole::Admin,
        );
        assert_eq!(list_public_keys(&context, None).unwrap().len(), 2);

        // list-test admin
        let context = new_context(
            "test-user-42",
            "test_permissions_1",
            true,
            ProjectRole::Member,
        );
        assert_eq!(list_public_keys(&context, None).unwrap().len(), 3);

        // get-test normal user
        let context = new_context(
            "test-user-42",
            "test_permissions_1",
            false,
            ProjectRole::Member,
        );
        let retrieved = expect_entry(get_public_key(&uuid1, &context));
        assert_eq!(retrieved.uuid, uuid1);

        // get-test normal user, entry of another user within the same project, which is visible
        // for all members of the project
        assert_eq!(expect_entry(get_public_key(&uuid2, &context)).uuid, uuid2);

        // get-test normal user, entry of another project
        assert!(get_public_key(&uuid3, &context).is_err());

        // get-test project-admin, entry of another user within the same project
        let context = new_context(
            "test-user-42",
            "test_permissions_1",
            false,
            ProjectRole::Admin,
        );
        let retrieved = expect_entry(get_public_key(&uuid2, &context));
        assert_eq!(retrieved.uuid, uuid2);

        // get-test admin, entry of another project
        let context = new_context(
            "test-user-42",
            "test_permissions_1",
            true,
            ProjectRole::Member,
        );
        let retrieved = expect_entry(get_public_key(&uuid3, &context));
        assert_eq!(retrieved.uuid, uuid3);

        // delete-test normal user, entry of another project
        let context = new_context(
            "test-user-42",
            "test_permissions_1",
            false,
            ProjectRole::Member,
        );
        assert!(delete_public_key(&uuid3, &context).is_err());

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);
        hard_delete_public_key(&uuid3);
    }

    #[test]
    #[serial]
    fn test_observer_can_not_change_public_keys() {
        let uuid1 = Uuid::new_v4();
        let uuid2 = Uuid::new_v4();
        let observer = new_context("test-user", "test-project", false, ProjectRole::Observer);
        let admin_observer = new_context("test-user", "test-project", true, ProjectRole::Observer);

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);

        // an observer can neither add nor delete, but still read
        let result = add_new_public_key(
            &uuid1,
            "key",
            PublicKeyType::Ssh,
            PUBLIC_KEY,
            FINGERPRINT,
            &observer,
        );
        assert!(matches!(result, Err(e) if enums::is_permission_denied(&e)));
        assert_not_found(get_public_key(&uuid1, &observer));
        add_public_key(new_entry(&uuid2, "test-user", "test-project")).unwrap();
        assert!(matches!(
            delete_public_key(&uuid2, &observer),
            Err(enums::DbError::PermissionDenied)
        ));
        expect_entry(get_public_key(&uuid2, &observer));

        // an admin is not restricted, even as observer of the project
        assert!(delete_public_key(&uuid2, &admin_observer).is_ok());

        hard_delete_public_key(&uuid1);
        hard_delete_public_key(&uuid2);
    }
}
