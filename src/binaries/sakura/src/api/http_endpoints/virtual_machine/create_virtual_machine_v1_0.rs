// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::{Json, Path};
use apistos::actix::CreatedJson;
use apistos::api_operation;
use uuid::Uuid;
use validator::Validate;

use crate::config;
use crate::core::processing::tasks::{
    CloudHypervisorVirtualMachineCreateInfo, Task, TaskMeta, TaskVariant,
};
use crate::database::task_table;
use crate::database::virtual_machine_table;
use crate::database::virtual_machine_table::VirtualMachineState;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::public_key_structs::{PublicKeyInternalResp, PublicKeyType};
use ainari_api_structs::task_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::DiskType;
use ainari_api_structs::volume_structs::{VolumeInternalResp, VolumeStatus};
use ainari_clients::endpoints::get_endpoints;
use ainari_clients::image::get_image;
use ainari_clients::public_key::get_public_key;
use ainari_clients::volume_attachment::get_volume_internal;

#[api_operation(
    tag = "task",
    summary = "Create new virtual_machine",
    description = r###"Create a new task, which creates the virtual_machine.

The image and the public-key of the request are stored on the reserved
virtual_machine, before the task is queued. The image must have the status `READY`, so an image,
which is still uploaded or encrypted, is rejected. The public-key must be an ssh-key, a
WireGuard-key is rejected with `400`.

The request has to match the disk-type of the reservation (`400` otherwise):

