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

use chrono::Utc;
use diesel::prelude::*;

use crate::database::db_handle;

use ainari_common::database::DbConnection;
use ainari_common::enums;

// Define the schema for the sessions table in the database
table! {
    sessions (id) {
        id -> Varchar,
        kind -> Varchar,
        user_id -> Varchar,
        project_id -> Varchar,
        refresh_hash -> Varchar,
        previous_refresh_hash -> Nullable<Varchar>,
        description -> Text,
        created_at -> BigInt,
        expires_at -> BigInt,
        revoked_at -> Nullable<BigInt>,
    }
}

/// Type of a session.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SessionKind {
    /// Session of a login of a user
    User,
    /// Session of a job of a component, which acts for a user, like a backup
    Job,
}

impl SessionKind {
    /// Returns the value of the kind within the database.
    ///
    /// # Returns
    ///
    /// The kind as string.
    pub fn as_str(&self) -> &'static str {
        match self {
            SessionKind::User => "user",
            SessionKind::Job => "job",
        }
    }
}

/// Represents a session in the database, to which the access-tokens belong.
///
/// All timestamps are unix-timestamps in seconds.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = sessions)]
pub struct SessionEntry {
    pub id: String,
    pub kind: String,
    pub user_id: String,
    /// Project of the last token of the session, which is used, when a refresh doesn't request
    /// another project
    pub project_id: String,
    /// sha256-hash of the secret of the current refresh-token
    pub refresh_hash: String,
    /// sha256-hash of the secret of the refresh-token before, to detect its reuse
    pub previous_refresh_hash: Option<String>,
    pub description: String,
    pub created_at: i64,
    /// End of the session. It can not be refreshed afterwards.
    pub expires_at: i64,
    /// Time, when the session was ended before its end, or None, if it is still active
    pub revoked_at: Option<i64>,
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

/// Inserts a new session into the database.
///
/// # Arguments
///
/// * `session` - The session to insert
///
/// # Returns
///
/// Ok(()) if the session was written, or DbError::InternalError if there was an internal error.
pub fn add_session(session: SessionEntry) -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::sessions::dsl::*;
    diesel::insert_into(sessions)
        .values(session)
        .execute(&mut *conn)
        .map(|_| ())
        .map_err(map_error)
}

/// Retrieves a session from the database.
///
/// # Arguments
///
/// * `session_id` - The ID of the session
///
/// # Returns
///
/// The session, DbError::NotFound if it doesn't exist, or DbError::InternalError if there was an
/// internal error.
pub fn get_session(session_id: &str) -> Result<SessionEntry, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::sessions::dsl::*;
    sessions
        .filter(id.eq(session_id))
        .select(SessionEntry::as_select())
        .first::<SessionEntry>(&mut *conn)
        .map_err(map_error)
}

/// Replaces the refresh-token of a session by a new one, and sets the project of the session.
///
/// The update is only done, if the given old hash is still the current one and the session is
/// not revoked. So of two refreshes with the same refresh-token, which run at the same time, only
/// one succeeds.
///
/// # Arguments
///
/// * `session_id` - The ID of the session
/// * `old_hash` - The hash of the refresh-token, which was used for the refresh
/// * `new_hash` - The hash of the new refresh-token
/// * `new_project_id` - The project of the new access-token
///
/// # Returns
///
/// * `Ok(true)` - The refresh-token was replaced
/// * `Ok(false)` - The refresh-token was already replaced or the session was revoked
/// * `Err(DbError::InternalError)` - There was an internal error
pub fn rotate_refresh_hash(
    session_id: &str,
    old_hash: &str,
    new_hash: &str,
    new_project_id: &str,
) -> Result<bool, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::sessions::dsl::*;
    diesel::update(
        sessions.filter(
            id.eq(session_id)
                .and(refresh_hash.eq(old_hash))
                .and(revoked_at.is_null()),
        ),
    )
    .set((
        previous_refresh_hash.eq(refresh_hash.nullable()),
        refresh_hash.eq(new_hash),
        project_id.eq(new_project_id),
    ))
    .execute(&mut *conn)
    .map(|updated| updated > 0)
    .map_err(map_error)
}

/// Ends a session, so it can not be refreshed anymore and its access-tokens are rejected. An
/// already ended session keeps its first end-time.
///
/// # Arguments
///
/// * `session_id` - The ID of the session
///
/// # Returns
///
/// Ok(()) if the session was ended or was already ended, or DbError::InternalError if there was
/// an internal error.
pub fn revoke_session(session_id: &str) -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::sessions::dsl::*;
    diesel::update(sessions.filter(id.eq(session_id).and(revoked_at.is_null())))
        .set(revoked_at.eq(Utc::now().timestamp()))
        .execute(&mut *conn)
        .map(|_| ())
        .map_err(map_error)
}

