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
    summary = "Detach volume (internal)",
    description = r###"Detach a volume from its virtual machine, after the sakura-host has closed it.
The volume is `AVAILABLE` afterwards and can be used by another virtual machine.

A volume, which is not attached by the virtual machine anymore, is no error, so a failed task can
be repeated. A volume, which is used by another virtual machine or migrated right now, is rejected
with `409`. A snapshot-volume, which is created, stays `CREATING`."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn detach_volume_internal(
    volume_uuid: Path<Uuid>,
    body: Json<VolumeDetachInternalReq>,
    context: UserContext,
) -> Result<Json<VolumeInternalResp>, ErrorResponse> {
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    let started = if volume.is_snapshot {
        volume_table::detach_snapshot_target(&volume_uuid, &body.vm_uuid, &context)
    } else {
        volume_table::start_detach(&volume_uuid, &body.vm_uuid, &context)
    }
    .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;

    if started == StatusChange::WrongStatus {
        // already detached by an earlier try
        if volume.attached_vm_uuid.is_none() {
            return Ok(Json(super::volume_internal_resp(volume)?));
        }
        return Err(ErrorResponse::Conflict(format!(
            "Volume with UUID '{}' is used by another virtual machine or migrated right now.",
            *volume_uuid
        )));
    }

    if volume.is_snapshot {
        return Ok(Json(super::volume_internal_resp(volume)?));
    }

    volume_table::finish_detach(&volume_uuid, &body.vm_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    Ok(Json(super::volume_internal_resp(volume)?))
}
