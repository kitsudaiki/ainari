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
use apistos::api_operation;
use uuid::Uuid;

use crate::config;
use crate::database::backup_table::StatusChange;
use crate::database::host_table;
use crate::database::volume_table::{self, VolumeEntry};

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::storage_structs::VolumeState;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;
use ainari_clients::secret::clone_secret;
use ainari_clients::volume;
use ainari_common::error::AinariError;

#[api_operation(
    tag = "volume",
    summary = "Restore snapshot into volume (internal)",
    description = r###"Start the restore of a snapshot-volume into the volume of a virtual machine.

The content of the snapshot is not copied into the volume. Instead the snapshot is copied within
the onsen-host of the snapshot into a new object, which gets a clone of the secret of the
snapshot. The volume is `RESTORING` afterwards and keeps its old content, until the sakura-host
confirms the switch to the copy with `restore/finish/internal`.

The volume must be `IN_USE` by the virtual machine and the snapshot an `AVAILABLE` snapshot-volume
of the same project, which is not bigger than the volume (`409` otherwise, `400`, if it is no
snapshot). A copy, which is smaller than the volume, is grown to its size. The onsen-host must have
enough free space for the copy (`409`).

A repeated request with the same snapshot returns the state of the copy, and as soon as it is
`READY`, also its location and secret. A `FAILED` copy is removed with
`restore/finish/internal`.

This is an internal call, which is protected by the internal api-key."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn restore_volume_internal(
    volume_uuid: Path<Uuid>,
    body: Json<VolumeRestoreInternalReq>,
    context: UserContext,
) -> Result<Json<VolumeRestoreInternalResp>, ErrorResponse> {
    let volume = get_volume(&volume_uuid, &context)?;

    // the repetition of a running restore only asks for the state of the copy
    if volume.volume_status == VolumeStatus::Restoring.as_str() {
        if volume.attached_vm_uuid != Some(body.vm_uuid)
            || volume.restore_snapshot_uuid != Some(body.snapshot_uuid)
        {
            return Err(ErrorResponse::Conflict(format!(
                "Volume with UUID '{}' is already restored with another snapshot.",
                *volume_uuid
            )));
        }
        return Ok(Json(copy_state(&volume, &context).await?));
    }

    let snapshot = get_volume(&body.snapshot_uuid, &context)?;
    check_restore(&volume, &snapshot, &body)?;

    // the object of an earlier restore, whose removal failed, is removed first
    super::remove_restore_object(&volume, &context).await?;

    let host = host_table::get_host(&snapshot.host_uuid, &context).map_err(|e| {
        map_db_uuid_get_delete_error("onsen-host", &snapshot.host_uuid, e, Some(&context))
    })?;
    let backend = volume::get_storage_backend(
        &host.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;
    if backend.free_capacity < super::size_in_bytes(volume.size as u64) {
        return Err(ErrorResponse::Conflict(format!(
            "Onsen-host of snapshot '{}' has not enough free space for its copy.",
            snapshot.uuid
        )));
    }

    // the copy has the same LUKS-key as the snapshot, but its own secret, so the snapshot can be
    // deleted independently
    let omamori_endpoint = super::super::get_omamori_endpoint().await?;
    let copy_secret = clone_secret(
        &omamori_endpoint,
        &context.token,
        &config::INTERNAL_API_KEY,
        &snapshot.secret_uuid,
        "volume",
        &volume.uuid,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;
    let copy_backend_id = Uuid::new_v4();

    let change = volume_table::start_restore(
        &volume.uuid,
        &body.vm_uuid,
        &snapshot,
        &copy_backend_id,
        &copy_secret.uuid,
        &context,
    )
    .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)));
    if !matches!(change, Ok(StatusChange::Changed)) {
        if let Err(e) = super::delete_volume_secret(&copy_secret.uuid, &context).await {
            log::error!(
                "Failed to delete secret {} of rejected restore of volume {}: {e:?}",
                copy_secret.uuid,
                volume.uuid
            );
        }
        change?;
        return Err(ErrorResponse::Conflict(format!(
            "Volume with UUID '{}' is not in use by virtual machine '{}', is migrated or the \
             snapshot is not available anymore.",
            *volume_uuid, body.vm_uuid
        )));
    }

    let copied = volume::copy_volume(
        &host.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        &snapshot.backend_id,
        &copy_backend_id,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)));
    if let Err(e) = copied {
        abort_failed_restore(&volume.uuid, &body.vm_uuid, &context).await;
        return Err(e);
    }

    let volume = get_volume(&volume_uuid, &context)?;
    Ok(Json(copy_state(&volume, &context).await?))
}

