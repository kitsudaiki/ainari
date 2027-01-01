// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0
use actix_web::web::Path;
use apistos::actix::NoContent;
use apistos::api_operation;
use uuid::Uuid;

use crate::database::vm_type_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "vm_type",
    summary = "Delete vm-type",
    description = r###"Delete a vm-type from the database. This can only be done by an admin."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn delete_vm_type_admin(
    vm_type_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    check_admin_context(&context)?;

    // delete vm-type from database
    vm_type_table::delete_vm_type(&vm_type_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("vm-type", &vm_type_uuid, e, Some(&context)))?;

    Ok(NoContent)
}
