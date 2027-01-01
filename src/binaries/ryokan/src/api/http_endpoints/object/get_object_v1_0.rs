// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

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
