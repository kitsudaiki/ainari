// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::{Json, Query};
use apistos::api_operation;
use validator::Validate;

use crate::database::error_log_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::log_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "error_log",
    summary = "List error-messages",
    description = r###"List the error-messages of the central error-log, sorted by their creation-time with the newest first. They can be filtered by the optional query-parameters `project_id`, `user_id` and `host_name`, and the number of returned entries can be limited by `limit`, which defaults to 100. This can only be done by an admin."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn list_error_log_admin(
    query: Query<LogEntryListQuery>,
    context: UserContext,
) -> Result<Json<ErrorLogListResp>, ErrorResponse> {
    check_admin_context(&context)?;

    // validate incoming query
    query
        .validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    // get error-messages from db
    let error_logs = error_log_table::list_error_logs(
        query.project_id.as_deref(),
        query.user_id.as_deref(),
        query.host_name.as_deref(),
        query.limit.unwrap_or(DEFAULT_LOG_LIST_LIMIT).into(),
    )
    .map_err(|e| map_db_list_error("error_logs", e, Some(&context)))?;

    let resp = ErrorLogListResp {
        entries: error_logs.into_iter().map(ErrorLogResp::from).collect(),
    };

    Ok(Json(resp))
}
