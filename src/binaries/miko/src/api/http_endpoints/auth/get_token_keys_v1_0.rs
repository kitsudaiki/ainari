// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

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
