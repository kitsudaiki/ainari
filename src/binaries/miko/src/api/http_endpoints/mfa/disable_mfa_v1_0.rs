// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::actix::NoContent;
use apistos::api_operation;
use validator::Validate;

use crate::config;
use crate::core::mfa_handling::{self, MfaCode, MfaLimits};

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::mfa_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "mfa",
    summary = "Disable MFA",
    description = r###"Disable the multi-factor authentication of the user of the token, which deletes the method and the recovery-codes. It has to be confirmed with either a current code (`otp`) or a recovery-code (`recovery_code`). Fails with `403`, if the config of miko requires the multi-factor authentication for the user."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 404,
    error_code = 500
)]
pub async fn disable_mfa(
    body: Json<MfaCodeReq>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    let code = MfaCode::from_request(body.otp.as_ref(), body.recovery_code.as_ref())?;

    let user = super::user_of_context(&context)?;
    mfa_handling::disable(
        &user,
        code,
        config::CONFIG.auth.mfa_required,
        MfaLimits::from_config(),
    )?;
    Ok(NoContent)
}
