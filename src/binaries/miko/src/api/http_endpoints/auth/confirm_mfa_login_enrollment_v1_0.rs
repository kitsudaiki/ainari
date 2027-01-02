// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use validator::Validate;

use crate::api::http_endpoints::mfa::parse_kind;
use crate::core::mfa_handling::{self, MfaLimits};

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::*;

#[api_operation(
    tag = "auth",
    summary = "Confirm MFA-enrollment at login",
    description = r###"Confirm the enrollment of a method during a login with its first code. This enables the multi-factor authentication and completes the login without a second code: the response contains the tokens of the new session and the recovery-codes, which are only shown once. It is authenticated by the `mfa_token` of the login instead of an access-token."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn confirm_mfa_login_enrollment(
    kind: Path<String>,
    body: Json<MfaLoginConfirmReq>,
) -> Result<Json<MfaLoginEnrollResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    let kind = parse_kind(&kind)?;

    let (challenge, recovery_codes) = mfa_handling::confirm_login_enrollment(
        &body.mfa_token,
        kind,
        &body.otp,
        MfaLimits::from_config(),
    )?;
    let tokens = super::start_session_of_challenge(&challenge)?;
    Ok(Json(MfaLoginEnrollResp {
        recovery_codes,
        tokens,
    }))
}
