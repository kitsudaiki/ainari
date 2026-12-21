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
    summary = "Finish restore of volume (internal)",
    description = r###"Finish the restore of a snapshot into the volume of a virtual machine.

With `success`, the virtual machine was booted with the copy of the snapshot: the location and the
secret of the volume are switched to the copy in one transaction, so the volume keeps its UUID and
its name, and the old content is removed afterwards. Without `success`, the copy is removed and the
volume keeps its old content. The volume is `IN_USE` again in both cases.

The removal of the replaced object is no part of the result: a failed removal is repeated by the
next restore or the deletion of the volume. A repeated request of the virtual machine is accepted,
so a failed task can be repeated.

This is an internal call, which is protected by the internal api-key."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn finish_restore_volume_internal(
    volume_uuid: Path<Uuid>,
    body: Json<VolumeRestoreFinishInternalReq>,
    context: UserContext,
) -> Result<Json<VolumeInternalResp>, ErrorResponse> {
    let change = if body.success {
        volume_table::switch_restore(&volume_uuid, &body.vm_uuid, &context)
    } else {
        volume_table::abort_restore(&volume_uuid, &body.vm_uuid, &context)
    }
    .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;

    // a repeated request finds the volume already finished
    if change == StatusChange::WrongStatus
        && (volume.volume_status == VolumeStatus::Restoring.as_str()
            || volume.attached_vm_uuid != Some(body.vm_uuid))
    {
        return Err(ErrorResponse::Conflict(format!(
            "Volume with UUID '{}' is not restored for virtual machine '{}'.",
            *volume_uuid, body.vm_uuid
        )));
    }

    if let Err(e) = super::remove_restore_object(&volume, &context).await {
        log::error!(
            "Failed to remove the replaced object of the restore of volume {}: {e:?}",
            volume.uuid
        );
    }

    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    Ok(Json(super::volume_internal_resp(volume)?))
}
