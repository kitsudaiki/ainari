// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

//! Paths of the entries of the object store.
//!
//! A path starts with `/` and consists of segments, which are separated by `/`. The root `/` is
//! the only path, which ends with `/`. Every segment is the name of a directory or file.

use uuid::Uuid;

use ainari_api::errors::ErrorResponse;

/// Maximum length of the name of a file or directory in bytes
pub const MAX_NAME_LENGTH: usize = 255;
/// Maximum number of segments of a path
pub const MAX_DEPTH: usize = 32;

/// Checks the name of a file or directory.
///
/// # Arguments
///
/// * `name` - Name of the entry
///
/// # Returns
///
/// `Ok(())` for a valid name, or a `BadRequest`, if the name is empty, longer than 255 bytes, `.`
/// or `..`, or contains a `/` or a control character (incl. `\0`).
pub fn check_name(name: &str) -> Result<(), ErrorResponse> {
    if name.is_empty() || name.len() > MAX_NAME_LENGTH {
        return Err(ErrorResponse::BadRequest(format!(
            "The name of an entry must have 1 to {MAX_NAME_LENGTH} bytes."
        )));
    }
    if name == "." || name == ".." {
        return Err(ErrorResponse::BadRequest(
            "The names '.' and '..' are not allowed.".to_string(),
        ));
    }
    if name.chars().any(|c| c == '/' || c.is_control()) {
        return Err(ErrorResponse::BadRequest(format!(
            "The name '{}' contains a '/' or a control character.",
            name.escape_default()
        )));
    }
    Ok(())
}

/// Splits a path into its segments.
///
/// # Arguments
///
/// * `path` - The path, for example `/dir/file.txt`
///
/// # Returns
///
/// The names of the segments, an empty list for the root `/`, or a `BadRequest`, if the path
/// doesn't start with `/`, ends with `/`, has empty or invalid segments or is deeper than 32.
pub fn parse_path(path: &str) -> Result<Vec<String>, ErrorResponse> {
    let Some(rest) = path.strip_prefix('/') else {
        return Err(ErrorResponse::BadRequest(format!(
            "The path '{}' doesn't start with '/'.",
            path.escape_default()
        )));
    };
    if rest.is_empty() {
        return Ok(Vec::new());
    }

    let segments: Vec<String> = rest.split('/').map(str::to_string).collect();
    if segments.len() > MAX_DEPTH {
        return Err(ErrorResponse::BadRequest(format!(
            "The path has more than {MAX_DEPTH} segments."
        )));
    }
    for segment in &segments {
        if segment.is_empty() {
            return Err(ErrorResponse::BadRequest(format!(
                "The path '{}' has an empty segment or ends with '/'.",
                path.escape_default()
            )));
        }
        check_name(segment)?;
    }
    Ok(segments)
}

/// Joins segments into a path.
///
/// # Arguments
///
/// * `segments` - The names of the segments
///
/// # Returns
///
/// The path, `/` for an empty list
pub fn join_path(segments: &[String]) -> String {
    format!("/{}", segments.join("/"))
}

/// Returns the path of an entry within a directory.
///
/// # Arguments
///
/// * `parent` - Path of the directory
/// * `name` - Name of the entry
///
/// # Returns
///
/// The path of the entry
pub fn child_path(parent: &str, name: &str) -> String {
    if parent == "/" {
        format!("/{name}")
    } else {
        format!("{parent}/{name}")
    }
}

/// Returns the path of a file of the object store on the onsen, relative to its storage-location.
///
/// It is the same path, which the onsen computes for its object-endpoints
/// (`object_file_path` in `src/binaries/onsen/src/api/http_endpoints/object/mod.rs`), so the
/// files can also be copied with the file-endpoints of the onsen, like for a backup.
///
/// # Arguments
///
/// * `file_uuid` - The `file_uuid` of the file
///
/// # Returns
///
/// The path `objects/<first 2 hex of the uuid>/<uuid>`
pub fn onsen_file_path(file_uuid: &Uuid) -> String {
    let uuid = file_uuid.to_string();
    format!("objects/{}/{uuid}", &uuid[..2])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segments(path: &str) -> Vec<String> {
        parse_path(path).unwrap_or_else(|_| panic!("valid path '{path}' was rejected"))
    }

    #[test]
    fn test_parse_path() {
        assert!(segments("/").is_empty());
        assert_eq!(segments("/dir"), ["dir"]);
        assert_eq!(
            segments("/dir/sub dir/file.tar.gz"),
            ["dir", "sub dir", "file.tar.gz"]
        );
        assert_eq!(segments("/ümlaut/日本"), ["ümlaut", "日本"]);
        assert_eq!(segments("/Dir/dir"), ["Dir", "dir"]);
        assert_eq!(segments("/...").len(), 1);

        let deepest = "/a".repeat(MAX_DEPTH);
        assert_eq!(segments(&deepest).len(), MAX_DEPTH);
        let longest = format!("/{}", "x".repeat(MAX_NAME_LENGTH));
        assert_eq!(segments(&longest).len(), 1);
    }

    #[test]
    fn test_reject_invalid_paths() {
        let too_deep = "/a".repeat(MAX_DEPTH + 1);
        let too_long = format!("/{}", "x".repeat(MAX_NAME_LENGTH + 1));
        for path in [
            "",
            "dir",
            "//",
            "/dir/",
            "/dir//file",
            "/.",
            "/dir/..",
            "/dir/\0",
            "/dir/a\nb",
            too_deep.as_str(),
            too_long.as_str(),
        ] {
            assert!(
                matches!(parse_path(path), Err(ErrorResponse::BadRequest(_))),
                "invalid path '{}' was accepted",
                path.escape_default()
            );
        }
    }

    #[test]
    fn test_onsen_file_path() {
        let uuid = Uuid::parse_str("ab12cd34-0000-4000-8000-000000000001").unwrap();
        assert_eq!(
            onsen_file_path(&uuid),
            "objects/ab/ab12cd34-0000-4000-8000-000000000001"
        );
    }

    #[test]
    fn test_join_path() {
        assert_eq!(join_path(&[]), "/");
        assert_eq!(join_path(&segments("/a/b")), "/a/b");
        assert_eq!(child_path("/", "a"), "/a");
        assert_eq!(child_path("/a", "b"), "/a/b");
    }
}
