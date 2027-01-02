// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web;
use actix_web::web::Json;
use apistos::api_operation;
use validator::Validate;

use crate::config::{self, MfaRequired};
use crate::core::mfa_handling::{self, MfaCode, MfaLimits};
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
- `grant_type=mfa_otp` with `mfa_token` and `otp`: second step of a login with multi-factor authentication, which starts the session.
- `grant_type=mfa_recovery_code` with `mfa_token` and `recovery_code`: second step of a login with one of the recovery-codes instead of a one-time-password. Each recovery-code can only be used once.

If the user has enabled the multi-factor authentication, the login returns an `mfa_token` with the accepted `mfa_methods` instead of the tokens, which is used for the second step. If the config of miko requires the multi-factor authentication for a user without a method, the login returns `mfa_enrollment_required` and the method has to be enrolled with `POST /v1alpha/token/mfa/{kind}` first. Clients distinguish both responses by `mfa_token`.

The tokens contain a new refresh-token, which replaces the one before. A refresh-token, which was already used, ends the whole session. A session can only be refreshed until its maximal lifetime, then a new login is required. A refresh doesn't require a second factor."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn create_token(body: String) -> Result<Json<CreateTokenResp>, ErrorResponse> {
    Ok(Json(process_token_request(&body).await?))
}

/// Handles a request of the token-endpoint.
///
/// # Arguments
///
/// * `body` - The raw form-encoded request-body
///
/// # Returns
///
/// The tokens of a session or the challenge of the second step of a login.
async fn process_token_request(body: &str) -> Result<CreateTokenResp, ErrorResponse> {
    let parsed = parse_oauth2_body(body)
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

    // the expired sessions, challenges and the old tombstones are deleted with each login, so
    // their number stays small without a separate background-task
    let response = match parsed.grant_type.as_str() {
        "client_credentials" => {
            token_handling::cleanup_expired_entries();
            login(
                parsed,
                config::CONFIG.auth.mfa_required,
                config::CONFIG.auth.mfa_challenge_lifetime,
            )
            .await?
        }
        "refresh_token" => CreateTokenResp::Tokens(refresh(parsed)?),
        "mfa_otp" => CreateTokenResp::Tokens(complete_mfa_login(parsed, false)?),
        "mfa_recovery_code" => CreateTokenResp::Tokens(complete_mfa_login(parsed, true)?),
        grant_type => {
            let msg = format!(
                "Grant-type '{grant_type}' is not supported. Supported types: [ \
                 client_credentials, refresh_token, mfa_otp, mfa_recovery_code ]"
            );
            return Err(ErrorResponse::BadRequest(msg));
        }
    };

    Ok(response)
}

/// Logs in a user with its passphrase and starts a new session, or creates the challenge of the
/// second step, if the user needs a second factor.
///
/// # Arguments
///
/// * `parsed` - The parsed request with `client_id` and `client_secret`
/// * `mfa_policy` - The users, for which the multi-factor authentication is mandatory
/// * `mfa_challenge_lifetime` - Lifetime of the challenge of the second step in seconds
///
/// # Returns
///
/// The response with the tokens of the new session or the challenge, or `Unauthorized`, if the
/// credentials are wrong or the user has no access to the project.
async fn login(
    parsed: OAuth2Request,
    mfa_policy: MfaRequired,
    mfa_challenge_lifetime: u64,
) -> Result<CreateTokenResp, ErrorResponse> {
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
    let requested_project_id = parsed.project_id;
    let project_id = requested_project_id
        .clone()
        .unwrap_or_else(|| project_table::default_project_id(&user.id));

    // get the role of the user within the project, which also checks the access to it
    let project_role = super::get_project_role_for_token(&user.id, &project_id)?;

    // users with multi-factor authentication get the challenge of the second step instead of the
    // session. The access to the project is already checked, so the second step fails only in
    // case of changes in between.
    let challenge = mfa_handling::login_challenge(
        &user,
        requested_project_id,
        mfa_policy,
        mfa_challenge_lifetime,
    )?;
    if let Some(challenge) = challenge {
        return Ok(CreateTokenResp::MfaChallenge(challenge));
    }

    let tokens = super::sessions::start_user_session(&user, &project_id, project_role)?;
    Ok(CreateTokenResp::Tokens(tokens))
}

