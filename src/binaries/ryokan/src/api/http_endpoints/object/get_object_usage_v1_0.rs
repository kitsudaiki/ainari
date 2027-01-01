// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::database::object_table;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::object_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "object",
    summary = "Get usage of the object store",
    description = r###"Get the number of files and directories and the size of all files of the
object store of the project, which count to the quotas `max_object` and `max_object_size`. Running
uploads are included."###,
    error_code = 401,
    error_code = 500
)]
pub async fn get_object_usage(
    context: UserContext,
) -> Result<Json<ObjectUsageResp>, ErrorResponse> {
    let usage = object_table::get_usage(&context.project_id)
        .map_err(|e| super::map_object_read_error(e, &context))?;

    Ok(Json(ObjectUsageResp {
        number_of_objects: usage.number_of_objects as u64,
        used_bytes: usage.used_bytes as u64,
    }))
}
