// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::http::Method;
use actix_web::http::header::{
    ACCEPT, Charset, ContentDisposition, DispositionParam, DispositionType, ExtendedValue,
};
use actix_web::web::Path;
use actix_web::{HttpRequest, HttpResponse, HttpResponseBuilder};
use apistos::api_operation;
use tokio::fs::File;
use uuid::Uuid;

use super::download_object_file_v1_0::{TempDir, file_stream};
use crate::config;
use crate::core::object_path::{child_path, join_path, parse_path};
use crate::database::object_table::{self, ObjectEntry};

use ainari_api::common_functions::create_directory_api;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::object_structs::*;
use ainari_clients::object_storage::download_object_file;
use ainari_common::secret::Secret;
use ainari_files::file_encryption::decrypt_file;

/// Maximum length of a project-ID in a public address
const MAX_PROJECT_ID_LENGTH: usize = 256;

#[api_operation(
    tag = "object",
    summary = "Get public file or directory",
    description = r###"Get a file or directory of the object store of the project `project_id`,
which is public itself or is in a public directory. This is the address `public_url` of the
entries, which needs **no token**, so everyone can read the public entries without account.

A file is sent with its content-type, only images, audio, video, plain text, pdf and json are shown
in the browser, all other types are sent as attachment. A directory is returned as json with its
direct entries, or as simple html-page, if the header `Accept` contains `text/html`.

The response is `404` for entries, which don't exist, and for entries, which are not public, so the
names of private entries can't be found out. Without the key of the public files in the config of
ryokan, every response is `404`. These requests are logged in the audit-log without user and
project."###,
    error_code = 404,
    error_code = 500
)]
pub async fn get_public_object(
    path: Path<(String, String)>,
    req: HttpRequest,
) -> Result<HttpResponse, ErrorResponse> {
    let (project, tail) = path.into_inner();
    let not_found = || ErrorResponse::NotFound("Not found".to_string());

    // the request has no user, so it must never use a user-context
    let Some(key) = config::public_file_key() else {
        return Err(not_found());
    };
    if project.len() > MAX_PROJECT_ID_LENGTH {
        return Err(not_found());
    }
    let segments = parse_path(&format!("/{tail}")).map_err(|_| not_found())?;
    if segments.is_empty() {
        return Err(not_found());
    }
    let entry = object_table::get_public_entry(&project, &segments)
        .map_err(|e| map_internal_error("read public object from database", e, None))?
        .ok_or_else(not_found)?;

    let path = join_path(&segments);
    if entry.is_directory {
        let accepts_html = req
            .headers()
            .get(ACCEPT)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.contains("text/html"));
        public_directory(&project, &entry, &path, accepts_html).await
    } else {
        // a file, which is not re-encrypted yet, is not public yet
        if entry.key_type != ObjectKeyType::Public.as_str() {
            return Err(not_found());
        }
        public_file(&entry, &key).await
    }
}

/// Checks if a request goes to the public access of the object store, which is allowed without
/// the token of a user.
///
/// # Arguments
///
/// * `method` - Method of the request
/// * `path` - Decoded path of the request
///
/// # Returns
///
/// True for reading requests below `/v1alpha/public/`
pub fn is_public_request(method: &Method, path: &str) -> bool {
    *method == Method::GET && path.starts_with("/v1alpha/public/")
}

/// Adds the headers to a public response, which stop the browser from executing its content.
///
/// # Arguments
///
/// * `response` - The response to extend
///
/// # Returns
///
/// The response with the security-headers
fn secure(mut response: HttpResponseBuilder) -> HttpResponseBuilder {
    response
        .insert_header(("X-Content-Type-Options", "nosniff"))
        .insert_header(("Content-Security-Policy", "sandbox"));
    response
}

/// Lists a public directory.
///
/// # Arguments
///
/// * `project` - The ID of the project
/// * `entry` - The directory
/// * `path` - Path of the directory
/// * `as_html` - Returns a html-page instead of json
///
/// # Returns
///
/// The response with the direct entries of the directory
async fn public_directory(
    project: &str,
    entry: &ObjectEntry,
    path: &str,
    as_html: bool,
) -> Result<HttpResponse, ErrorResponse> {
    let children = object_table::list_entries_of_project(project, &entry.uuid)
        .map_err(|e| map_internal_error("list public directory", e, None))?;
    let public_address = super::get_public_address(None).await?;
    let entries: Vec<PublicObjectEntry> = children
        .iter()
        .map(|child| PublicObjectEntry {
            name: child.name.clone(),
            is_directory: child.is_directory,
            file_size: child.file_size as u64,
            content_type: child.content_type.clone(),
            public_url: super::public_url(&public_address, project, &child_path(path, &child.name)),
            updated_at: child.updated_at,
        })
        .collect();

    if as_html {
        return Ok(secure(HttpResponse::Ok())
            .content_type("text/html; charset=utf-8")
            .body(html_listing(path, &entries)));
    }
    Ok(secure(HttpResponse::Ok()).json(PublicDirectoryResp {
        path: path.to_string(),
        entries,
    }))
}

