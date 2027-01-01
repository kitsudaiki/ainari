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

//! Helpers to read the multipart-forms of the uploads, which stream the uploaded file directly to
//! disk instead of collecting it in memory.

use actix_multipart::Field;
use futures_util::StreamExt;
use schemars::r#gen::SchemaGenerator;
use schemars::schema::{InstanceType, Schema, SchemaObject};
use tokio::fs;
use tokio::io::AsyncWriteExt;

use ainari_api::errors::ErrorResponse;

/// Maximum size of a text-field of the multipart-form in bytes
pub(crate) const MAX_TEXT_FIELD_SIZE: usize = 1024;

/// Returns the openapi-schema of an uploaded file
pub(crate) fn binary_file_schema(_: &mut SchemaGenerator) -> Schema {
    SchemaObject {
        instance_type: Some(InstanceType::String.into()),
        format: Some("binary".to_string()),
        ..Default::default()
    }
    .into()
}

/// Reads a text-field of the multipart-form.
///
/// # Arguments
///
/// * `field` - The field to read
/// * `field_name` - Name of the field for the error-message
/// * `max_size` - Maximum size of the field in bytes
///
/// # Returns
///
/// A `Result` containing the trimmed text of the field, or an `ErrorResponse`, if the field is too
/// long or not valid utf-8
pub(crate) async fn read_text_field(
    field: &mut Field,
    field_name: &str,
    max_size: usize,
) -> Result<String, ErrorResponse> {
    let mut data = Vec::new();
    while let Some(chunk) = field.next().await {
        let chunk = chunk.map_err(|_| {
            ErrorResponse::BadRequest(format!("Failed to read field '{field_name}'."))
        })?;
        if data.len() + chunk.len() > max_size {
            return Err(ErrorResponse::BadRequest(format!(
                "Field '{field_name}' is longer than {max_size} bytes."
            )));
        }
        data.extend_from_slice(&chunk);
    }

    let text = String::from_utf8(data).map_err(|_| {
        ErrorResponse::BadRequest(format!("Field '{field_name}' is not valid utf-8."))
    })?;

    Ok(text.trim().to_string())
}

/// Writes the content of a field of the multipart-form into a file.
///
/// # Arguments
///
/// * `field` - The field, which contains the uploaded file
/// * `file_path` - Path of the file to create
/// * `max_size` - Maximum size of the file in bytes, which is checked while the file is written,
///   or None for no limit
///
/// # Returns
///
/// The size of the written file, or an `ErrorResponse`, if the file is too big (`400`) or could
/// not be written. In this case the incomplete file is removed again.
pub(crate) async fn write_field_into_file(
    field: &mut Field,
    file_path: &str,
    max_size: Option<u64>,
) -> Result<u64, ErrorResponse> {
    // create file
    let mut f = fs::File::create(file_path).await.map_err(|e| {
        ainari_api::report_internal_error!(
            None,
            "Failed to create upload-file '{file_path}' with error: {e}."
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })?;

    // fill content into file
    let result = async {
        let mut size: u64 = 0;
        while let Some(chunk) = field.next().await {
            let data = chunk.map_err(|e| {
                ainari_api::report_internal_error!(
                    None,
                    "Failed to fill content into file with error '{e}'"
                );
                ErrorResponse::InternalError("Internal Error".to_string())
            })?;

            // the limit is checked while streaming, so a too big file is never stored completely
            size += data.len() as u64;
            if let Some(max_size) = max_size
                && size > max_size
            {
                return Err(ErrorResponse::BadRequest(format!(
                    "The file is bigger than the maximum of {max_size} bytes."
                )));
            }

            f.write_all(&data).await.map_err(|e| {
                ainari_api::report_internal_error!(
                    None,
                    "Failed to write all chunks into file with error: '{e}'"
                );
                ErrorResponse::InternalError("Internal Error".to_string())
            })?;
        }

        f.sync_all().await.map_err(|e| {
            ainari_api::report_internal_error!(
                None,
                "Failed to sync file to disc with error: '{e}'"
            );
            ErrorResponse::InternalError("Internal Error".to_string())
        })?;

        Ok(size)
    }
    .await;

    if result.is_err() {
        log::debug!("Upload broken, canceled or too big.");
        let _ = std::fs::remove_file(file_path).map_err(|e| {
            log::error!("Failed to delete temp-file {file_path} from disc with error {e}.");
        });
    }

    result
}
