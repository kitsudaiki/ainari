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
use actix_web::http::header::{
    Charset, ContentDisposition, DispositionParam, DispositionType, ExtendedValue,
};
use actix_web::web::{Bytes, BytesMut, Query};
use apistos::api_operation;
use futures_util::stream;
use tokio::fs::File;
use tokio::io::AsyncReadExt;
use uuid::Uuid;
use validator::Validate;

use crate::config;
use crate::core::object_path::parse_path;
use crate::database::object_table;

use ainari_api::common_functions::create_directory_api;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::object_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::object_storage::download_object_file;
use ainari_common::constants::CHUNK_SIZE;
use ainari_files::file_encryption::decrypt_file;

/// Temporary directory of a download, which is deleted, when the download ends or is dropped.
pub(super) struct TempDir(pub(super) String);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0).map_err(|e| {
            log::error!(
                "Failed to delete temp-dir {} from disk with error {e}.",
                self.0
            );
        });
    }
}

#[api_operation(
    tag = "object",
    summary = "Download file",
    description = r###"Download a file of the object store of the project by its `path`. The file
is decrypted completely, before it is sent, so a manipulated file is never sent. It is always sent
as attachment with its content-type."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn download_object(
    query: Query<ObjectPathQuery>,
    context: UserContext,
) -> Result<HttpResponse, ErrorResponse> {
    query
        .validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    let segments = parse_path(&query.path)?;
    if segments.is_empty() {
        return Err(ErrorResponse::BadRequest(
            "The root is a directory and can't be downloaded.".to_string(),
        ));
    }
    let entry = object_table::get_object_by_path(&segments, &context)
        .map_err(|e| super::map_object_read_error(e, &context))?
        .ok_or_else(|| ErrorResponse::NotFound(format!("'{}' not found", query.path)))?;
    if entry.is_directory {
        return Err(ErrorResponse::BadRequest(format!(
            "'{}' is a directory and can't be downloaded.",
            query.path
        )));
    }
    let file = object_table::stored_file_of(&entry).ok_or_else(|| {
        map_internal_error(
            "read file of object store",
            format!("invalid key-type of object {}", entry.uuid),
            Some(&context),
        )
    })?;

    let temp_dir = TempDir(format!(
        "{}/{}",
        config::CONFIG.storage.tempfile_location,
        Uuid::new_v4()
    ));
    create_directory_api(&temp_dir.0, Some(&context)).await?;
    let encrypted_path = format!("{}/encrypted.bin", temp_dir.0);
    let decrypted_path = format!("{}/decrypted.bin", temp_dir.0);

    download_object_file(
        &file.onsen_address,
        &config::INTERNAL_API_KEY,
        &file.file_uuid,
        &encrypted_path,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;
    let key = super::get_file_key(&file, &context).await?;
    // the tag is checked at the end of the decryption, so nothing is sent before the whole file
    // is verified
    decrypt_file(&encrypted_path, &decrypted_path, &key)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

    let content = File::open(&decrypted_path)
        .await
        .map_err(|e| map_internal_error("open decrypted file", e, Some(&context)))?;
    let size = content
        .metadata()
        .await
        .map_err(|e| map_internal_error("read size of decrypted file", e, Some(&context)))?
        .len();

    Ok(HttpResponse::Ok()
        .content_type(file.content_type.as_str())
        .insert_header(("X-Content-Type-Options", "nosniff"))
        .insert_header(attachment(&entry.name))
        .no_chunking(size)
        .streaming(file_stream(content, temp_dir)))
}

/// Returns the header, which sends a file as attachment with its name.
///
/// # Arguments
///
/// * `file_name` - Name of the file
///
/// # Returns
///
/// The header `Content-Disposition`, the name is utf-8-encoded, so it can have any character
pub(super) fn attachment(file_name: &str) -> ContentDisposition {
    ContentDisposition {
        disposition: DispositionType::Attachment,
        parameters: vec![DispositionParam::FilenameExt(ExtendedValue {
            charset: Charset::Ext("UTF-8".to_string()),
            language_tag: None,
            value: file_name.as_bytes().to_vec(),
        })],
    }
}

/// Reads a local file chunk by chunk as stream. The temporary directory is deleted, when the
/// stream ends or is dropped, because the download broke off.
///
/// # Arguments
///
/// * `file` - The opened file
/// * `temp_dir` - The temporary directory of the file
///
/// # Returns
///
/// The content of the file
pub(super) fn file_stream(
    file: File,
    temp_dir: TempDir,
) -> impl futures_util::Stream<Item = Result<Bytes, std::io::Error>> + 'static {
    stream::try_unfold((file, temp_dir), |(mut file, temp_dir)| async move {
        let mut buf = BytesMut::zeroed(CHUNK_SIZE);
        let n = file.read(&mut buf).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.truncate(n);
        Ok(Some((buf.freeze(), (file, temp_dir))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;

    #[test]
    fn test_attachment() {
        let header = attachment("bericht über \"alles\".pdf").to_string();
        // the name is percent-encoded, so it can't break out of the header
        let name = header
            .strip_prefix("attachment; filename*=UTF-8''")
            .expect("unexpected header");
        assert!(!name.contains(['"', ' ', ';']));
        assert!(name.starts_with("bericht%20%C3%BCber"));
    }

    #[actix_rt::test]
    async fn test_file_stream_removes_temp_dir() {
        for read_all in [true, false] {
            let dir = std::env::temp_dir().join(format!("object-download-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("decrypted.bin");
            let content: Vec<u8> = (0..CHUNK_SIZE * 2 + 7).map(|i| (i % 251) as u8).collect();
            std::fs::write(&path, &content).unwrap();

            let file = File::open(&path).await.unwrap();
            let mut stream = Box::pin(file_stream(
                file,
                TempDir(dir.to_string_lossy().to_string()),
            ));
            let mut received = Vec::new();
            if let Some(chunk) = stream.next().await {
                received.extend_from_slice(&chunk.unwrap());
            }
            if read_all {
                while let Some(chunk) = stream.next().await {
                    received.extend_from_slice(&chunk.unwrap());
                }
                assert_eq!(received, content);
            }
            // a download, which ends or breaks off, removes the temporary files
            drop(stream);
            assert!(!dir.exists());
        }
    }
}
