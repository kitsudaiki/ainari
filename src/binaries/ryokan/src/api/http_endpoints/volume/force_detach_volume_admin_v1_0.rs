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

use ainari_api::common_functions::check_admin_context;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;

#[api_operation(
    tag = "volume",
    summary = "Force detach of volume",
    description = r###"Release a volume, which is attached by a sakura-host, which doesn't run
anymore. This can only be done by an admin.

The volume is `AVAILABLE` afterwards, also if its virtual machine was migrated. Only an attached
volume, which is no snapshot and not restored right now, can be released (`409` otherwise).

The admin must make sure, that the sakura-host is really off and doesn't use the volume anymore,
otherwise two hosts write into the same volume and destroy its content."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn force_detach_volume_admin(
    volume_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<Json<VolumeResp>, ErrorResponse> {
    check_admin_context(&context)?;

    let change = volume_table::force_detach(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    if change == StatusChange::WrongStatus {
        return Err(ErrorResponse::Conflict(format!(
            "Volume with UUID '{}' is not attached, a snapshot or restored right now.",
            *volume_uuid
        )));
    }

    Ok(Json(super::get_volume_resp(&volume_uuid, &context)?))
}
