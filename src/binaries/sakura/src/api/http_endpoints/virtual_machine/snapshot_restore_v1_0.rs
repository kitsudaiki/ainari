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

use actix_web::web::{Json, Path};
use apistos::actix::CreatedJson;
use apistos::api_operation;
use uuid::Uuid;
use validator::Validate;

use crate::config;
use crate::core::processing::tasks::{
    CloudHypervisorVirtualMachineRestoreInfo, RestoreSource, Task, TaskMeta, TaskVariant,
};
use crate::database::task_table;
use crate::database::virtual_machine_table;
use crate::database::virtual_machine_table::VirtualMachineEntry;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::DiskType;
use ainari_api_structs::volume_structs::VolumeStatus;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::image::get_image;
use ainari_clients::volume_attachment::get_volume_internal;
use ainari_common::config::Endpoints;

#[api_operation(
    tag = "task",
    summary = "Create new snapshot-restore-task",
    description = r###"Create a new task, which resets the root-disk of an existing virtual_machine to
the state of a snapshot.

A local root-disk is reset with `image_uuid` to an image, which is marked as snapshot. A root-disk,
which is a volume, is reset with `volume_uuid` to an `AVAILABLE` snapshot-volume of the same
project. Exactly one of both has to be given, and it has to match the disk of the virtual_machine
(`400` otherwise).

The virtual_machine is shut down, while its root-disk is replaced, and booted again afterwards.
The snapshot-volume is not copied into the volume: it is copied within the onsen, while the
virtual_machine still runs, and the volume is switched to the copy. If the virtual_machine can't
be booted with the copy, it is booted with its old content again."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn snapshot_restore_task(
    body: Json<TaskSnapshotRestoreReq>,
    virtual_machine_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<CreatedJson<TaskResp>, ErrorResponse> {
    // validate incoming json
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let source = match (body.image_uuid, body.volume_uuid) {
        (Some(image_uuid), None) => RestoreSource::Image { image_uuid },
        (None, Some(volume_uuid)) => RestoreSource::Volume { volume_uuid },
        _ => {
            return Err(ErrorResponse::BadRequest(
                "Invalid input: exactly one of 'image_uuid' and 'volume_uuid' is required"
                    .to_string(),
            ));
        }
    };
    let resp = create_restore_task(
        &virtual_machine_uuid,
        source,
        TaskType::SnapshotRestore,
        |snapshot_uuid, virtual_machine_uuid| {
            format!(
                "Restore snapshot {snapshot_uuid} into virtual machine with UUID \
                 {virtual_machine_uuid}"
            )
        },
        &context,
    )
    .await?;
    Ok(CreatedJson(resp))
}

/// Creates a task, which replaces the root-disk of a virtual_machine with a snapshot.
///
/// It is shared by the restore of a snapshot and of the root-disk of a backup, which only differ
/// in the type and the description of their task.
///
/// # Arguments
///
/// * `virtual_machine_uuid` - The virtual_machine, whose root-disk is replaced
/// * `source` - The snapshot, which replaces the root-disk
/// * `task_type` - Type of the new task
/// * `description` - Creates the description of the task from the UUIDs of the snapshot and the
///   virtual_machine
/// * `context` - User-context of the request
///
/// # Returns
///
/// The new task, or `BadRequest`, if the source is no snapshot or doesn't match the disk of the
/// virtual_machine, `NotFound`, if the virtual_machine or the snapshot doesn't exist, and
/// `Conflict`, if the virtual_machine is migrated or the snapshot is not ready.
pub(super) async fn create_restore_task(
    virtual_machine_uuid: &Uuid,
    source: RestoreSource,
    task_type: TaskType,
    description: impl FnOnce(&Uuid, &Uuid) -> String,
    context: &UserContext,
) -> Result<TaskResp, ErrorResponse> {
    let task_uuid = Uuid::new_v4();

    // check if virtual_machine exist
    let virtual_machine_data =
        virtual_machine_table::get_virtual_machine(virtual_machine_uuid, context).map_err(|e| {
            map_db_uuid_get_delete_error("virtual_machine", virtual_machine_uuid, e, Some(context))
        })?;
    super::reject_migrating(&virtual_machine_data)?;

    let endpoints = get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;

    // check if the snapshot exist, matches the disk and is ready, so an invalid snapshot is
    // rejected before the task is queued
    let disk_type = super::disk_type_of(&virtual_machine_data, context)?;
    let snapshot_uuid = match (disk_type, source) {
        (DiskType::Local, RestoreSource::Image { image_uuid }) => {
            check_snapshot_image(&endpoints, &image_uuid, context).await?
        }
        (DiskType::Volume, RestoreSource::Volume { volume_uuid }) => {
            check_snapshot_volume(&endpoints, &virtual_machine_data, &volume_uuid, context).await?
        }
        (DiskType::Local, RestoreSource::Volume { .. }) => {
            return Err(ErrorResponse::BadRequest(
                "Invalid input: a virtual_machine with a local disk can only restore a \
                 snapshot-image"
                    .to_string(),
            ));
        }
        (DiskType::Volume, RestoreSource::Image { .. }) => {
            return Err(ErrorResponse::BadRequest(
                "Invalid input: a virtual_machine with a volume can only restore a \
                 snapshot-volume"
                    .to_string(),
            ));
        }
    };

    // prepare task-info
    let task_description = description(&snapshot_uuid, &virtual_machine_data.uuid);
    let info = CloudHypervisorVirtualMachineRestoreInfo {
        vm_uuid: virtual_machine_data.uuid,
        source,
        description: task_description.clone(),
        context: context.clone(),
    };

    // create new task, which is processed by the same worker-thread as all other tasks of the
    // virtual_machine, so the restore can not overtake its creation
    let task = Task {
        uuid: task_uuid,
        resouce_uuid: *virtual_machine_uuid,
        resource_type: TaskResourceType::VirtualMachine,
        description: task_description,
        info: TaskVariant::CloudHypervisorVirtualMachineRestore(info),
        session: crate::core::processing::task_session::TaskSession::default(),
        meta: TaskMeta::new(),
    };
    super::super::task::add_task(task, &task_type, context)
        .await
        .inspect_err(|e| log::error!("Creating a restore-task failed with error: {e}"))?;

    // get new created task from database to get additional information
    let task_data = task_table::get_task(&task_uuid, context)
        .map_err(|e| map_db_uuid_get_delete_error("task", &task_uuid, e, Some(context)))?;

    Ok(TaskResp {
        uuid: task_uuid,
        description: task_data.description,
        task_type: task_data.task_type,
        state: task_data.task_state,
        queued_at: task_data.queued_at,
        started_at: task_data.started_at,
        finished_at: task_data.finished_at,
        messages: task_data.messages,
        created_by: task_data.created_by,
    })
}