/// Reads a volume from the database.
///
/// # Arguments
///
/// * `volume_uuid` - The UUID of the volume
/// * `context` - The user context of the request
///
/// # Returns
///
/// The volume, or `NotFound`, if it doesn't exist in the project of the context.
fn get_volume(volume_uuid: &Uuid, context: &UserContext) -> Result<VolumeEntry, ErrorResponse> {
    volume_table::get_volume(volume_uuid, context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", volume_uuid, e, Some(context)))
}

/// Checks, if a snapshot can be restored into a volume.
///
/// # Arguments
///
/// * `volume` - The volume, which gets the content of the snapshot
/// * `snapshot` - The snapshot-volume
/// * `request` - The request of the restore
///
/// # Returns
///
/// * `Ok(())` - If the restore can be started
/// * `Err(ErrorResponse)` - `BadRequest`, if the snapshot is no snapshot, `Conflict`, if one of the
///   volumes is not in the required state or the snapshot is too big
fn check_restore(
    volume: &VolumeEntry,
    snapshot: &VolumeEntry,
    request: &VolumeRestoreInternalReq,
) -> Result<(), ErrorResponse> {
    if !snapshot.is_snapshot {
        return Err(ErrorResponse::BadRequest(format!(
            "Invalid input: volume '{}' is no snapshot and can't be restored.",
            snapshot.uuid
        )));
    }
    if snapshot.project_id != volume.project_id {
        return Err(ErrorResponse::Conflict(format!(
            "Snapshot '{}' belongs to another project than volume '{}'.",
            snapshot.uuid, volume.uuid
        )));
    }
    if snapshot.volume_status != VolumeStatus::Available.as_str() {
        return Err(ErrorResponse::Conflict(format!(
            "Snapshot '{}' is {} and not AVAILABLE.",
            snapshot.uuid, snapshot.volume_status
        )));
    }
    if snapshot.size > volume.size {
        return Err(ErrorResponse::Conflict(format!(
            "Snapshot '{}' has {} GiB and doesn't fit into volume '{}' with {} GiB.",
            snapshot.uuid, snapshot.size, volume.uuid, volume.size
        )));
    }
    if volume.volume_status != VolumeStatus::InUse.as_str()
        || volume.attached_vm_uuid != Some(request.vm_uuid)
    {
        return Err(ErrorResponse::Conflict(format!(
            "Volume '{}' is not in use by virtual machine '{}'.",
            volume.uuid, request.vm_uuid
        )));
    }
    Ok(())
}

/// Reads the state of the copy of a running restore from the onsen.
///
/// A copy, which is `READY`, but smaller than the volume, is grown to the size of the volume
/// first. A copy, which doesn't exist anymore, failed, like after a restart of the onsen.
///
/// # Arguments
///
/// * `volume` - The volume, which is restored
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(VolumeRestoreInternalResp)` - The state of the copy and the copy, if it is ready
/// * `Err(ErrorResponse)` - If the onsen couldn't be asked
async fn copy_state(
    volume: &VolumeEntry,
    context: &UserContext,
) -> Result<VolumeRestoreInternalResp, ErrorResponse> {
    let (Some(host_uuid), Some(backend_id), Some(secret_uuid)) = (
        volume.restore_host_uuid,
        volume.restore_backend_id,
        volume.restore_secret_uuid,
    ) else {
        ainari_api::report_internal_error!(
            Some(context),
            "Volume '{}' is restored, but has no copy",
            volume.uuid
        );
        return Err(ErrorResponse::InternalError("Internal Error".to_string()));
    };
    let host = host_table::get_host(&host_uuid, context)
        .map_err(|e| map_db_uuid_get_delete_error("onsen-host", &host_uuid, e, Some(context)))?;

    let info = match volume::get_volume_info(
        &host.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        &backend_id,
        config::CONFIG.skip_tls_verification,
    )
    .await
    {
        Ok(info) => info,
        Err(AinariError::NotFound(_)) => {
            return Ok(VolumeRestoreInternalResp {
                state: VolumeState::Failed,
                copy: None,
            });
        }
        Err(e) => return Err(map_ainari_error_to_api_response(e, Some(context))),
    };
    if info.state != VolumeState::Ready {
        return Ok(VolumeRestoreInternalResp {
            state: info.state,
            copy: None,
        });
    }

    let volume_size = super::size_in_bytes(volume.size as u64);
    if info.size < volume_size {
        volume::resize_volume(
            &host.address,
            &context.token,
            &config::INTERNAL_API_KEY,
            &backend_id,
            volume_size,
            config::CONFIG.skip_tls_verification,
        )
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    }

    Ok(VolumeRestoreInternalResp {
        state: VolumeState::Ready,
        copy: Some(VolumeRestoreCopy {
            backend_id,
            host_uuid,
            secret_uuid,
            connection: super::object_connection(&host_uuid, &backend_id, context).await?,
        }),
    })
}

/// Aborts a restore, whose copy couldn't be started, and removes the copy and its secret again.
///
/// This is used for cleanup, so failures are only logged: the restore already has its own error.
/// A copy, which can't be removed, is removed by the next restore or the deletion of the volume.
///
/// # Arguments
///
/// * `volume_uuid` - The UUID of the volume
/// * `vm_uuid` - The virtual_machine, which uses the volume
/// * `context` - The user context of the request
async fn abort_failed_restore(volume_uuid: &Uuid, vm_uuid: &Uuid, context: &UserContext) {
    if volume_table::abort_restore(volume_uuid, vm_uuid, context).is_err() {
        log::error!("Failed to abort restore of volume {volume_uuid}.");
        return;
    }
    let result = match volume_table::get_volume(volume_uuid, context) {
        Ok(volume) => super::remove_restore_object(&volume, context).await,
        Err(e) => Err(map_db_uuid_get_delete_error(
            "volume",
            volume_uuid,
            e,
            Some(context),
        )),
    };
    if let Err(e) = result {
        log::error!("Failed to remove copy of failed restore of volume {volume_uuid}: {e:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ainari_common::enums::ProjectRole;

    fn entry(size: i64, is_snapshot: bool, status: VolumeStatus) -> VolumeEntry {
        let context = UserContext {
            token: "".to_string(),
            user_id: "test-user".to_string(),
            project_id: "test-project".to_string(),
            is_admin: false.to_string(),
            project_role: ProjectRole::Member.to_string(),
        };
        let mut volume = volume_table::new_volume_entry(
            &Uuid::new_v4(),
            &Uuid::new_v4(),
            "volume",
            &Uuid::new_v4(),
            "LOCAL",
            size,
            &Uuid::new_v4(),
            &context,
        );
        volume.is_snapshot = is_snapshot;
        volume.volume_status = status.to_string();
        volume
    }

    #[test]
    fn test_check_restore() {
        let vm_uuid = Uuid::new_v4();
        let mut volume = entry(10, false, VolumeStatus::InUse);
        volume.attached_vm_uuid = Some(vm_uuid);
        let snapshot = entry(10, true, VolumeStatus::Available);
        let request = VolumeRestoreInternalReq {
            vm_uuid,
            snapshot_uuid: snapshot.uuid,
        };
        assert!(check_restore(&volume, &snapshot, &request).is_ok());

        // only a snapshot can be restored
        let no_snapshot = entry(10, false, VolumeStatus::Available);
        assert!(matches!(
            check_restore(&volume, &no_snapshot, &request),
            Err(ErrorResponse::BadRequest(_))
        ));

        // a snapshot, which is still created, or which is too big
        let creating = entry(10, true, VolumeStatus::Creating);
        let too_big = entry(11, true, VolumeStatus::Available);
        let mut other_project = entry(10, true, VolumeStatus::Available);
        other_project.project_id = "other-project".to_string();
        for snapshot in [creating, too_big, other_project] {
            assert!(matches!(
                check_restore(&volume, &snapshot, &request),
                Err(ErrorResponse::Conflict(_))
            ));
        }

        // a smaller snapshot is grown
        let smaller = entry(5, true, VolumeStatus::Available);
        assert!(check_restore(&volume, &smaller, &request).is_ok());

        // the volume must be used by the virtual_machine
        volume.attached_vm_uuid = Some(Uuid::new_v4());
        assert!(matches!(
            check_restore(&volume, &snapshot, &request),
            Err(ErrorResponse::Conflict(_))
        ));
        volume.attached_vm_uuid = Some(vm_uuid);
        volume.volume_status = VolumeStatus::Available.to_string();
        assert!(matches!(
            check_restore(&volume, &snapshot, &request),
            Err(ErrorResponse::Conflict(_))
        ));
    }
}
