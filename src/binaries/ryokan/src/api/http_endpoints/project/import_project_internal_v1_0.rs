// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;
use chrono::Utc;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path as FilePath};
use uuid::Uuid;
use validator::Validate;

use crate::api::http_endpoints::object::{delete_files, remove_secrets};
use crate::config;
use crate::core::object_path::{MAX_DEPTH, check_name};
use crate::database::host_table;
use crate::database::image_table::{self, ImageEntry};
use crate::database::object_table::{self, ObjectImportEntry};

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::image_structs::ImageStatus;
use ainari_api_structs::imports::{
    ImportedResource, ObjectImportResult, RyokanObjectImport, RyokanProjectImportReq,
    RyokanProjectImportResp,
};
use ainari_api_structs::object_structs::ObjectKeyType;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::storage;

/// Directory on the onsen, which contains the files of the images.
const IMAGE_DIRECTORY: &str = "images";

#[api_operation(
    tag = "project",
    summary = "Import project",
    description = r###"Import the images, snapshots and the object store of a project from a backup.

The files of the images must already be copied to a normal onsen, for example with
`POST /v1alpha/backup/{backup_uuid}/copy/internal`. Each image is registered as `READY` with the
location of its copy (`onsen_address` and `file_path` within `images/`). A backup-target or an
unknown onsen is rejected with `400`.

The images keep their UUIDs, unless the `id_map` gives them a new one, which is also applied to
their secrets. A UUID, which is used by another project, is rejected with `409`. An existing
image of the project with the same UUID is rejected with `409`, unless `force` is set, which
overwrites it and deletes its old file, if the location changed. All conflicts are checked, before
anything is changed. The quota of the project is not checked here.
Users, which are not admin, can only import into their own project.

The files of the object store must already be copied to a normal onsen under their new `file_uuid`.
The entries of the object store are matched by their path and always get new UUIDs. Directories
are merged with existing directories of the same path. Without `force` an existing entry with the
same path is kept and the entry of the backup is skipped together with its content; with `force`
it is replaced. With `prune` the entries, which are not part of the backup, are deleted. The
object store is imported in one transaction. Afterwards the files and secrets, which are not used
anymore, are deleted. If the project has no object store yet, the secret of the backup becomes
its secret. The `id_map` is applied to the secrets of the object store.

