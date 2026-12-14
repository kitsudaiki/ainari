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

use diesel::prelude::*;
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::database::db_handle;

use ainari_common::database::DbConnection;
use ainari_common::enums;

// Define the schema for the auth-tombstones table in the database
table! {
    auth_tombstones (kind, id) {
        kind -> Varchar,
        id -> Varchar,
        deleted_at -> BigInt,
    }
}

/// Type of the deleted object of a tombstone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TombstoneKind {
    User,
    Project,
}

impl TombstoneKind {
    fn as_str(&self) -> &'static str {
        match self {
            TombstoneKind::User => "user",
            TombstoneKind::Project => "project",
        }
    }
}

/// Represents the tombstone of a deleted user or project in the database.
#[derive(Insertable, Queryable, Selectable, Debug, PartialEq, Clone)]
#[diesel(table_name = auth_tombstones)]
pub struct TombstoneEntry {
    pub kind: String,
    pub id: String,
    /// Time of the deletion as unix-timestamp in seconds, like the `iat`-claim of the tokens
    pub deleted_at: i64,
}

/// Returns the current time as unix-timestamp in seconds.
///
/// # Returns
///
/// The seconds since the UNIX epoch.
pub fn now_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Writes the tombstone of a deleted user or project.
///
/// An older tombstone of the same object, which was created and deleted again, is replaced. It is
/// called within the transaction of the deletion, so the deletion and the tombstone are written
/// together.
///
/// # Arguments
///
/// * `conn` - The connection of the transaction of the deletion
/// * `tombstone_kind` - The type of the deleted object
/// * `object_id` - The ID of the deleted object
///
/// # Returns
///
/// Ok(()) if the tombstone was written, or the error of the database.
pub fn add_tombstone(
    conn: &mut DbConnection,
    tombstone_kind: TombstoneKind,
    object_id: &str,
) -> QueryResult<()> {
    use self::auth_tombstones::dsl::*;

    diesel::delete(auth_tombstones.filter(kind.eq(tombstone_kind.as_str()).and(id.eq(object_id))))
        .execute(conn)?;
    diesel::insert_into(auth_tombstones)
        .values(TombstoneEntry {
            kind: tombstone_kind.as_str().to_string(),
            id: object_id.to_string(),
            deleted_at: now_timestamp(),
        })
        .execute(conn)?;
    Ok(())
}

/// Checks, if a token was created before a user or project was deleted.
///
/// A user or project with the same ID can be created again after the deletion, so only the
/// tokens, which were created before the deletion, are rejected.
///
/// # Arguments
///
/// * `tombstone_kind` - The type of the object
/// * `object_id` - The ID of the user or project of the token
/// * `issued_at` - The `iat`-claim of the token
///
/// # Returns
///
/// * `Ok(true)` - The object was deleted after the token was created
/// * `Ok(false)` - The object was not deleted since the token was created
/// * `Err(DbError::InternalError)` - The database could not be read
pub fn is_deleted_since(
    tombstone_kind: TombstoneKind,
    object_id: &str,
    issued_at: u64,
) -> Result<bool, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::auth_tombstones::dsl::*;
    match auth_tombstones
        .filter(kind.eq(tombstone_kind.as_str()).and(id.eq(object_id)))
        .select(deleted_at)
        .first::<i64>(&mut *conn)
        .optional()
    {
        // a token, which was created within the same second as the deletion, is rejected too
        Ok(Some(deleted)) => Ok(issued_at as i64 <= deleted),
        Ok(None) => Ok(false),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Lists all tombstones of a kind.
///
/// # Arguments
///
/// * `tombstone_kind` - The type of the deleted objects
///
/// # Returns
///
/// The times of the deletions by the IDs of the deleted objects, or DbError::InternalError if
/// there was an internal error.
pub fn list_tombstones(
    tombstone_kind: TombstoneKind,
) -> Result<BTreeMap<String, i64>, enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::auth_tombstones::dsl::*;
    match auth_tombstones
        .filter(kind.eq(tombstone_kind.as_str()))
        .select((id, deleted_at))
        .load::<(String, i64)>(&mut *conn)
    {
        Ok(tombstones) => Ok(tombstones.into_iter().collect()),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Deletes the tombstones, which are older than the given age. They are not needed anymore,
/// when all tokens, which were created before the deletion, are expired.
///
/// # Arguments
///
/// * `max_age` - Age in seconds, after which a tombstone is deleted
///
/// # Returns
///
/// Ok(()) if the old tombstones were deleted, or DbError::InternalError if there was an
/// internal error.
pub fn prune_tombstones(max_age: u64) -> Result<(), enums::DbError> {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::auth_tombstones::dsl::*;
    let oldest = now_timestamp() - max_age as i64;
    match diesel::delete(auth_tombstones.filter(deleted_at.lt(oldest))).execute(&mut *conn) {
        Ok(_) => Ok(()),
        Err(e) => {
            log::error!("Database-error: {e:?}");
            Err(enums::DbError::InternalError)
        }
    }
}

/// Deletes all tombstones of an object, to clean up after the tests.
///
/// # Arguments
///
/// * `object_id` - The ID of the user or project
#[cfg(test)]
pub fn hard_delete_tombstone(object_id: &str) {
    let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
    use self::auth_tombstones::dsl::*;
    let _ = diesel::delete(auth_tombstones.filter(id.eq(object_id))).execute(&mut *conn);
}

#[cfg(test)]
mod tests {
    use super::*;

    use serial_test::serial;

    fn set_deleted_at(object_id: &str, timestamp: i64) {
        let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
        use self::auth_tombstones::dsl::*;
        diesel::update(auth_tombstones.filter(id.eq(object_id)))
            .set(deleted_at.eq(timestamp))
            .execute(&mut *conn)
            .unwrap();
    }

    fn is_deleted(tombstone_kind: TombstoneKind, object_id: &str, issued_at: u64) -> bool {
        is_deleted_since(tombstone_kind, object_id, issued_at)
            .ok()
            .expect("failed to read tombstone")
    }

    fn add(tombstone_kind: TombstoneKind, object_id: &str) {
        let mut conn = db_handle::DB_CONN.lock().expect("mutex poisoned");
        add_tombstone(&mut conn, tombstone_kind, object_id).unwrap();
    }

    #[test]
    #[serial]
    fn test_tombstones() {
        let object_id = "test-tombstone-object";
        hard_delete_tombstone(object_id);
        let before = now_timestamp() as u64 - 10;

        assert!(!is_deleted(TombstoneKind::User, object_id, before));

        add(TombstoneKind::User, object_id);
        let deleted = now_timestamp() as u64;

        // only tokens, which were created before the deletion, are affected
        assert!(is_deleted(TombstoneKind::User, object_id, before));
        assert!(!is_deleted(TombstoneKind::User, object_id, deleted + 1));
        // the kind is part of the key
        assert!(!is_deleted(TombstoneKind::Project, object_id, before));

        // a second deletion replaces the tombstone
        set_deleted_at(object_id, before as i64 - 100);
        add(TombstoneKind::User, object_id);
        assert!(is_deleted(TombstoneKind::User, object_id, before));

        // only old tombstones are pruned
        assert!(prune_tombstones(60).is_ok());
        assert!(is_deleted(TombstoneKind::User, object_id, before));
        set_deleted_at(object_id, now_timestamp() - 120);
        assert!(prune_tombstones(60).is_ok());
        assert!(!is_deleted(TombstoneKind::User, object_id, 0));

        hard_delete_tombstone(object_id);
    }
}
