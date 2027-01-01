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

use actix_multipart::Multipart;
use actix_web::dev::Payload;
use actix_web::{FromRequest, HttpRequest};
use apistos::actix::CreatedJson;
use apistos::reference_or::ReferenceOr;
use apistos::{ApiComponent, api_operation};
use chrono::Utc;
use futures_util::StreamExt;
use schemars::JsonSchema;
use std::future::{Ready, ready};
use uuid::Uuid;
use validator::Validate;

use super::super::multipart::*;
use crate::config;
use crate::core::object_path::{join_path, parse_path};
use crate::database::object_table::{self, ObjectUploadEntry, StoredFile};
use crate::onsen_functions::select_onsen;

use ainari_api::common_functions::create_directory_api;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::object_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::object_storage::upload_object_file;
use ainari_files::file_encryption::encrypt_file;

/// Content-type of the files, whose upload has no valid content-type
const DEFAULT_CONTENT_TYPE: &str = "application/octet-stream";
/// Maximum length of a content-type
const MAX_CONTENT_TYPE_LENGTH: usize = 127;

// It is only used for the openapi-documentation, because the file is streamed directly to disk,
// instead of collecting it in memory.
/// Multipart-form to upload a file into the object store
#[derive(JsonSchema, ApiComponent)]
#[allow(dead_code)]
struct ObjectUploadForm {
    #[schemars(flatten)]
    fields: ObjectUploadReq,
    /// The content of the file
    #[schemars(schema_with = "binary_file_schema")]
    file: String,
}

/// Multipart-payload of the upload, which documents the fields of the form in the openapi-
/// specification. A plain `Multipart` is documented without any fields.
pub struct ObjectUploadPayload(Multipart);

impl FromRequest for ObjectUploadPayload {
    type Error = actix_web::Error;
    type Future = Ready<Result<Self, Self::Error>>;

    fn from_request(req: &HttpRequest, payload: &mut Payload) -> Self::Future {
        ready(Ok(Self(Multipart::new(req.headers(), payload.take()))))
    }
}

impl ApiComponent for ObjectUploadPayload {
    fn content_type() -> String {
        "multipart/form-data".to_string()
    }

    fn child_schemas() -> Vec<(String, ReferenceOr<apistos::Schema>)> {
        ObjectUploadForm::child_schemas()
    }

    fn schema() -> Option<(String, ReferenceOr<apistos::Schema>)> {
        ObjectUploadForm::schema()
    }
}

/// Content of the multipart-form of an upload.
#[derive(Debug)]
struct UploadForm {
    /// The text-fields of the form
    req: ObjectUploadReq,
    /// Size of the uploaded file in bytes
    file_size: u64,
    /// Content-type of the uploaded file
    content_type: String,
}

#[api_operation(
    tag = "object",
    summary = "Upload file",
    description = r###"Upload a file into the object store of the project with a multipart-form with
the fields `path` (like `/dir/file.txt`), the optional `overwrite` (`true` or `false`) and the
content as `file`. Missing parent-directories are created.

An existing file is only replaced with `overwrite=true`, otherwise the response is `409`, like for
an existing directory with the same path. The file must not be bigger than the maximum file-size of
the config of ryokan (`400`). Every file and every new directory counts to the quota `max_object`,
the size of the files to `max_object_size` of the project (`409`, if the quota is exceeded).

