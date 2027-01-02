// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;

use crate::config;
use crate::core::mfa_handling;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::mfa_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "mfa",
    summary = "Start MFA-enrollment",
    description = r###"Start the enrollment of a new method of the multi-factor authentication for the user of the token. The only supported kind is `totp`. The response contains the secret, the `otpauth://`-URI and its QR-code for the authenticator app, which are only shown once. The method is enabled with the first code by `POST /v1alpha/mfa/{kind}/confirm`. An older unconfirmed enrollment is replaced. Fails with `409`, if the user already has a confirmed method."###,
    error_code = 400,
    error_code = 401,
    error_code = 409,
    error_code = 500
)]
pub async fn start_mfa_enrollment(
    kind: Path<String>,
    context: UserContext,
) -> Result<Json<OtpProvisioning>, ErrorResponse> {
    let kind = super::parse_kind(&kind)?;
    let resp =
        mfa_handling::start_enrollment(&context.user_id, kind, &config::CONFIG.auth.mfa_issuer)?;
    Ok(Json(resp))
}
