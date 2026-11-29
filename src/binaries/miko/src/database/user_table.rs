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

use argon2::Argon2;
use argon2::password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash};
use chrono::{DateTime, Utc};
use diesel::prelude::*;
use diesel::result::DatabaseErrorKind;
use rand::RngExt;
use std::collections::BTreeMap;
use std::env;
use std::error::Error;
use subtle::ConstantTimeEq;

use crate::database::auth_tombstone_table::{self, TombstoneKind};
use crate::database::db_handle;
use crate::database::project_table;
use crate::database::session_table;
use crate::database::user_project_mapping_table;

use ainari_api_structs::user_context::UserContext;
use ainari_common::database::DbConnection;
use ainari_common::enums;
use ainari_common::enums::ProjectRole;
use ainari_common::functions::sha256_hash;
use ainari_common::objects::*;
use ainari_common::secret::Secret;

// Define the schema for the users table in the database
table! {
    users (id) {
        id -> Varchar,
        name -> Varchar,
        is_admin -> Varchar,
        token_version -> BigInt,
        pw_hash -> Varchar,
        salt -> Varchar,
        created_at -> Varchar,
        created_by -> Varchar,
        updated_at -> Varchar,
        updated_by -> Varchar,
    }
}

/// Represents a user entry in the database.
///
/// This struct is used for inserting, querying, and selecting user data from the database.
/// It contains all the fields necessary for user management including authentication
/// and audit information.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = users)]
pub struct UserEntry {
    pub id: String,
    pub name: String,
    pub is_admin: String,
    /// Version of the content of the tokens of the user, see `bump_token_versions`
    pub token_version: i64,
    pub pw_hash: String,
    pub salt: String,
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub created_at: DateTime<Utc>,
    pub created_by: String,
    #[diesel(serialize_as = DbDateTime, deserialize_as = DbDateTime)]
    pub updated_at: DateTime<Utc>,
    pub updated_by: String,
}

/// Initializes the first admin user in the system.
///
/// This function checks if there are any existing users in the database.
/// If no users are found, it creates a new admin user using environment variables
/// for the admin credentials.
///
/// # Errors
///
/// Returns an error if any of the required environment variables are missing
/// or if there's an issue creating the admin user.
pub fn init_admin() -> Result<(), Box<dyn Error>> {
    let fake_admin_context = UserContext {
        token: "".to_string(),
        user_id: "AINARI_INIT".to_string(),
        project_id: "AINARI_INIT".to_string(),
        is_admin: true.to_string(),
        project_role: ProjectRole::Member.to_string(),
    };

    let users = list_users(&fake_admin_context)?;
    if !users.is_empty() {
        log::debug!("Already existing user found, so no new admin will be created.");
        return Ok(());
    }
    log::info!("No user found in user-table -> Create a new initial admin.");

    let admin_id: String = match env::var("AINARI_ADMIN_ID") {
        Ok(val) => val,
        Err(_) => {
            log::error!("couldn't find env-variable: AINARI_ADMIN_ID");
            return Err("An error occurred while initializing new admin-user".into());
        }
    };

    let admin_name: String = match env::var("AINARI_ADMIN_NAME") {
        Ok(val) => val,
        Err(_) => {
            log::error!("couldn't find env-variable: AINARI_ADMIN_NAME");
            return Err("An error occurred while initializing new admin-user".into());
        }
    };

    let admin_passphrase: Secret = match env::var("AINARI_ADMIN_PASSPHRASE") {
        Ok(val) => Secret::from(val),
        Err(_) => {
            log::error!("couldn't find env-variable: AINARI_ADMIN_PASSPHRASE");
            return Err("An error occurred while initializing new admin-user".into());
        }
    };

    add_new_user(
        &admin_id,
        &admin_name,
        &admin_passphrase,
        &true.to_string(),
        &fake_admin_context,
    )?;

    Ok(())
}

