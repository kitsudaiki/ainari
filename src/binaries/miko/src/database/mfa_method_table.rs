// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use diesel::prelude::*;

use crate::database::db_handle;
use crate::database::mfa_challenge_table;
use crate::database::mfa_recovery_code_table;

use ainari_common::database::DbConnection;
use ainari_common::enums;

// Define the schema for the mfa_methods table in the database
table! {
    mfa_methods (id) {
        id -> Varchar,
        user_id -> Varchar,
        kind -> Varchar,
        secret -> Varchar,
        last_used -> BigInt,
        failed_attempts -> Integer,
        locked_until -> Nullable<BigInt>,
        confirmed_at -> Nullable<BigInt>,
        created_at -> BigInt,
    }
}

/// Represents a one-time-password method of a user in the database.
///
/// There is no `Debug`, so the secret can't end up in the logs. All timestamps are
/// unix-timestamps in seconds.
#[derive(Insertable, Queryable, Selectable, PartialEq, Clone)]
#[diesel(table_name = mfa_methods)]
pub struct MfaMethodEntry {
    pub id: String,
    pub user_id: String,
    /// Kind of the method, like `totp`
    pub kind: String,
    /// Secret of the method, for TOTP in base32
    pub secret: String,
    /// Last accepted time-step for TOTP, or the counter for HOTP
    pub last_used: i64,
    /// Wrong codes since the last valid code or the last lock
    pub failed_attempts: i32,
    /// End of the lock after too many wrong codes, or None, if not locked
    pub locked_until: Option<i64>,
    /// Time of the confirmation with the first code, or None, while the enrollment is not
    /// finished
    pub confirmed_at: Option<i64>,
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

/// Adds a new unconfirmed method for a user, which replaces an older unconfirmed method of the
/// user. The check and the insert are done in one transaction, so a user never gets a second
/// method, while another request confirms the first one.
///
/// # Arguments
///
/// * `method` - The new method, whose `confirmed_at` has to be None
///
/// # Returns
///
/// * `Ok(true)` - The method was added
/// * `Ok(false)` - The user already has a confirmed method, so nothing was changed
/// * `Err(DbError::InternalError)` - There was an internal error
pub fn add_unconfirmed_method(method: MfaMethodEntry) -> Result<bool, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_methods::dsl::*;
    conn.transaction(|conn| {
        let confirmed: i64 = mfa_methods
            .filter(user_id.eq(&method.user_id).and(confirmed_at.is_not_null()))
            .count()
            .get_result(conn)?;
        if confirmed > 0 {
            return Ok(false);
        }
        diesel::delete(mfa_methods.filter(user_id.eq(&method.user_id))).execute(conn)?;
        diesel::insert_into(mfa_methods)
            .values(&method)
            .execute(conn)?;
        Ok(true)
    })
    .map_err(map_error)
}

/// Retrieves the confirmed method of a user.
///
/// # Arguments
///
/// * `method_user_id` - The ID of the user
///
/// # Returns
///
/// The method, None if the user has no confirmed method, or DbError::InternalError if there was
/// an internal error.
pub fn get_confirmed_method(
    method_user_id: &str,
) -> Result<Option<MfaMethodEntry>, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_methods::dsl::*;
    mfa_methods
        .filter(user_id.eq(method_user_id).and(confirmed_at.is_not_null()))
        .select(MfaMethodEntry::as_select())
        .first::<MfaMethodEntry>(&mut *conn)
        .optional()
        .map_err(map_error)
}

/// Retrieves the unconfirmed method of a user, whose enrollment is not finished yet.
///
/// # Arguments
///
/// * `method_user_id` - The ID of the user
/// * `method_kind` - The kind of the method
///
/// # Returns
///
/// The method, None if the user has no unconfirmed method of this kind, or
/// DbError::InternalError if there was an internal error.
pub fn get_unconfirmed_method(
    method_user_id: &str,
    method_kind: &str,
) -> Result<Option<MfaMethodEntry>, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_methods::dsl::*;
    mfa_methods
        .filter(
            user_id
                .eq(method_user_id)
                .and(kind.eq(method_kind))
                .and(confirmed_at.is_null()),
        )
        .select(MfaMethodEntry::as_select())
        .first::<MfaMethodEntry>(&mut *conn)
        .optional()
        .map_err(map_error)
}

