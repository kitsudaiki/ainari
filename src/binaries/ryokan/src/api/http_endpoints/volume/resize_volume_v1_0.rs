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
use validator::Validate;

use crate::config;
use crate::database::host_table;
use crate::database::volume_table::{self, VolumeResizeResult};

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;
use ainari_clients::volume;

#[api_operation(
    tag = "volume",
    summary = "Resize volume",
    description = r###"Grow a volume to the new size in GiB.

A volume can only grow (`400` for a size, which is not bigger than the current one), and only
while it is `AVAILABLE`, so not while it is used by a virtual machine (`409`). Snapshot-volumes
can't be resized (`409`). The new size counts to the quota `max_volume_size` of the project
(`409`, if it is exceeded). The file-system within the volume is not grown, this has to be done
within the virtual machine."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn resize_volume(
    volume_uuid: Path<Uuid>,
    body: Json<VolumeResizeReq>,
    context: UserContext,
) -> Result<Json<VolumeResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let limits = super::volume_limits(&context).await?;
    let result = volume_table::start_resize(&volume_uuid, body.size as i64, &limits, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    let volume = match result {
        VolumeResizeResult::Started(volume) => volume,
        VolumeResizeResult::NotBigger => {
            return Err(ErrorResponse::BadRequest(
                "A volume can only grow, so the new size must be bigger than the current size."
                    .to_string(),
            ));
        }
        VolumeResizeResult::WrongStatus => {
            return Err(ErrorResponse::Conflict(format!(
                "Volume with UUID '{}' can only be resized, while it is AVAILABLE.",
                *volume_uuid
            )));
        }
        VolumeResizeResult::IsSnapshot => {
            return Err(ErrorResponse::Conflict(format!(
                "Volume with UUID '{}' is a snapshot, which can not be resized.",
                *volume_uuid
            )));
        }
        VolumeResizeResult::SizeExceeded => {
            return Err(ErrorResponse::Conflict(
                "Maximum size of all volumes exceeded.".to_string(),
            ));
        }
    };

    let resized = grow_in_onsen(&volume, body.size, &context).await;
    // the volume keeps its old size, if the onsen failed
    let new_size = resized.as_ref().ok().map(|_| body.size as i64);
    volume_table::finish_resize(&volume_uuid, new_size, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    resized?;

    Ok(Json(super::get_volume_resp(&volume_uuid, &context)?))
}

/// Grows a volume in the storage-backend of its onsen-host.
///
/// # Arguments
///
/// * `volume` - The volume to grow
/// * `new_size` - The new size of the volume in GiB
/// * `context` - The user context of the request
///
/// # Returns
///
/// * `Ok(())` - If the volume was grown
/// * `Err(ErrorResponse)` - If the host or the onsen failed
async fn grow_in_onsen(
    volume: &volume_table::VolumeEntry,
    new_size: u64,
    context: &UserContext,
) -> Result<(), ErrorResponse> {
    let host = host_table::get_host(&volume.host_uuid, context).map_err(|e| {
        map_db_uuid_get_delete_error("onsen-host", &volume.host_uuid, e, Some(context))
    })?;
    volume::resize_volume(
        &host.address,
        &context.token,
        &config::INTERNAL_API_KEY,
        &volume.backend_id,
        super::size_in_bytes(new_size),
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(context)))?;
    Ok(())
}