/// Adds a new user to the system.
///
/// This function creates a new user with the provided credentials.
/// It checks if the user already exists, generates a salt for the password,
/// hashes the password, and stores the user information in the database.
///
/// # Arguments
///
/// * `user_id` - The unique identifier for the user
/// * `user_name` - The display name for the user
/// * `passphrase` - The user's password
/// * `is_admin` - Indicates if the user has admin privileges
/// * `context` - The user context containing authentication information
///
/// # Errors
///
/// Returns an error if the calling user doesn't have admin privileges,
/// if the user already exists, or if there's an issue storing the user.
pub fn add_new_user(
    user_id: &String,
    user_name: &str,
    passphrase: &Secret,
    is_admin: &str,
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

    // check if user alredy exist in the database
    if get_user(user_id, context).is_ok() {
        return Err(diesel::result::Error::DatabaseError(
            DatabaseErrorKind::UniqueViolation,
            Box::new(format!("User with ID '{user_id}' already exist.")),
        ));
    };

    let (pw_hash, salt) = hash_new_passphrase(passphrase)?;

    // each user gets its own default-project, in which the user is admin
    let default_project_id = project_table::default_project_id(user_id);
    project_table::add_new_project(&default_project_id, &default_project_id, context)?;

    let user = UserEntry {
        id: user_id.clone(),
        name: user_name.to_owned(),
        is_admin: is_admin.to_string(),
        token_version: 0,
        pw_hash,
        salt,
        created_at: Utc::now(),
        created_by: context.user_id.clone(),
        updated_at: Utc::now(),
        updated_by: context.user_id.clone(),
    };

    // rollback the default-project, if the user itself could not be written
    if let Err(e) = add_user(user) {
        let _ = project_table::delete_project(&default_project_id, context);
        return Err(e);
    }

    // rollback the user and the default-project, if the user could not be assigned to it
    user_project_mapping_table::add_new_mapping(
        &default_project_id,
        user_id,
        ProjectRole::Admin,
        context,
    )
    .inspect_err(|_| {
        let _ = delete_user(user_id, context);
        let _ = project_table::delete_project(&default_project_id, context);
    })
}

/// Prefix of the passphrase-hashes, which were created with argon2id. Older hashes are plain
/// salted sha256-hashes, which are upgraded at the next successful login.
const ARGON2_HASH_PREFIX: &str = "$argon2";

/// Hashes the passphrase with argon2id and a new random salt.
///
/// # Arguments
///
/// * `passphrase` - The plain passphrase
///
/// # Returns
///
/// The hash in the PHC string format, which contains the parameters and the salt, together with
/// the value for the separate salt-column. The salt-column is only required by the legacy
/// sha256-hashes, so it stays empty for argon2-hashes. Returns an error, if the hash could not be
/// created, which is not expected with the default parameters and a valid salt.
fn hash_new_passphrase(passphrase: &Secret) -> QueryResult<(String, String)> {
    let mut salt_bytes = [0u8; 16];
    rand::rng().fill(&mut salt_bytes);

    let pw_hash = Argon2::default()
        .hash_password_with_salt(passphrase.reveal().as_bytes(), &salt_bytes)
        .map_err(|e| {
            diesel::result::Error::DatabaseError(
                DatabaseErrorKind::Unknown,
                Box::new(format!("Failed to hash the passphrase: {e}")),
            )
        })?
        .to_string();

    Ok((pw_hash, String::new()))
}

/// Checks, if a passphrase matches the stored passphrase-hash of a user.
///
/// Supports argon2-hashes and the legacy salted sha256-hashes.
///
/// # Arguments
///
/// * `user` - The user from the database
/// * `passphrase` - The plain passphrase to check
///
/// # Returns
///
/// True, if the passphrase is correct.
pub fn verify_passphrase(user: &UserEntry, passphrase: &Secret) -> bool {
    if !needs_passphrase_rehash(user) {
        return match PasswordHash::new(&user.pw_hash) {
            Ok(parsed_hash) => Argon2::default()
                .verify_password(passphrase.reveal().as_bytes(), &parsed_hash)
                .is_ok(),
            Err(e) => {
                log::error!("Invalid passphrase-hash of user '{}': {e}", user.id);
                false
            }
        };
    }

    let salted_passphrase = Secret::from(format!("{}{}", passphrase.reveal(), user.salt));
    sha256_hash(salted_passphrase.reveal())
        .as_bytes()
        .ct_eq(user.pw_hash.as_bytes())
        .into()
}

/// Checks, if the passphrase-hash of a user is still a legacy sha256-hash, which should be
/// replaced by an argon2-hash.
///
/// # Arguments
///
/// * `user` - The user from the database
///
/// # Returns
///
/// True, if the hash is not an argon2-hash.
pub fn needs_passphrase_rehash(user: &UserEntry) -> bool {
    !user.pw_hash.starts_with(ARGON2_HASH_PREFIX)
}

