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
    CloudHypervisorVirtualMachineRestoreInfo, Task, TaskMeta, TaskVariant,
};
use crate::database::task_table;
use crate::database::virtual_machine_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::image::get_image;

#[api_operation(
    tag = "task",
    summary = "Create new snapshot-restore-task",
    description = r###"Create a new task, which resets the root-disk of an existing virtual_machine to
the state of a snapshot.

Only images, which are marked as snapshot, can be restored.

The virtual_machine is shut down, while its root-disk is replaced, and booted again afterwards."###,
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

    let resp = create_restore_task(
        &virtual_machine_uuid,
        &body.image_uuid,
        TaskType::SnapshotRestore,
        |image_uuid, virtual_machine_uuid| {
            format!(
                "Restore snapshot-image {image_uuid} into virtual machine with UUID \
                 {virtual_machine_uuid}"
            )
        },
        &context,
    )
    .await?;
    Ok(CreatedJson(resp))
}

/// Creates a task, which replaces the root-disk of a virtual_machine with a snapshot-image.
///
/// It is shared by the restore of a snapshot and of the root-disk of a backup, which only differ
/// in the type and the description of their task.
///
/// # Arguments
///
/// * `virtual_machine_uuid` - The virtual_machine, whose root-disk is replaced
/// * `image_uuid` - The snapshot-image, which replaces the root-disk
/// * `task_type` - Type of the new task
/// * `description` - Creates the description of the task from the UUIDs of the image and the
///   virtual_machine
/// * `context` - User-context of the request
///
/// # Returns
///
/// The new task, or `BadRequest`, if the image is no snapshot, `NotFound`, if the
/// virtual_machine or the image doesn't exist, and `Conflict`, if the virtual_machine is migrated
/// or the image is not ready.
pub(super) async fn create_restore_task(
    virtual_machine_uuid: &Uuid,
    image_uuid: &Uuid,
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

    // check if the image exist, is a snapshot and is ready, so an invalid image is rejected
    // before the task is queued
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

    // prepare task-info
    let task_description = description(&image_resp.uuid, &virtual_machine_data.uuid);
    let info = CloudHypervisorVirtualMachineRestoreInfo {
        vm_uuid: virtual_machine_data.uuid,
        image_uuid: image_resp.uuid,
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
