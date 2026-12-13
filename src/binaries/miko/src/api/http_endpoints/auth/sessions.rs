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

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use rand::RngExt;
use subtle::ConstantTimeEq;

use crate::config;
use crate::core::token_handling;
use crate::database::session_table::{self, SessionEntry, SessionKind};
use crate::database::user_table::{self, UserEntry};

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::UserTokenResp;
use ainari_api_structs::user_context::UserContext;
use ainari_common::enums::{DbError, ProjectRole};
use ainari_common::functions::sha256_hash;
use ainari_common::secret::Secret;

/// Number of random bytes of the secret of a refresh-token
const REFRESH_SECRET_BYTES: usize = 32;

/// Creates a new refresh-token for a session.
///
/// The token has the form `<session id>.<secret>`, where the secret consists of random bytes
/// in base64url-encoding. Only the hash of the secret is stored in the database.
///
/// # Arguments
///
/// * `session_id` - The ID of the session
///
/// # Returns
///
/// The refresh-token together with the sha256-hash of its secret.
fn new_refresh_token(session_id: &str) -> (Secret, String) {
    let mut secret_bytes = [0u8; REFRESH_SECRET_BYTES];
    rand::rng().fill(&mut secret_bytes);
    let secret = Secret::from(URL_SAFE_NO_PAD.encode(secret_bytes));
    let hash = sha256_hash(secret.reveal());
    (
        Secret::from(format!("{session_id}.{}", secret.reveal())),
        hash,
    )
}

/// Splits a refresh-token into the ID of its session and its secret.
///
/// # Arguments
///
/// * `refresh_token` - The refresh-token
///
/// # Returns
///
/// The ID of the session and the secret, or None, if the token has the wrong format.
fn split_refresh_token(refresh_token: &str) -> Option<(&str, &str)> {
    let (session_id, secret) = refresh_token.split_once('.')?;
    if session_id.is_empty() || secret.is_empty() {
        return None;
    }
    Some((session_id, secret))
}

/// Compares two hashes in constant time.
///
/// # Arguments
///
/// * `first` - The first hash
/// * `second` - The second hash
///
/// # Returns
///
/// True, if both hashes are equal.
fn hashes_equal(first: &str, second: &str) -> bool {
    first.as_bytes().ct_eq(second.as_bytes()).into()
}

/// Returns the response for an internal error, which is reported before.
///
/// # Arguments
///
/// * `message` - Description of the failed action for the report
///
/// # Returns
///
/// The error-response with a generic message.
fn internal_error(message: &str) -> ErrorResponse {
    ainari_api::report_internal_error!(None, "{message}");
    ErrorResponse::InternalError("Internal Error".to_string())
}

/// Creates a new access-token for a session and builds the response.
///
/// # Arguments
///
/// * `user` - The user from the database, which has to be read before the role
/// * `project_id` - The project of the new access-token
/// * `project_role` - The role of the user within the project
/// * `session` - The session, to which the token belongs
/// * `refresh_token` - The new refresh-token of the session, which is returned to the client, or
///   None for the renewals over `PUT`, which don't change the refresh-token
///
/// # Returns
///
/// The response with the new tokens, or an internal error, if the token could not be created.
pub(crate) fn token_response(
    user: &UserEntry,
    project_id: &str,
    project_role: ProjectRole,
    session: &SessionEntry,
    refresh_token: Option<Secret>,
) -> Result<UserTokenResp, ErrorResponse> {
    let (access_token, expires) =
        token_handling::create_token(user, project_id, project_role.as_str(), session).map_err(
            |_| {
                internal_error(&format!(
                    "Failed to create token for user '{}' in project '{project_id}'",
                    user.id
                ))
            },
        )?;

    let session_expires = u64::try_from(session.expires_at - Utc::now().timestamp()).unwrap_or(0);
    Ok(UserTokenResp {
        access_token,
        token_type: "bearer".to_string(),
        expires,
        session_expires: refresh_token.as_ref().map(|_| session_expires),
        refresh_token: refresh_token.map(|token| token.reveal().to_string()),
    })
}