/// Replaces the legacy passphrase-hash of a user by an argon2-hash.
///
/// Must only be called after the passphrase was successfully verified, because there is no
/// user-context to check, like when the user itself changes the passphrase.
///
/// # Arguments
///
/// * `user_id` - The ID of the user, whose hash should be upgraded
/// * `passphrase` - The already verified plain passphrase
///
/// # Returns
///
/// Returns Ok(()) if the hash was successfully upgraded, or an appropriate DbError if the user
/// wasn't found or if there was an internal error.
pub fn upgrade_passphrase_hash(
    user_id: &String,
    passphrase: &Secret,
) -> Result<(), enums::DbError> {
    let (new_pw_hash, new_salt) = hash_new_passphrase(passphrase).map_err(|e| {
        log::error!("Database-error: {e:?}");
        enums::DbError::InternalError
    })?;

    let mut conn = db_handle::DB_CONN.lock();
    use self::users::dsl::*;
    match diesel::update(users.filter(id.eq(user_id)))
        .set((pw_hash.eq(new_pw_hash), salt.eq(new_salt)))
        .execute(&mut *conn)
    {
        Ok(0) => Err(enums::DbError::NotFound),
        Ok(_) => Ok(()),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Sets a new passphrase for a user.
///
/// A new salt is created together with the new hash. A user can only change its own
/// passphrase, while an admin can change the passphrase of every user. Because the passphrase
/// belongs to the user and not to a project, the project-role of the context is not relevant.
///
/// # Arguments
///
/// * `user_id` - The ID of the user, whose passphrase should be changed
/// * `passphrase` - The new plain passphrase
/// * `context` - The user context containing authentication information
///
/// # Returns
///
/// Returns Ok(()) if the passphrase was successfully changed, or an appropriate
/// DbError if the user wasn't found or if there was an internal error.
pub fn update_passphrase(
    user_id: &String,
    passphrase: &Secret,
    context: &UserContext,
) -> Result<(), enums::DbError> {
    if context.is_admin != true.to_string() && context.user_id != *user_id {
        return Err(enums::DbError::NotFound);
    }

    let (new_pw_hash, new_salt) = hash_new_passphrase(passphrase).map_err(|e| {
        log::error!("Database-error: {e:?}");
        enums::DbError::InternalError
    })?;

    let mut conn = db_handle::DB_CONN.lock();
    use self::users::dsl::*;
    match diesel::update(users.filter(id.eq(user_id)))
        .set((
            pw_hash.eq(new_pw_hash),
            salt.eq(new_salt),
            updated_at.eq(Utc::now().to_rfc3339()),
            updated_by.eq(&context.user_id),
        ))
        .execute(&mut *conn)
    {
        Ok(0) => Err(enums::DbError::NotFound),
        Ok(_) => Ok(()),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Inserts a user into the database.
///
/// This function takes a UserEntry and inserts it into the users table.
///
/// # Arguments
///
/// * `user` - The user to insert
///
/// # Returns
///
/// Returns the number of rows affected by the insert operation.
pub fn add_user(user: UserEntry) -> QueryResult<usize> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::users::dsl::*;

    diesel::insert_into(users).values(user).execute(&mut *conn)
}

/// Retrieves an authenticated user from the database.
///
/// This function fetches a user by their ID.
/// Unlike get_user, this function doesn't check for admin privileges.
///
/// # Arguments
///
/// * `user_id` - The ID of the user to retrieve
///
/// # Returns
///
/// Returns the UserEntry if found, or an appropriate DbError if not found
/// or if there's an internal error.
pub fn get_auth_user(user_id: &String) -> Result<UserEntry, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::users::dsl::*;
    match users
        .filter(id.eq(user_id))
        .select(UserEntry::as_select())
        .first::<UserEntry>(&mut *conn)
    {
        Ok(user) => Ok(user),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Retrieves a user from the database with admin privileges check.
///
/// This function fetches a user by their ID.
/// The caller must have admin privileges to retrieve user information.
///
/// # Arguments
///
/// * `user_id` - The ID of the user to retrieve
/// * `context` - The user context containing authentication information
///
/// # Returns
///
/// Returns the UserEntry if found, or an appropriate DbError if not found
/// or if there's an internal error.
pub fn get_user(user_id: &String, context: &UserContext) -> Result<UserEntry, enums::DbError> {
    if context.is_admin != true.to_string() {
        return Err(enums::DbError::NotFound);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::users::dsl::*;
    match users
        .filter(id.eq(user_id))
        .select(UserEntry::as_select())
        .first::<UserEntry>(&mut *conn)
    {
        Ok(user) => Ok(user),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Lists all users in the system.
///
/// Only users with admin privileges can list all users.
///
/// # Arguments
///
/// * `context` - The user context containing authentication information
///
/// # Returns
///
/// Returns a vector of UserEntry if successful, or an empty vector if
/// the caller doesn't have admin privileges.
pub fn list_users(context: &UserContext) -> QueryResult<Vec<UserEntry>> {
    if context.is_admin != true.to_string() {
        let dummy: QueryResult<Vec<UserEntry>> = Ok(vec![]);
        return dummy;
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::users::dsl::*;
    users.select(UserEntry::as_select()).load(&mut *conn)
}

/// Deletes a user from the system.
///
/// Only users with admin privileges can delete other users.
///
/// # Arguments
///
/// * `user_id` - The ID of the user to delete
/// * `context` - The user context containing authentication information
///
/// # Returns
///
/// Returns Ok(()) if the user was successfully deleted, or an appropriate
/// DbError if the user wasn't found or if there was an internal error.
pub fn delete_user(user_id: &String, context: &UserContext) -> Result<(), enums::DbError> {
    // observers without admin-privileges are only allowed to read
    if context.is_read_only() {
        return Err(enums::DbError::PermissionDenied);
    }

    if context.is_admin != true.to_string() {
        return Err(enums::DbError::NotFound);
    }

    let mut conn = db_handle::DB_CONN.lock();
    use self::users::dsl::*;
    // all sessions of the user, also the ones of its jobs, are ended, and the tombstone rejects
    // the tokens of the user, also if a user with the same ID is created again
    let result = conn.transaction(|conn| {
        let deleted = diesel::delete(users.filter(id.eq(user_id))).execute(conn)?;
        if deleted > 0 {
            session_table::revoke_sessions_of_user(conn, user_id, None)?;
            auth_tombstone_table::add_tombstone(conn, TombstoneKind::User, user_id)?;
        }
        Ok::<_, diesel::result::Error>(())
    });
    match result {
        Ok(_) => Ok(()),
        Err(diesel::result::Error::NotFound) => Err(enums::DbError::NotFound),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Lists the token versions of all users, whose version is not 0.
///
/// # Returns
///
/// The versions by the IDs of the users, or DbError::InternalError if there was an internal
/// error.
pub fn list_token_versions() -> Result<BTreeMap<String, i64>, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::users::dsl::*;
    match users
        .filter(token_version.ne(0))
        .select((id, token_version))
        .load::<(String, i64)>(&mut *conn)
    {
        Ok(versions) => Ok(versions.into_iter().collect()),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Increases the token version of users, so all of their existing tokens are rejected. The next
/// refresh or login creates a token with the new version and the current content.
///
/// This is called within the transaction of every change, which changes the content of the
/// tokens of a user: the admin-flag and the projects and roles of the user.
///
/// # Arguments
///
/// * `conn` - The connection of the transaction of the change
/// * `user_ids` - The IDs of the affected users
///
/// # Returns
///
/// Ok(()) if the versions were increased, or the error of the database.
pub fn bump_token_versions(conn: &mut DbConnection, user_ids: &[String]) -> QueryResult<()> {
    use self::users::dsl::*;
    if user_ids.is_empty() {
        return Ok(());
    }
    diesel::update(users.filter(id.eq_any(user_ids)))
        .set(token_version.eq(token_version + 1))
        .execute(conn)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::quota_table;
    use serial_test::serial;

    fn hard_delete_user(user_id: &String) {
        use self::users::dsl::*;
        let mut conn = db_handle::DB_CONN.lock();
        let _ = diesel::delete(users.filter(id.eq(user_id))).execute(&mut *conn);
    }

    #[test]
    #[serial]
    fn test_add_get_user() {
        let project_id = "test-project-1".to_string();
        let owner_id = "test-user-1".to_string();
        let context = UserContext {
            token: "".to_string(),
            user_id: owner_id.clone(),
            project_id: project_id.clone(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        let user = UserEntry {
            id: owner_id.clone(),
            name: "Alice".to_string(),
            is_admin: true.to_string(),
            token_version: 0,
            pw_hash: "hash123".to_string(),
            salt: "salt123".to_string(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_user(&user.id);

        add_user(user.clone()).unwrap();
        if let Ok(retrieved_user) = get_user(&owner_id, &context) {
            assert_eq!(retrieved_user.id, user.id);
            assert_eq!(retrieved_user.name, user.name);
            assert_eq!(retrieved_user.is_admin, user.is_admin);
            assert_eq!(retrieved_user.pw_hash, user.pw_hash);
            assert_eq!(retrieved_user.salt, user.salt);
            assert_eq!(retrieved_user.created_by, user.created_by);
            assert_eq!(retrieved_user.updated_by, user.updated_by);
        };

        let _ = delete_user(&user.id, &context);
    }

    #[test]
    #[serial]
    fn test_list_users() {
        let project_id = "test-project-1".to_string();
        let owner_id1 = "test-user-2".to_string();
        let owner_id2 = "test-user-3".to_string();
        let context = UserContext {
            token: "".to_string(),
            user_id: owner_id1.clone(),
            project_id: project_id.clone(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        let user1 = UserEntry {
            id: owner_id1.clone(),
            name: "Alice".to_string(),
            is_admin: true.to_string(),
            token_version: 0,
            pw_hash: "hash123".to_string(),
            salt: "salt123".to_string(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        let user2 = UserEntry {
            id: owner_id2.clone(),
            name: "Bob".to_string(),
            is_admin: false.to_string(),
            token_version: 0,
            pw_hash: "hash456".to_string(),
            salt: "salt456".to_string(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_user(&user1.id);
        hard_delete_user(&user2.id);

        add_user(user1.clone()).unwrap();
        add_user(user2.clone()).unwrap();
        assert!(delete_user(&user2.id, &context).is_ok());

        let users = list_users(&context).unwrap();
        assert_eq!(users.len(), 1);

        let _ = delete_user(&user1.id, &context);
        let _ = delete_user(&user2.id, &context);
    }

    #[test]
    #[serial]
    fn test_delete_user() {
        let project_id = "test-project-1".to_string();
        let owner_id = "test-user-4".to_string();
        let context = UserContext {
            token: "".to_string(),
            user_id: owner_id.clone(),
            project_id: project_id.clone(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        let user = UserEntry {
            id: owner_id.clone(),
            name: "Alice".to_string(),
            is_admin: true.to_string(),
            token_version: 0,
            pw_hash: "hash123".to_string(),
            salt: "salt123".to_string(),
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };

        hard_delete_user(&user.id);

        add_user(user).unwrap();
        let _ = delete_user(&owner_id, &context);
        let result = get_user(&owner_id, &context);
        assert!(result.is_err());
    }

    #[test]
    #[serial]
    fn test_add_new_user_creates_default_project() {
        let user_id = "test-user-5".to_string();
        let default_project_id = format!("default-{user_id}");
        let context = UserContext {
            token: "".to_string(),
            user_id: "admin".to_string(),
            project_id: "test-project-1".to_string(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };

        hard_delete_user(&user_id);
        let _ = project_table::delete_project(&default_project_id, &context);
        let _ = user_project_mapping_table::delete_mappings_of_user(&user_id);
        quota_table::hard_delete_quota(&default_project_id, &context);

        add_new_user(
            &user_id,
            "Carol",
            &Secret::from("passphrase".to_string()),
            &false.to_string(),
            &context,
        )
        .unwrap();

        assert!(get_user(&user_id, &context).is_ok());
        assert!(project_table::get_project(&default_project_id, &context).is_ok());
        assert!(quota_table::get_quota(&default_project_id, &context).is_ok());
        let mappings = user_project_mapping_table::list_mappings_of_user(&user_id).unwrap();
        assert_eq!(mappings.len(), 1);
        assert_eq!(mappings[0].project_id, default_project_id);
        assert_eq!(mappings[0].role, ProjectRole::Admin);

        let _ = delete_user(&user_id, &context);
        let _ = project_table::delete_project(&default_project_id, &context);
        let _ = user_project_mapping_table::delete_mappings_of_user(&user_id);
        quota_table::hard_delete_quota(&default_project_id, &context);
    }

    #[test]
    #[serial]
    fn test_update_passphrase() {
        let user_id = "test-user-6".to_string();
        let admin_context = UserContext {
            token: "".to_string(),
            user_id: "admin".to_string(),
            project_id: "test-project-1".to_string(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        let own_context = UserContext {
            user_id: user_id.clone(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Observer.to_string(),
            ..admin_context.clone()
        };
        let other_context = UserContext {
            user_id: "test-user-7".to_string(),
            ..own_context.clone()
        };

        let old_passphrase = Secret::from("old-passphrase");
        let new_passphrase = Secret::from("new-passphrase");
        let admin_passphrase = Secret::from("admin-passphrase");

        hard_delete_user(&user_id);
        let (old_pw_hash, old_salt) = hash_new_passphrase(&old_passphrase).unwrap();
        let user = UserEntry {
            id: user_id.clone(),
            name: "Dave".to_string(),
            is_admin: false.to_string(),
            token_version: 0,
            pw_hash: old_pw_hash,
            salt: old_salt,
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };
        add_user(user).unwrap();
        let user = get_auth_user(&user_id).ok().expect("user not found");
        assert!(verify_passphrase(&user, &old_passphrase));
        assert!(!verify_passphrase(&user, &new_passphrase));

        // another non-admin user can not change the passphrase
        assert!(matches!(
            update_passphrase(&user_id, &new_passphrase, &other_context),
            Err(enums::DbError::NotFound)
        ));

        // the user itself can change its own passphrase, even as observer
        assert!(update_passphrase(&user_id, &new_passphrase, &own_context).is_ok());
        let user = get_auth_user(&user_id).ok().expect("user not found");
        assert!(!verify_passphrase(&user, &old_passphrase));
        assert!(verify_passphrase(&user, &new_passphrase));
        assert_eq!(user.updated_by, user_id);

        // an admin can change the passphrase of any user
        assert!(update_passphrase(&user_id, &admin_passphrase, &admin_context).is_ok());
        let user = get_auth_user(&user_id).ok().expect("user not found");
        assert!(verify_passphrase(&user, &admin_passphrase));
        assert_eq!(user.updated_by, "admin");

        // unknown users are not found
        assert!(matches!(
            update_passphrase(&"unknown-user".to_string(), &new_passphrase, &admin_context),
            Err(enums::DbError::NotFound)
        ));

        hard_delete_user(&user_id);
    }

    #[test]
    #[serial]
    fn test_upgrade_legacy_passphrase_hash() {
        let user_id = "test-user-8".to_string();
        let passphrase = Secret::from("legacy-passphrase");
        let wrong_passphrase = Secret::from("wrong-passphrase");

        // new hashes are argon2-hashes, which contain their own salt
        let (pw_hash, salt) = hash_new_passphrase(&passphrase).unwrap();
        assert!(pw_hash.starts_with(ARGON2_HASH_PREFIX));
        assert!(salt.is_empty());

        // user with a legacy salted sha256-hash, like created by older versions
        hard_delete_user(&user_id);
        let legacy_salt = "legacy-salt".to_string();
        let user = UserEntry {
            id: user_id.clone(),
            name: "Erin".to_string(),
            is_admin: false.to_string(),
            token_version: 0,
            pw_hash: sha256_hash(&format!("{}{legacy_salt}", passphrase.reveal())),
            salt: legacy_salt,
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };
        add_user(user).unwrap();
        let user = get_auth_user(&user_id).ok().expect("user not found");
        assert!(needs_passphrase_rehash(&user));
        assert!(verify_passphrase(&user, &passphrase));
        assert!(!verify_passphrase(&user, &wrong_passphrase));

        // after the upgrade the same passphrase still works with the argon2-hash
        assert!(upgrade_passphrase_hash(&user_id, &passphrase).is_ok());
        let user = get_auth_user(&user_id).ok().expect("user not found");
        assert!(!needs_passphrase_rehash(&user));
        assert!(user.salt.is_empty());
        assert!(verify_passphrase(&user, &passphrase));
        assert!(!verify_passphrase(&user, &wrong_passphrase));

        hard_delete_user(&user_id);
    }
}
