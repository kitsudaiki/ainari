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

//! Files of the object store of ryokan.
//!
//! The onsen stores them flat under their `file_uuid` and computes the path itself, so the callers
//! of these endpoints can't reach any other file of the storage-location.

pub mod delete_object_files_internal_v1_0;
pub mod download_object_file_internal_v1_0;
pub mod upload_object_file_internal_v1_0;

use actix_web::http::Method;
use uuid::Uuid;

/// Directory within the storage-location, which holds the files of the object store.
const OBJECT_DIRECTORY: &str = "objects";

/// Returns the path of a file of the object store relative to the storage-location.
///
/// The files are spread over subdirectories by the first two hex-characters of their UUID, so no
/// directory gets too many entries.
///
/// # Arguments
///
/// * `file_uuid` - UUID of the file
///
/// # Returns
///
/// The path `objects/<first 2 hex of the uuid>/<uuid>`
pub(crate) fn object_file_path(file_uuid: &Uuid) -> String {
    let uuid = file_uuid.to_string();
    format!("{OBJECT_DIRECTORY}/{}/{uuid}", &uuid[..2])
}

/// Checks if a request downloads a file of the object store, which is allowed without the token
/// of a user, so ryokan can serve the public files. The request still needs the internal API-key
/// and the internal port.
///
/// # Arguments
///
/// * `method` - Method of the request
/// * `path` - Decoded path of the request
///
/// # Returns
///
/// True, if the request is the download of a file of the object store
pub fn is_object_download_request(method: &Method, path: &str) -> bool {
    if *method != Method::GET {
        return false;
    }
    path.strip_prefix("/v1alpha/object/")
        .and_then(|rest| rest.strip_suffix("/internal"))
        .is_some_and(|uuid| Uuid::parse_str(uuid).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_object_file_path() {
        let uuid = Uuid::parse_str("ab12cd34-0000-4000-8000-000000000001").unwrap();
        assert_eq!(
            object_file_path(&uuid),
            "objects/ab/ab12cd34-0000-4000-8000-000000000001"
        );
    }

    #[test]
    fn test_is_object_download_request() {
        let uuid = Uuid::new_v4();
        let path = format!("/v1alpha/object/{uuid}/internal");
        assert!(is_object_download_request(&Method::GET, &path));
        assert!(!is_object_download_request(&Method::PUT, &path));
        assert!(!is_object_download_request(&Method::POST, &path));
        assert!(!is_object_download_request(
            &Method::GET,
            "/v1alpha/object/delete/internal"
        ));
        assert!(!is_object_download_request(
            &Method::GET,
            &format!("/v1alpha/object/{uuid}/x/internal")
        ));
        assert!(!is_object_download_request(
            &Method::GET,
            "/v1alpha/file/internal"
        ));
    }
}
