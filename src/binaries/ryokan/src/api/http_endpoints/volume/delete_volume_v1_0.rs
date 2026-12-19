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

use actix_web::web::Path;
use apistos::actix::NoContent;
use apistos::api_operation;
use uuid::Uuid;

use crate::database::backup_table::StatusChange;
use crate::database::volume_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "volume",
    summary = "Delete volume",
    description = r###"Delete a volume from the storage-backend, together with its secret.

A volume, which is used by a virtual machine or busy with another operation, and a snapshot,
which is restored right now, can't be deleted (`409`). A failed deletion leaves the volume in the state `DELETING` and can be repeated."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 409,
    error_code = 500
)]
pub async fn delete_volume(
    volume_uuid: Path<Uuid>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    let volume = volume_table::get_volume(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;

    let change = volume_table::start_delete(&volume_uuid, &context)
        .map_err(|e| map_db_uuid_get_delete_error("volume", &volume_uuid, e, Some(&context)))?;
    if change == StatusChange::WrongStatus {
        return Err(ErrorResponse::Conflict(format!(
            "Volume with UUID '{}' is in use or busy and can not be deleted.",
            *volume_uuid
        )));
    }

    super::remove_volume(&volume, &context).await?;

    Ok(NoContent)
}
