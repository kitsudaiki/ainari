// SPDX-FileCopyrightText: 2027 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

//! Endpoints of the object store, which stores files and directories of a project.
//!
//! The tree and the metadata are stored in the database of ryokan, the files encrypted under their
//! `file_uuid` on the onsen-hosts. Private files are encrypted with the secret of the project in
//! omamori, public files with the key of the config of ryokan.

pub mod create_object_directory_v1_0;
pub mod delete_object_v1_0;
pub mod download_object_file_v1_0;
pub mod get_object_usage_v1_0;
pub mod get_object_v1_0;
pub mod get_public_object_v1_0;
pub mod move_object_v1_0;
pub mod set_object_public_v1_0;
pub mod upload_object_file_v1_0;

use std::collections::BTreeMap;

use chrono::{TimeDelta, Utc};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use uuid::Uuid;

use crate::config;
use crate::core::object_path::{child_path, parse_path};
use crate::database::object_table::{
    self, ObjectDbError, ObjectEntry, ObjectLimits, ObjectStoreEntry, ObjectUploadEntry, StoredFile,
};
use crate::onsen_functions::select_onsen;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::object_structs::*;
use ainari_api_structs::secret_structs::SECRET_OWNER_OBJECT_STORE;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::object_storage::{
    delete_object_files, download_object_file, upload_object_file,
};
use ainari_clients::quota::get_quota;
use ainari_clients::secret::{delete_secret, get_secret_payload};
use ainari_common::secret::Secret;
use ainari_files::file_encryption::{decrypt_file, encrypt_file};

/// Uploads, which are older, broke off, so their files and rows are removed. It is much longer
/// than an upload of the maximum size takes, so no running upload is removed.
const STALE_UPLOAD_AGE: TimeDelta = TimeDelta::hours(24);

/// Maximum number of files, which are deleted with one request on an onsen
const MAX_FILES_PER_DELETE: usize = 1000;

/// Characters, which are percent-encoded in a segment of a public address. Only the unreserved
/// characters of RFC 3986 stay as they are.
const PATH_SEGMENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Returns the key of the public files.
///
/// # Returns
///
/// The key, or `409`, if the public access is disabled, because the config has no key
fn public_key() -> Result<Secret, ErrorResponse> {
    config::public_file_key().ok_or_else(|| {
        ErrorResponse::Conflict(
            "The public access of the object store is disabled in the config of ryokan."
                .to_string(),
        )
    })
}

/// Builds the public address of an entry of the object store.
///
/// # Arguments
///
/// * `public_address` - Public address of ryokan
/// * `project` - The ID of the project
/// * `path` - Absolute path of the entry
///
/// # Returns
///
/// The address, in which the project and every segment of the path are percent-encoded
fn public_url(public_address: &str, project: &str, path: &str) -> String {
    let mut url = format!(
        "{}/v1alpha/public/{}",
        public_address.trim_end_matches('/'),
        utf8_percent_encode(project, PATH_SEGMENT)
    );
    for segment in path.split('/').filter(|segment| !segment.is_empty()) {
        url.push('/');
        url.extend(utf8_percent_encode(segment, PATH_SEGMENT));
    }
    url
}

/// Returns the public address of ryokan, which is requested from miko.
///
/// # Arguments
///
/// * `context` - User-context of the request, or None for the public access
///
/// # Returns
///
/// The public address of ryokan
async fn get_public_address(context: Option<&UserContext>) -> Result<String, ErrorResponse> {
    let endpoints = get_endpoints(
        &config::miko_endpoint(),
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, context))?;
    Ok(endpoints.ryokan.public_address)
}

