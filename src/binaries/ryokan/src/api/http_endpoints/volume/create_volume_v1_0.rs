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
use uuid::Uuid;
use validator::Validate;

use crate::database::volume_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;

#[api_operation(
    tag = "volume",
    summary = "Create new volume",
    description = r###"Create a new, empty volume with the given size in GiB.

The volume is stored in the storage-backend of an onsen-host, which supports volumes, and can be
attached by every sakura-host as disk of a virtual machine. It is always encrypted by the
sakura-host, which attaches it, with its own secret in the omamori, so the onsen only stores
cipher-text. The encryption-header is part of the volume, so the usable size is a bit smaller.

The volume is `AVAILABLE`, when it is returned. It counts to the quota `max_volume` and
`max_volume_size` of the project (`409`, if the quota is exceeded). If no onsen-host supports
volumes, the volume can't be created (`409`)."###,
    error_code = 400,
    error_code = 401,
    error_code = 409,
    error_code = 500
)]
pub async fn create_volume(
    body: Json<VolumeCreateReq>,
    context: UserContext,
) -> Result<CreatedJson<VolumeResp>, ErrorResponse> {
    body.validate()
        .map_err(|e| ErrorResponse::BadRequest(format!("Invalid input: {e}")))?;

    let volume_uuid = Uuid::new_v4();
    super::register_volume(&volume_uuid, &body.name, body.size, false, None, &context).await?;

    volume_table::change_volume_status(
        &volume_uuid,
        &[VolumeStatus::Creating],
        VolumeStatus::Available,
        &context,
    )
    .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;

    Ok(CreatedJson(super::get_volume_resp(&volume_uuid, &context)?))
}
