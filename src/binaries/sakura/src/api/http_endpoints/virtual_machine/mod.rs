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

pub mod backup_virtual_machine_internal_v1_0;
pub mod create_virtual_machine_v1_0;
pub mod delete_virtual_machine_internal_v1_0;
pub mod export_virtual_machine_internal_v1_0;
pub mod get_virtual_machine_internal_v1_0;
pub mod list_virtual_machine_internal_v1_0;
pub mod reboot_virtual_machine_v1_0;
pub mod reserve_virtual_machine_internal_v1_0;
pub mod restore_backup_disk_internal_v1_0;
pub mod snapshot_restore_v1_0;
pub mod snapshot_save_v1_0;
pub mod start_virtual_machine_v1_0;
pub mod stop_virtual_machine_v1_0;

use uuid::Uuid;

use crate::core::processing::tasks::{
    CloudHypervisorVirtualMachinePowerInfo, Task, TaskMeta, TaskVariant,
};
use crate::database::task_table;
use crate::database::virtual_machine_table;
use crate::database::virtual_machine_table::{VirtualMachineEntry, VirtualMachineState};

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::image_structs::{ImageInternalResp, ImageStatus};
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::DiskType;

/// Removes all files and directories in the specified target directory.
///
/// This function performs a complete cleanup of the specified directory,
/// removing all files and subdirectories within it.
///
/// # Arguments
/// * `target_dir_path` - The path to the directory to remove
#[allow(dead_code)]
fn remove_all(target_dir_path: &String) {
    // delete all temporary files
    let _ = std::fs::remove_dir_all(target_dir_path).map_err(|e| {
        log::error!("Failed to delete temp-dir {target_dir_path} from disk with error {e}.");
    });
}

/// Rejects a request for a virtual_machine, which is migrated right now, before a task is
/// created for it
///
/// The task checks it again, when it runs, because a migration could have been queued before.
///
/// # Arguments
/// * `virtual_machine_data` - The virtual_machine of the request
///
/// # Returns
/// * `Ok(())` if the virtual_machine is not migrated
/// * `Err(ErrorResponse::Conflict)` if it is migrated
fn reject_migrating(virtual_machine_data: &VirtualMachineEntry) -> Result<(), ErrorResponse> {
    if virtual_machine_data.vm_state == VirtualMachineState::Migrating.as_str() {
        return Err(ErrorResponse::Conflict(format!(
            "Virtual_machine '{}' is migrated to another host right now.",
            virtual_machine_data.uuid
        )));
    }
    Ok(())
}

/// Returns the kind of the root-disk of a virtual_machine from the database as value of the api.
///
/// # Arguments
/// * `virtual_machine_data` - The virtual_machine from the database
/// * `context` - User context of the request
///
/// # Returns
/// * `Ok(DiskType)` - The kind of the root-disk
/// * `Err(ErrorResponse::InternalError)` - The database contains an unknown value
fn disk_type_of(
    virtual_machine_data: &VirtualMachineEntry,
    context: &UserContext,
) -> Result<DiskType, ErrorResponse> {
    virtual_machine_data.disk_type().map_err(|e| {
        ainari_api::report_internal_error!(
            Some(context),
            "Invalid disk-type of virtual_machine with UUID '{}' in database: {e}",
            virtual_machine_data.uuid
        );
        ErrorResponse::InternalError("Internal Error".to_string())
    })
}

/// Rejects an image, which is not completely uploaded and encrypted yet, before a task is created
/// for it
///
/// # Arguments
/// * `image_resp` - The image of the request
///
/// # Returns
/// * `Ok(())` if the image is ready
/// * `Err(ErrorResponse::Conflict)` if it is not ready
fn reject_image_not_ready(image_resp: &ImageInternalResp) -> Result<(), ErrorResponse> {
    if image_resp.image_status != ImageStatus::Ready {
        return Err(ErrorResponse::Conflict(format!(
            "Image '{}' has the status '{}' and can only be used, when it is '{}'.",
            image_resp.uuid,
            image_resp.image_status,
            ImageStatus::Ready
        )));
    }
    Ok(())
}

/// Creates a new task, which changes the power-state of a virtual_machine
///
/// This is shared by the start-, stop- and reboot-endpoints, which only differ in the type of
/// the task and the operation, which the task runs.
///
/// # Arguments
/// * `virtual_machine_uuid` - Unique identifier of the virtual_machine
/// * `task_type` - Type of the new task
/// * `action` - Name of the operation, which is used for the description of the task
/// * `variant` - Wraps the task-info into the variant of the task
/// * `context` - User context containing authentication information
///
/// # Returns
/// * `Ok(TaskResp)` with the new task on success
/// * `Err(ErrorResponse)` if the virtual_machine doesn't exist or the task could not be created
async fn add_power_task(
    virtual_machine_uuid: &Uuid,
    task_type: TaskType,
    action: &str,
    variant: fn(CloudHypervisorVirtualMachinePowerInfo) -> TaskVariant,
    context: &UserContext,
) -> Result<TaskResp, ErrorResponse> {
    // check that the virtual_machine exists, before a task for it is created
    let virtual_machine_data =
        virtual_machine_table::get_virtual_machine(virtual_machine_uuid, context).map_err(|e| {
            map_db_uuid_get_delete_error("virtual_machine", virtual_machine_uuid, e, Some(context))
        })?;
    reject_migrating(&virtual_machine_data)?;

    let task_uuid = Uuid::new_v4();

    // prepare task-info
    let task_description = format!(
        "{action} virtual machine with UUID {}",
        virtual_machine_data.uuid
    );
    let info = CloudHypervisorVirtualMachinePowerInfo {
        vm_uuid: virtual_machine_data.uuid,
        description: task_description.clone(),
        context: context.clone(),
    };

    // create new task, which is processed by the same worker-thread as all other tasks of the
    // virtual_machine, so it can not overtake its creation
    let task = Task {
        uuid: task_uuid,
        resouce_uuid: *virtual_machine_uuid,
        resource_type: TaskResourceType::VirtualMachine,
        description: task_description,
        info: variant(info),
        session: crate::core::processing::task_session::TaskSession::default(),
        meta: TaskMeta::new(),
    };
    super::task::add_task(task, &task_type, context)
        .await
        .inspect_err(|e| log::error!("Creating a {task_type} failed with error: {e}"))?;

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
