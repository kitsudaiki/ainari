// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use uuid::Uuid;

use crate::database::audit_log_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::log_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "audit_log",
    summary = "Get audit-log entry",
    description = r###"Get a single entry from the central audit-log. This can only be done by an admin."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn get_audit_log_admin(
    audit_log_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<Json<AuditLogResp>, ErrorResponse> {
    check_admin_context(&context)?;

    let audit_log_entry = audit_log_table::get_audit_log(&audit_log_uuid).map_err(|e| {
        map_db_uuid_get_delete_error("audit_log", &audit_log_uuid, e, Some(&context))
    })?;

    Ok(Json(audit_log_entry.into()))
}
