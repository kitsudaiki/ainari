// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::core::token_handling;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::auth_structs::*;

#[api_operation(
    tag = "auth",
    summary = "Get token keys",
    description = r###"Get the public keys, with which the access-tokens can be verified, as JWKS.

The `kid` in the header of a token is the `kid` of the key, which signed it. This endpoint
requires no token."###,
    error_code = 500
)]
pub async fn get_token_keys() -> Result<Json<JwkSet>, ErrorResponse> {
    Ok(Json(token_handling::get_jwks().clone()))
}