The content-type of the file is taken from the multipart-field `file`. The file is stored encrypted
on an onsen."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 409,
    error_code = 500
)]
pub async fn upload_object(
    payload: ObjectUploadPayload,
    context: UserContext,
) -> Result<CreatedJson<ObjectResp>, ErrorResponse> {
    if context.is_read_only() {
        return Err(permission_denied_response());
    }
    super::remove_stale_uploads(&context).await;

    let file_uuid = Uuid::new_v4();
    let target_dir_path = format!("{}/{file_uuid}", config::CONFIG.storage.tempfile_location);
    let source_path = format!("{target_dir_path}/upload.bin");
    let encrypted_path = format!("{target_dir_path}/encrypted.bin");
    create_directory_api(&target_dir_path, Some(&context)).await?;

    let result = async {
        let form = read_upload_form(
            payload.0,
            &source_path,
            config::CONFIG.object_store.max_file_size,
        )
        .await?;
        form.req
            .validate()
            .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
        let segments = parse_path(&form.req.path)?;
        if segments.is_empty() {
            return Err(ErrorResponse::BadRequest(
                "The root is a directory and can't be uploaded.".to_string(),
            ));
        }

        let limits = super::get_object_limits(&context).await?;
        let onsen = select_onsen(&context)?;
        let upload = ObjectUploadEntry {
            uuid: file_uuid,
            project_id: context.project_id.clone(),
            file_size: form.file_size as i64,
            onsen_address: onsen.address.clone(),
            created_at: Utc::now(),
        };
        object_table::add_upload(upload, &limits, &context)
            .map_err(|e| super::map_object_db_error("register upload", e, &context))?;

        let stored = async {
            // there are no public directories yet, so every file is encrypted with the secret of
            // the project
            let (secret_uuid, secret) = super::get_project_key(&context).await?;
            encrypt_file(&source_path, &encrypted_path, &secret)
                .await
                .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;
            upload_object_file(
                &onsen.address,
                &context.token,
                &config::INTERNAL_API_KEY,
                &file_uuid,
                &encrypted_path,
                config::CONFIG.skip_tls_verification,
            )
            .await
            .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

            let file = StoredFile {
                file_uuid,
                onsen_address: onsen.address.clone(),
                file_size: form.file_size as i64,
                content_type: form.content_type.clone(),
                key_type: ObjectKeyType::Project,
                secret_uuid: Some(secret_uuid),
            };
            object_table::finish_upload(&segments, form.req.overwrite, &file, &limits, &context)
                .map_err(|e| super::map_object_db_error("add file", e, &context))
        }
        .await;

        match stored {
            Ok((entry, replaced)) => {
                // the old content of a replaced file is not used anymore
                if let Some(old) = replaced {
                    super::delete_files(&[(old.onsen_address, old.file_uuid)], &context).await;
                }
                Ok((entry, segments))
            }
            Err(e) => {
                // onsen accepts the deletion of a file, which doesn't exist
                super::delete_files(&[(onsen.address.clone(), file_uuid)], &context).await;
                if let Err(e) = object_table::remove_upload(&file_uuid) {
                    log::error!("Failed to remove failed upload {file_uuid}: {e}");
                }
                Err(e)
            }
        }
    }
    .await;

    // remove temporary directory again
    let _ = std::fs::remove_dir_all(&target_dir_path).map_err(|e| {
        log::error!("Failed to delete temp-dir {target_dir_path} from disk with error {e}.");
    });

    let (entry, segments) = result?;
    Ok(CreatedJson(super::object_resp(
        Some(&entry),
        &join_path(&segments),
        &context,
    )?))
}

/// Returns the content-type of an uploaded file.
///
/// # Arguments
///
/// * `content_type` - The content-type of the multipart-field, if it has one
///
/// # Returns
///
/// The content-type without parameters, or `application/octet-stream`, if it is missing or too
/// long
fn content_type_of(content_type: Option<&str>) -> String {
    match content_type {
        Some(value) if value.len() <= MAX_CONTENT_TYPE_LENGTH && value.split('/').count() == 2 => {
            value.to_string()
        }
        _ => DEFAULT_CONTENT_TYPE.to_string(),
    }
}

