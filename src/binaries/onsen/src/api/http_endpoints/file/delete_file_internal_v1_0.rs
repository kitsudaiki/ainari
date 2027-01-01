// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::{Data, Query};
use apistos::actix::NoContent;
use apistos::api_operation;

use crate::api::http_endpoints::*;
use crate::core::backend::{Backend, FileBackend};

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::storage_structs::StoragePathQuery;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "file",
    summary = "Delete file (internal)",
    description = r###"Delete the file under the query-parameter `path`, which is relative to the
storage-location. Deleting a not existing file is no error. A symbolic link is removed itself and
not followed.

This is an internal call, which is protected by the internal api-key and the token of a user."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn delete_file_internal(
    query: Query<StoragePathQuery>,
    backend: Data<Backend>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    validate_query(&query)?;

    backend
        .delete_file(&query.path)
        .await
        .map_err(|e| map_storage_error(e, &context))?;

    Ok(NoContent)
}