/// Confirms a method after the first valid code and replaces the recovery-codes of its user in
/// one transaction.
///
/// # Arguments
///
/// * `method_id` - The ID of the method
/// * `new_last_used` - The state of the first valid code
/// * `now` - The time of the confirmation
/// * `code_hashes` - The hashes of the new recovery-codes
///
/// # Returns
///
/// * `Ok(true)` - The method was confirmed
/// * `Ok(false)` - The method doesn't exist anymore or was already confirmed
/// * `Err(DbError::InternalError)` - There was an internal error
pub fn confirm_method(
    method_id: &str,
    new_last_used: i64,
    now: i64,
    code_hashes: &[String],
) -> Result<bool, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_methods::dsl::*;
    conn.transaction(|conn| {
        let method = mfa_methods
            .filter(id.eq(method_id).and(confirmed_at.is_null()))
            .select(MfaMethodEntry::as_select())
            .first::<MfaMethodEntry>(conn)
            .optional()?;
        let Some(method) = method else {
            return Ok(false);
        };
        diesel::update(mfa_methods.filter(id.eq(method_id)))
            .set((
                confirmed_at.eq(Some(now)),
                last_used.eq(new_last_used),
                failed_attempts.eq(0),
                locked_until.eq(None::<i64>),
            ))
            .execute(conn)?;
        mfa_recovery_code_table::replace_codes_of_user(conn, &method.user_id, code_hashes, now)?;
        Ok(true)
    })
    .map_err(map_error)
}

/// Stores the state of a valid code and resets the failed attempts. The update is only done, if
/// the new state is newer than the stored one, so of two requests with the same code, which run
/// at the same time, only one succeeds.
///
/// # Arguments
///
/// * `method_id` - The ID of the method
/// * `new_last_used` - The state of the valid code
///
/// # Returns
///
/// * `Ok(true)` - The state was stored
/// * `Ok(false)` - The code was already used by another request
/// * `Err(DbError::InternalError)` - There was an internal error
pub fn set_last_used(method_id: &str, new_last_used: i64) -> Result<bool, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_methods::dsl::*;
    diesel::update(mfa_methods.filter(id.eq(method_id).and(last_used.lt(new_last_used))))
        .set((last_used.eq(new_last_used), failed_attempts.eq(0)))
        .execute(&mut *conn)
        .map(|updated| updated > 0)
        .map_err(map_error)
}

/// Resets the failed attempts of a method after a valid recovery-code.
///
/// # Arguments
///
/// * `method_id` - The ID of the method
///
/// # Returns
///
/// Ok(()) if the counter was reset, or DbError::InternalError if there was an internal error.
pub fn reset_failed_attempts(method_id: &str) -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_methods::dsl::*;
    diesel::update(mfa_methods.filter(id.eq(method_id)))
        .set(failed_attempts.eq(0))
        .execute(&mut *conn)
        .map(|_| ())
        .map_err(map_error)
}

/// Counts a wrong code of a method. When the maximal number of wrong codes is reached, the method
/// is locked and the counter starts again.
///
/// # Arguments
///
/// * `method_id` - The ID of the method
/// * `max_attempts` - Number of wrong codes, which lock the method
/// * `lock_until` - End of the lock, if the method is locked now
///
/// # Returns
///
/// True, if the method was locked, or DbError::InternalError if there was an internal error.
pub fn add_failed_attempt(
    method_id: &str,
    max_attempts: u32,
    lock_until: i64,
) -> Result<bool, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_methods::dsl::*;
    conn.transaction(|conn| {
        diesel::update(mfa_methods.filter(id.eq(method_id)))
            .set(failed_attempts.eq(failed_attempts + 1))
            .execute(conn)?;
        let attempts: i32 = mfa_methods
            .filter(id.eq(method_id))
            .select(failed_attempts)
            .first(conn)?;
        if i64::from(attempts) < i64::from(max_attempts) {
            return Ok(false);
        }
        diesel::update(mfa_methods.filter(id.eq(method_id)))
            .set((failed_attempts.eq(0), locked_until.eq(Some(lock_until))))
            .execute(conn)?;
        Ok(true)
    })
    .map_err(map_error)
}

/// Lists the IDs of the users, which have a confirmed method.
///
/// # Arguments
///
/// * `user_ids` - The IDs of the users to check
///
/// # Returns
///
/// The IDs of the users out of the given ones with a confirmed method, or
/// DbError::InternalError if there was an internal error.
pub fn list_users_with_confirmed_method(
    user_ids: &[String],
) -> Result<Vec<String>, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_methods::dsl::*;
    mfa_methods
        .filter(user_id.eq_any(user_ids).and(confirmed_at.is_not_null()))
        .select(user_id)
        .load::<String>(&mut *conn)
        .map_err(map_error)
}

