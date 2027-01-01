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
