// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::database::volume_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::volume_structs::*;

#[api_operation(
    tag = "volume",
    summary = "List volumes",
    description = r###"List basic information of all volumes of the project, including the
snapshot-volumes."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_volume(context: UserContext) -> Result<Json<VolumeListResp>, ErrorResponse> {
    let volumes = volume_table::list_volumes(&context)
        .map_err(|e| map_db_list_error("volumes", e, Some(&context)))?;

    let mut resp = VolumeListResp {
        volumes: Vec::new(),
    };
    for volume in volumes {
        resp.volumes.push(VolumeBasicResp {
            volume_status: super::volume_status_of(&volume)?,
            uuid: volume.uuid,
            name: volume.name,
            size: volume.size as u64,
            is_snapshot: volume.is_snapshot,
            attached_vm_uuid: volume.attached_vm_uuid,
        });
    }

    Ok(Json(resp))
}
