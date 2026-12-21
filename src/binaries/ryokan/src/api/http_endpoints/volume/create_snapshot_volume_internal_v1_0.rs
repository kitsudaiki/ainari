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

use actix_web::web::Json;
use apistos::actix::CreatedJson;
use apistos::api_operation;
use validator::Validate;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;

#[api_operation(
    tag = "volume",
    summary = "Register snapshot-volume (internal)",
    description = r###"Register a new, empty snapshot-volume, into which a sakura-host copies the
root-disk of a virtual machine, whose root-disk is a volume.

The snapshot is marked with `is_snapshot` and stays `CREATING`, until the sakura-host sets it to
`AVAILABLE` or `ERROR` with `status/internal`. It counts to the quota `max_volume` and
`max_volume_size` of the project immediately (`409`, if the quota is exceeded). With
`secret_uuid`, the snapshot is encrypted with a clone of this already existing secret of the
omamori, instead of a new generated secret.

A snapshot-volume can't be the root-disk of a virtual machine and can't be resized.

This is an internal call, which is protected by the internal api-key."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn create_snapshot_volume_internal(
    body: Json<VolumeSnapshotInternalReq>,
    context: UserContext,
) -> Result<CreatedJson<VolumeInternalResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let volume = super::register_volume(
        &body.uuid,
        &body.name,
        body.size,
        true,
        body.secret_uuid.as_ref(),
        &context,
    )
    .await?;

    Ok(CreatedJson(super::volume_internal_resp(volume)?))
}