- `LOCAL`: `image_uuid` is required, `volume_uuid` must be empty.
- `VOLUME`: `volume_uuid` is required. The volume must be `AVAILABLE`, no snapshot (`409`) and of
  the project of the user (`404`). A new volume, which was never used, requires `image_uuid`,
  which is written into it. A volume, which was already used, requires an empty `image_uuid`,
  because the virtual_machine boots from its content."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn create_virtual_machine(
    body: Json<VirtualMachineCreateTaskReq>,
    virtual_machine_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<CreatedJson<TaskResp>, ErrorResponse> {
    // validate incoming json
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let reserved = virtual_machine_table::get_virtual_machine(&virtual_machine_uuid, &context)
        .map_err(|e| {
            map_db_uuid_get_delete_error(
                "virtual_machine",
                &virtual_machine_uuid,
                e,
                Some(&context),
            )
        })?;
    let disk_type = super::disk_type_of(&reserved, &context)?;

    let task_uuid = Uuid::new_v4();
    let task_type = TaskType::VirtualMachineCreate;

    let endpoints = get_endpoints(&config::CONFIG.miko, config::CONFIG.skip_tls_verification)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

    // the volume is only checked here, it is attached by the task
    let volume = match (disk_type, &body.volume_uuid) {
        (DiskType::Volume, Some(volume_uuid)) => Some(
            get_volume_internal(
                &endpoints.ryokan,
                &context.token,
                &config::INTERNAL_API_KEY,
                volume_uuid,
                config::CONFIG.skip_tls_verification,
            )
            .await
            .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?,
        ),
        _ => None,
    };
    check_root_disk(disk_type, &body, volume.as_ref())?;

    // only an ssh-key can be injected into the virtual_machine
    let public_key_resp = get_public_key(
        &endpoints.omamori,
        &context.token,
        &config::INTERNAL_API_KEY,
        &body.public_key_uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;
    reject_non_ssh_key(&public_key_resp)?;

    // check if the image exist and is ready, so an image, which is still uploaded or encrypted,
    // is rejected before the task is queued
    if let Some(image_uuid) = &body.image_uuid {
        let image_resp = get_image(
            &endpoints.ryokan,
            &context.token,
            &config::INTERNAL_API_KEY,
            image_uuid,
            config::CONFIG.skip_tls_verification,
        )
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;
        super::reject_image_not_ready(&image_resp)?;
    }

    // the virtual_machine was reserved without an image, a public-key and a volume, so they are
    // stored now, before the task, which creates the virtual_machine, reads them again
    virtual_machine_table::set_virtual_machine_image(
        &virtual_machine_uuid,
        &body.image_uuid.unwrap_or_else(Uuid::nil),
        &body.public_key_uuid,
        volume.as_ref().map(|volume| &volume.uuid),
        &context,
    )
    .map_err(|e| {
        map_db_uuid_get_after_add_error("virtual_machine", &virtual_machine_uuid, e, Some(&context))
    })?;

    // mark the virtual_machine as created, before the task for its creation is queued
    virtual_machine_table::update_virtual_machine_state(
        &virtual_machine_uuid,
        &VirtualMachineState::Created,
        &context,
    )
    .map_err(|e| {
        map_db_uuid_get_after_add_error("virtual_machine", &virtual_machine_uuid, e, Some(&context))
    })?;

    let virtual_machine_data = virtual_machine_table::get_virtual_machine(
        &virtual_machine_uuid,
        &context,
    )
    .map_err(|e| {
        map_db_uuid_get_after_add_error("virtual_machine", &virtual_machine_uuid, e, Some(&context))
    })?;

    // prepare task-info
    let task_description = format!(
        "Create virtual machine with UUID {}",
        virtual_machine_data.uuid
    );
    let info = CloudHypervisorVirtualMachineCreateInfo {
        vm_uuid: virtual_machine_data.uuid,
        description: task_description.clone(),
        context: context.clone(),
    };

    // create new task
    let task = Task {
        uuid: task_uuid,
        resouce_uuid: *virtual_machine_uuid,
        resource_type: TaskResourceType::VirtualMachine,
        description: task_description.clone(),
        info: TaskVariant::CloudHypervisorVirtualMachineCreate(info),
        session: crate::core::processing::task_session::TaskSession::default(),
        meta: TaskMeta::new(),
    };
    super::super::task::add_task(task, &task_type, &context)
        .await
        .inspect_err(|e| {
            log::error!("Creating a train-task failed with error: {e}");
            // in case of an error, delete the temp-directory with all downlaoded files of this task again
            // TODO: revert all
            // super::remove_all(&temp_dir);
        })?;

    // get new created task from database to get additional information
    let task_data = task_table::get_task(&task_uuid, &context)
        .map_err(|e| map_db_uuid_get_after_add_error("task", &task_uuid, e, Some(&context)))?;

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

/// Rejects a public-key, which is no ssh-key and can't be injected into a virtual_machine.
///
/// # Arguments
/// * `public_key_resp` - The public-key of the request
///
/// # Returns
/// * `Ok(())` - The public-key is an ssh-key
/// * `Err(ErrorResponse::BadRequest)` - The public-key has another type
fn reject_non_ssh_key(public_key_resp: &PublicKeyInternalResp) -> Result<(), ErrorResponse> {
    if public_key_resp.key_type != PublicKeyType::Ssh {
        return Err(ErrorResponse::BadRequest(format!(
            "Invalid input: public-key '{}' has the type '{}', but only '{}' can be used for a \
             virtual_machine.",
            public_key_resp.uuid,
            public_key_resp.key_type,
            PublicKeyType::Ssh
        )));
    }
    Ok(())
}

/// Checks the root-disk of the request against the disk-type of the reservation.
///
/// # Arguments
/// * `disk_type` - Disk-type of the reserved virtual_machine
/// * `body` - The request
/// * `volume` - The volume of the request, which was read from ryokan
///
/// # Returns
/// * `Ok(())` - The request matches the reservation
/// * `Err(ErrorResponse::BadRequest)` - Image or volume don't match the disk-type
/// * `Err(ErrorResponse::Conflict)` - The volume can't be used as root-disk
fn check_root_disk(
    disk_type: DiskType,
    body: &VirtualMachineCreateTaskReq,
    volume: Option<&VolumeInternalResp>,
) -> Result<(), ErrorResponse> {
    let bad_request = |msg: &str| Err(ErrorResponse::BadRequest(format!("Invalid input: {msg}")));
    match disk_type {
        DiskType::Local => {
            if body.volume_uuid.is_some() {
                return bad_request("a virtual_machine with a local disk can't have a volume");
            }
            if body.image_uuid.is_none() {
                return bad_request("a virtual_machine with a local disk requires an image");
            }
            Ok(())
        }
        DiskType::Volume => {
            let Some(volume) = volume else {
                return bad_request(
                    "a virtual_machine with the disk-type VOLUME requires a volume",
                );
            };
            if volume.is_snapshot {
                return Err(ErrorResponse::Conflict(format!(
                    "Volume '{}' is a snapshot, which can't be the disk of a virtual_machine.",
                    volume.uuid
                )));
            }
            if volume.volume_status != VolumeStatus::Available {
                return Err(ErrorResponse::Conflict(format!(
                    "Volume '{}' is {} and not AVAILABLE.",
                    volume.uuid, volume.volume_status
                )));
            }
            match (volume.is_initialized, body.image_uuid.is_some()) {
                (false, false) => bad_request("a new volume requires an image, which is installed"),
                (true, true) => bad_request(
                    "the volume was already used, so the virtual_machine boots from its content \
                     and no image can be given",
                ),
                _ => Ok(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_api_structs::storage_structs::StorageBackendType;

    fn request(image: bool, volume: bool) -> VirtualMachineCreateTaskReq {
        VirtualMachineCreateTaskReq {
            vm_uuid: Uuid::new_v4(),
            image_uuid: image.then(Uuid::new_v4),
            public_key_uuid: Uuid::new_v4(),
            volume_uuid: volume.then(Uuid::new_v4),
        }
    }

    fn volume(status: VolumeStatus, is_initialized: bool) -> VolumeInternalResp {
        VolumeInternalResp {
            uuid: Uuid::new_v4(),
            backend_id: Uuid::new_v4(),
            name: "volume".to_string(),
            host_uuid: Uuid::new_v4(),
            backend_type: StorageBackendType::Local,
            size: 10,
            volume_status: status,
            is_initialized,
            is_snapshot: false,
            secret_uuid: Uuid::new_v4(),
            attached_vm_uuid: None,
            attached_host_uuid: None,
            migration_host_uuid: None,
            restore_backend_id: None,
            restore_host_uuid: None,
            project_id: "project".to_string(),
        }
    }

    fn public_key(key_type: PublicKeyType) -> PublicKeyInternalResp {
        PublicKeyInternalResp {
            uuid: Uuid::new_v4(),
            name: "key".to_string(),
            key_type,
            public_key: "key".to_string(),
            fingerprint: "fingerprint".to_string(),
            created_at: chrono::Utc::now(),
            created_by: "user".to_string(),
            updated_at: chrono::Utc::now(),
            updated_by: "user".to_string(),
        }
    }

    fn is_bad_request(result: Result<(), ErrorResponse>) -> bool {
        matches!(result, Err(ErrorResponse::BadRequest(_)))
    }

    fn is_conflict(result: Result<(), ErrorResponse>) -> bool {
        matches!(result, Err(ErrorResponse::Conflict(_)))
    }

    #[test]
    fn test_reject_non_ssh_key() {
        assert!(reject_non_ssh_key(&public_key(PublicKeyType::Ssh)).is_ok());
        assert!(is_bad_request(reject_non_ssh_key(&public_key(
            PublicKeyType::Wireguard
        ))));
    }

    #[test]
    fn test_local_root_disk() {
        assert!(check_root_disk(DiskType::Local, &request(true, false), None).is_ok());
        assert!(is_bad_request(check_root_disk(
            DiskType::Local,
            &request(false, false),
            None
        )));
        assert!(is_bad_request(check_root_disk(
            DiskType::Local,
            &request(true, true),
            None
        )));
    }

    #[test]
    fn test_volume_root_disk() {
        let new = volume(VolumeStatus::Available, false);
        let used = volume(VolumeStatus::Available, true);

        // a new volume gets an image, a used one boots from its content
        assert!(check_root_disk(DiskType::Volume, &request(true, true), Some(&new)).is_ok());
        assert!(check_root_disk(DiskType::Volume, &request(false, true), Some(&used)).is_ok());
        assert!(is_bad_request(check_root_disk(
            DiskType::Volume,
            &request(false, true),
            Some(&new)
        )));
        assert!(is_bad_request(check_root_disk(
            DiskType::Volume,
            &request(true, true),
            Some(&used)
        )));

        // a volume is required
        assert!(is_bad_request(check_root_disk(
            DiskType::Volume,
            &request(true, false),
            None
        )));

        // a volume in use and a snapshot can't be the root-disk
        let in_use = volume(VolumeStatus::InUse, true);
        assert!(is_conflict(check_root_disk(
            DiskType::Volume,
            &request(false, true),
            Some(&in_use)
        )));
        let mut snapshot = volume(VolumeStatus::Available, true);
        snapshot.is_snapshot = true;
        assert!(is_conflict(check_root_disk(
            DiskType::Volume,
            &request(false, true),
            Some(&snapshot)
        )));
    }
}
