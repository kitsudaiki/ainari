// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use uuid::Uuid;
use validator::Validate;

use crate::config;
use crate::core::object_path::onsen_file_path;
use crate::database::image_table;
use crate::database::object_table;
use crate::onsen_functions::select_onsen;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::backup_structs::*;
use ainari_api_structs::image_structs::ImageStatus;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::storage;
use ainari_common::error::AinariError;

#[api_operation(
    tag = "backup",
    summary = "Copy file of backup",
    description = r###"Copy a file between the package of a backup and the normal onsens.

The file is streamed chunk by chunk from the source-onsen to the target-onsen, without storing it in
ryokan. If the copy fails, the incomplete copy is deleted again.

- `INTO_BACKUP`: the file of the `READY` image `resource_uuid` (resource `IMAGE`) or of the
  object store with the `file_uuid` `resource_uuid` (resource `OBJECT`) is copied unchanged into
  the package under `path`. The package must be in the state `CREATING`.
- `OUT_OF_BACKUP`: the file `path` of the package is copied to a normal onsen under
  `images/<resource_uuid>` (resource `IMAGE`) or `objects/<xx>/<resource_uuid>` (resource
  `OBJECT`), where it can be imported afterwards. The UUID must not be used by any image or file
  of the object store yet and the package must be in the state `READY`, so it stays untouched.

This is an internal call, which is protected by the internal api-key."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn copy_backup_file_internal(
    backup_uuid: Path<Uuid>,
    body: Json<BackupCopyReq>,
    context: UserContext,
) -> Result<Json<BackupCopyResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    super::check_package_path(&body.path)?;
    // both directions write a new file
    if context.is_read_only() {
        return Err(permission_denied_response());
    }

    let backup = super::get_backup_entry(&backup_uuid, &context)?;
    let backup_host = super::get_backup_host(&backup, &context)?;
    let package_file = format!("{}/{}", backup.directory_path, body.path);

    let (source_address, source_path, target_address, target_path) = match body.direction {
        BackupCopyDirection::IntoBackup => {
            super::check_backup_status(&backup, BackupStatus::Creating, "copying a file into it")?;

            let (address, path) = source_of(&body, &context)?;
            (address, path, backup_host.address, package_file)
        }
        BackupCopyDirection::OutOfBackup => {
            super::check_backup_status(&backup, BackupStatus::Ready, "copying a file out of it")?;

            let target_path = target_path_of(&body, &context)?;
            let target_host = select_onsen(&context)?;
            (
                backup_host.address,
                package_file,
                target_host.address,
                target_path,
            )
        }
    };

    let size = storage::copy_file(
        &source_address,
        &source_path,
        &target_address,
        &target_path,
        &context.token,
        &config::INTERNAL_API_KEY,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| match e {
        AinariError::NotFound(_) => ErrorResponse::NotFound(format!(
            "File '{source_path}' not found on onsen '{source_address}'."
        )),
        e => map_ainari_error_to_api_response(e, Some(&context)),
    })?;

    Ok(Json(BackupCopyResp {
        onsen_address: target_address,
        file_path: target_path,
        size,
    }))
}

/// Returns the location of the file, which is copied into the package.
///
/// # Arguments
///
/// * `body` - The request of the copy
/// * `context` - User-context of the request
///
/// # Returns
///
/// The address of the onsen and the path of the file of the `READY` image or of the file of the
/// object store, or `404`/`409`, if it doesn't exist or is not ready
fn source_of(
    body: &BackupCopyReq,
    context: &UserContext,
) -> Result<(String, String), ErrorResponse> {
    let uuid = &body.resource_uuid;
    match body.resource {
        BackupResource::Image => {
            let image = image_table::get_image(uuid, context)
                .map_err(|e| map_db_uuid_get_delete_error("image", uuid, e, Some(context)))?;
            if image.image_status != ImageStatus::Ready.as_str() {
                return Err(ErrorResponse::Conflict(format!(
                    "Image with UUID '{uuid}' is not ready."
                )));
            }
            Ok((image.onsen_address, image.file_path))
        }
        BackupResource::Object => {
            let object = object_table::find_object_by_file_uuid(uuid, context)
                .map_err(|e| map_db_uuid_get_delete_error("object-file", uuid, e, Some(context)))?;
            Ok((object.onsen_address, onsen_file_path(&object.file_uuid)))
        }
    }
}

/// Returns the path on the normal onsen, where a file of the package is copied to.
///
/// # Arguments
///
/// * `body` - The request of the copy
/// * `context` - User-context of the request
///
/// # Returns
///
/// The path of the new image or file of the object store, or `409`, if its UUID is already used
fn target_path_of(body: &BackupCopyReq, context: &UserContext) -> Result<String, ErrorResponse> {
    let uuid = &body.resource_uuid;
    let (is_taken, path) = match body.resource {
        BackupResource::Image => (
            image_table::is_uuid_taken(uuid)
                .map_err(|e| map_db_list_error("images", e, Some(context)))?,
            format!("images/{uuid}"),
        ),
        BackupResource::Object => (
            object_table::is_file_uuid_taken(uuid)
                .map_err(|e| map_db_list_error("objects", e, Some(context)))?,
            onsen_file_path(uuid),
        ),
    };
    if is_taken {
        return Err(ErrorResponse::Conflict(format!(
            "The UUID '{uuid}' is already used."
        )));
    }
    Ok(path)
}
