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

use crate::database::backup_table::StatusChange;
use crate::database::volume_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;

#[api_operation(
    tag = "volume",
    summary = "Confirm attachment of volume (internal)",
    description = r###"Confirm, that a sakura-host has opened an attached volume, which is `IN_USE`
by the virtual machine afterwards. With `initialized` the volume is marked as formatted, so it is
never formatted again. A repeated confirmation of the same virtual machine is accepted, the
confirmation of another virtual machine is rejected with `409`. A snapshot-volume, which is
created, stays `CREATING`."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn attached_volume_internal(
    volume_uuid: Path<Uuid>,
    body: Json<VolumeAttachedInternalReq>,
    context: UserContext,
) -> Result<Json<VolumeInternalResp>, ErrorResponse> {
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    if volume.is_snapshot {
        return attached_snapshot(&volume_uuid, &body, &context);
    }

    let change =
        volume_table::finish_attach(&volume_uuid, &body.vm_uuid, body.initialized, &context)
            .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;

    if change == StatusChange::WrongStatus {
        let in_use_by_vm = volume.volume_status == VolumeStatus::InUse.as_str()
            && volume.attached_vm_uuid == Some(body.vm_uuid);
        if !in_use_by_vm {
            return Err(ErrorResponse::Conflict(format!(
                "Volume with UUID '{}' is not attached by virtual machine '{}'.",
                *volume_uuid, body.vm_uuid
            )));
        }
        // the repeated confirmation of a task can still bring the information of the format
        if body.initialized && !volume.is_initialized {
            volume_table::mark_initialized(&volume_uuid, &context).map_err(|e| {
                map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context))
            })?;
            return get_internal(&volume_uuid, &context);
        }
    }

    Ok(Json(super::volume_internal_resp(volume)?))
}

/// Reads a volume and converts it into the internal response.
///
/// # Arguments
///
/// * `volume_uuid` - The UUID of the volume
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(Json<VolumeInternalResp>)` - The volume
/// * `Err(ErrorResponse)` - If the volume can't be read
fn get_internal(
    volume_uuid: &Uuid,
    context: &UserContext,
) -> Result<Json<VolumeInternalResp>, ErrorResponse> {
    let volume = volume_table::get_volume(volume_uuid, context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", volume_uuid, e, Some(context)))?;
    Ok(Json(super::volume_internal_resp(volume)?))
}

/// Confirms, that a snapshot-volume, which is created, is open on the sakura-host. The change is
/// repeatable, because the snapshot stays `CREATING`.
///
/// # Arguments
///
/// * `volume_uuid` - The UUID of the snapshot-volume
/// * `body` - The confirmation of the sakura-host
/// * `context` - The user context of the request
///
/// # Returns
///
/// The snapshot, or `Conflict`, if it is not attached by the virtual_machine.
fn attached_snapshot(
    volume_uuid: &Uuid,
    body: &VolumeAttachedInternalReq,
    context: &UserContext,
) -> Result<Json<VolumeInternalResp>, ErrorResponse> {
    let change = volume_table::finish_attach_snapshot_target(
        volume_uuid,
        &body.vm_uuid,
        body.initialized,
        context,
    )
    .map_err(|e| map_db_uuid_get_delete_error("volume", volume_uuid, e, Some(context)))?;
    if change == StatusChange::WrongStatus {
        return Err(ErrorResponse::Conflict(format!(
            "Snapshot-volume with UUID '{volume_uuid}' is not attached by virtual machine '{}'.",
            body.vm_uuid
        )));
    }
    get_internal(volume_uuid, context)
}
