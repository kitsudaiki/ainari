// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::config;
use crate::core::mfa_handling;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::mfa_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "mfa",
    summary = "Get MFA-status",
    description = r###"Get the state of the multi-factor authentication of the user of the token: if it is enabled, the kind of the method, the number of the unused recovery-codes and if it is required by the config of miko."###,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn get_mfa_status(context: UserContext) -> Result<Json<MfaStatusResp>, ErrorResponse> {
    let user = super::user_of_context(&context)?;
    let resp = mfa_handling::status(&user, config::CONFIG.auth.mfa_required)?;
    Ok(Json(resp))
}
