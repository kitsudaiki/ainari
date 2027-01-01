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

use actix_web::HttpResponse;
use actix_web::web::{Data, Path};
use apistos::api_operation;
use uuid::Uuid;

use super::object_file_path;
use crate::core::backend::{Backend, FileBackend};

use ainari_api::error_mapping::map_ainari_error_to_api_response;
use ainari_api::errors::ErrorResponse;

#[api_operation(
    tag = "object",
    summary = "Download file of the object store (internal)",
    description = r###"Stream the content of the file of the object store with the given
`file_uuid`.

The size of the file is sent in the header `Content-Length`, so the caller detects a download,
which broke off.

This is an internal call, which is protected by the internal api-key alone, without the token of a
user, so ryokan can serve the public files of the object store. The files are encrypted by ryokan,
so the onsen never sends any plain content."###,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn download_object_file_internal(
    file_uuid: Path<Uuid>,
    backend: Data<Backend>,
) -> Result<HttpResponse, ErrorResponse> {
    // the request has no token, so there is no user-context for the error-report
    let (size, content) = backend
        .read_file(&object_file_path(&file_uuid))
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, None))?;
    log::info!("Send object-file '{file_uuid}' with {size} bytes");

    Ok(HttpResponse::Ok()
        .content_type("application/octet-stream")
        .no_chunking(size)
        .streaming(content))
}