/// Reads the limits of the quota of the object store of the project from miko.
///
/// # Arguments
///
/// * `context` - User-context of the request
///
/// # Returns
///
/// * `Ok(ObjectLimits)` - The maximum number of objects and the maximum size in bytes.
/// * `Err(ErrorResponse)` - The quota could not be read.
async fn get_object_limits(context: &UserContext) -> Result<ObjectLimits, ErrorResponse> {
    let quota = get_quota(
        &config::miko_endpoint(),
        &context.token,
        &context.project_id,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    Ok(ObjectLimits {
        max_object: quota.max_object as i64,
        max_bytes: (quota.max_object_size as i64) << 30,
    })
}

/// Maps the error of a change of the object store to the response.
///
/// # Arguments
///
/// * `action` - Description of the change for the error-report
/// * `e` - The error of the change
/// * `context` - User-context of the request
///
/// # Returns
///
/// `404` for missing entries, `409` for conflicts and an exceeded quota, `403` for read-only
/// users, otherwise `500`
fn map_object_db_error(action: &str, e: ObjectDbError, context: &UserContext) -> ErrorResponse {
    match e {
        ObjectDbError::NotFound(msg) => ErrorResponse::NotFound(msg),
        ObjectDbError::Conflict(msg) | ObjectDbError::QuotaExceeded(msg) => {
            ErrorResponse::Conflict(msg)
        }
        ObjectDbError::Db(e) => map_db_write_error(action, e, Some(context)),
    }
}

/// Maps a failed read of the object store to the response.
///
/// # Arguments
///
/// * `e` - The error of the database
/// * `context` - User-context of the request
///
/// # Returns
///
/// Always `500`, the error is only reported
fn map_object_read_error(e: diesel::result::Error, context: &UserContext) -> ErrorResponse {
    map_internal_error("read the object store from database", e, Some(context))
}

/// Reads the payload of a secret of the omamori with the token of the user.
///
/// # Arguments
///
/// * `secret_uuid` - UUID of the secret
/// * `context` - User-context of the request
///
/// # Returns
///
/// The payload of the secret
async fn read_secret(secret_uuid: &Uuid, context: &UserContext) -> Result<Secret, ErrorResponse> {
    let omamori_endpoint = super::get_omamori_endpoint().await?;
    get_secret_payload(
        &omamori_endpoint,
        &context.token,
        secret_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))
}

/// Returns the secret of the project, which encrypts its private files, and creates it together
/// with the object store of the project, if it doesn't exist yet.
///
/// # Arguments
///
/// * `context` - User-context of the request
///
/// # Returns
///
/// * `Ok((Uuid, Secret))` - UUID and payload of the secret of the project.
/// * `Err(ErrorResponse)` - The secret could not be read or created.
async fn get_project_key(context: &UserContext) -> Result<(Uuid, Secret), ErrorResponse> {
    let existing = object_table::get_object_store(&context.project_id)
        .map_err(|e| map_object_read_error(e, context))?;
    if let Some(store) = existing {
        let secret = read_secret(&store.secret_uuid, context).await?;
        return Ok((store.secret_uuid, secret));
    }

    let store_uuid = Uuid::new_v4();
    let (secret_uuid, secret) = super::generate_new_key(
        &format!("autogenerated secret for object store {store_uuid}"),
        SECRET_OWNER_OBJECT_STORE,
        &store_uuid,
        context,
    )
    .await?;
    let entry = ObjectStoreEntry {
        uuid: store_uuid,
        project_id: context.project_id.clone(),
        secret_uuid,
        created_at: Utc::now(),
        created_by: context.user_id.clone(),
        updated_at: Utc::now(),
        updated_by: context.user_id.clone(),
    };

    match object_table::add_object_store(entry, context) {
        Ok(stored) if stored.uuid == store_uuid => Ok((secret_uuid, secret)),
        // another request created the object store at the same time, so its secret is used
        Ok(stored) => {
            remove_secret(&secret_uuid, context).await;
            let stored_secret = read_secret(&stored.secret_uuid, context).await?;
            Ok((stored.secret_uuid, stored_secret))
        }
        Err(e) => {
            remove_secret(&secret_uuid, context).await;
            Err(map_db_write_error(
                "add object store to database",
                e,
                Some(context),
            ))
        }
    }
}

/// Deletes a secret, which is not used. This is used for cleanup, so failures are only logged.
///
/// # Arguments
///
/// * `secret_uuid` - UUID of the secret
/// * `context` - User-context of the request
async fn remove_secret(secret_uuid: &Uuid, context: &UserContext) {
    let result = match super::get_omamori_endpoint().await {
        Ok(omamori_endpoint) => delete_secret(
            &omamori_endpoint,
            &context.token,
            &config::INTERNAL_API_KEY,
            secret_uuid,
            config::CONFIG.skip_tls_verification,
        )
        .await
        .map_err(|e| e.to_string()),
        Err(e) => Err(format!("{e:?}")),
    };
    if let Err(e) = result {
        log::error!("Failed to delete unused secret {secret_uuid}: {e}");
    }
}

/// Deletes the secrets of the object store, which are not used anymore. Failures are only logged,
/// because the change of the object store itself is already done.
///
/// # Arguments
///
/// * `secrets` - The unused secrets
/// * `context` - User-context of the request
pub(in crate::api::http_endpoints) async fn remove_secrets(
    secrets: &[Uuid],
    context: &UserContext,
) {
    for secret_uuid in secrets {
        remove_secret(secret_uuid, context).await;
    }
}

