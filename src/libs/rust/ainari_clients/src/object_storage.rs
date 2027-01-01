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

//! Clients of the internal endpoints of an onsen for the files of the object store of ryokan.
//!
//! The onsen stores these files under their `file_uuid` and computes the path itself. The content
//! is streamed in both directions and is always encrypted by ryokan before the upload.

use awc::body::SizedStream;
use tokio::fs::File;
use uuid::Uuid;

use ainari_api_structs::storage_structs::ObjectFilesDeleteReq;
use ainari_common::error::AinariError;
use ainari_common::secret::Secret;

use crate::storage::{TRANSFER_TIMEOUT, file_stream, successful_response, write_response_to_file};
use crate::{handle_empty_response, prepare_client};

/// Returns the url of the endpoint of a single file of the object store.
fn object_file_url(onsen_address: &str, file_uuid: &Uuid) -> String {
    format!("{onsen_address}/v1alpha/object/{file_uuid}/internal")
}

/// Uploads a local file as file of the object store into the onsen.
///
/// An existing file with the same UUID is overwritten.
///
/// # Arguments
///
/// * `onsen_address` - The address of the onsen.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `file_uuid` - The UUID, under which the onsen stores the file.
/// * `local_file_path` - The path of the local file, which is uploaded.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// * `Result<(), AinariError>` - Ok if the upload is successful, otherwise an AinariError.
pub async fn upload_object_file(
    onsen_address: &str,
    token: &str,
    internal_api_key: &Secret,
    file_uuid: &Uuid,
    local_file_path: &str,
    insecure_client: bool,
) -> Result<(), AinariError> {
    let file = File::open(local_file_path).await.map_err(|e| {
        AinariError::internal(format!(
            "Failed to open local file '{local_file_path}' for upload: {e}"
        ))
    })?;
    let size = file
        .metadata()
        .await
        .map_err(|e| {
            AinariError::internal(format!(
                "Failed to read size of local file '{local_file_path}': {e}"
            ))
        })?
        .len();

    let client = prepare_client(onsen_address, insecure_client)?;
    let response = client
        .put(object_file_url(onsen_address, file_uuid))
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .timeout(TRANSFER_TIMEOUT)
        .content_type("application/octet-stream")
        .send_body(SizedStream::new(size, file_stream(file)))
        .await;

    handle_empty_response(response, "object-file", &file_uuid.to_string()).await
}

/// Downloads a file of the object store from the onsen into a local file.
///
/// The download needs no token of a user, only the internal API-key, so ryokan can also serve
/// the public files of the object store.
///
/// # Arguments
///
/// * `onsen_address` - The address of the onsen.
/// * `internal_api_key` - Internal API key for authorization.
/// * `file_uuid` - The UUID, under which the onsen stores the file.
/// * `local_file_path` - The path, where the downloaded file is stored locally.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// * `Result<(), AinariError>` - Ok if the download is successful, `NotFound`, if the file
///   doesn't exist, otherwise an AinariError.
pub async fn download_object_file(
    onsen_address: &str,
    internal_api_key: &Secret,
    file_uuid: &Uuid,
    local_file_path: &str,
    insecure_client: bool,
) -> Result<(), AinariError> {
    let client = prepare_client(onsen_address, insecure_client)?;
    let response = client
        .get(object_file_url(onsen_address, file_uuid))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send()
        .await;
    let response = successful_response(response, "download object-file").await?;

    write_response_to_file(response, &file_uuid.to_string(), local_file_path).await
}

/// Deletes files of the object store from the onsen.
///
/// Not existing files are no error. At most 1000 files can be deleted with one call.
///
/// # Arguments
///
/// * `onsen_address` - The address of the onsen.
/// * `token` - Authentication token for the API.
/// * `internal_api_key` - Internal API key for authorization.
/// * `file_uuids` - The UUIDs of the files, which are deleted.
/// * `insecure_client` - Whether to use an insecure client (no TLS verification).
///
/// # Returns
///
/// * `Result<(), AinariError>` - Ok if the deletion is successful, otherwise an AinariError.
pub async fn delete_object_files(
    onsen_address: &str,
    token: &str,
    internal_api_key: &Secret,
    file_uuids: &[Uuid],
    insecure_client: bool,
) -> Result<(), AinariError> {
    let client = prepare_client(onsen_address, insecure_client)?;
    let body = ObjectFilesDeleteReq {
        file_uuids: file_uuids.to_vec(),
    };
    let response = client
        .post(format!("{onsen_address}/v1alpha/object/delete/internal"))
        .insert_header(("Authorization", format!("Bearer {token}")))
        .insert_header(("X-Internal-API-Key", internal_api_key.reveal()))
        .send_json(&body)
        .await;

    handle_empty_response(response, "object-files", "delete").await
}
