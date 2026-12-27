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
    CloudHypervisorVirtualMachineSnapshotInfo, SnapshotKind, Task, TaskMeta, TaskVariant,
};
use crate::database::task_table;
use crate::database::virtual_machine_table;
use crate::database::virtual_machine_table::VirtualMachineEntry;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::DiskType;
use ainari_api_structs::volume_structs::{VolumeSnapshotInternalReq, VolumeStatus};
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::image::init_image_in_ryokan;
use ainari_clients::volume_attachment::{get_volume_internal, register_snapshot_volume};
use ainari_common::config::Endpoints;

#[api_operation(
    tag = "task",
    summary = "Create new snapshot-save-task",
    description = r###"Create a new task, which saves the root-disk of a virtual_machine as new snapshot.

The snapshot of a local root-disk is registered in ryokan as image, which is marked as snapshot,
before the task is queued, so the image-quota of the project is checked immediately. The task
encrypts the root-disk and uploads it into the onsen. With `secret_uuid`, the snapshot is
encrypted with this already existing secret of the omamori, instead of a new generated secret.

The snapshot of a root-disk, which is a volume, is a new volume with the size of the volume, which
is marked as snapshot and counts to the volume-quota of the project. The task copies the content
of the volume into it, both stay encrypted in the storage. The snapshot-volume always gets a new
generated secret, so `secret_uuid` is rejected with `400` for a root-disk, which is a volume.

The virtual_machine is only paused, while its root-disk is copied. Data, which was written shortly
before, can still be in the memory of the virtual_machine and is then missing in the snapshot.
Run `sync` inside the virtual_machine right before creating the snapshot."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn snapshot_save_task(
    body: Json<TaskSnapshotSaveReq>,
    virtual_machine_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<CreatedJson<TaskResp>, ErrorResponse> {
    // validate incoming json
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let task_uuid = Uuid::new_v4();
    let task_type = TaskType::SnapshotSave;

    // check if virtual_machine exist
    let virtual_machine_data = virtual_machine_table::get_virtual_machine(
        &virtual_machine_uuid,
        &context,
    )
    .map_err(|e| {
        map_db_uuid_get_delete_error("virtual_machine", &virtual_machine_uuid, e, Some(&context))
    })?;
    super::reject_migrating(&virtual_machine_data)?;

    let endpoints = get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

    // register the snapshot in ryokan, which also generates the secret for its encryption, if no
    // secret was provided
    let (kind, secret_uuid) = match super::disk_type_of(&virtual_machine_data, &context)? {
        DiskType::Local => register_snapshot_image(&endpoints, &body, &context).await?,
        DiskType::Volume => {
            register_snapshot_of_volume(&endpoints, &virtual_machine_data, &body, &context).await?
        }
    };

    // prepare task-info
    let (target, target_uuid) = match kind {
        SnapshotKind::Image { image_uuid } => ("snapshot-image", image_uuid),
        SnapshotKind::Volume { volume_uuid } => ("snapshot-volume", volume_uuid),
        SnapshotKind::BackupDisk { backup_uuid } => ("backup", backup_uuid),
    };
    let task_description = format!(
        "Create {target} {target_uuid} of virtual machine with UUID {}",
        virtual_machine_data.uuid
    );
    let info = CloudHypervisorVirtualMachineSnapshotInfo {
        vm_uuid: virtual_machine_data.uuid,
        kind,
        secret_uuid,
        stop_vm: false,
        description: task_description.clone(),
        context: context.clone(),
    };

    // create new task, which is processed by the same worker-thread as all other tasks of the
    // virtual_machine, so the snapshot can not overtake its creation
    let task = Task {
        uuid: task_uuid,
        resouce_uuid: *virtual_machine_uuid,
        resource_type: TaskResourceType::VirtualMachine,
        description: task_description,
        info: TaskVariant::CloudHypervisorVirtualMachineSnapshot(info),
        session: crate::core::processing::task_session::TaskSession::default(),
        meta: TaskMeta::new(),
    };
    super::super::task::add_task(task, &task_type, &context)
        .await
        .inspect_err(|e| log::error!("Creating a snapshot-task failed with error: {e}"))?;

    // get new created task from database to get additional information
    let task_data = task_table::get_task(&task_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("task", &task_uuid, e, Some(&context)))?;

    let resp = TaskResp {
        uuid: task_uuid,
        description: task_data.description,
        task_type: task_data.task_type,
        state: task_data.task_state,
        queued_at: task_data.queued_at,
        started_at: task_data.started_at,
        finished_at: task_data.finished_at,
        messages: task_data.messages,
        created_by: task_data.created_by,
    };

    Ok(CreatedJson(resp))
}