This is an internal call, which is protected by the internal api-key."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 409,
    error_code = 500
)]
pub async fn import_project_internal(
    project_id: Path<String>,
    body: Json<RyokanProjectImportReq>,
    context: UserContext,
) -> Result<Json<RyokanProjectImportResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;
    check_project_access(&project_id, &context)?;
    if context.is_read_only() {
        return Err(permission_denied_response());
    }
    let new_uuid = |uuid: &Uuid| *body.id_map.get(uuid).unwrap_or(uuid);

    // check the locations of all files first
    for import in &body.images {
        check_image_location(&import.onsen_address, &import.file_path, &context)?;
    }
    let objects = match &body.objects {
        Some(objects) => Some(order_objects(objects, &context)?),
        None => None,
    };

    // check all conflicts, before anything is changed
    let image_uuids: Vec<Uuid> = body
        .images
        .iter()
        .map(|i| new_uuid(&i.image.uuid))
        .collect();
    check_unique_uuids(&image_uuids)?;
    let mut existing_images = Vec::new();
    for uuid in &image_uuids {
        let existing = image_table::find_image(uuid)
            .map_err(|e| map_db_list_error("images", e, Some(&context)))?;
        check_import_target(
            existing.as_ref().map(|image| image.project_id.as_str()),
            &project_id,
            body.force,
            "Image",
            uuid,
        )?;
        existing_images.push(existing);
    }

    let mut imported = Vec::new();
    for ((import, uuid), existing) in body.images.iter().zip(image_uuids).zip(existing_images) {
        let image = &import.image;
        image_table::put_image(ImageEntry {
            uuid,
            name: image.name.clone(),
            onsen_address: import.onsen_address.clone(),
            file_path: import.file_path.clone(),
            file_type: image.file_type.clone(),
            file_size: i64::try_from(image.file_size).unwrap_or(i64::MAX),
            image_status: ImageStatus::Ready.to_string(),
            secret_uuid: new_uuid(&image.secret_uuid),
            is_snapshot: image.is_snapshot,
            owner_id: context.user_id.clone(),
            project_id: project_id.clone(),
            created_at: Utc::now(),
            created_by: context.user_id.clone(),
            updated_at: Utc::now(),
            updated_by: context.user_id.clone(),
        })
        .map_err(|e| {
            map_db_write_error(
                &format!("import image with UUID '{uuid}'"),
                e,
                Some(&context),
            )
        })?;

        // the file of the overwritten image is not used anymore. A failure is only logged,
        // because the image itself was already imported.
        if let Some(old) = &existing
            && (old.onsen_address != import.onsen_address || old.file_path != import.file_path)
            && let Err(e) = storage::delete_file(
                &old.onsen_address,
                &context.token,
                &config::INTERNAL_API_KEY,
                &old.file_path,
                config::CONFIG.skip_tls_verification,
            )
            .await
        {
            log::warn!("Failed to delete the old file of the overwritten image '{uuid}': {e}");
        }

        imported.push(ImportedResource {
            source_uuid: image.uuid,
            uuid,
            overwritten: existing.is_some(),
        });
    }

    let objects = match objects {
        Some(objects) => Some(import_objects(&project_id, &body, &objects, &context).await?),
        None => None,
    };

    Ok(Json(RyokanProjectImportResp {
        project_id: project_id.clone(),
        images: imported,
        objects,
    }))
}

/// Imports the object store of a backup and deletes the files and secrets, which are not used
/// anymore afterwards.
///
/// # Arguments
///
/// * `project_id` - The project
/// * `body` - The request of the import with the options and the `id_map`
/// * `objects` - The entries of the backup, the parents before their content
/// * `context` - User-context of the request
///
/// # Returns
///
/// The numbers of the imported, replaced, skipped and pruned entries
async fn import_objects(
    project_id: &str,
    body: &RyokanProjectImportReq,
    objects: &[&RyokanObjectImport],
    context: &UserContext,
) -> Result<ObjectImportResult, ErrorResponse> {
    let new_uuid = |uuid: &Uuid| *body.id_map.get(uuid).unwrap_or(uuid);
    let entries: Vec<ObjectImportEntry> = objects
        .iter()
        .map(|import| {
            let mut object = import.object.clone();
            object.secret_uuid = object.secret_uuid.as_ref().map(new_uuid);
            ObjectImportEntry {
                object,
                onsen_address: import.onsen_address.clone(),
                file_uuid: import.file_uuid,
            }
        })
        .collect();

    let outcome = object_table::import_objects(
        project_id,
        &entries,
        body.object_secret_uuid.as_ref().map(new_uuid),
        body.force,
        body.prune,
        context,
    )
    .map_err(|e| map_db_write_error("import object store", e, Some(context)))?;

    // the object store is already imported, so the failures of the cleanup are only logged
    let deleted = delete_files(&outcome.unused_files, context).await;
    if deleted.len() != outcome.unused_files.len() {
        log::warn!(
            "Failed to delete {} unused files of the object store of project '{project_id}'",
            outcome.unused_files.len() - deleted.len()
        );
    }
    remove_secrets(&outcome.unused_secrets, context).await;

    Ok(outcome.result)
}

