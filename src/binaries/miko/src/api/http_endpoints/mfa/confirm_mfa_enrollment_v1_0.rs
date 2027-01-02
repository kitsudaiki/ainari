// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use validator::Validate;

use crate::core::mfa_handling::{self, MfaLimits};

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::mfa_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "mfa",
    summary = "Confirm MFA-enrollment",
    description = r###"Confirm the started enrollment of a method with its first code, which enables the multi-factor authentication for all future logins of the user of the token. The response contains new recovery-codes, which replace all older ones and are only shown once. Existing sessions stay valid."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn confirm_mfa_enrollment(
    kind: Path<String>,
    body: Json<MfaConfirmReq>,
    context: UserContext,
) -> Result<Json<RecoveryCodesResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    let kind = super::parse_kind(&kind)?;

    let recovery_codes = mfa_handling::confirm_enrollment(
        &context.user_id,
        kind,
        &body.otp,
        MfaLimits::from_config(),
    )?;
    Ok(Json(RecoveryCodesResp { recovery_codes }))
}
