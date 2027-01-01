// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::actix::NoContent;
use apistos::api_operation;
use validator::Validate;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::*;
use ainari_common::secret::Secret;

#[api_operation(
    tag = "auth",
    summary = "Revoke Token",
    description = r###"End the session of the given refresh-token, like at a logout. The refresh-token can't be used anymore and all access-tokens of the session are rejected. This endpoint requires no access-token, the refresh-token is the proof of the session."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn revoke_token(body: Json<TokenRevokeReq>) -> Result<NoContent, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    super::sessions::end_session(&Secret::from(body.into_inner().refresh_token))?;

    Ok(NoContent)
}
