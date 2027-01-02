// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use chrono::Utc;
use diesel::prelude::*;

use crate::database::db_handle;

use ainari_common::database::DbConnection;
use ainari_common::enums;

// Define the schema for the mfa_challenges table in the database
table! {
    mfa_challenges (id) {
        id -> Varchar,
        user_id -> Varchar,
        project_id -> Nullable<Varchar>,
        purpose -> Varchar,
        attempts -> Integer,
        created_at -> BigInt,
        expires_at -> BigInt,
    }
}

/// Represents the pending second step of a login in the database. It is stored in the database
/// and not in memory, because multiple replicas of miko can share the database.
///
/// All timestamps are unix-timestamps in seconds.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = mfa_challenges)]
pub struct MfaChallengeEntry {
    /// sha256-hash of the mfa-token, which is only known by the client
    pub id: String,
    pub user_id: String,
    /// Requested project of the login, or None for the default-project of the user
    pub project_id: Option<String>,
    /// `login` for the second factor, `enroll` for the enrollment at the login
    pub purpose: String,
    /// Number of wrong codes for this challenge
    pub attempts: i32,
    pub created_at: i64,
    pub expires_at: i64,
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

/// Inserts a new challenge into the database.
///
/// # Arguments
///
/// * `challenge` - The challenge to insert
///
/// # Returns
///
/// Ok(()) if the challenge was written, or DbError::InternalError if there was an internal error.
pub fn add_challenge(challenge: MfaChallengeEntry) -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_challenges::dsl::*;
    diesel::insert_into(mfa_challenges)
        .values(challenge)
        .execute(&mut *conn)
        .map(|_| ())
        .map_err(map_error)
}

/// Retrieves a challenge from the database.
///
/// # Arguments
///
/// * `challenge_id` - The ID of the challenge, which is the hash of the mfa-token
///
/// # Returns
///
/// The challenge, DbError::NotFound if it doesn't exist, or DbError::InternalError if there was an
/// internal error.
pub fn get_challenge(challenge_id: &str) -> Result<MfaChallengeEntry, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_challenges::dsl::*;
    mfa_challenges
        .filter(id.eq(challenge_id))
        .select(MfaChallengeEntry::as_select())
        .first::<MfaChallengeEntry>(&mut *conn)
        .map_err(map_error)
}

/// Counts a wrong code of a challenge. When the maximal number of wrong codes is reached, the
/// challenge is deleted, so a new login with the passphrase is required.
///
/// # Arguments
///
/// * `challenge_id` - The ID of the challenge
/// * `max_attempts` - Number of wrong codes, which delete the challenge
///
/// # Returns
///
/// True, if the challenge was deleted, or DbError::InternalError if there was an internal error.
pub fn add_failed_attempt(challenge_id: &str, max_attempts: u32) -> Result<bool, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_challenges::dsl::*;
    conn.transaction(|conn| {
        diesel::update(mfa_challenges.filter(id.eq(challenge_id)))
            .set(attempts.eq(attempts + 1))
            .execute(conn)?;
        let current: Option<i32> = mfa_challenges
            .filter(id.eq(challenge_id))
            .select(attempts)
            .first(conn)
            .optional()?;
        match current {
            Some(current) if i64::from(current) < i64::from(max_attempts) => Ok(false),
            _ => {
                diesel::delete(mfa_challenges.filter(id.eq(challenge_id))).execute(conn)?;
                Ok(true)
            }
        }
    })
    .map_err(map_error)
}

/// Deletes a challenge. Only one of multiple requests, which delete the same challenge at the same
/// time, gets true, so a challenge can only be used once.
///
/// # Arguments
///
/// * `challenge_id` - The ID of the challenge
///
/// # Returns
///
/// True, if the challenge was deleted by this call, or DbError::InternalError if there was an
/// internal error.
pub fn delete_challenge(challenge_id: &str) -> Result<bool, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_challenges::dsl::*;
    diesel::delete(mfa_challenges.filter(id.eq(challenge_id)))
        .execute(&mut *conn)
        .map(|deleted| deleted > 0)
        .map_err(map_error)
}

