// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;
use validator::Validate;

use crate::core::mfa_handling::{self, MfaLimits};

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::mfa_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "mfa",
    summary = "Create new recovery-codes",
    description = r###"Create new recovery-codes for the user of the token, which replace all older ones, also the unused ones. It has to be confirmed with a current code. The codes are only shown once."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn regenerate_recovery_codes(
    body: Json<MfaConfirmReq>,
    context: UserContext,
) -> Result<Json<RecoveryCodesResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let recovery_codes = mfa_handling::regenerate_recovery_codes(
        &context.user_id,
        &body.otp,
        MfaLimits::from_config(),
    )?;
    Ok(Json(RecoveryCodesResp { recovery_codes }))
}
