// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Path;
use apistos::actix::NoContent;
use apistos::api_operation;
use uuid::Uuid;

use crate::database::host_table;

use ainari_api::common_functions::check_admin_context;
use ainari_api::error_mapping::map_db_uuid_get_delete_error;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "host",
    summary = "Delete host",
    description = r###"Delete a host from the database. A host, which still stores volumes, can't be
deleted (`409`)."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn delete_host_admin(
    host_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    check_admin_context(&context)?;

    // delete host from database
    let deleted = host_table::delete_host_admin(&host_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("onsen-host", &host_uuid, e, Some(&context)))?;
    if !deleted {
        return Err(ErrorResponse::Conflict(format!(
            "Onsen-host '{host_uuid}' still stores volumes."
        )));
    }

    Ok(NoContent)
}