/// Starts a new session.
///
/// # Arguments
///
/// * `user` - The user from the database, which has to be read before the role
/// * `project_id` - The project of the first access-token
/// * `project_role` - The role of the user within the project
/// * `kind` - The kind of the session
/// * `description` - Description of the session, empty for user-sessions
///
/// # Returns
///
/// The response with the first access-token and the refresh-token of the new session.
fn start_session(
    user: &UserEntry,
    project_id: &str,
    project_role: ProjectRole,
    kind: SessionKind,
    description: &str,
) -> Result<UserTokenResp, ErrorResponse> {
    let lifetime = match kind {
        SessionKind::User => config::CONFIG.auth.max_session_lifetime,
        SessionKind::Job => config::CONFIG.auth.max_job_session_lifetime,
    };
    let session_id = uuid::Uuid::new_v4().to_string();
    let (refresh_token, refresh_hash) = new_refresh_token(&session_id);
    let now = Utc::now().timestamp();
    let session = SessionEntry {
        id: session_id,
        kind: kind.as_str().to_string(),
        user_id: user.id.clone(),
        project_id: project_id.to_string(),
        refresh_hash,
        previous_refresh_hash: None,
        description: description.to_string(),
        created_at: now,
        expires_at: now + lifetime as i64,
        revoked_at: None,
    };
    session_table::add_session(session.clone())
        .map_err(|_| internal_error(&format!("Failed to create session for user '{}'", user.id)))?;

    token_response(
        user,
        project_id,
        project_role,
        &session,
        Some(refresh_token),
    )
}

/// Starts a new user-session after a successful login.
///
/// # Arguments
///
/// * `user` - The user from the database, which has to be read before the role
/// * `project_id` - The project of the first access-token
/// * `project_role` - The role of the user within the project
///
/// # Returns
///
/// The response with the first access-token and the refresh-token of the new session.
pub(crate) fn start_user_session(
    user: &UserEntry,
    project_id: &str,
    project_role: ProjectRole,
) -> Result<UserTokenResp, ErrorResponse> {
    start_session(user, project_id, project_role, SessionKind::User, "")
}

/// Starts a new job-session for the user of the token of a request.
///
/// The job-session is independent of the session of the token: it is not ended by a logout or a
/// logout everywhere of the user, and it has its own maximal lifetime. The token can belong to
/// a user-session or to another job-session. The project follows the same rules as for a refresh.
///
/// The token is checked against the database again, also if the middleware has already done it,
/// so an outdated token or a token of an ended session can never start a job-session.
///
/// # Arguments
///
/// * `context` - The context of the request with the token of the user
/// * `requested_project_id` - Project of the job, or None for the project of the token
/// * `description` - Description of the job
///
/// # Returns
///
/// The response with the first access-token and the refresh-token of the new job-session, or
/// `Unauthorized`, if the token is invalid or the user has no access to the project.
pub(crate) fn start_job_session(
    context: &UserContext,
    requested_project_id: Option<String>,
    description: &str,
) -> Result<UserTokenResp, ErrorResponse> {
    let claims =
        token_handling::validate_token(&context.token).map_err(ErrorResponse::Unauthorized)?;
    token_handling::check_token_against_database(&claims, false)
        .map_err(ErrorResponse::Unauthorized)?;

    // the user is read before the role, so the token never gets the current token version
    // together with an older role
    let user = user_table::get_auth_user(&claims.user_id)
        .map_err(|_| ErrorResponse::Unauthorized("User doesn't exist anymore".to_string()))?;
    let project_id = requested_project_id.unwrap_or(claims.project_id);
    let project_role = role_for_refresh(&user, &project_id)?;

    let response = start_session(
        &user,
        &project_id,
        project_role,
        SessionKind::Job,
        description,
    )?;
    log::info!(
        "Started job-session for user '{}' in project '{project_id}': {description}",
        user.id
    );
    Ok(response)
}

