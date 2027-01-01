// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Query;
use apistos::actix::NoContent;
use apistos::api_operation;
use uuid::Uuid;
use validator::Validate;

use crate::core::object_path::parse_path;
use crate::database::object_table;

use ainari_api::error_mapping::{map_internal_error, permission_denied_response};
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::object_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "object",
    summary = "Delete file or directory",
    description = r###"Delete a file or directory of the object store of the project by its `path`.
A directory, which is not empty, is only deleted with `recursive=true`, otherwise the response is
`409`. The root can't be deleted (`400`).

The files are deleted on the onsen first. If this fails, nothing is deleted from the object store
and the delete can be repeated. When no file uses the secret of the project anymore, it is deleted
as well."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn delete_object(
    query: Query<ObjectDeleteQuery>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    query
        .validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    if context.is_read_only() {
        return Err(permission_denied_response());
    }
    let segments = parse_path(&query.path)?;
    if segments.is_empty() {
        return Err(ErrorResponse::BadRequest(
            "The root can't be deleted.".to_string(),
        ));
    }
    super::remove_stale_uploads(&context).await;

    let subtree = object_table::get_subtree(&segments, &context)
        .map_err(|e| super::map_object_db_error("read object", e, &context))?;
    if subtree.len() > 1 && !query.recursive {
        return Err(ErrorResponse::Conflict(format!(
            "'{}' is not empty, it can only be deleted with 'recursive'.",
            query.path
        )));
    }

    // the files are deleted first, so a failure leaves the entries, with which the delete can be
    // repeated
    let files: Vec<(String, Uuid)> = subtree
        .iter()
        .filter(|entry| !entry.is_directory)
        .map(|entry| (entry.onsen_address.clone(), entry.file_uuid))
        .collect();
    let deleted = super::delete_files(&files, &context).await;
    if deleted.len() != files.len() {
        return Err(map_internal_error(
            "delete files of the object store",
            format!("{} of {} files were deleted", deleted.len(), files.len()),
            Some(&context),
        ));
    }

    let unused_secrets = object_table::delete_subtree(&subtree, &context)
        .map_err(|e| super::map_object_db_error("delete objects", e, &context))?;
    super::remove_secrets(&unused_secrets, &context).await;

    Ok(NoContent)
}
