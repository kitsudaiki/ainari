// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use diesel::prelude::*;

use crate::database::db_handle;

use ainari_common::database::DbConnection;
use ainari_common::enums;

// Define the schema for the mfa_recovery_codes table in the database
table! {
    mfa_recovery_codes (id) {
        id -> Varchar,
        user_id -> Varchar,
        code_hash -> Varchar,
        used_at -> Nullable<BigInt>,
        created_at -> BigInt,
    }
}

/// Represents a recovery-code of a user in the database, which can be used once instead of a
/// one-time-password. Only the hash of the code is stored.
///
/// All timestamps are unix-timestamps in seconds.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = mfa_recovery_codes)]
pub struct MfaRecoveryCodeEntry {
    pub id: String,
    pub user_id: String,
    /// sha256-hash of the normalized code
    pub code_hash: String,
    /// Time, when the code was used, or None, while it is unused
    pub used_at: Option<i64>,
    pub created_at: i64,
}

/// Converts a database-error into a DbError and logs it.
///
/// # Arguments
///
/// * `e` - The error of the database
///
/// # Returns
///
/// The matching DbError.
fn map_error(e: diesel::result::Error) -> enums::DbError {
    match e {
        diesel::result::Error::NotFound => enums::DbError::NotFound,
        e => {
            log::error!("Database-error: {e:?}");
            enums::DbError::InternalError
        }
    }
}

/// Replaces all recovery-codes of a user by new ones.
///
/// # Arguments
///
/// * `conn` - The connection, which should be the one of a transaction
/// * `code_user_id` - The ID of the user
/// * `code_hashes` - The hashes of the new codes
/// * `now` - The time of the creation
///
/// # Returns
///
/// Ok(()) if the codes were replaced, or the error of the database.
pub fn replace_codes_of_user(
    conn: &mut DbConnection,
    code_user_id: &str,
    code_hashes: &[String],
    now: i64,
) -> QueryResult<()> {
    use self::mfa_recovery_codes::dsl::*;
    delete_codes_of_user(conn, code_user_id)?;
    // one insert per code, because the batch-insert is not supported by all backends
    for hash in code_hashes {
        let entry = MfaRecoveryCodeEntry {
            id: uuid::Uuid::new_v4().to_string(),
            user_id: code_user_id.to_string(),
            code_hash: hash.clone(),
            used_at: None,
            created_at: now,
        };
        diesel::insert_into(mfa_recovery_codes)
            .values(entry)
            .execute(conn)?;
    }
    Ok(())
}

/// Replaces all recovery-codes of a user by new ones in one transaction.
///
/// # Arguments
///
/// * `code_user_id` - The ID of the user
/// * `code_hashes` - The hashes of the new codes
/// * `now` - The time of the creation
///
/// # Returns
///
/// Ok(()) if the codes were replaced, or DbError::InternalError if there was an internal error.
pub fn replace_recovery_codes(
    code_user_id: &str,
    code_hashes: &[String],
    now: i64,
) -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| replace_codes_of_user(conn, code_user_id, code_hashes, now))
        .map_err(map_error)
}

/// Lists the unused recovery-codes of a user.
///
/// # Arguments
///
/// * `code_user_id` - The ID of the user
///
/// # Returns
///
/// The unused codes, or DbError::InternalError if there was an internal error.
pub fn list_unused_codes(code_user_id: &str) -> Result<Vec<MfaRecoveryCodeEntry>, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_recovery_codes::dsl::*;
    mfa_recovery_codes
        .filter(user_id.eq(code_user_id).and(used_at.is_null()))
        .select(MfaRecoveryCodeEntry::as_select())
        .load::<MfaRecoveryCodeEntry>(&mut *conn)
        .map_err(map_error)
}

/// Marks a recovery-code as used. The update is only done, if the code is still unused, so of two
/// requests with the same code, which run at the same time, only one succeeds.
///
/// # Arguments
///
/// * `code_id` - The ID of the code
/// * `now` - The time of the usage
///
/// # Returns
///
/// * `Ok(true)` - The code was marked as used
/// * `Ok(false)` - The code was already used or doesn't exist anymore
/// * `Err(DbError::InternalError)` - There was an internal error
pub fn mark_code_used(code_id: &str, now: i64) -> Result<bool, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_recovery_codes::dsl::*;
    diesel::update(mfa_recovery_codes.filter(id.eq(code_id).and(used_at.is_null())))
        .set(used_at.eq(Some(now)))
        .execute(&mut *conn)
        .map(|updated| updated > 0)
        .map_err(map_error)
}

/// Counts the unused recovery-codes of a user.
///
/// # Arguments
///
/// * `code_user_id` - The ID of the user
///
/// # Returns
///
/// The number of unused codes, or DbError::InternalError if there was an internal error.
pub fn count_unused_codes(code_user_id: &str) -> Result<u64, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_recovery_codes::dsl::*;
    mfa_recovery_codes
        .filter(user_id.eq(code_user_id).and(used_at.is_null()))
        .count()
        .get_result::<i64>(&mut *conn)
        .map(|count| u64::try_from(count).unwrap_or(0))
        .map_err(map_error)
}

/// Deletes all recovery-codes of a user.
///
/// # Arguments
///
/// * `conn` - The connection, which can be the one of a transaction
/// * `code_user_id` - The ID of the user
///
/// # Returns
///
/// The number of deleted codes, or the error of the database.
pub fn delete_codes_of_user(conn: &mut DbConnection, code_user_id: &str) -> QueryResult<usize> {
    use self::mfa_recovery_codes::dsl::*;
    diesel::delete(mfa_recovery_codes.filter(user_id.eq(code_user_id))).execute(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use serial_test::serial;

    #[test]
    #[serial]
    fn test_recovery_codes() {
        let test_user = format!("test-mfa-recovery-{}", uuid::Uuid::new_v4());
        let now = Utc::now().timestamp();
        let hashes = vec!["hash-1".to_string(), "hash-2".to_string()];

        assert!(replace_recovery_codes(&test_user, &hashes, now).is_ok());
        let codes = list_unused_codes(&test_user).ok().unwrap();
        assert_eq!(codes.len(), 2);
        assert_eq!(count_unused_codes(&test_user).ok(), Some(2));

        // a code can only be used once
        assert_eq!(mark_code_used(&codes[0].id, now).ok(), Some(true));
        assert_eq!(mark_code_used(&codes[0].id, now).ok(), Some(false));
        assert_eq!(count_unused_codes(&test_user).ok(), Some(1));
        let unused = list_unused_codes(&test_user).ok().unwrap();
        assert_eq!(unused.len(), 1);
        assert_eq!(unused[0].id, codes[1].id);

        // new codes replace all old ones, also the used ones
        let new_hashes = vec!["hash-3".to_string()];
        assert!(replace_recovery_codes(&test_user, &new_hashes, now).is_ok());
        let codes = list_unused_codes(&test_user).ok().unwrap();
        assert_eq!(codes.len(), 1);
        assert_eq!(codes[0].code_hash, "hash-3");

        let mut conn = db_handle::DB_CONN.lock();
        assert_eq!(delete_codes_of_user(&mut conn, &test_user).ok(), Some(1));
    }
}