/// Completes the second step of a login with multi-factor authentication and starts the session.
///
/// # Arguments
///
/// * `parsed` - The parsed request with `mfa_token` and either `otp` or `recovery_code`
/// * `use_recovery_code` - true for `mfa_recovery_code`, false for `mfa_otp`
///
/// # Returns
///
/// The response with the tokens of the new session, or `Unauthorized`, if the mfa-token or the
/// code is invalid.
fn complete_mfa_login(
    parsed: OAuth2Request,
    use_recovery_code: bool,
) -> Result<UserTokenResp, ErrorResponse> {
    let Some(mfa_token) = parsed.mfa_token else {
        return Err(ErrorResponse::BadRequest(
            "'mfa_token' is required for the second step of a login".to_string(),
        ));
    };
    let (code, field) = match use_recovery_code {
        true => (parsed.recovery_code, "recovery_code"),
        false => (parsed.otp, "otp"),
    };
    let Some(code) = code else {
        return Err(ErrorResponse::BadRequest(format!(
            "'{field}' is required for the second step of a login"
        )));
    };

    let (mfa_token, code) = (Secret::from(mfa_token), Secret::from(code));
    let mfa_code = match use_recovery_code {
        true => MfaCode::RecoveryCode(&code),
        false => MfaCode::Otp(&code),
    };
    let challenge = mfa_handling::complete_login(&mfa_token, mfa_code, MfaLimits::from_config())?;
    super::start_session_of_challenge(&challenge)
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

#[cfg(test)]
mod tests {
    use super::*;

    use serial_test::serial;

    use crate::core::mfa_handling::tests::{current_code, enroll, wrong_code};
    use crate::database::quota_table;
    use crate::database::user_project_mapping_table;
    use ainari_api_structs::user_context::UserContext;
    use ainari_common::enums::ProjectRole;

    const PASSPHRASE: &str = "test-passphrase";

    /// User with a passphrase and its default-project, which are deleted at the end.
    struct TestUser {
        id: String,
    }

    impl TestUser {
        fn new() -> Self {
            let id = format!("test-token-mfa-{}", uuid::Uuid::new_v4());
            user_table::add_new_user(
                &id,
                "mfa",
                &Secret::from(PASSPHRASE),
                &false.to_string(),
                &admin_context(),
            )
            .unwrap();
            TestUser { id }
        }
    }

    impl Drop for TestUser {
        fn drop(&mut self) {
            let context = admin_context();
            let default_project_id = project_table::default_project_id(&self.id);
            let _ = user_table::delete_user(&self.id, &context);
            let _ = project_table::delete_project(&default_project_id, &context);
            let _ = user_project_mapping_table::delete_mappings_of_user(&self.id);
            quota_table::hard_delete_quota(&default_project_id, &context);
            crate::database::session_table::hard_delete_sessions_of_user(&self.id);
            crate::database::auth_tombstone_table::hard_delete_tombstone(&self.id);
            crate::database::auth_tombstone_table::hard_delete_tombstone(&default_project_id);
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

    async fn request(fields: &[(&str, &str)]) -> Result<CreateTokenResp, ErrorResponse> {
        let mut form = vec![("token_format", "jwt")];
        form.extend_from_slice(fields);
        process_token_request(&serde_urlencoded::to_string(&form).unwrap()).await
    }

    async fn login(user: &TestUser) -> Result<CreateTokenResp, ErrorResponse> {
        request(&[
            ("grant_type", "client_credentials"),
            ("client_id", &user.id),
            ("client_secret", PASSPHRASE),
        ])
        .await
    }

    async fn mfa_token(user: &TestUser) -> String {
        match login(user).await.unwrap() {
            CreateTokenResp::MfaChallenge(challenge) => {
                assert_eq!(challenge.mfa_methods, vec!["totp", "recovery_code"]);
                challenge.mfa_token.reveal().to_string()
            }
            CreateTokenResp::Tokens(_) => panic!("login without MFA"),
        }
    }

    fn tokens(resp: Result<CreateTokenResp, ErrorResponse>) -> UserTokenResp {
        match resp.unwrap() {
            CreateTokenResp::Tokens(tokens) => tokens,
            CreateTokenResp::MfaChallenge(_) => panic!("unexpected MFA-challenge"),
        }
    }

    fn is_unauthorized(resp: Result<CreateTokenResp, ErrorResponse>) -> bool {
        matches!(resp, Err(ErrorResponse::Unauthorized(_)))
    }

    #[actix_rt::test]
    #[serial]
    async fn test_login_with_mfa() {
        let user = TestUser::new();

        // without MFA, the login returns the tokens directly
        let direct = tokens(login(&user).await);
        let json = serde_json::to_value(CreateTokenResp::Tokens(direct)).unwrap();
        assert!(json.get("access_token").is_some());
        assert!(json.get("mfa_token").is_none());

        // with MFA, the login returns the challenge
        let codes = enroll(&user.id);
        let token = mfa_token(&user).await;
        assert!(matches!(
            request(&[("grant_type", "mfa_otp"), ("mfa_token", &token)]).await,
            Err(ErrorResponse::BadRequest(_))
        ));
        let otp = current_code(&user.id);
        let wrong = wrong_code(&otp);
        let second_step = |code: String| {
            let token = token.clone();
            async move {
                request(&[
                    ("grant_type", "mfa_otp"),
                    ("mfa_token", &token),
                    ("otp", &code),
                ])
                .await
            }
        };
        assert!(is_unauthorized(
            second_step(wrong.reveal().to_string()).await
        ));
        let session = tokens(second_step(otp.reveal().to_string()).await);
        let claims = token_handling::validate_token(&session.access_token).unwrap();
        assert_eq!(
            claims.project_id,
            project_table::default_project_id(&user.id)
        );

        // the mfa-token can't be used twice
        let otp = current_code(&user.id);
        assert!(is_unauthorized(second_step(otp.reveal().to_string()).await));

        // the refresh doesn't need a code
        let refreshed = tokens(
            request(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &session.refresh_token),
            ])
            .await,
        );
        assert_eq!(
            token_handling::validate_token(&refreshed.access_token)
                .unwrap()
                .sid,
            claims.sid
        );

        // login with a recovery-code
        let token = mfa_token(&user).await;
        let recovery = |code: String| {
            let token = token.clone();
            async move {
                request(&[
                    ("grant_type", "mfa_recovery_code"),
                    ("mfa_token", &token),
                    ("recovery_code", &code),
                ])
                .await
            }
        };
        assert!(recovery(codes[0].reveal().to_uppercase()).await.is_ok());
        let token = mfa_token(&user).await;
        assert!(is_unauthorized(
            request(&[
                ("grant_type", "mfa_recovery_code"),
                ("mfa_token", &token),
                ("recovery_code", codes[0].reveal()),
            ])
            .await
        ));

        // a wrong passphrase gives no challenge
        assert!(is_unauthorized(
            request(&[
                ("grant_type", "client_credentials"),
                ("client_id", &user.id),
                ("client_secret", "wrong-passphrase"),
            ])
            .await
        ));
        assert!(matches!(
            request(&[("grant_type", "mfa_unknown")]).await,
            Err(ErrorResponse::BadRequest(_))
        ));
    }

    #[actix_rt::test]
    #[serial]
    async fn test_challenge_serialization() {
        let user = TestUser::new();
        enroll(&user.id);
        let challenge = login(&user).await.unwrap();
        let json = serde_json::to_value(&challenge).unwrap();
        assert!(json.get("mfa_token").is_some());
        assert_eq!(json["mfa_enrollment_required"], false);
        assert!(json.get("access_token").is_none());
        // a client can read the response as untagged enum
        let parsed: CreateTokenResp = serde_json::from_value(json).unwrap();
        assert!(matches!(parsed, CreateTokenResp::MfaChallenge(_)));
    }
}
