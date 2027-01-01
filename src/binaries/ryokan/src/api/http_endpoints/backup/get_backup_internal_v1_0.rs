// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use uuid::Uuid;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::backup_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "backup",
    summary = "Get backup",
    description = r###"Get the state of the package of a backup together with the backup-target,
which stores it.

This is an internal call, which is protected by the internal api-key."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn get_backup_internal(
    backup_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<Json<BackupResp>, ErrorResponse> {
    let backup = super::get_backup_entry(&backup_uuid, &context)?;
    Ok(Json(super::to_backup_resp(backup, &context)?))
}