/// Removes the object store of the project together with its secret, if no file uses it anymore.
/// It is used after a failed upload, which may have created the object store, so failures are
/// only logged.
///
/// # Arguments
///
/// * `context` - User-context of the request
async fn remove_unused_project_key(context: &UserContext) {
    match object_table::remove_unused_project_key(context) {
        Ok(Some(secret_uuid)) => remove_secret(&secret_uuid, context).await,
        Ok(None) => {}
        Err(e) => log::error!("Failed to remove unused object store: {e}"),
    }
}

/// Returns the key, with which a file of the object store is encrypted.
///
/// # Arguments
///
/// * `file` - The file on the onsen
/// * `context` - User-context of the request
///
/// # Returns
///
/// The secret of the project from omamori or the public key of the config
async fn get_file_key(file: &StoredFile, context: &UserContext) -> Result<Secret, ErrorResponse> {
    match (file.key_type, &file.secret_uuid) {
        (ObjectKeyType::Project, Some(secret_uuid)) => read_secret(secret_uuid, context).await,
        (ObjectKeyType::Public, _) => public_key(),
        (ObjectKeyType::Project, None) => Err(map_internal_error(
            "read private file",
            "the file has no secret",
            Some(context),
        )),
    }
}

/// Deletes files of the object store from their onsen-hosts.
///
/// # Arguments
///
/// * `files` - Onsen-address and file-UUID of the files
/// * `context` - User-context of the request
///
/// # Returns
///
/// The UUIDs of the files, which were deleted, files on an onsen, which failed, are missing
pub(in crate::api::http_endpoints) async fn delete_files(
    files: &[(String, Uuid)],
    context: &UserContext,
) -> Vec<Uuid> {
    let mut by_onsen: BTreeMap<&str, Vec<Uuid>> = BTreeMap::new();
    for (onsen_address, file_uuid) in files {
        by_onsen.entry(onsen_address).or_default().push(*file_uuid);
    }

    let mut deleted = Vec::new();
    for (onsen_address, file_uuids) in by_onsen {
        for chunk in file_uuids.chunks(MAX_FILES_PER_DELETE) {
            match delete_object_files(
                onsen_address,
                &context.token,
                &config::INTERNAL_API_KEY,
                chunk,
                config::CONFIG.skip_tls_verification,
            )
            .await
            {
                Ok(()) => deleted.extend_from_slice(chunk),
                Err(e) => log::error!("Failed to delete object-files on '{onsen_address}': {e}"),
            }
        }
    }
    deleted
}

/// Removes the uploads of the project, which broke off, together with their files on the onsen.
///
/// The files can only be deleted with the token of a user, so this is done at the beginning of
/// the next upload of the project. Failures are only logged, the rows stay and are removed with
/// the next try.
///
/// # Arguments
///
/// * `context` - User-context of the request
async fn remove_stale_uploads(context: &UserContext) {
    let uploads = match object_table::list_stale_uploads(
        &context.project_id,
        Utc::now() - STALE_UPLOAD_AGE,
    ) {
        Ok(uploads) => uploads,
        Err(e) => {
            log::error!("Failed to list stale uploads: {e}");
            return;
        }
    };
    if uploads.is_empty() {
        return;
    }

    let files: Vec<(String, Uuid)> = uploads
        .iter()
        .map(|upload| (upload.onsen_address.clone(), upload.uuid))
        .collect();
    for file_uuid in delete_files(&files, context).await {
        if let Err(e) = object_table::remove_upload(&file_uuid) {
            log::error!("Failed to remove stale upload {file_uuid}: {e}");
        }
    }
}

/// Converts an entry into the response of a direct entry of a directory.
///
/// # Arguments
///
/// * `entry` - The entry from the database
/// * `parent_path` - Path of the directory of the entry
/// * `public_url` - Public address of the entry, if it is public
///
/// # Returns
///
/// The response of the entry
fn basic_resp(
    entry: &ObjectEntry,
    parent_path: &str,
    public_url: Option<String>,
) -> ObjectBasicResp {
    ObjectBasicResp {
        uuid: entry.uuid,
        name: entry.name.clone(),
        path: child_path(parent_path, &entry.name),
        is_directory: entry.is_directory,
        is_public: entry.is_public,
        public_url,
        file_size: entry.file_size as u64,
        content_type: entry.content_type.clone(),
        updated_at: entry.updated_at,
    }
}

