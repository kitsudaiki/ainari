// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::errors::ErrorResponse;
use ainari_api_structs::common_structs::ReadyResp;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "version",
    summary = "Get ready status",
    description = r###"Get status of the service endpoint."###,
    error_code = 500
)]
pub async fn get_ready_status(_: UserContext) -> Result<Json<ReadyResp>, ErrorResponse> {
    // Create a new ReadyResp instance indicating the API is ready
    let resp = ReadyResp { api: true };

    // Return the response wrapped in Json
    Ok(Json(resp))
}