/// Checks the entries of the object store of a backup and sorts them, so every directory comes
/// before its content.
///
/// # Arguments
///
/// * `objects` - The entries of the backup
/// * `context` - User-context of the request
///
/// # Returns
///
/// The sorted entries, or `400`, if the tree is invalid: a parent is missing or no directory,
/// a name is invalid or used twice within a directory, the tree is too deep or has a cycle, or a
/// file has no valid location or key
fn order_objects<'a>(
    objects: &'a [RyokanObjectImport],
    context: &UserContext,
) -> Result<Vec<&'a RyokanObjectImport>, ErrorResponse> {
    let invalid = |msg: String| ErrorResponse::BadRequest(msg);

    let mut by_uuid: HashMap<Uuid, &RyokanObjectImport> = HashMap::new();
    let mut names: HashSet<(Uuid, &str)> = HashSet::new();
    let mut checked_onsens: HashSet<&str> = HashSet::new();
    for import in objects {
        let object = &import.object;
        check_name(&object.name)?;
        if by_uuid.insert(object.uuid, import).is_some() || object.uuid.is_nil() {
            return Err(invalid(format!(
                "The object '{}' is not unique.",
                object.uuid
            )));
        }
        if !names.insert((object.parent_uuid, object.name.as_str())) {
            return Err(invalid(format!(
                "The name '{}' is used twice within a directory.",
                object.name
            )));
        }
        if object.is_directory {
            continue;
        }
        let valid_key = match object.key_type {
            Some(ObjectKeyType::Project) => object.secret_uuid.is_some(),
            Some(ObjectKeyType::Public) => true,
            None => false,
        };
        if !valid_key || import.file_uuid.is_nil() {
            return Err(invalid(format!(
                "The file '{}' has no valid key or file_uuid.",
                object.uuid
            )));
        }
        if checked_onsens.insert(import.onsen_address.as_str()) {
            check_onsen(&import.onsen_address, context)?;
        }
    }

    // breadth-first from the root, so every parent is placed before its content and entries,
    // which are not reachable from the root, are detected
    let mut children: BTreeMap<Uuid, Vec<&RyokanObjectImport>> = BTreeMap::new();
    for import in objects {
        children
            .entry(import.object.parent_uuid)
            .or_default()
            .push(import);
    }
    let mut ordered = Vec::with_capacity(objects.len());
    let mut level = vec![Uuid::nil()];
    let mut depth = 0;
    while !level.is_empty() {
        let mut next = Vec::new();
        for parent in level {
            for import in children.remove(&parent).unwrap_or_default() {
                if import.object.is_directory {
                    next.push(import.object.uuid);
                }
                ordered.push(import);
            }
        }
        if !next.is_empty() {
            depth += 1;
        }
        if depth > MAX_DEPTH {
            return Err(invalid(format!(
                "The object store has more than {MAX_DEPTH} levels."
            )));
        }
        level = next;
    }
    if ordered.len() != objects.len() {
        return Err(invalid(
            "The object store has entries, whose parent is missing or no directory.".to_string(),
        ));
    }
    Ok(ordered)
}

/// Checks, that an onsen is registered and no backup-target, so it can store imported files.
///
/// # Arguments
///
/// * `onsen_address` - Address of the onsen
/// * `context` - User-context of the request
///
/// # Returns
///
/// `Ok(())`, or `400`, if the onsen is unknown or a backup-target
fn check_onsen(onsen_address: &str, context: &UserContext) -> Result<(), ErrorResponse> {
    match host_table::get_host_by_address(&onsen_address.to_string(), context) {
        Ok(host) if !host.is_backup_target => Ok(()),
        Ok(_) => Err(ErrorResponse::BadRequest(format!(
            "Onsen '{onsen_address}' is a backup-target and can't store images or objects."
        ))),
        Err(ainari_common::enums::DbError::NotFound) => Err(ErrorResponse::BadRequest(format!(
            "Onsen '{onsen_address}' is not registered."
        ))),
        Err(e) => Err(map_db_id_get_delete_error(
            "onsen-host",
            onsen_address,
            e,
            Some(context),
        )),
    }
}