/// Converts an entry into its response.
///
/// # Arguments
///
/// * `entry` - The entry from the database, None for the root
/// * `path` - Path of the entry
/// * `context` - User-context of the request, whose project is listed
///
/// # Returns
///
/// The response with the direct entries of a directory and the public addresses
async fn object_resp(
    entry: Option<&ObjectEntry>,
    path: &str,
    context: &UserContext,
) -> Result<ObjectResp, ErrorResponse> {
    let is_directory = entry.is_none_or(|e| e.is_directory);
    let children = if is_directory {
        let directory = entry.map_or(Uuid::nil(), |e| e.uuid);
        object_table::list_entries(&directory, context)
            .map_err(|e| map_object_read_error(e, context))?
    } else {
        Vec::new()
    };

    // an entry is public, if it or one of its parents is public, which also applies to the
    // entries of a directory
    let entry_public = match entry {
        Some(entry) => {
            entry.is_public
                || object_table::is_in_public_directory(entry, context)
                    .map_err(|e| map_object_read_error(e, context))?
        }
        None => false,
    };
    let any_public = entry_public || children.iter().any(|child| child.is_public);
    let public_address = if any_public {
        Some(get_public_address(Some(context)).await?)
    } else {
        None
    };
    let url_of = |public: bool, entry_path: &str| {
        public_address
            .as_ref()
            .filter(|_| public)
            .map(|address| public_url(address, &context.project_id, entry_path))
    };

    let entries = children
        .iter()
        .map(|child| {
            let public = entry_public || child.is_public;
            basic_resp(child, path, url_of(public, &child_path(path, &child.name)))
        })
        .collect();

    let Some(entry) = entry else {
        // the root is no entry of the database, so it has no own metadata
        return Ok(ObjectResp {
            uuid: Uuid::nil(),
            name: String::new(),
            path: "/".to_string(),
            is_directory: true,
            is_public: false,
            public_url: None,
            file_size: 0,
            content_type: String::new(),
            entries,
            created_by: String::new(),
            created_at: Utc::now(),
            updated_by: String::new(),
            updated_at: Utc::now(),
        });
    };
    Ok(ObjectResp {
        uuid: entry.uuid,
        name: entry.name.clone(),
        path: path.to_string(),
        is_directory: entry.is_directory,
        is_public: entry.is_public,
        public_url: url_of(entry_public, path),
        file_size: entry.file_size as u64,
        content_type: entry.content_type.clone(),
        entries,
        created_by: entry.created_by.clone(),
        created_at: entry.created_at,
        updated_by: entry.updated_by.clone(),
        updated_at: entry.updated_at,
    })
}

/// Returns the key, with which a new file is encrypted.
///
/// # Arguments
///
/// * `key_type` - The kind of the key
/// * `context` - User-context of the request
///
/// # Returns
///
/// The key together with the secret of the project for the key-type `PROJECT`
async fn new_file_key(
    key_type: ObjectKeyType,
    context: &UserContext,
) -> Result<(Secret, Option<Uuid>), ErrorResponse> {
    match key_type {
        ObjectKeyType::Public => Ok((public_key()?, None)),
        ObjectKeyType::Project => {
            let (secret_uuid, secret) = get_project_key(context).await?;
            Ok((secret, Some(secret_uuid)))
        }
    }
}

