// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;
use validator::Validate;

use crate::core::object_path::{join_path, parse_path};
use crate::database::object_table;

use ainari_api::error_mapping::permission_denied_response;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::object_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "object",
    summary = "Move or rename file or directory",
    description = r###"Move a file or directory of the object store of the project from
`source_path` to `target_path`, which also renames it. A directory is moved together with its
content.

The parent-directory of the target must exist (`404`). The response is `409`, if the target already
exists, its parent is a file or a directory is moved into itself or one of its subdirectories. The
root can't be moved (`400`).

If the entry is moved into or out of a public directory, its files are re-encrypted afterwards. If
this fails, the response is `500` and `PUT /v1alpha/object/public` with the path repeats it."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn move_object(
    body: Json<ObjectMoveReq>,
    context: UserContext,
) -> Result<Json<ObjectResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    if context.is_read_only() {
        return Err(permission_denied_response());
    }
    let source = parse_path(&body.source_path)?;
    let target = parse_path(&body.target_path)?;
    if source.is_empty() || target.is_empty() {
        return Err(ErrorResponse::BadRequest(
            "The root can't be moved and can't be a target.".to_string(),
        ));
    }

    let entry = object_table::move_object(&source, &target, &context)
        .map_err(|e| super::map_object_db_error("move object", e, &context))?;
    // a move into or out of a public directory changes the public access of the files
    super::sync_encryption(&entry.uuid, &context).await?;

    Ok(Json(
        super::object_resp(Some(&entry), &join_path(&target), &context).await?,
    ))
}