/// Deletes the methods of a user.
///
/// # Arguments
///
/// * `conn` - The connection, which can be the one of a transaction
/// * `method_user_id` - The ID of the user
///
/// # Returns
///
/// The number of deleted methods, or the error of the database.
pub fn delete_methods_of_user(conn: &mut DbConnection, method_user_id: &str) -> QueryResult<usize> {
    use self::mfa_methods::dsl::*;
    diesel::delete(mfa_methods.filter(user_id.eq(method_user_id))).execute(conn)
}

/// Deletes the whole multi-factor authentication of a user in one transaction: the methods, the
/// recovery-codes and the pending challenges.
///
/// # Arguments
///
/// * `conn` - The connection, which can be the one of a transaction
/// * `mfa_user_id` - The ID of the user
///
/// # Returns
///
/// The number of deleted methods, or the error of the database.
pub fn delete_mfa_of_user_in(conn: &mut DbConnection, mfa_user_id: &str) -> QueryResult<usize> {
    let deleted = delete_methods_of_user(conn, mfa_user_id)?;
    mfa_recovery_code_table::delete_codes_of_user(conn, mfa_user_id)?;
    mfa_challenge_table::delete_challenges_of_user(conn, mfa_user_id)?;
    Ok(deleted)
}

/// Deletes the whole multi-factor authentication of a user: the methods, the recovery-codes and
/// the pending challenges.
///
/// # Arguments
///
/// * `mfa_user_id` - The ID of the user
///
/// # Returns
///
/// The number of deleted methods, or DbError::InternalError if there was an internal error.
pub fn delete_mfa_of_user(mfa_user_id: &str) -> Result<usize, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    conn.transaction(|conn| delete_mfa_of_user_in(conn, mfa_user_id))
        .map_err(map_error)
}

/// Retrieves a method by its ID, to check the state in the tests.
///
/// # Arguments
///
/// * `method_id` - The ID of the method
///
/// # Returns
///
/// The method, or None if it doesn't exist.
#[cfg(test)]
pub fn get_method(method_id: &str) -> Option<MfaMethodEntry> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_methods::dsl::*;
    mfa_methods
        .filter(id.eq(method_id))
        .select(MfaMethodEntry::as_select())
        .first::<MfaMethodEntry>(&mut *conn)
        .ok()
}

