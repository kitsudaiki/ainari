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
    tag = "directory",
    summary = "Delete directory (internal)",
    description = r###"Delete the directory under the query-parameter `path`, which is relative to
the storage-location, with all of its content. Deleting a not existing directory is no error.
Symbolic links within the directory are removed, but not followed. The storage-location itself
can not be deleted.

This is an internal call, which is protected by the internal api-key and the token of a user."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn delete_directory_internal(
    query: Query<StoragePathQuery>,
    backend: Data<Backend>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    validate_query(&query)?;

    backend
        .delete_directory(&query.path)
        .await
        .map_err(|e| map_storage_error(e, &context))?;

    Ok(NoContent)
}
