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
    summary = "Update status of snapshot-volume (internal)",
    description = r###"Set the status of a snapshot-volume at the end of its creation.

`AVAILABLE` is only accepted, after the sakura-host has formatted the snapshot and detached it
again, so a snapshot never changes after its creation. `ERROR` marks a failed snapshot, which can
only be deleted afterwards. Only a snapshot-volume, which is `CREATING`, can be changed (`409`
otherwise), and only to `AVAILABLE` or `ERROR` (`400` otherwise). A repetition of the same change
is accepted.

This is an internal call, which is protected by the internal api-key."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn update_volume_status_internal(
    volume_uuid: Path<Uuid>,
    body: Json<VolumeStatusInternalReq>,
    context: UserContext,
) -> Result<Json<VolumeInternalResp>, ErrorResponse> {
    let success = match body.volume_status {
        VolumeStatus::Available => true,
        VolumeStatus::Error => false,
        other => {
            return Err(ErrorResponse::BadRequest(format!(
                "Invalid input: the status of a snapshot can only be set to AVAILABLE or ERROR, \
                 not to {other}"
            )));
        }
    };

    let change = volume_table::finish_snapshot(&volume_uuid, success, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;

    // a repeated request of a task finds the status, which it has already set
    if change == StatusChange::WrongStatus
        && (!volume.is_snapshot || volume.volume_status != body.volume_status.as_str())
    {
        return Err(ErrorResponse::Conflict(format!(
            "Volume with UUID '{}' is no snapshot, which is created right now, or is still \
             attached or not formatted.",
            *volume_uuid
        )));
    }

    Ok(Json(super::volume_internal_resp(volume)?))
}