/// Checks, that an image exists, is a snapshot and is ready.
///
/// # Arguments
///
/// * `endpoints` - Endpoints of the other components
/// * `image_uuid` - The image, which is restored
/// * `context` - User-context of the request
///
/// # Returns
///
/// The UUID of the image, or `BadRequest`, if it is no snapshot, `NotFound`, if it doesn't exist,
/// and `Conflict`, if it is not ready.
async fn check_snapshot_image(
    endpoints: &Endpoints,
    image_uuid: &Uuid,
    context: &UserContext,
) -> Result<Uuid, ErrorResponse> {
    let image_resp = get_image(
        &endpoints.ryokan,
        &context.token,
        &config::INTERNAL_API_KEY,
        image_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    if !image_resp.is_snapshot {
        return Err(ErrorResponse::BadRequest(format!(
            "Image {} is not a snapshot and can not be restored.",
            image_resp.uuid
        )));
    }
    super::reject_image_not_ready(&image_resp)?;
    Ok(image_resp.uuid)
}

/// Checks, that a volume is an available snapshot-volume of the project of the request, and that
/// the volume of the virtual_machine can be restored.
///
/// # Arguments
///
/// * `endpoints` - Endpoints of the other components
/// * `virtual_machine_data` - The virtual_machine, whose volume is restored
/// * `snapshot_uuid` - The snapshot-volume, which is restored
/// * `context` - User-context of the request
///
/// # Returns
///
/// The UUID of the snapshot-volume, or `BadRequest`, if it is no snapshot, `NotFound`, if it
/// doesn't exist in the project, and `Conflict`, if one of the volumes is not ready.
async fn check_snapshot_volume(
    endpoints: &Endpoints,
    virtual_machine_data: &VirtualMachineEntry,
    snapshot_uuid: &Uuid,
    context: &UserContext,
) -> Result<Uuid, ErrorResponse> {
    let get_volume = async |volume_uuid: &Uuid| {
        get_volume_internal(
            &endpoints.ryokan,
            &context.token,
            &config::INTERNAL_API_KEY,
            volume_uuid,
            config::CONFIG.skip_tls_verification,
        )
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))
    };

    let snapshot = get_volume(snapshot_uuid).await?;
    if !snapshot.is_snapshot {
        return Err(ErrorResponse::BadRequest(format!(
            "Invalid input: volume {} is not a snapshot and can not be restored.",
            snapshot.uuid
        )));
    }
    if snapshot.volume_status != VolumeStatus::Available {
        return Err(ErrorResponse::Conflict(format!(
            "Snapshot-volume {} is {} and not AVAILABLE.",
            snapshot.uuid, snapshot.volume_status
        )));
    }

    // a volume, whose restore was interrupted, is finished by the task, so it can be restored
    // again
    let volume_uuid = virtual_machine_data.volume_uuid.ok_or_else(|| {
        ErrorResponse::Conflict(format!(
            "Virtual_machine '{}' has no volume yet.",
            virtual_machine_data.uuid
        ))
    })?;
    let volume = get_volume(&volume_uuid).await?;
    let usable = matches!(
        volume.volume_status,
        VolumeStatus::InUse | VolumeStatus::Restoring
    );
    if !usable || volume.attached_vm_uuid != Some(virtual_machine_data.uuid) {
        return Err(ErrorResponse::Conflict(format!(
            "Volume {volume_uuid} is {} and not in use by virtual_machine '{}'.",
            volume.volume_status, virtual_machine_data.uuid
        )));
    }
    if snapshot.size > volume.size {
        return Err(ErrorResponse::Conflict(format!(
            "Snapshot-volume {} has {} GiB and doesn't fit into volume {volume_uuid} with {} \
             GiB.",
            snapshot.uuid, snapshot.size, volume.size
        )));
    }
    Ok(snapshot.uuid)
}