/// Re-encrypts a file with another key and stores it under a new `file_uuid` on an onsen.
///
/// The file is only switched to the new content, when it is completely stored, so a failure
/// leaves the file unchanged. The temporary files are always removed.
///
/// # Arguments
///
/// * `entry` - The file
/// * `key_type` - The key, with which the file is encrypted afterwards
/// * `context` - User-context of the request
///
/// # Returns
///
/// `Ok(())`, if the file is encrypted with the new key
async fn reencrypt_file(
    entry: &ObjectEntry,
    key_type: ObjectKeyType,
    context: &UserContext,
) -> Result<(), ErrorResponse> {
    let old = object_table::stored_file_of(entry).ok_or_else(|| {
        map_internal_error(
            "re-encrypt file",
            format!("invalid key-type of object {}", entry.uuid),
            Some(context),
        )
    })?;
    if old.key_type == key_type {
        return Ok(());
    }

    let file_uuid = Uuid::new_v4();
    let temp_dir = download_object_file_v1_0::TempDir(format!(
        "{}/{file_uuid}",
        config::CONFIG.storage.tempfile_location
    ));
    ainari_api::common_functions::create_directory_api(&temp_dir.0, Some(context)).await?;
    let encrypted_path = format!("{}/old.bin", temp_dir.0);
    let decrypted_path = format!("{}/decrypted.bin", temp_dir.0);
    let reencrypted_path = format!("{}/new.bin", temp_dir.0);

    // decrypt the old content completely, so also its tag is checked
    download_object_file(
        &old.onsen_address,
        &config::INTERNAL_API_KEY,
        &old.file_uuid,
        &encrypted_path,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    let old_key = get_file_key(&old, context).await?;
    decrypt_file(&encrypted_path, &decrypted_path, &old_key)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    let (new_key, secret_uuid) = new_file_key(key_type, context).await?;
    encrypt_file(&decrypted_path, &reencrypted_path, &new_key)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    let onsen = select_onsen(context)?;
    let upload = ObjectUploadEntry {
        uuid: file_uuid,
        project_id: context.project_id.clone(),
        file_size: old.file_size,
        onsen_address: onsen.address.clone(),
        created_at: Utc::now(),
    };
    object_table::add_reencryption(upload, context)
        .map_err(|e| map_db_write_error("register re-encryption", e, Some(context)))?;

    let stored = async {
        upload_object_file(
            &onsen.address,
            &context.token,
            &config::INTERNAL_API_KEY,
            &file_uuid,
            &reencrypted_path,
            config::CONFIG.skip_tls_verification,
        )
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
        let file = StoredFile {
            file_uuid,
            onsen_address: onsen.address.clone(),
            key_type,
            secret_uuid,
            ..old.clone()
        };
        object_table::switch_file(&entry.uuid, &old.file_uuid, &file, context)
            .map_err(|e| map_object_db_error("switch re-encrypted file", e, context))
    }
    .await;

    match stored {
        Ok(()) => {
            delete_files(&[(old.onsen_address, old.file_uuid)], context).await;
            Ok(())
        }
        Err(e) => {
            delete_files(&[(onsen.address, file_uuid)], context).await;
            if let Err(e) = object_table::remove_upload(&file_uuid) {
                log::error!("Failed to remove failed re-encryption {file_uuid}: {e}");
            }
            Err(e)
        }
    }
}

/// Re-encrypts all files of an entry and below it, whose encryption doesn't match their public
/// access. It is done after the public access or the directory of an entry changed.
///
/// All files are tried, also if one fails, and a repeated call only re-encrypts the remaining
/// files. Afterwards the secret of the project is removed, if no file uses it anymore.
///
/// # Arguments
///
/// * `entry_uuid` - The UUID of the entry
/// * `context` - User-context of the request
///
/// # Returns
///
/// `Ok(())`, if all files have the right key, otherwise the first error
async fn sync_encryption(entry_uuid: &Uuid, context: &UserContext) -> Result<(), ErrorResponse> {
    let files = object_table::files_with_wrong_key(entry_uuid, context)
        .map_err(|e| map_object_read_error(e, context))?;

    let mut result = Ok(());
    for (file, key_type) in &files {
        if let Err(e) = reencrypt_file(file, *key_type, context).await {
            log::error!("Failed to re-encrypt object {}: {e:?}", file.uuid);
            if result.is_ok() {
                result = Err(e);
            }
        }
    }
    remove_unused_project_key(context).await;
    result
}

/// Selects the key of a new file by the public access of its path.
///
/// # Arguments
///
/// * `path` - Absolute path of the new file
/// * `context` - User-context of the request
///
/// # Returns
///
/// `PUBLIC`, if an existing parent or the replaced file is public, otherwise `PROJECT`
fn key_type_of_new_file(path: &str, context: &UserContext) -> Result<ObjectKeyType, ErrorResponse> {
    let segments = parse_path(path)?;
    let public = object_table::is_public_target(&segments, context)
        .map_err(|e| map_object_read_error(e, context))?;
    Ok(if public {
        ObjectKeyType::Public
    } else {
        ObjectKeyType::Project
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_public_url() {
        assert_eq!(
            public_url("http://ryokan/", "my project", "/dir/a b+c%.txt"),
            "http://ryokan/v1alpha/public/my%20project/dir/a%20b%2Bc%25.txt"
        );
        assert_eq!(
            public_url("http://ryokan", "p", "/ü/x-y_z~.1"),
            "http://ryokan/v1alpha/public/p/%C3%BC/x-y_z~.1"
        );
    }
}
