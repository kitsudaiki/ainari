// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use uuid::Uuid;

use crate::core::floating_ip::to_floating_ip_resp;
use crate::database::floating_ip_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::floating_ip_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "floating_ip",
    summary = "Get floating_ip",
    description = r###"Get information of a floating_ip from the database."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn get_floating_ip(
    floating_ip_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<Json<FloatingIpResp>, ErrorResponse> {
    let floating_ip_data = floating_ip_table::get_floating_ip(&floating_ip_uuid, &context)
        .map_err(|e| {
            map_db_uuid_get_delete_error("floating_ip", &floating_ip_uuid, e, Some(&context))
        })?;

    Ok(Json(to_floating_ip_resp(floating_ip_data)))
}