/// Registers the snapshot of a local root-disk in ryokan as image, which is marked as snapshot.
///
/// # Arguments
///
/// * `endpoints` - Endpoints of the other components
/// * `body` - The request of the snapshot
/// * `context` - User-context of the request
///
/// # Returns
///
/// The target of the snapshot and the secret, which encrypts it, or the error of ryokan.
async fn register_snapshot_image(
    endpoints: &Endpoints,
    body: &TaskSnapshotSaveReq,
    context: &UserContext,
) -> Result<(SnapshotKind, Uuid), ErrorResponse> {
    let image_uuid = Uuid::new_v4();
    let image_resp = init_image_in_ryokan(
        &endpoints.ryokan,
        &context.token,
        &config::INTERNAL_API_KEY,
        &image_uuid,
        &body.name,
        true,
        body.secret_uuid.as_ref(),
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    Ok((SnapshotKind::Image { image_uuid }, image_resp.secret_uuid))
}

/// Registers the snapshot of a root-disk, which is a volume, in ryokan as new snapshot-volume
/// with the size of the volume.
///
/// # Arguments
///
/// * `endpoints` - Endpoints of the other components
/// * `virtual_machine_data` - The virtual_machine, whose volume is saved
/// * `body` - The request of the snapshot
/// * `context` - User-context of the request
///
/// # Returns
///
/// The target of the snapshot and the secret, which encrypts it, `BadRequest`, if a secret was
/// given, `Conflict`, if the volume is not used by the virtual_machine, or the error of ryokan.
async fn register_snapshot_of_volume(
    endpoints: &Endpoints,
    virtual_machine_data: &VirtualMachineEntry,
    body: &TaskSnapshotSaveReq,
    context: &UserContext,
) -> Result<(SnapshotKind, Uuid), ErrorResponse> {
    // the secret of a volume is its LUKS-key, which must be a random key of the omamori, so a
    // secret of the user is never used for it
    if body.secret_uuid.is_some() {
        return Err(ErrorResponse::BadRequest(
            "A snapshot of a root-disk, which is a volume, can't use an existing secret."
                .to_string(),
        ));
    }

    let not_in_use = || {
        ErrorResponse::Conflict(format!(
            "The volume of virtual_machine '{}' is not in use by it, for example because it is \
             restored right now.",
            virtual_machine_data.uuid
        ))
    };
    let volume_uuid = virtual_machine_data.volume_uuid.ok_or_else(not_in_use)?;
    let volume = get_volume_internal(
        &endpoints.ryokan,
        &context.token,
        &config::INTERNAL_API_KEY,
        &volume_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    // a volume, which is attached right now, is in use, when the queued task runs
    let attached = matches!(
        volume.volume_status,
        VolumeStatus::Attaching | VolumeStatus::InUse
    );
    if !attached || volume.attached_vm_uuid != Some(virtual_machine_data.uuid) {
        return Err(not_in_use());
    }

    let request = VolumeSnapshotInternalReq {
        uuid: Uuid::new_v4(),
        name: body.name.clone(),
        size: volume.size,
    };
    let snapshot = register_snapshot_volume(
        &endpoints.ryokan,
        &context.token,
        &config::INTERNAL_API_KEY,
        &request,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    Ok((
        SnapshotKind::Volume {
            volume_uuid: snapshot.uuid,
        },
        snapshot.secret_uuid,
    ))
}