/// Checks a refresh-token against its session.
///
/// A refresh-token, which was already replaced by the last refresh, is a sign, that another
/// client has a copy of it, so the whole session is ended. Other wrong refresh-tokens are only
/// rejected: the ID of the session is part of every access-token, so otherwise everyone, who sees
/// an access-token, could end its session with a made-up refresh-token.
///
/// # Arguments
///
/// * `refresh_token` - The refresh-token
///
/// # Returns
///
/// The session together with the hash of the secret of the refresh-token, or `Unauthorized`, if
/// the refresh-token is invalid or was reused.
fn check_refresh_token(refresh_token: &Secret) -> Result<(SessionEntry, String), ErrorResponse> {
    let invalid = || ErrorResponse::Unauthorized("Invalid refresh-token".to_string());

    let (session_id, secret) = split_refresh_token(refresh_token.reveal()).ok_or_else(invalid)?;
    let session = session_table::get_session(session_id).map_err(|e| match e {
        DbError::InternalError => internal_error(&format!("Failed to get session '{session_id}'")),
        _ => invalid(),
    })?;
    let hash = sha256_hash(secret);

    if hashes_equal(&hash, &session.refresh_hash) {
        return Ok((session, hash));
    }
    let reused = session
        .previous_refresh_hash
        .as_ref()
        .is_some_and(|previous| hashes_equal(&hash, previous));
    if reused {
        revoke_reused_session(&session)?;
        return Err(ErrorResponse::Unauthorized(
            "Refresh-token was already used, the session was ended".to_string(),
        ));
    }
    Err(invalid())
}

/// Ends a session, whose refresh-token was used twice.
///
/// # Arguments
///
/// * `session` - The session
///
/// # Returns
///
/// Ok(()) if the session was ended, or an internal error.
fn revoke_reused_session(session: &SessionEntry) -> Result<(), ErrorResponse> {
    log::warn!(
        "Refresh-token of session '{}' of user '{}' was used twice, so the session is ended",
        session.id,
        session.user_id
    );
    session_table::revoke_session(&session.id)
        .map_err(|_| internal_error(&format!("Failed to end session '{}'", session.id)))
}

/// Gets the role of a user for the access-token of a refresh.
///
/// Users can switch to all projects, to which they are assigned, and global admins also to all
/// other projects.
///
/// # Arguments
///
/// * `user` - The user from the database
/// * `project_id` - The project of the new access-token
///
/// # Returns
///
/// The role of the user within the project, or an error, if the user has no access to it.
fn role_for_refresh(user: &UserEntry, project_id: &String) -> Result<ProjectRole, ErrorResponse> {
    if user.is_admin == true.to_string() {
        super::get_admin_role_for_token(user, project_id)
    } else {
        super::get_project_role_for_token(&user.id, project_id)
    }
}

/// Creates a new access-token and a new refresh-token for a session.
///
/// The user, its admin-flag, the project and the role are read again from the database, so
/// changes are applied with the refresh. The used refresh-token is replaced by the new one.
///
/// # Arguments
///
/// * `refresh_token` - The current refresh-token of the session
/// * `requested_project_id` - Project of the new access-token, or None to stay in the current
///   project of the session
///
/// # Returns
///
/// The response with the new tokens, or `Unauthorized`, if the session is ended or expired, the
/// refresh-token is invalid or the user has no access to the project.
pub(crate) fn refresh_session(
    refresh_token: &Secret,
    requested_project_id: Option<String>,
) -> Result<UserTokenResp, ErrorResponse> {
    let (session, old_hash) = check_refresh_token(refresh_token)?;
    if session.revoked_at.is_some() {
        return Err(ErrorResponse::Unauthorized(
            "Session was ended, a new login is required".to_string(),
        ));
    }
    if session.expires_at <= Utc::now().timestamp() {
        return Err(ErrorResponse::Unauthorized(
            "Session has reached its maximal lifetime, a new login is required".to_string(),
        ));
    }

    // the user is read before the role, so the token never gets the current token version
    // together with an older role
    let user = user_table::get_auth_user(&session.user_id)
        .map_err(|_| ErrorResponse::Unauthorized("User doesn't exist anymore".to_string()))?;
    let project_id = requested_project_id.unwrap_or_else(|| session.project_id.clone());
    let project_role = role_for_refresh(&user, &project_id)?;

    let (new_refresh_token, new_hash) = new_refresh_token(&session.id);
    let rotated =
        session_table::rotate_refresh_hash(&session.id, &old_hash, &new_hash, &project_id)
            .map_err(|_| {
                internal_error(&format!(
                    "Failed to replace refresh-token of session '{}'",
                    session.id
                ))
            })?;
    if !rotated {
        // another refresh with the same refresh-token was faster
        revoke_reused_session(&session)?;
        return Err(ErrorResponse::Unauthorized(
            "Refresh-token was already used, the session was ended".to_string(),
        ));
    }

    let session = SessionEntry {
        project_id: project_id.clone(),
        refresh_hash: new_hash,
        ..session
    };
    token_response(
        &user,
        &project_id,
        project_role,
        &session,
        Some(new_refresh_token),
    )
}

