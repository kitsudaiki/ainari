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

use actix_web::web::{Json, Query};
use apistos::api_operation;
use validator::Validate;

use crate::core::object_path::{join_path, parse_path};
use crate::database::object_table;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::object_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "object",
    summary = "Get file or directory",
    description = r###"Get a file or directory of the object store of the project by its `path`,
like `/dir/file.txt`. A directory is returned together with its direct entries, directories first
and then sorted by name. The root `/` always exists."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn get_object(
    query: Query<ObjectPathQuery>,
    context: UserContext,
) -> Result<Json<ObjectResp>, ErrorResponse> {
    query
        .validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    let segments = parse_path(&query.path)?;
    if segments.is_empty() {
        return Ok(Json(super::object_resp(None, "/", &context)?));
    }

    let entry = object_table::get_object_by_path(&segments, &context)
        .map_err(|e| super::map_object_read_error(e, &context))?
        .ok_or_else(|| ErrorResponse::NotFound(format!("'{}' not found", query.path)))?;

    Ok(Json(super::object_resp(
        Some(&entry),
        &join_path(&segments),
        &context,
    )?))
}
