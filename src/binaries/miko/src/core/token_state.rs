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

use crate::config;
use crate::database::auth_tombstone_table::{self, TombstoneKind};
use crate::database::project_table;
use crate::database::session_table;
use crate::database::user_table;

use ainari_api_structs::auth_structs::TokenStateResp;
use ainari_common::enums::DbError;
use ainari_common::functions::sha256_hash;

/// Returns the time in seconds, after which all components know a change of the revocation-state,
/// like a new lock of a project. A component requests the state every `sync_interval`, so one
/// interval for the request of the component and one more as tolerance for slow requests.
///
/// # Returns
///
/// The time in seconds.
pub fn effective_after() -> u64 {
    2 * config::CONFIG.auth.revocation_sync_interval
}

/// Reads the current revocation-state from the database.
///
/// The revision is a hash over the whole state, so it changes exactly, when the state changes,
/// and is the same on all replicas of miko, which use the same database.
///
/// # Returns
///
/// The state, or DbError::InternalError if the database could not be read.
pub fn get_token_state() -> Result<TokenStateResp, DbError> {
    let mut state = TokenStateResp {
        revision: String::new(),
        sync_interval: config::CONFIG.auth.revocation_sync_interval,
        token_versions: user_table::list_token_versions()?,
        revoked_sessions: session_table::list_revoked_sessions()?,
        deleted_users: auth_tombstone_table::list_tombstones(TombstoneKind::User)?,
        deleted_projects: auth_tombstone_table::list_tombstones(TombstoneKind::Project)?,
        locked_projects: project_table::list_locked_projects()?,
    };
    state.revision = revision_of(&state)?;
    Ok(state)
}

/// Calculates the revision of a state, which is the sha256-hash of the state without the
/// revision. The maps and lists are sorted, so the same state always gives the same hash.
///
/// # Arguments
///
/// * `state` - The state
///
/// # Returns
///
/// The revision as hex-string, or DbError::InternalError if the state could not be serialized.
fn revision_of(state: &TokenStateResp) -> Result<String, DbError> {
    let without_revision = TokenStateResp {
        revision: String::new(),
        ..state.clone()
    };
    let serialized = serde_json::to_string(&without_revision).map_err(|e| {
        log::error!("Failed to serialize the token-state: {e}");
        DbError::InternalError
    })?;
    Ok(sha256_hash(&serialized))
}

#[cfg(test)]
mod tests {
    use super::*;

    use chrono::Utc;
    use serial_test::serial;
    use uuid::Uuid;

    use crate::database::quota_table;
    use crate::database::session_table::{SessionEntry, SessionKind};
    use crate::database::user_project_mapping_table;
    use crate::database::user_table::UserEntry;
    use ainari_api_structs::user_context::UserContext;
    use ainari_common::enums::ProjectRole;