/// Ends the session of a refresh-token, like at a logout or at the end of a job.
///
/// # Arguments
///
/// * `refresh_token` - The current refresh-token of the session
///
/// # Returns
///
/// Ok(()) if the session is ended, also if it was already ended before, or `Unauthorized`, if the
/// refresh-token is invalid.
pub(crate) fn end_session(refresh_token: &Secret) -> Result<(), ErrorResponse> {
    let (session, _) = check_refresh_token(refresh_token)?;
    session_table::revoke_session(&session.id)
        .map_err(|_| internal_error(&format!("Failed to end session '{}'", session.id)))
}

/// Gets the session of the access-token of a request.
///
/// # Arguments
///
/// * `context` - The context of the request, which contains the access-token
///
/// # Returns
///
/// The session, or `Unauthorized`, if it doesn't exist anymore.
pub(crate) fn session_of_context(context: &UserContext) -> Result<SessionEntry, ErrorResponse> {
    let claims =
        token_handling::validate_token(&context.token).map_err(ErrorResponse::Unauthorized)?;
    session_table::get_session(&claims.sid).map_err(|e| match e {
        DbError::InternalError => {
            internal_error(&format!("Failed to get session '{}'", claims.sid))
        }
        _ => ErrorResponse::Unauthorized("Session of the token was ended".to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use serial_test::serial;

    use crate::database::project_table;
    use crate::database::quota_table;
    use crate::database::user_project_mapping_table;
    use ainari_api_structs::auth_structs::TokenClaims;

    struct TestData {
        suffix: String,
        users: Vec<String>,
        projects: Vec<String>,
    }

    impl TestData {
        fn new() -> Self {
            TestData {
                suffix: uuid::Uuid::new_v4().to_string(),
                users: Vec::new(),
                projects: Vec::new(),
            }
        }

        fn user(&mut self, name: &str, is_admin: bool) -> UserEntry {
            let user = UserEntry {
                id: format!("test-session-{name}-{}", self.suffix),
                name: name.to_string(),
                is_admin: is_admin.to_string(),
                token_version: 0,
                pw_hash: String::new(),
                salt: String::new(),
                created_at: Utc::now(),
                created_by: "admin".to_string(),
                updated_at: Utc::now(),
                updated_by: "admin".to_string(),
            };
            user_table::add_user(user.clone()).unwrap();
            self.users.push(user.id.clone());
            user
        }

        fn project(&mut self, name: &str) -> String {
            let project_id = format!("test-session-{name}-{}", self.suffix);
            project_table::add_new_project(&project_id, name, &admin_context()).unwrap();
            self.projects.push(project_id.clone());
            project_id
        }
    }

    impl Drop for TestData {
        fn drop(&mut self) {
            let context = admin_context();
            for user_id in &self.users {
                let _ = user_table::delete_user(user_id, &context);
                let _ = user_project_mapping_table::delete_mappings_of_user(user_id);
                session_table::hard_delete_sessions_of_user(user_id);
                crate::database::auth_tombstone_table::hard_delete_tombstone(user_id);
            }
            for project_id in &self.projects {
                let _ = project_table::delete_project(project_id, &context);
                quota_table::hard_delete_quota(project_id, &context);
                crate::database::auth_tombstone_table::hard_delete_tombstone(project_id);
            }
        }
    }

    fn admin_context() -> UserContext {
        UserContext {
            token: String::new(),
            user_id: "admin".to_string(),
            project_id: "admin-project".to_string(),
            is_admin: true.to_string(),
            project_role: ProjectRole::Admin.to_string(),
        }
    }

    fn assign(user: &UserEntry, project_id: &str, role: ProjectRole) {
        user_project_mapping_table::add_new_mapping(project_id, &user.id, role, &admin_context())
            .unwrap();
    }

    /// Starts a session like a login, which reads the user from the database before the role.
    fn log_in(user: &UserEntry, project_id: &str, role: ProjectRole) -> UserTokenResp {
        let user = user_table::get_auth_user(&user.id).ok().unwrap();
        start_user_session(&user, project_id, role).unwrap()
    }

    fn claims(resp: &UserTokenResp) -> TokenClaims {
        token_handling::validate_token(&resp.access_token).unwrap()
    }

    /// True, if miko accepts the access-token of the response.
    fn is_accepted(resp: &UserTokenResp) -> bool {
        token_handling::check_token_against_database(&claims(resp), false).is_ok()
    }

    fn refresh(
        resp: &UserTokenResp,
        project_id: Option<&str>,
    ) -> Result<UserTokenResp, ErrorResponse> {
        let refresh_token = Secret::from(resp.refresh_token.clone().unwrap());
        refresh_session(&refresh_token, project_id.map(str::to_string))
    }

    fn is_unauthorized(result: Result<UserTokenResp, ErrorResponse>) -> bool {
        matches!(result, Err(ErrorResponse::Unauthorized(_)))
    }

    #[test]
    #[serial]
    fn test_refresh_rotation_and_reuse() {
        let mut data = TestData::new();
        let user = data.user("user", false);
        let project_id = data.project("project");
        assign(&user, &project_id, ProjectRole::Member);

        let login = log_in(&user, &project_id, ProjectRole::Member);
        assert!(is_accepted(&login));
        let session_expires = login.session_expires.unwrap();
        assert!(session_expires <= config::CONFIG.auth.max_session_lifetime);
        assert!(session_expires + 5 >= config::CONFIG.auth.max_session_lifetime);
        assert_eq!(claims(&login).project_id, project_id);

        // a refresh returns a new pair within the same session
        let first = refresh(&login, None).unwrap();
        assert_ne!(first.refresh_token, login.refresh_token);
        assert_eq!(claims(&first).sid, claims(&login).sid);
        assert_eq!(claims(&first).project_id, project_id);
        assert_eq!(claims(&first).project_role, "member");
        let second = refresh(&first, None).unwrap();
        assert!(is_accepted(&second));

        // a made-up refresh-token with the ID of the session is only rejected
        let made_up = Secret::from(format!("{}.made-up", claims(&second).sid));
        assert!(is_unauthorized(refresh_session(&made_up, None)));
        assert!(end_session(&made_up).is_err());
        assert!(is_accepted(&second));

        // reusing the refresh-token before the last one ends the whole session
        assert!(is_unauthorized(refresh(&first, None)));
        assert!(!is_accepted(&second));
        assert!(is_unauthorized(refresh(&second, None)));

        // older refresh-tokens are only rejected
        assert!(is_unauthorized(refresh(&login, None)));
    }

    #[test]
    #[serial]
    fn test_refresh_applies_changes() {
        let mut data = TestData::new();
        let user = data.user("user", false);
        let project_id = data.project("project");
        assign(&user, &project_id, ProjectRole::Member);

        let login = log_in(&user, &project_id, ProjectRole::Member);
        assert!(
            user_project_mapping_table::set_mapping_role(
                &project_id,
                &user.id,
                ProjectRole::Observer,
                &admin_context()
            )
            .is_ok()
        );

        // the old token is outdated, the refresh gets the new role
        assert!(!is_accepted(&login));
        let refreshed = refresh(&login, None).unwrap();
        assert!(is_accepted(&refreshed));
        assert_eq!(claims(&refreshed).project_role, "observer");

        // without access to the project, the refresh is rejected
        assert!(
            user_project_mapping_table::delete_mapping(&project_id, &user.id, &admin_context())
                .is_ok()
        );
        assert!(is_unauthorized(refresh(&refreshed, None)));
    }

    #[test]
    #[serial]
    fn test_refresh_project_switch() {
        let mut data = TestData::new();
        let user = data.user("user", false);
        let admin = data.user("admin", true);
        let first_project = data.project("first");
        let second_project = data.project("second");
        let foreign_project = data.project("foreign");
        assign(&user, &first_project, ProjectRole::Member);
        assign(&user, &second_project, ProjectRole::Observer);
        assign(&admin, &first_project, ProjectRole::Member);

        // switch to an assigned project, the session stays there afterwards
        let login = log_in(&user, &first_project, ProjectRole::Member);
        let switched = refresh(&login, Some(&second_project)).unwrap();
        assert_eq!(claims(&switched).project_id, second_project);
        assert_eq!(claims(&switched).project_role, "observer");
        let stayed = refresh(&switched, None).unwrap();
        assert_eq!(claims(&stayed).project_id, second_project);

        // not to a foreign project, but the session can still be used
        assert!(is_unauthorized(refresh(&stayed, Some(&foreign_project))));
        assert!(refresh(&stayed, None).is_ok());

        // a global admin can switch to a foreign project
        let login = log_in(&admin, &first_project, ProjectRole::Member);
        let switched = refresh(&login, Some(&foreign_project)).unwrap();
        assert_eq!(claims(&switched).project_id, foreign_project);
        assert_eq!(claims(&switched).project_role, "admin");
        assert!(is_accepted(&switched));
    }

    #[test]
    #[serial]
    fn test_session_lifetime() {
        let mut data = TestData::new();
        let user = data.user("user", false);
        let project_id = data.project("project");
        assign(&user, &project_id, ProjectRole::Member);

        let login = log_in(&user, &project_id, ProjectRole::Member);
        let session_id = claims(&login).sid;

        // the access-tokens don't live longer than their session
        session_table::set_expires_at(&session_id, Utc::now().timestamp() + 10);
        let refreshed = refresh(&login, None).unwrap();
        assert!(refreshed.expires <= 10);
        assert!(claims(&refreshed).exp <= Utc::now().timestamp() as u64 + 10);
        assert!(refreshed.session_expires.unwrap() <= 10);

        // after the end of the session, it can't be refreshed anymore
        session_table::set_expires_at(&session_id, Utc::now().timestamp() - 1);
        assert!(is_unauthorized(refresh(&refreshed, None)));
    }

    #[test]
    #[serial]
    fn test_end_sessions() {
        let mut data = TestData::new();
        let user = data.user("user", false);
        let project_id = data.project("project");
        assign(&user, &project_id, ProjectRole::Member);

        // logout of a single session
        let first = log_in(&user, &project_id, ProjectRole::Member);
        let second = log_in(&user, &project_id, ProjectRole::Member);
        assert!(end_session(&Secret::from("invalid")).is_err());
        let refresh_token = Secret::from(first.refresh_token.clone().unwrap());
        assert!(end_session(&refresh_token).is_ok());
        assert!(!is_accepted(&first));
        assert!(is_unauthorized(refresh(&first, None)));
        assert!(is_accepted(&second));
        // ending it again is fine
        assert!(end_session(&refresh_token).is_ok());

        // logout everywhere
        let third = log_in(&user, &project_id, ProjectRole::Member);
        assert_eq!(
            session_table::revoke_user_sessions_of_user(&user.id).ok(),
            Some(2)
        );
        assert!(!is_accepted(&second));
        assert!(!is_accepted(&third));
        assert!(is_unauthorized(refresh(&third, None)));

        // the deletion of the user ends its sessions
        let fourth = log_in(&user, &project_id, ProjectRole::Member);
        assert!(user_table::delete_user(&user.id, &admin_context()).is_ok());
        let session = session_table::get_session(&claims(&fourth).sid)
            .ok()
            .unwrap();
        assert!(session.revoked_at.is_some());

        // the deletion of a project ends the sessions within it
        let other = data.user("other", false);
        assign(&other, &project_id, ProjectRole::Member);
        let fifth = log_in(&other, &project_id, ProjectRole::Member);
        assert!(project_table::delete_project(&project_id, &admin_context()).is_ok());
        let session = session_table::get_session(&claims(&fifth).sid)
            .ok()
            .unwrap();
        assert!(session.revoked_at.is_some());
    }

    /// Context of a request with the access-token of the response, like the endpoints get it.
    fn context(resp: &UserTokenResp) -> UserContext {
        let claims = claims(resp);
        UserContext {
            token: resp.access_token.clone(),
            user_id: claims.user_id,
            project_id: claims.project_id,
            is_admin: claims.is_admin,
            project_role: claims.project_role,
        }
    }

    fn session_of(resp: &UserTokenResp) -> SessionEntry {
        session_table::get_session(&claims(resp).sid).ok().unwrap()
    }

    #[test]
    #[serial]
    fn test_job_sessions() {
        let mut data = TestData::new();
        let user = data.user("user", false);
        let project_id = data.project("project");
        let job_project_id = data.project("job");
        let foreign_project_id = data.project("foreign");
        assign(&user, &project_id, ProjectRole::Member);
        assign(&user, &job_project_id, ProjectRole::Observer);

        // a job-session is a new session of the user of the token
        let login = log_in(&user, &project_id, ProjectRole::Member);
        let job = start_job_session(&context(&login), None, "isekai backup 1").unwrap();
        assert!(is_accepted(&job));
        assert_ne!(claims(&job).sid, claims(&login).sid);
        assert_eq!(claims(&job).project_id, project_id);
        let session = session_of(&job);
        assert_eq!(session.kind, "job");
        assert_eq!(session.description, "isekai backup 1");
        assert!(job.session_expires.unwrap() <= config::CONFIG.auth.max_job_session_lifetime);

        // the project of the job follows the rules of the refresh
        let other_job =
            start_job_session(&context(&login), Some(job_project_id.clone()), "job").unwrap();
        assert_eq!(claims(&other_job).project_id, job_project_id);
        assert_eq!(claims(&other_job).project_role, "observer");
        assert!(is_unauthorized(start_job_session(
            &context(&login),
            Some(foreign_project_id.clone()),
            "job"
        )));

        // a job-session can be started with the token of another job-session, and is refreshed
        // like a user-session
        let sub_job = start_job_session(&context(&job), None, "sakura task").unwrap();
        assert_ne!(claims(&sub_job).sid, claims(&job).sid);
        let job = refresh(&job, None).unwrap();
        assert!(is_accepted(&job));

        // neither a logout nor a logout everywhere ends the job-sessions
        let refresh_token = Secret::from(login.refresh_token.clone().unwrap());
        assert!(end_session(&refresh_token).is_ok());
        let second_login = log_in(&user, &project_id, ProjectRole::Member);
        assert_eq!(
            session_table::revoke_user_sessions_of_user(&user.id).ok(),
            Some(1)
        );
        assert!(!is_accepted(&second_login));
        assert!(is_accepted(&job));
        assert!(is_accepted(&sub_job));
        let job = refresh(&job, None).unwrap();

        // a job-session can't be started with the token of an ended session
        assert!(is_unauthorized(start_job_session(
            &context(&login),
            None,
            "job"
        )));

        // ending a job-session doesn't end the job-sessions, which were started with its token
        let refresh_token = Secret::from(job.refresh_token.clone().unwrap());
        assert!(end_session(&refresh_token).is_ok());
        assert!(!is_accepted(&job));
        assert!(is_accepted(&sub_job));

        // a job-session can't be started with an outdated token
        let login = log_in(&user, &project_id, ProjectRole::Member);
        assert!(
            user_project_mapping_table::set_mapping_role(
                &project_id,
                &user.id,
                ProjectRole::Observer,
                &admin_context()
            )
            .is_ok()
        );
        assert!(is_unauthorized(start_job_session(
            &context(&login),
            None,
            "job"
        )));

        // the deletion of the project ends the job-sessions within it
        assert!(session_of(&other_job).revoked_at.is_none());
        assert!(project_table::delete_project(&job_project_id, &admin_context()).is_ok());
        assert!(session_of(&other_job).revoked_at.is_some());

        // the deletion of the user ends all of its job-sessions
        assert!(session_of(&sub_job).revoked_at.is_none());
        assert!(user_table::delete_user(&user.id, &admin_context()).is_ok());
        assert!(session_of(&sub_job).revoked_at.is_some());
    }
}