/// Checks the location of the file of an imported image.
///
/// # Arguments
///
/// * `onsen_address` - Address of the onsen, which stores the file
/// * `file_path` - Path of the file on the onsen
/// * `context` - User-context of the request
///
/// # Returns
///
/// * `Ok(())` - The file is within `images/` of a registered onsen, which is no backup-target
/// * `Err(ErrorResponse::BadRequest)` - The location is invalid
fn check_image_location(
    onsen_address: &str,
    file_path: &str,
    context: &UserContext,
) -> Result<(), ErrorResponse> {
    if !is_image_path(file_path) {
        return Err(ErrorResponse::BadRequest(format!(
            "'{file_path}' is no valid path of a file within '{IMAGE_DIRECTORY}/'."
        )));
    }
    check_onsen(onsen_address, context)
}

/// Checks, that a path points to a file within the directory of the images.
fn is_image_path(file_path: &str) -> bool {
    let components: Vec<Component> = FilePath::new(file_path).components().collect();
    components.len() >= 2
        && components[0] == Component::Normal(IMAGE_DIRECTORY.as_ref())
        && components
            .iter()
            .all(|component| matches!(component, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::http_endpoints::project::export_project_internal_v1_0::export_project_internal;
    use crate::database::db_handle;
    use crate::database::host_table::HostEntry;
    use ainari_api_structs::exports::{ImageExport, ObjectExport, RyokanProjectExport};
    use ainari_api_structs::imports::RyokanImageImport;
    use ainari_common::enums::ProjectRole;
    use diesel::prelude::*;
    use serial_test::serial;
    use std::collections::BTreeMap;

    fn context(project: &str, is_admin: bool, role: ProjectRole) -> UserContext {
        UserContext {
            token: "".to_string(),
            user_id: "test-user".to_string(),
            project_id: project.to_string(),
            is_admin: is_admin.to_string(),
            project_role: role.to_string(),
        }
    }

    fn new_project() -> String {
        format!("test-project-{}", Uuid::new_v4())
    }

    fn add_host(is_backup_target: bool) -> HostEntry {
        let host = HostEntry {
            uuid: Uuid::new_v4(),
            name: "onsen".to_string(),
            address: format!("http://{}:10426", Uuid::new_v4()),
            is_backup_target,
            backend_type: "LOCAL".to_string(),
            supports_volumes: false,
            created_at: Utc::now(),
            created_by: "admin".to_string(),
            updated_at: Utc::now(),
            updated_by: "admin".to_string(),
        };
        host_table::add_host(host.clone()).unwrap();
        host
    }

    fn add_image(project: &str, onsen: &str, status: ImageStatus, is_snapshot: bool) -> Uuid {
        let uuid = Uuid::new_v4();
        image_table::add_image(ImageEntry {
            uuid,
            name: "image".to_string(),
            onsen_address: onsen.to_string(),
            file_path: format!("images/{uuid}"),
            file_type: "qcow2".to_string(),
            file_size: 4096,
            image_status: status.to_string(),
            secret_uuid: Uuid::new_v4(),
            is_snapshot,
            owner_id: "test-user".to_string(),
            project_id: project.to_string(),
            created_at: Utc::now(),
            created_by: "test-user".to_string(),
            updated_at: Utc::now(),
            updated_by: "test-user".to_string(),
        })
        .unwrap();
        uuid
    }

    fn cleanup(projects: &[&str], hosts: &[&HostEntry]) {
        let mut conn = db_handle::DB_CONN.lock();
        for project in projects {
            use crate::database::image_table::images::dsl::*;
            let _ = diesel::delete(images.filter(project_id.eq(*project))).execute(&mut *conn);
        }
        for host in hosts {
            use crate::database::host_table::hosts::dsl::*;
            let _ =
                diesel::delete(hosts.filter(uuid.eq(host.uuid.to_string()))).execute(&mut *conn);
        }
    }

    async fn export(project: &str) -> RyokanProjectExport {
        export_project_internal(
            Path::from(project.to_string()),
            context(project, true, ProjectRole::Member),
        )
        .await
        .unwrap()
        .into_inner()
    }

    /// Imports the exported images like they were copied to the given onsen.
    async fn import(
        project: &str,
        images: &[ImageExport],
        onsen: &str,
        force: bool,
        id_map: BTreeMap<Uuid, Uuid>,
        context: &UserContext,
    ) -> Result<RyokanProjectImportResp, ErrorResponse> {
        let body = RyokanProjectImportReq {
            images: images
                .iter()
                .map(|image| RyokanImageImport {
                    image: image.clone(),
                    onsen_address: onsen.to_string(),
                    file_path: format!("images/{}", Uuid::new_v4()),
                })
                .collect(),
            objects: None,
            object_secret_uuid: None,
            force,
            prune: false,
            id_map,
        };
        import_project_internal(Path::from(project.to_string()), Json(body), context.clone())
            .await
            .map(|resp| resp.into_inner())
    }

    #[actix_rt::test]
    #[serial]
    async fn test_export_project() {
        let host = add_host(false);
        let project = new_project();
        let image = add_image(&project, &host.address, ImageStatus::Ready, false);
        let snapshot = add_image(&project, &host.address, ImageStatus::Ready, true);
        add_image(&project, &host.address, ImageStatus::Uploading, false);
        let other_project = new_project();
        add_image(&other_project, &host.address, ImageStatus::Ready, false);

        // only the complete images and snapshots of the project are exported
        let exported = export(&project).await;
        let uuids: Vec<Uuid> = exported.images.iter().map(|i| i.uuid).collect();
        assert_eq!(uuids.len(), 2);
        assert!(uuids.contains(&image) && uuids.contains(&snapshot));
        let exported_snapshot = exported.images.iter().find(|i| i.uuid == snapshot).unwrap();
        assert!(exported_snapshot.is_snapshot);
        assert_eq!(exported_snapshot.file_type, "qcow2");
        assert_eq!(exported_snapshot.file_size, 4096);

        // users can only export their own project
        let other = context(&other_project, false, ProjectRole::Admin);
        let result = export_project_internal(Path::from(project.clone()), other).await;
        assert!(matches!(result, Err(ErrorResponse::Forbidden(_))));

        cleanup(&[&project, &other_project], &[&host]);
    }

    #[actix_rt::test]
    #[serial]
    async fn test_round_trip_into_other_project() {
        let host = add_host(false);
        let source = new_project();
        let image = add_image(&source, &host.address, ImageStatus::Ready, true);
        let exported = export(&source).await;
        let secret = exported.images[0].secret_uuid;

        // the image and its secret get new UUIDs
        let target = new_project();
        let (new_image, new_secret) = (Uuid::new_v4(), Uuid::new_v4());
        let id_map = BTreeMap::from([(image, new_image), (secret, new_secret)]);
        let admin = context(&target, true, ProjectRole::Member);
        let resp = import(
            &target,
            &exported.images,
            &host.address,
            false,
            id_map,
            &admin,
        )
        .await
        .unwrap();
        assert_eq!(
            resp.images,
            vec![ImportedResource {
                source_uuid: image,
                uuid: new_image,
                overwritten: false,
            }]
        );

        let restored = image_table::find_image(&new_image).unwrap().unwrap();
        assert_eq!(restored.project_id, target);
        assert_eq!(restored.secret_uuid, new_secret);
        assert_eq!(restored.onsen_address, host.address);
        assert!(restored.file_path.starts_with("images/"));
        assert_eq!(restored.image_status, "READY");
        assert!(restored.is_snapshot);

        cleanup(&[&source, &target], &[&host]);
    }

    #[actix_rt::test]
    #[serial]
    async fn test_import_into_same_project() {
        let host = add_host(false);
        let project = new_project();
        let image = add_image(&project, &host.address, ImageStatus::Ready, false);
        let mut exported = export(&project).await;
        exported.images[0].name = "renamed".to_string();
        let context = context(&project, false, ProjectRole::Admin);
        let no_map = BTreeMap::new;

        // an existing image is only overwritten with force
        assert!(matches!(
            import(
                &project,
                &exported.images,
                &host.address,
                false,
                no_map(),
                &context
            )
            .await,
            Err(ErrorResponse::Conflict(_))
        ));
        let resp = import(
            &project,
            &exported.images,
            &host.address,
            true,
            no_map(),
            &context,
        )
        .await
        .unwrap();
        assert!(resp.images[0].overwritten);
        let overwritten = image_table::find_image(&image).unwrap().unwrap();
        assert_eq!(overwritten.name, "renamed");
        assert_ne!(overwritten.file_path, format!("images/{image}"));

        // a deleted image is imported again with its UUID, also without force
        assert!(image_table::delete_image(&image, &context).is_ok());
        let resp = import(
            &project,
            &exported.images,
            &host.address,
            false,
            no_map(),
            &context,
        )
        .await
        .unwrap();
        assert!(!resp.images[0].overwritten);
        assert!(image_table::find_image(&image).unwrap().is_some());

        cleanup(&[&project], &[&host]);
    }

    #[actix_rt::test]
    #[serial]
    async fn test_import_errors() {
        let host = add_host(false);
        let backup_target = add_host(true);
        let project = new_project();
        let image = add_image(&project, &host.address, ImageStatus::Ready, false);
        let exported = export(&project).await;
        let target = new_project();
        let admin = context(&target, true, ProjectRole::Member);
        let new_uuid = Uuid::new_v4();
        let id_map = || BTreeMap::from([(image, new_uuid)]);

        // the UUID of another project is never overwritten, also not with force
        assert!(matches!(
            import(
                &target,
                &exported.images,
                &host.address,
                true,
                BTreeMap::new(),
                &admin
            )
            .await,
            Err(ErrorResponse::Conflict(_))
        ));
        assert_eq!(
            image_table::find_image(&image).unwrap().unwrap().project_id,
            project
        );

        // files on a backup-target, an unknown onsen or outside of the images are rejected
        for onsen in [backup_target.address.as_str(), "http://unknown:10426"] {
            assert!(matches!(
                import(&target, &exported.images, onsen, false, id_map(), &admin).await,
                Err(ErrorResponse::BadRequest(_))
            ));
        }
        let body = RyokanProjectImportReq {
            images: vec![RyokanImageImport {
                image: exported.images[0].clone(),
                onsen_address: host.address.clone(),
                file_path: "backups/other/disk.enc".to_string(),
            }],
            objects: None,
            object_secret_uuid: None,
            force: false,
            prune: false,
            id_map: id_map(),
        };
        let result =
            import_project_internal(Path::from(target.clone()), Json(body), admin.clone()).await;
        assert!(matches!(result, Err(ErrorResponse::BadRequest(_))));

        // users can only import into their own project, observers not at all
        let member = context(&project, false, ProjectRole::Member);
        assert!(matches!(
            import(
                &target,
                &exported.images,
                &host.address,
                false,
                id_map(),
                &member
            )
            .await,
            Err(ErrorResponse::Forbidden(_))
        ));
        let observer = context(&target, false, ProjectRole::Observer);
        assert!(matches!(
            import(
                &target,
                &exported.images,
                &host.address,
                false,
                id_map(),
                &observer
            )
            .await,
            Err(ErrorResponse::Forbidden(_))
        ));
        assert!(image_table::find_image(&new_uuid).unwrap().is_none());

        cleanup(&[&project, &target], &[&host, &backup_target]);
    }

    /// Adds a file to the object store of a project, like an upload without the onsen.
    fn add_object_file(context: &UserContext, path: &str, onsen: &str) -> Uuid {
        let limits = object_table::ObjectLimits {
            max_object: 1000,
            max_bytes: 1 << 30,
        };
        let file_uuid = Uuid::new_v4();
        object_table::add_upload(
            object_table::ObjectUploadEntry {
                uuid: file_uuid,
                project_id: context.project_id.clone(),
                file_size: 3,
                onsen_address: onsen.to_string(),
                created_at: Utc::now(),
            },
            &limits,
            context,
        )
        .unwrap();
        let file = object_table::StoredFile {
            file_uuid,
            onsen_address: onsen.to_string(),
            file_size: 3,
            content_type: "text/plain".to_string(),
            key_type: ObjectKeyType::Project,
            secret_uuid: Some(Uuid::new_v4()),
        };
        let segments = crate::core::object_path::parse_path(path).unwrap();
        object_table::finish_upload(&segments, false, &file, &limits, context).unwrap();
        file_uuid
    }

    /// The entries of the export like they were copied to the given onsen.
    fn object_imports(exported: &RyokanProjectExport, onsen: &str) -> Vec<RyokanObjectImport> {
        exported
            .objects
            .iter()
            .map(|object| RyokanObjectImport {
                object: object.clone(),
                onsen_address: if object.is_directory {
                    String::new()
                } else {
                    onsen.to_string()
                },
                file_uuid: if object.is_directory {
                    Uuid::nil()
                } else {
                    Uuid::new_v4()
                },
            })
            .collect()
    }

    /// Imports the object store of a backup.
    async fn import_objects(
        project: &str,
        objects: Vec<RyokanObjectImport>,
        object_secret_uuid: Option<Uuid>,
        force: bool,
        prune: bool,
    ) -> Result<ObjectImportResult, ErrorResponse> {
        let body = RyokanProjectImportReq {
            images: Vec::new(),
            objects: Some(objects),
            object_secret_uuid,
            force,
            prune,
            id_map: BTreeMap::new(),
        };
        import_project_internal(
            Path::from(project.to_string()),
            Json(body),
            context(project, false, ProjectRole::Admin),
        )
        .await
        .map(|resp| resp.into_inner().objects.unwrap())
    }

    /// File-UUID of an entry of the object store, the nil-UUID for directories
    fn file_uuid_of(project: &str, path: &str) -> Option<Uuid> {
        let segments = crate::core::object_path::parse_path(path).unwrap();
        object_table::get_object_by_path(&segments, &context(project, false, ProjectRole::Admin))
            .unwrap()
            .map(|entry| entry.file_uuid)
    }

    #[actix_rt::test]
    #[serial]
    async fn test_import_objects() {
        let host = add_host(false);
        let source = new_project();
        let source_context = context(&source, false, ProjectRole::Admin);
        add_object_file(&source_context, "/docs/a", &host.address);
        add_object_file(&source_context, "/docs/new", &host.address);
        add_object_file(&source_context, "/other/x", &host.address);
        let exported = export(&source).await;
        assert_eq!(exported.objects.len(), 5);
        assert!(exported.object_secret_uuid.is_none());

        let target = new_project();
        let target_context = context(&target, false, ProjectRole::Admin);
        let old_a = add_object_file(&target_context, "/docs/a", &host.address);
        add_object_file(&target_context, "/docs/keep", &host.address);
        // the files of the backup are encrypted with the secret of its object store
        let project_secret = Uuid::new_v4();
        let mut imports = object_imports(&exported, &host.address);
        for import in imports.iter_mut().filter(|i| !i.object.is_directory) {
            import.object.secret_uuid = Some(project_secret);
        }

        // the directories are merged and the existing file is kept without force
        let result = import_objects(&target, imports.clone(), Some(project_secret), false, false)
            .await
            .unwrap();
        assert_eq!(
            result,
            ObjectImportResult {
                imported: 3,
                replaced: 0,
                skipped: 1,
                pruned: 0,
            }
        );
        assert_eq!(file_uuid_of(&target, "/docs/a"), Some(old_a));
        assert!(file_uuid_of(&target, "/other/x").is_some());
        // the project had no object store, so the one of the backup is used
        assert_eq!(
            object_table::get_object_store(&target)
                .unwrap()
                .map(|store| store.secret_uuid),
            Some(project_secret)
        );

        // with force the existing file is replaced, with prune the other files are deleted
        let result = import_objects(&target, imports, None, true, true)
            .await
            .unwrap();
        assert_eq!(result.replaced, 3);
        assert_eq!(result.pruned, 1);
        assert_ne!(file_uuid_of(&target, "/docs/a"), Some(old_a));
        assert!(file_uuid_of(&target, "/docs/keep").is_none());
        assert_eq!(object_table::count_objects_of_project(&target).unwrap(), 5);

        object_table::remove_object_store_of_project(&source);
        object_table::remove_object_store_of_project(&target);
        cleanup(&[&source, &target], &[&host]);
    }

    #[actix_rt::test]
    #[serial]
    async fn test_import_objects_replaces_directory_with_file() {
        let host = add_host(false);
        let source = new_project();
        add_object_file(
            &context(&source, false, ProjectRole::Admin),
            "/entry",
            &host.address,
        );
        let exported = export(&source).await;

        let target = new_project();
        add_object_file(
            &context(&target, false, ProjectRole::Admin),
            "/entry/inner",
            &host.address,
        );
        let imports = object_imports(&exported, &host.address);

        // without force the directory is kept, with force it is replaced with its content
        let result = import_objects(&target, imports.clone(), None, false, false)
            .await
            .unwrap();
        assert_eq!(result.skipped, 1);
        let result = import_objects(&target, imports, None, true, false)
            .await
            .unwrap();
        assert_eq!(result.replaced, 1);
        assert!(file_uuid_of(&target, "/entry/inner").is_none());
        assert_eq!(object_table::count_objects_of_project(&target).unwrap(), 1);

        object_table::remove_object_store_of_project(&source);
        object_table::remove_object_store_of_project(&target);
        cleanup(&[&source, &target], &[&host]);
    }

    #[actix_rt::test]
    #[serial]
    async fn test_import_invalid_objects() {
        let host = add_host(false);
        let backup_target = add_host(true);
        let source = new_project();
        add_object_file(
            &context(&source, false, ProjectRole::Admin),
            "/dir/file",
            &host.address,
        );
        let exported = export(&source).await;
        let target = new_project();
        let valid = object_imports(&exported, &host.address);
        let file_index = valid.iter().position(|i| !i.object.is_directory).unwrap();

        let mut missing_parent = valid.clone();
        missing_parent.retain(|import| !import.object.is_directory);
        let mut duplicate = valid.clone();
        duplicate.push(RyokanObjectImport {
            object: ObjectExport {
                uuid: Uuid::new_v4(),
                ..valid[file_index].object.clone()
            },
            ..valid[file_index].clone()
        });
        let mut cycle = valid.clone();
        let dir_index = 1 - file_index;
        cycle[dir_index].object.parent_uuid = cycle[file_index].object.uuid;
        let mut no_key = valid.clone();
        no_key[file_index].object.key_type = None;
        let on_backup_target = object_imports(&exported, &backup_target.address);
        let mut invalid_name = valid.clone();
        invalid_name[file_index].object.name = "..".to_string();

        for imports in [
            missing_parent,
            duplicate,
            cycle,
            no_key,
            on_backup_target,
            invalid_name,
        ] {
            assert!(matches!(
                import_objects(&target, imports, None, false, false).await,
                Err(ErrorResponse::BadRequest(_))
            ));
        }
        assert_eq!(object_table::count_objects_of_project(&target).unwrap(), 0);

        object_table::remove_object_store_of_project(&source);
        cleanup(&[&source, &target], &[&host, &backup_target]);
    }

    #[test]
    fn test_is_image_path() {
        assert!(is_image_path("images/abc"));
        assert!(is_image_path("images/sub/abc"));
        for path in [
            "images",
            "images/",
            "backups/x/disk.enc",
            "/images/abc",
            "images/../x",
            "./images/x",
            "",
        ] {
            assert!(!is_image_path(path), "{path}");
        }
    }
}
