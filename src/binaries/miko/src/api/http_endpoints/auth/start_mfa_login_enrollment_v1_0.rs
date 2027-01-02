// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use validator::Validate;

use crate::api::http_endpoints::mfa::parse_kind;
use crate::config;
use crate::core::mfa_handling;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::*;
use ainari_api_structs::mfa_structs::OtpProvisioning;

#[api_operation(
    tag = "auth",
    summary = "Start MFA-enrollment at login",
    description = r###"Start the enrollment of a method of the multi-factor authentication during a login, which returned `mfa_enrollment_required`, because the config of miko requires it for the user. It is authenticated by the `mfa_token` of the login instead of an access-token. The only supported kind is `totp`. The response contains the secret, the `otpauth://`-URI and its QR-code for the authenticator app. The login is completed by `POST /v1alpha/token/mfa/{kind}/confirm`."###,
    error_code = 400,
    error_code = 401,
    error_code = 409,
    error_code = 500
)]
pub async fn start_mfa_login_enrollment(
    kind: Path<String>,
    body: Json<MfaLoginEnrollReq>,
) -> Result<Json<OtpProvisioning>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    let kind = parse_kind(&kind)?;

    let resp = mfa_handling::start_login_enrollment(
        &body.mfa_token,
        kind,
        &config::CONFIG.auth.mfa_issuer,
    )?;
    Ok(Json(resp))
}
