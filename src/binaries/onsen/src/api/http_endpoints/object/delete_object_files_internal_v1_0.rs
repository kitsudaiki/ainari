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

use actix_web::web::{Data, Json};
use apistos::actix::NoContent;
use apistos::api_operation;
use validator::Validate;

use super::object_file_path;
use crate::api::http_endpoints::*;
use crate::core::backend::{Backend, FileBackend};

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::storage_structs::ObjectFilesDeleteReq;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "object",
    summary = "Delete files of the object store (internal)",
    description = r###"Delete the files of the object store with the given `file_uuids`. Not
existing files are no error, so a failed delete can be repeated.

This is an internal call, which is protected by the internal api-key and the token of a user."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn delete_object_files_internal(
    body: Json<ObjectFilesDeleteReq>,
    backend: Data<Backend>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    for file_uuid in &body.file_uuids {
        backend
            .delete_file(&object_file_path(file_uuid))
            .await
            .map_err(|e| map_storage_error(e, &context))?;
    }
    log::info!("Deleted {} object-files", body.file_uuids.len());

    Ok(NoContent)
}
