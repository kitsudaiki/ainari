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

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::image::init_image_in_ryokan;

#[api_operation(
    tag = "task",
    summary = "Create new snapshot-save-task",
    description = r###"Create a new task, which saves the root-disk of a virtual_machine as new snapshot.

The snapshot is registered in ryokan as image, which is marked as snapshot, before the task is
queued, so the image-quota of the project is checked immediately. The task encrypts the root-disk
and uploads it into the onsen. With `secret_uuid`, the snapshot is encrypted with this already
existing secret of the omamori, instead of a new generated secret.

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

    // register the snapshot in ryokan as image, which also generates the secret for its
    // encryption, if no secret was provided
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
    .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

    // prepare task-info
    let task_description = format!(
        "Create snapshot-image {image_uuid} of virtual machine with UUID {}",
        virtual_machine_data.uuid
    );
    let info = CloudHypervisorVirtualMachineSnapshotInfo {
        vm_uuid: virtual_machine_data.uuid,
        kind: SnapshotKind::Image { image_uuid },
        secret_uuid: image_resp.secret_uuid,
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
