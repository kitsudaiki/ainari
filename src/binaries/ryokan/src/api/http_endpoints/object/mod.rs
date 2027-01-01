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
pub mod move_object_v1_0;
pub mod upload_object_file_v1_0;

use std::collections::BTreeMap;

use chrono::{TimeDelta, Utc};
use uuid::Uuid;

use crate::config;
use crate::core::object_path::child_path;
use crate::database::object_table::{
    self, ObjectDbError, ObjectEntry, ObjectLimits, ObjectStoreEntry, StoredFile,
};

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::object_structs::*;
use ainari_api_structs::secret_structs::SECRET_OWNER_OBJECT_STORE;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::object_storage::delete_object_files;
use ainari_clients::quota::get_quota;
use ainari_clients::secret::{delete_secret, get_secret_payload};
use ainari_common::secret::Secret;

/// Uploads, which are older, broke off, so their files and rows are removed. It is much longer
/// than an upload of the maximum size takes, so no running upload is removed.
const STALE_UPLOAD_AGE: TimeDelta = TimeDelta::hours(24);

/// Maximum number of files, which are deleted with one request on an onsen
const MAX_FILES_PER_DELETE: usize = 1000;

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
async fn remove_secrets(secrets: &[Uuid], context: &UserContext) {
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
        (ObjectKeyType::Public, _) => config::CONFIG
            .object_store
            .public_file_key
            .clone()
            .ok_or_else(|| {
                map_internal_error(
                    "read public file",
                    "'object_store.public_file_key' is not set",
                    Some(context),
                )
            }),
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
async fn delete_files(files: &[(String, Uuid)], context: &UserContext) -> Vec<Uuid> {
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
///
/// # Returns
///
/// The response of the entry
fn basic_resp(entry: &ObjectEntry, parent_path: &str) -> ObjectBasicResp {
    ObjectBasicResp {
        uuid: entry.uuid,
        name: entry.name.clone(),
        path: child_path(parent_path, &entry.name),
        is_directory: entry.is_directory,
        is_public: entry.is_public,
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
/// The response with the direct entries of a directory
fn object_resp(
    entry: Option<&ObjectEntry>,
    path: &str,
    context: &UserContext,
) -> Result<ObjectResp, ErrorResponse> {
    let is_directory = entry.is_none_or(|e| e.is_directory);
    let entries = if is_directory {
        let directory = entry.map_or(Uuid::nil(), |e| e.uuid);
        object_table::list_entries(&directory, context)
            .map_err(|e| map_object_read_error(e, context))?
            .iter()
            .map(|child| basic_resp(child, path))
            .collect()
    } else {
        Vec::new()
    };

    let Some(entry) = entry else {
        // the root is no entry of the database, so it has no own metadata
        return Ok(ObjectResp {
            uuid: Uuid::nil(),
            name: String::new(),
            path: "/".to_string(),
            is_directory: true,
            is_public: false,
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
        file_size: entry.file_size as u64,
        content_type: entry.content_type.clone(),
        entries,
        created_by: entry.created_by.clone(),
        created_at: entry.created_at,
        updated_by: entry.updated_by.clone(),
        updated_at: entry.updated_at,
    })
}