/// Sets the state of the last valid code of a method, so the tests can use the same codes again.
///
/// # Arguments
///
/// * `method_id` - The ID of the method
/// * `new_last_used` - The new state
#[cfg(test)]
pub fn force_last_used(method_id: &str, new_last_used: i64) {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_methods::dsl::*;
    diesel::update(mfa_methods.filter(id.eq(method_id)))
        .set(last_used.eq(new_last_used))
        .execute(&mut *conn)
        .expect("failed to set the state of the method");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database::mfa_challenge_table::MfaChallengeEntry;
    use crate::database::mfa_recovery_code_table as recovery_codes;
    use chrono::Utc;
    use serial_test::serial;

    fn method(method_user_id: &str) -> MfaMethodEntry {
        MfaMethodEntry {
            id: uuid::Uuid::new_v4().to_string(),
            user_id: method_user_id.to_string(),
            kind: "totp".to_string(),
            secret: "SECRET".to_string(),
            last_used: 0,
            failed_attempts: 0,
            locked_until: None,
            confirmed_at: None,
            created_at: Utc::now().timestamp(),
        }
    }

    #[test]
    #[serial]
    fn test_enrollment_and_confirmation() {
        let test_user = format!("test-mfa-method-{}", uuid::Uuid::new_v4());
        let now = Utc::now().timestamp();

        // a new unconfirmed method replaces the older one
        let first = method(&test_user);
        assert_eq!(add_unconfirmed_method(first.clone()).ok(), Some(true));
        let second = method(&test_user);
        assert_eq!(add_unconfirmed_method(second.clone()).ok(), Some(true));
        assert!(get_method(&first.id).is_none());
        let unconfirmed = get_unconfirmed_method(&test_user, "totp").ok().flatten();
        assert_eq!(unconfirmed.map(|m| m.id), Some(second.id.clone()));
        assert!(get_confirmed_method(&test_user).ok().unwrap().is_none());

        // the confirmation also creates the recovery-codes
        let hashes = vec!["hash-1".to_string(), "hash-2".to_string()];
        assert_eq!(confirm_method(&second.id, 7, now, &hashes).ok(), Some(true));
        assert_eq!(
            confirm_method(&second.id, 8, now, &hashes).ok(),
            Some(false)
        );
        let confirmed = get_confirmed_method(&test_user).ok().flatten().unwrap();
        assert_eq!(confirmed.id, second.id);
        assert_eq!(confirmed.last_used, 7);
        assert_eq!(confirmed.confirmed_at, Some(now));
        assert_eq!(recovery_codes::count_unused_codes(&test_user).ok(), Some(2));
        assert!(
            get_unconfirmed_method(&test_user, "totp")
                .ok()
                .unwrap()
                .is_none()
        );

        // no new enrollment with a confirmed method
        assert_eq!(add_unconfirmed_method(method(&test_user)).ok(), Some(false));
        assert!(get_confirmed_method(&test_user).ok().flatten().is_some());

        assert_eq!(delete_mfa_of_user(&test_user).ok(), Some(1));
        assert!(get_method(&second.id).is_none());
        assert_eq!(recovery_codes::count_unused_codes(&test_user).ok(), Some(0));
    }

    #[test]
    #[serial]
    fn test_last_used_and_failed_attempts() {
        let test_user = format!("test-mfa-method-{}", uuid::Uuid::new_v4());
        let entry = method(&test_user);
        assert_eq!(add_unconfirmed_method(entry.clone()).ok(), Some(true));

        // the lock after the maximal number of wrong codes resets the counter
        assert_eq!(add_failed_attempt(&entry.id, 3, 100).ok(), Some(false));
        assert_eq!(add_failed_attempt(&entry.id, 3, 100).ok(), Some(false));
        assert_eq!(get_method(&entry.id).unwrap().failed_attempts, 2);
        assert_eq!(add_failed_attempt(&entry.id, 3, 100).ok(), Some(true));
        let locked = get_method(&entry.id).unwrap();
        assert_eq!(locked.failed_attempts, 0);
        assert_eq!(locked.locked_until, Some(100));

        // a valid code resets the counter, the same state can't be stored twice
        assert_eq!(add_failed_attempt(&entry.id, 3, 100).ok(), Some(false));
        assert_eq!(set_last_used(&entry.id, 5).ok(), Some(true));
        assert_eq!(get_method(&entry.id).unwrap().failed_attempts, 0);
        assert_eq!(set_last_used(&entry.id, 5).ok(), Some(false));
        assert_eq!(set_last_used(&entry.id, 4).ok(), Some(false));
        assert_eq!(get_method(&entry.id).unwrap().last_used, 5);

        assert_eq!(delete_mfa_of_user(&test_user).ok(), Some(1));
    }

    #[test]
    #[serial]
    fn test_delete_mfa_of_user() {
        let test_user = format!("test-mfa-method-{}", uuid::Uuid::new_v4());
        let other_user = format!("test-mfa-method-{}", uuid::Uuid::new_v4());
        let now = Utc::now().timestamp();
        for entry_user in [&test_user, &other_user] {
            let entry = method(entry_user);
            assert_eq!(add_unconfirmed_method(entry.clone()).ok(), Some(true));
            assert_eq!(
                confirm_method(&entry.id, 1, now, &["hash".to_string()]).ok(),
                Some(true)
            );
            let challenge = MfaChallengeEntry {
                id: uuid::Uuid::new_v4().to_string(),
                user_id: entry_user.to_string(),
                project_id: None,
                purpose: "login".to_string(),
                attempts: 0,
                created_at: now,
                expires_at: now + 60,
            };
            assert!(mfa_challenge_table::add_challenge(challenge).is_ok());
        }
        assert_eq!(
            list_users_with_confirmed_method(&[test_user.clone(), "unknown".to_string()]).ok(),
            Some(vec![test_user.clone()])
        );

        // only the rows of the given user are deleted
        assert_eq!(delete_mfa_of_user(&test_user).ok(), Some(1));
        assert!(get_confirmed_method(&test_user).ok().unwrap().is_none());
        assert_eq!(recovery_codes::count_unused_codes(&test_user).ok(), Some(0));
        assert_eq!(mfa_challenge_table::count_challenges_of_user(&test_user), 0);
        assert!(get_confirmed_method(&other_user).ok().unwrap().is_some());
        assert_eq!(
            recovery_codes::count_unused_codes(&other_user).ok(),
            Some(1)
        );
        assert_eq!(
            mfa_challenge_table::count_challenges_of_user(&other_user),
            1
        );

        assert_eq!(delete_mfa_of_user(&other_user).ok(), Some(1));
        assert_eq!(
            mfa_challenge_table::count_challenges_of_user(&other_user),
            0
        );
    }
}
