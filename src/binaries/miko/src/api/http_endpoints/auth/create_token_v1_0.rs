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

use actix_web::web;
use actix_web::web::Json;
use apistos::api_operation;
use validator::Validate;

use crate::core::token_handling;
use crate::database::project_table;
use crate::database::user_table;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::*;
use ainari_common::secret::Secret;

#[api_operation(
    tag = "auth",
    summary = "Create Token",
    description = r###"Create a new access-token, either by a login or by the refresh of a session. The body is form-encoded, like for OAuth2.

- `grant_type=client_credentials` with `client_id` and `client_secret`: login of a user, which starts a new session. The token is scoped to the project given by the optional `project_id`, or to the default-project of the user, if not set. The user must be assigned to the project.
- `grant_type=refresh_token` with `refresh_token`: refresh of a session. The role is read again, so changes are applied. With `project_id` the session switches to this project, which must be assigned to the user, or can be any project for global admins. Without `project_id` the session stays in its current project.

Both return a new refresh-token, which replaces the one before. A refresh-token, which was already used, ends the whole session. A session can only be refreshed until its maximal lifetime, then a new login is required."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn create_token(body: String) -> Result<Json<UserTokenResp>, ErrorResponse> {
    let parsed = parse_oauth2_body(body.as_str())
        .map_err(|e| ErrorResponse::BadRequest(format!("Failed to parse body: {e}")))?;

    // validate incoming json
    parsed
        .validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    // get and check token-format
    if parsed.token_format != "jwt" {
        let token_format = parsed.token_format;
        let msg =
            format!("Token-format '{token_format}' is not supported. Supported formats: [ jwt ]");
        return Err(ErrorResponse::BadRequest(msg));
    }

    // the expired sessions and the old tombstones are deleted with each login, so their number
    // stays small without a separate background-task
    let response = match parsed.grant_type.as_str() {
        "client_credentials" => {
            token_handling::cleanup_expired_entries();
            login(parsed).await?
        }
        "refresh_token" => refresh(parsed)?,
        grant_type => {
            let msg = format!(
                "Grant-type '{grant_type}' is not supported. Supported types: [ \
                 client_credentials, refresh_token ]"
            );
            return Err(ErrorResponse::BadRequest(msg));
        }
    };

    Ok(Json(response))
}

/// Logs in a user with its passphrase and starts a new session.
///
/// # Arguments
///
/// * `parsed` - The parsed request with `client_id` and `client_secret`
///
/// # Returns
///
/// The response with the tokens of the new session, or `Unauthorized`, if the credentials are
/// wrong or the user has no access to the project.
async fn login(parsed: OAuth2Request) -> Result<UserTokenResp, ErrorResponse> {
    let (Some(client_id), Some(client_secret)) = (parsed.client_id, parsed.client_secret) else {
        return Err(ErrorResponse::BadRequest(
            "'client_id' and 'client_secret' are required for a login".to_string(),
        ));
    };

    // get user from database
    let user = user_table::get_auth_user(&client_id)
        .map_err(|_| ErrorResponse::Unauthorized("Invalid user-id or passphrase".to_string()))?;

    // check passphrase. Argon2 is expensive by design, so it runs on the blocking thread-pool
    // instead of blocking the worker-thread of the web-server.
    let passphrase = Secret::from(client_secret);
    let (user, passphrase, is_valid) = web::block(move || {
        let is_valid = user_table::verify_passphrase(&user, &passphrase);
        (user, passphrase, is_valid)
    })
    .await
    .map_err(|e| {
        ainari_api::report_internal_error!(None, "Failed to verify passphrase: {e}");
        ErrorResponse::InternalError("Internal Error".to_string())
    })?;
    if !is_valid {
        return Err(ErrorResponse::Unauthorized(
            "Invalid user-id or passphrase".to_string(),
        ));
    }

    // replace a legacy sha256-hash by an argon2-hash, now that the plain passphrase is known.
    // A failure is not critical, because the old hash still works and the upgrade is tried
    // again at the next login.
    if user_table::needs_passphrase_rehash(&user) {
        let user_id = user.id.clone();
        let result =
            web::block(move || user_table::upgrade_passphrase_hash(&user_id, &passphrase)).await;
        match result {
            Ok(Ok(())) => log::info!("Upgraded passphrase-hash of user '{}' to argon2", user.id),
            Ok(Err(_)) => log::warn!("Failed to upgrade passphrase-hash of user '{}'", user.id),
            Err(e) => log::warn!(
                "Failed to upgrade passphrase-hash of user '{}': {e}",
                user.id
            ),
        }
    }

    // use the requested project, or the default-project of the user, if none was requested
    let project_id = parsed
        .project_id
        .unwrap_or_else(|| project_table::default_project_id(&user.id));

    // get the role of the user within the project, which also checks the access to it
    let project_role = super::get_project_role_for_token(&user.id, &project_id)?;

    super::sessions::start_user_session(&user, &project_id, project_role)
}

/// Refreshes a session with its refresh-token.
///
/// # Arguments
///
/// * `parsed` - The parsed request with `refresh_token` and the optional `project_id`
///
/// # Returns
///
/// The response with the new tokens of the session.
fn refresh(parsed: OAuth2Request) -> Result<UserTokenResp, ErrorResponse> {
    let Some(refresh_token) = parsed.refresh_token else {
        return Err(ErrorResponse::BadRequest(
            "'refresh_token' is required for a refresh".to_string(),
        ));
    };
    super::sessions::refresh_session(&Secret::from(refresh_token), parsed.project_id)
}

/// Parses the form-encoded body of a token-request.
///
/// The token-endpoint follows the oauth2-conventions, so the credentials arrive as
/// `application/x-www-form-urlencoded` instead of json.
///
/// # Arguments
///
/// * `body` - The raw request-body
///
/// # Returns
///
/// * `Ok(OAuth2Request)` - The parsed request.
/// * `Err(...)` - The body is not valid form-encoding or misses a required field.
fn parse_oauth2_body(body: &str) -> Result<OAuth2Request, serde_urlencoded::de::Error> {
    serde_urlencoded::from_str(body)
}