    fn admin_context() -> UserContext {
        UserContext {
            token: String::new(),
            user_id: "admin".to_string(),
            project_id: "admin-project".to_string(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Admin.to_string(),
        }
    }

    fn state() -> TokenStateResp {
        get_token_state()
            .ok()
            .expect("failed to read the token-state")
    }

    fn add_session(user_id: &str, project_id: &str, kind: SessionKind) -> String {
        let now = Utc::now().timestamp();
        let session_id = Uuid::new_v4().to_string();
        assert!(
            session_table::add_session(SessionEntry {
                id: session_id.clone(),
                kind: kind.as_str().to_string(),
                user_id: user_id.to_string(),
                project_id: project_id.to_string(),
                refresh_hash: "hash".to_string(),
                previous_refresh_hash: None,
                description: String::new(),
                created_at: now,
                expires_at: now + 3600,
                revoked_at: None,
            })
            .is_ok()
        );
        session_id
    }

    /// Runs a change and checks, if it changed the revision.
    fn assert_changes(changes: bool, change: impl FnOnce()) -> TokenStateResp {
        let before = state();
        change();
        let after = state();
        assert_eq!(before.revision != after.revision, changes);
        after
    }

    #[test]
    #[serial]
    fn test_token_state_revision() {
        let suffix = Uuid::new_v4();
        let user_id = format!("test-state-user-{suffix}");
        let project_id = format!("test-state-project-{suffix}");
        let context = admin_context();
        let job_uuid = Uuid::new_v4();

        assert!(
            user_table::add_user(UserEntry {
                id: user_id.clone(),
                name: "state".to_string(),
                is_admin: false.to_string(),
                token_version: 0,
                pw_hash: String::new(),
                salt: String::new(),
                created_at: Utc::now(),
                created_by: "admin".to_string(),
                updated_at: Utc::now(),
                updated_by: "admin".to_string(),
            })
            .is_ok()
        );
        assert!(project_table::add_new_project(&project_id, "state", &context).is_ok());

        // the revision is stable and the same for the same state
        assert_changes(false, || {});
        assert_eq!(state(), state());
        assert_eq!(
            state().sync_interval,
            config::CONFIG.auth.revocation_sync_interval
        );

        // the token version is part of the state from the first change on
        let after = assert_changes(true, || {
            assert!(
                user_project_mapping_table::add_new_mapping(
                    &project_id,
                    &user_id,
                    ProjectRole::Member,
                    &context
                )
                .is_ok()
            );
        });
        assert_eq!(after.token_versions.get(&user_id), Some(&1));
        assert_changes(true, || {
            assert!(
                user_project_mapping_table::set_mapping_role(
                    &project_id,
                    &user_id,
                    ProjectRole::Observer,
                    &context
                )
                .is_ok()
            );
        });

        // new and refreshed sessions don't change the state, ended sessions do
        let mut session_id = String::new();
        assert_changes(false, || {
            session_id = add_session(&user_id, &project_id, SessionKind::User);
        });
        assert_changes(false, || {
            assert_eq!(
                session_table::rotate_refresh_hash(&session_id, "hash", "new-hash", &project_id)
                    .ok(),
                Some(true)
            );
        });
        let after = assert_changes(true, || {
            assert!(session_table::revoke_session(&session_id).is_ok());
        });
        assert!(after.revoked_sessions.contains(&session_id));

        let mut user_session = String::new();
        let mut job_session = String::new();
        assert_changes(false, || {
            user_session = add_session(&user_id, &project_id, SessionKind::User);
            job_session = add_session(&user_id, &project_id, SessionKind::Job);
        });
        let after = assert_changes(true, || {
            assert!(session_table::revoke_user_sessions_of_user(&user_id).is_ok());
        });
        assert!(after.revoked_sessions.contains(&user_session));
        assert!(!after.revoked_sessions.contains(&job_session));

        // locking and unlocking the project
        let after = assert_changes(true, || {
            assert!(
                project_table::lock_project(&project_id, &job_uuid, "backup", &context).is_ok()
            );
        });
        assert!(after.locked_projects.contains(&project_id));
        let after = assert_changes(true, || {
            assert!(project_table::unlock_project(&project_id, Some(&job_uuid), &context).is_ok());
        });
        assert!(!after.locked_projects.contains(&project_id));

        // removing the user from the project
        assert_changes(true, || {
            assert!(
                user_project_mapping_table::delete_mapping(&project_id, &user_id, &context).is_ok()
            );
        });

        // deleting the project and the user
        let after = assert_changes(true, || {
            assert!(project_table::delete_project(&project_id, &context).is_ok());
        });
        assert!(after.deleted_projects.contains_key(&project_id));
        assert!(after.revoked_sessions.contains(&job_session));
        let after = assert_changes(true, || {
            assert!(user_table::delete_user(&user_id, &context).is_ok());
        });
        assert!(after.deleted_users.contains_key(&user_id));
        assert!(!after.token_versions.contains_key(&user_id));

        quota_table::hard_delete_quota(&project_id, &context);
        session_table::hard_delete_sessions_of_user(&user_id);
        auth_tombstone_table::hard_delete_tombstone(&user_id);
        auth_tombstone_table::hard_delete_tombstone(&project_id);
    }
}