/// Deletes all expired challenges.
///
/// # Returns
///
/// Ok(()) if the challenges were deleted, or DbError::InternalError if there was an internal
/// error.
pub fn delete_expired_challenges() -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_challenges::dsl::*;
    diesel::delete(mfa_challenges.filter(expires_at.lt(Utc::now().timestamp())))
        .execute(&mut *conn)
        .map(|_| ())
        .map_err(map_error)
}

/// Deletes all challenges of a user.
///
/// # Arguments
///
/// * `conn` - The connection, which can be the one of a transaction
/// * `challenge_user_id` - The ID of the user
///
/// # Returns
///
/// The number of deleted challenges, or the error of the database.
pub fn delete_challenges_of_user(
    conn: &mut DbConnection,
    challenge_user_id: &str,
) -> QueryResult<usize> {
    use self::mfa_challenges::dsl::*;
    diesel::delete(mfa_challenges.filter(user_id.eq(challenge_user_id))).execute(conn)
}

/// Counts the challenges of a user, to check the cleanup in the tests.
///
/// # Arguments
///
/// * `challenge_user_id` - The ID of the user
///
/// # Returns
///
/// The number of challenges.
#[cfg(test)]
pub fn count_challenges_of_user(challenge_user_id: &str) -> i64 {
    let mut conn = db_handle::DB_CONN.lock();
    use self::mfa_challenges::dsl::*;
    mfa_challenges
        .filter(user_id.eq(challenge_user_id))
        .count()
        .get_result(&mut *conn)
        .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    fn challenge(challenge_user_id: &str, expires: i64) -> MfaChallengeEntry {
        MfaChallengeEntry {
            id: uuid::Uuid::new_v4().to_string(),
            user_id: challenge_user_id.to_string(),
            project_id: Some("project".to_string()),
            purpose: "login".to_string(),
            attempts: 0,
            created_at: Utc::now().timestamp(),
            expires_at: expires,
        }
    }

    #[test]
    #[serial]
    fn test_challenges() {
        let test_user = format!("test-mfa-challenge-{}", uuid::Uuid::new_v4());
        let now = Utc::now().timestamp();
        let entry = challenge(&test_user, now + 60);
        assert!(add_challenge(entry.clone()).is_ok());
        assert_eq!(get_challenge(&entry.id).ok(), Some(entry.clone()));
        assert!(matches!(
            get_challenge("unknown"),
            Err(enums::DbError::NotFound)
        ));

        // the challenge is deleted with the last allowed wrong code
        assert_eq!(add_failed_attempt(&entry.id, 2).ok(), Some(false));
        assert_eq!(get_challenge(&entry.id).ok().unwrap().attempts, 1);
        assert_eq!(add_failed_attempt(&entry.id, 2).ok(), Some(true));
        assert!(get_challenge(&entry.id).is_err());
        assert_eq!(add_failed_attempt(&entry.id, 2).ok(), Some(true));

        // a challenge can only be deleted once
        let entry = challenge(&test_user, now + 60);
        assert!(add_challenge(entry.clone()).is_ok());
        assert_eq!(delete_challenge(&entry.id).ok(), Some(true));
        assert_eq!(delete_challenge(&entry.id).ok(), Some(false));

        // only the expired challenges are deleted by the cleanup
        let expired = challenge(&test_user, now - 1);
        let active = challenge(&test_user, now + 60);
        assert!(add_challenge(expired.clone()).is_ok());
        assert!(add_challenge(active.clone()).is_ok());
        assert!(delete_expired_challenges().is_ok());
        assert!(get_challenge(&expired.id).is_err());
        assert!(get_challenge(&active.id).is_ok());

        let mut conn = db_handle::DB_CONN.lock();
        assert_eq!(
            delete_challenges_of_user(&mut conn, &test_user).ok(),
            Some(1)
        );
    }
}
