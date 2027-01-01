// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;

use crate::database::image_table;
use crate::database::object_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::exports::{ImageExport, ObjectExport, RyokanProjectExport};
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "project",
    summary = "Export project",
    description = r###"Export the images, snapshots and the object store of a project for a backup.

Only the metadata is exported. The files are copied into the backup separately and their location
is not part of the export. Images, which are not `READY`, are skipped, because their file is not
complete, like the running uploads of the object store. Backups are not part of the export. Users, which are not admin, can only export their
own project.

This is an internal call, which is protected by the internal api-key."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 500
)]
pub async fn export_project_internal(
    project_id: Path<String>,
    context: UserContext,
) -> Result<Json<RyokanProjectExport>, ErrorResponse> {
    check_project_access(&project_id, &context)?;

    let images = image_table::list_ready_images_of_project(&project_id)
        .map_err(|e| map_db_list_error("images", e, Some(&context)))?;
    let objects = object_table::list_objects_of_project(&project_id)
        .map_err(|e| map_db_list_error("objects", e, Some(&context)))?;
    let object_store = object_table::get_object_store(&project_id)
        .map_err(|e| map_db_list_error("object stores", e, Some(&context)))?;

    Ok(Json(RyokanProjectExport {
        images: images
            .into_iter()
            .map(|image| ImageExport {
                uuid: image.uuid,
                name: image.name,
                file_type: image.file_type,
                file_size: image.file_size.max(0) as u64,
                is_snapshot: image.is_snapshot,
                secret_uuid: image.secret_uuid,
            })
            .collect(),
        objects: objects.iter().map(object_export).collect(),
        object_secret_uuid: object_store.map(|store| store.secret_uuid),
    }))
}

/// Converts a file or directory of the object store into its export.
///
/// # Arguments
///
/// * `entry` - The entry from the database
///
/// # Returns
///
/// The export of the entry
fn object_export(entry: &object_table::ObjectEntry) -> ObjectExport {
    let file = object_table::stored_file_of(entry);
    ObjectExport {
        uuid: entry.uuid,
        parent_uuid: entry.parent_uuid,
        name: entry.name.clone(),
        is_directory: entry.is_directory,
        is_public: entry.is_public,
        file_uuid: entry.file_uuid,
        file_size: entry.file_size.max(0) as u64,
        content_type: entry.content_type.clone(),
        key_type: file.as_ref().map(|file| file.key_type),
        secret_uuid: file.and_then(|file| file.secret_uuid),
    }
}