/// Ends all active sessions of a user.
///
/// # Arguments
///
/// * `conn` - The connection, which can be the one of a transaction
/// * `session_user_id` - The ID of the user
/// * `session_kind` - Only the sessions of this kind are ended, or all sessions, if None
///
/// # Returns
///
/// The number of ended sessions, or the error of the database.
pub fn revoke_sessions_of_user(
    conn: &mut DbConnection,
    session_user_id: &str,
    session_kind: Option<SessionKind>,
) -> QueryResult<usize> {
    use self::sessions::dsl::*;
    let active = sessions
        .filter(user_id.eq(session_user_id).and(revoked_at.is_null()))
        .into_boxed();
    let active = match session_kind {
        Some(session_kind) => active.filter(kind.eq(session_kind.as_str())),
        None => active,
    };
    let session_ids: Vec<String> = active.select(id).load(conn)?;
    diesel::update(sessions.filter(id.eq_any(session_ids)))
        .set(revoked_at.eq(Utc::now().timestamp()))
        .execute(conn)
}

/// Ends all active user-sessions of a user, which are the logins of the user. The sessions of
/// the jobs, which act for the user, are not ended.
///
/// # Arguments
///
/// * `session_user_id` - The ID of the user
///
/// # Returns
///
/// The number of ended sessions, or DbError::InternalError if there was an internal error.
pub fn revoke_user_sessions_of_user(session_user_id: &str) -> Result<usize, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    revoke_sessions_of_user(&mut conn, session_user_id, Some(SessionKind::User)).map_err(map_error)
}

/// Ends all active sessions, whose current project is the given one.
///
/// # Arguments
///
/// * `conn` - The connection, which can be the one of a transaction
/// * `session_project_id` - The ID of the project
///
/// # Returns
///
/// The number of ended sessions, or the error of the database.
pub fn revoke_sessions_of_project(
    conn: &mut DbConnection,
    session_project_id: &str,
) -> QueryResult<usize> {
    use self::sessions::dsl::*;
    diesel::update(sessions.filter(project_id.eq(session_project_id).and(revoked_at.is_null())))
        .set(revoked_at.eq(Utc::now().timestamp()))
        .execute(conn)
}

/// Lists the IDs of all ended sessions, whose maximal lifetime has not passed yet. The access
/// tokens of older sessions are expired anyway.
///
/// # Returns
///
/// The sorted IDs of the sessions, or DbError::InternalError if there was an internal error.
pub fn list_revoked_sessions() -> Result<Vec<String>, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::sessions::dsl::*;
    sessions
        .filter(
            revoked_at
                .is_not_null()
                .and(expires_at.gt(Utc::now().timestamp())),
        )
        .select(id)
        .order(id.asc())
        .load::<String>(&mut *conn)
        .map_err(map_error)
}

/// Deletes all sessions, whose maximal lifetime has passed. Their access-tokens are expired, so
/// they are not needed anymore, also when they were revoked.
///
/// # Returns
///
/// Ok(()) if the sessions were deleted, or DbError::InternalError if there was an internal error.
pub fn delete_expired_sessions() -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::sessions::dsl::*;
    diesel::delete(sessions.filter(expires_at.lt(Utc::now().timestamp())))
        .execute(&mut *conn)
        .map(|_| ())
        .map_err(map_error)
}

/// Deletes all sessions of a user, to clean up after the tests.
///
/// # Arguments
///
/// * `session_user_id` - The ID of the user
#[cfg(test)]
pub fn hard_delete_sessions_of_user(session_user_id: &str) {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::sessions::dsl::*;
    let _ = diesel::delete(sessions.filter(user_id.eq(session_user_id))).execute(&mut *conn);
}

/// Sets the end of a session, to test its maximal lifetime.
///
/// # Arguments
///
/// * `session_id` - The ID of the session
/// * `timestamp` - The new end of the session
#[cfg(test)]
pub fn set_expires_at(session_id: &str, timestamp: i64) {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::sessions::dsl::*;
    diesel::update(sessions.filter(id.eq(session_id)))
        .set(expires_at.eq(timestamp))
        .execute(&mut *conn)
        .expect("failed to set the end of the session");
}