/// Reads the multipart-form of an upload.
///
/// The text-fields are collected into the request and the uploaded file is written to the given
/// path, so also large files don't have to be kept in memory.
///
/// # Arguments
///
/// * `payload` - The multipart data to process
/// * `file_path` - Path, where the uploaded file is written to
/// * `max_file_size` - Maximum size of the file in bytes
///
/// # Returns
///
/// The fields of the form with the size and content-type of the file, or an `ErrorResponse`, if
/// the form is not valid, the file is too big or could not be written
async fn read_upload_form(
    mut payload: Multipart,
    file_path: &str,
    max_file_size: u64,
) -> Result<UploadForm, ErrorResponse> {
    let mut req = ObjectUploadReq::default();
    let mut has_path = false;
    let mut file: Option<(u64, String)> = None;

    while let Some(item) = payload.next().await {
        let mut field = item.map_err(|_| {
            ErrorResponse::BadRequest("Failed to read next item from input.".to_string())
        })?;

        let field_name = field.name().unwrap_or_default().to_string();
        match field_name.as_str() {
            "path" => {
                req.path =
                    read_text_field(&mut field, &field_name, MAX_OBJECT_PATH_LENGTH as usize)
                        .await?;
                has_path = true;
            }
            "overwrite" => {
                let value = read_text_field(&mut field, &field_name, MAX_TEXT_FIELD_SIZE).await?;
                req.overwrite = match value.as_str() {
                    "true" => true,
                    // an empty field is handled like a missing one, which is easier for html-forms
                    "false" | "" => false,
                    _ => {
                        return Err(ErrorResponse::BadRequest(format!(
                            "'{value}' is not a valid value for 'overwrite'."
                        )));
                    }
                };
            }
            "file" => {
                if file.is_some() {
                    return Err(ErrorResponse::BadRequest(
                        "Expect only 1 uploaded file.".to_string(),
                    ));
                }
                let content_type = content_type_of(field.content_type().map(|m| m.essence_str()));
                let size =
                    write_field_into_file(&mut field, file_path, Some(max_file_size)).await?;
                file = Some((size, content_type));
            }
            _ => {
                return Err(ErrorResponse::BadRequest(format!(
                    "Unknown field '{field_name}' in the multipart-form."
                )));
            }
        }
    }

    if !has_path {
        return Err(ErrorResponse::BadRequest(
            "Field 'path' is missing in the multipart-form.".to_string(),
        ));
    }
    let Some((file_size, content_type)) = file else {
        return Err(ErrorResponse::BadRequest(
            "Field 'file' is missing in the multipart-form.".to_string(),
        ));
    };

    Ok(UploadForm {
        req,
        file_size,
        content_type,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::error::PayloadError;
    use actix_web::http::header::{CONTENT_TYPE, HeaderMap, HeaderValue};
    use bytes::Bytes;
    use std::time::Duration;

    const BOUNDARY: &str = "test-boundary";

    /// Creates a multipart-payload, which is delivered in small chunks like over the network.
    /// The field `file` gets the given content-type.
    fn multipart(parts: &[(&str, &[u8])], content_type: &str) -> Multipart {
        let mut body = Vec::new();
        for (name, content) in parts {
            body.extend_from_slice(
                format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"")
                    .as_bytes(),
            );
            if *name == "file" {
                body.extend_from_slice(
                    format!("; filename=\"file.txt\"\r\nContent-Type: {content_type}").as_bytes(),
                );
            }
            body.extend_from_slice(b"\r\n\r\n");
            body.extend_from_slice(content);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());

        let mut headers = HeaderMap::new();
        let value = format!("multipart/form-data; boundary={BOUNDARY}");
        headers.insert(CONTENT_TYPE, HeaderValue::from_str(&value).unwrap());
        let chunks: Vec<Result<Bytes, PayloadError>> = body
            .chunks(1000)
            .map(|chunk| Ok(Bytes::copy_from_slice(chunk)))
            .collect();
        Multipart::new(&headers, futures_util::stream::iter(chunks))
    }

    /// Reads the form like the upload. A blocked payload makes the test fail instead of hanging.
    async fn read_form(
        payload: Multipart,
        file_path: &str,
        max_file_size: u64,
    ) -> Result<UploadForm, ErrorResponse> {
        tokio::time::timeout(
            Duration::from_secs(10),
            read_upload_form(payload, file_path, max_file_size),
        )
        .await
        .expect("reading the multipart-form is blocked")
    }

    fn temp_file_path() -> String {
        std::env::temp_dir()
            .join(format!("object-upload-{}", Uuid::new_v4()))
            .to_string_lossy()
            .to_string()
    }

    #[actix_rt::test]
    async fn read_complete_form() {
        let content: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let file_path = temp_file_path();
        let payload = multipart(
            &[
                ("file", &content),
                ("path", b"/dir/file.txt"),
                ("overwrite", b"true"),
            ],
            "text/plain; charset=utf-8",
        );
        let form = read_form(payload, &file_path, 1 << 20).await.unwrap();

        assert_eq!(form.req.path, "/dir/file.txt");
        assert!(form.req.overwrite);
        assert_eq!(form.file_size, content.len() as u64);
        assert_eq!(form.content_type, "text/plain");
        assert_eq!(std::fs::read(&file_path).unwrap(), content);
        let _ = std::fs::remove_file(&file_path);
    }

    #[actix_rt::test]
    async fn reject_too_big_file() {
        let file_path = temp_file_path();
        let payload = multipart(&[("path", b"/file"), ("file", &[1u8; 5000])], "text/plain");

        let result = read_form(payload, &file_path, 4999).await;
        assert!(matches!(result, Err(ErrorResponse::BadRequest(_))));
        // the incomplete file is removed
        assert!(!std::path::Path::new(&file_path).exists());
    }

    #[actix_rt::test]
    async fn reject_invalid_forms() {
        let file_path = temp_file_path();
        let invalid_forms: [&[(&str, &[u8])]; 4] = [
            &[("file", b"data")],
            &[("path", b"/file")],
            &[("path", b"/file"), ("file", b"a"), ("file", b"b")],
            &[("path", b"/file"), ("overwrite", b"yes"), ("file", b"a")],
        ];
        for parts in invalid_forms {
            let result = read_form(multipart(parts, "text/plain"), &file_path, 1 << 20).await;
            assert!(matches!(result, Err(ErrorResponse::BadRequest(_))));
        }
        let _ = std::fs::remove_file(&file_path);
    }

    #[test]
    fn test_content_type_of() {
        assert_eq!(content_type_of(Some("image/png")), "image/png");
        assert_eq!(content_type_of(None), DEFAULT_CONTENT_TYPE);
        assert_eq!(content_type_of(Some("invalid")), DEFAULT_CONTENT_TYPE);
        let too_long = format!("text/{}", "x".repeat(MAX_CONTENT_TYPE_LENGTH));
        assert_eq!(content_type_of(Some(&too_long)), DEFAULT_CONTENT_TYPE);
    }
}
