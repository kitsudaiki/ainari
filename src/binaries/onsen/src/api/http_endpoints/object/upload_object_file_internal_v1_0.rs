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

use actix_web::web::{Data, Path};
use apistos::actix::NoContent;
use apistos::api_operation;
use uuid::Uuid;

use super::object_file_path;
use crate::api::http_endpoints::file::upload_file_internal_v1_0::FilePayload;
use crate::api::http_endpoints::*;
use crate::core::backend::{Backend, FileBackend};

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "object",
    summary = "Upload file of the object store (internal)",
    description = r###"Store the body of the request as file of the object store under the given
`file_uuid`. The onsen computes the path of the file from the UUID, an existing file with the same
UUID is overwritten.

The body is streamed directly into the file, so it can have any size. If the upload breaks off
before the announced `Content-Length` was received, the incomplete file is deleted again.

This is an internal call, which is protected by the internal api-key and the token of a user."###,
    error_code = 400,
    error_code = 401,
    error_code = 500
)]
pub async fn upload_object_file_internal(
    file_uuid: Path<Uuid>,
    payload: FilePayload,
    backend: Data<Backend>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    let path = object_file_path(&file_uuid);
    let size = backend
        .write_file(&path, payload.0)
        .await
        .map_err(|e| map_storage_error(e, &context))?;
    log::info!("Stored object-file '{file_uuid}' with {size} bytes");

    Ok(NoContent)
}
