// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use uuid::Uuid;

use crate::database::error_log_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::log_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "error_log",
    summary = "Get error-message",
    description = r###"Get a single error-message from the central error-log. This can only be done by an admin."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn get_error_log_admin(
    error_log_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<Json<ErrorLogResp>, ErrorResponse> {
    check_admin_context(&context)?;

    let error_log_entry = error_log_table::get_error_log(&error_log_uuid).map_err(|e| {
        map_db_uuid_get_delete_error("error_log", &error_log_uuid, e, Some(&context))
    })?;

    Ok(Json(error_log_entry.into()))
}