/// Sends a public file.
///
/// # Arguments
///
/// * `entry` - The file, which is encrypted with the public key
/// * `key` - The key of the public files
///
/// # Returns
///
/// The response, which streams the decrypted file
async fn public_file(entry: &ObjectEntry, key: &Secret) -> Result<HttpResponse, ErrorResponse> {
    let temp_dir = TempDir(format!(
        "{}/{}",
        config::CONFIG.storage.tempfile_location,
        Uuid::new_v4()
    ));
    create_directory_api(&temp_dir.0, None).await?;
    let encrypted_path = format!("{}/encrypted.bin", temp_dir.0);
    let decrypted_path = format!("{}/decrypted.bin", temp_dir.0);

    download_object_file(
        &entry.onsen_address,
        &config::INTERNAL_API_KEY,
        &entry.file_uuid,
        &encrypted_path,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, None))?;
    // the tag is checked at the end of the decryption, so nothing is sent before the whole file
    // is verified
    decrypt_file(&encrypted_path, &decrypted_path, key)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, None))?;

    let content = File::open(&decrypted_path)
        .await
        .map_err(|e| map_internal_error("open decrypted public file", e, None))?;
    let size = content
        .metadata()
        .await
        .map_err(|e| map_internal_error("read size of decrypted public file", e, None))?
        .len();

    Ok(secure(HttpResponse::Ok())
        .content_type(entry.content_type.as_str())
        .insert_header(disposition(&entry.name, &entry.content_type))
        .no_chunking(size)
        .streaming(file_stream(content, temp_dir)))
}

/// Checks if a file can be shown in the browser, because it can't contain active content.
///
/// # Arguments
///
/// * `content_type` - The content-type of the file
///
/// # Returns
///
/// True for images (beside svg), audio, video, plain text, pdf and json
fn is_inline(content_type: &str) -> bool {
    let content_type = content_type.to_ascii_lowercase();
    (content_type.starts_with("image/") && content_type != "image/svg+xml")
        || content_type.starts_with("audio/")
        || content_type.starts_with("video/")
        || ["text/plain", "application/pdf", "application/json"].contains(&content_type.as_str())
}

/// Returns the header `Content-Disposition` of a public file.
///
/// # Arguments
///
/// * `file_name` - Name of the file
/// * `content_type` - The content-type of the file
///
/// # Returns
///
/// `inline` for the types of `is_inline`, otherwise `attachment`, always with the utf-8-encoded
/// name of the file
fn disposition(file_name: &str, content_type: &str) -> ContentDisposition {
    let disposition = if is_inline(content_type) {
        DispositionType::Inline
    } else {
        DispositionType::Attachment
    };
    ContentDisposition {
        disposition,
        parameters: vec![DispositionParam::FilenameExt(ExtendedValue {
            charset: Charset::Ext("UTF-8".to_string()),
            language_tag: None,
            value: file_name.as_bytes().to_vec(),
        })],
    }
}

/// Escapes a text for html.
///
/// # Arguments
///
/// * `text` - The text
///
/// # Returns
///
/// The text, in which `&`, `<`, `>`, `"` and `'` are replaced by entities
fn escape_html(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

/// Builds the html-page of a public directory.
///
/// # Arguments
///
/// * `path` - Path of the directory
/// * `entries` - The entries of the directory
///
/// # Returns
///
/// The page with a link to every entry
fn html_listing(path: &str, entries: &[PublicObjectEntry]) -> String {
    let path = escape_html(path);
    let mut page = format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{path}</title>\n\
         </head>\n<body>\n<h1>{path}</h1>\n<ul>\n"
    );
    for entry in entries {
        let suffix = if entry.is_directory { "/" } else { "" };
        page.push_str(&format!(
            "<li><a href=\"{}\">{}{suffix}</a></li>\n",
            escape_html(&entry.public_url),
            escape_html(&entry.name)
        ));
    }
    page.push_str("</ul>\n</body>\n</html>\n");
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    #[test]
    fn test_is_public_request() {
        assert!(is_public_request(&Method::GET, "/v1alpha/public/p/file"));
        assert!(!is_public_request(&Method::POST, "/v1alpha/public/p/file"));
        assert!(!is_public_request(&Method::GET, "/v1alpha/object/public"));
        assert!(!is_public_request(&Method::GET, "/v1alpha/publicx"));
    }

    #[test]
    fn test_is_inline() {
        for content_type in ["image/png", "video/mp4", "text/plain", "application/pdf"] {
            assert!(is_inline(content_type), "{content_type}");
        }
        for content_type in [
            "text/html",
            "image/svg+xml",
            "application/octet-stream",
            "application/javascript",
        ] {
            assert!(!is_inline(content_type), "{content_type}");
        }
    }

    #[test]
    fn test_html_listing_is_escaped() {
        let entry = PublicObjectEntry {
            name: "<script>alert('x')</script>&\"".to_string(),
            is_directory: false,
            file_size: 1,
            content_type: "text/plain".to_string(),
            public_url: "http://ryokan/v1alpha/public/p/a\"onclick=\"x".to_string(),
            updated_at: Utc::now(),
        };
        let page = html_listing("/<dir>", &[entry]);
        assert!(!page.contains("<script>"));
        assert!(!page.contains("<dir>"));
        assert!(page.contains("&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;&amp;&quot;"));
        assert!(page.contains("href=\"http://ryokan/v1alpha/public/p/a&quot;onclick=&quot;x\""));
    }
}
