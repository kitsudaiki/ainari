// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use actix_web::web::Path;
use apistos::api_operation;

use crate::database::quota_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::quota_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "quota",
    summary = "Set quota",
    description = r###"Update the quota of a specific project.

Only the values, which are not 0, are applied, so single limits can be changed
without providing all of them. This can only be done by an admin."###,
    error_code = 400,
    error_code = 401,
    error_code = 404,
    error_code = 500
)]
pub async fn set_quota_admin(
    project_id: Path<String>,
    body: Json<QuotaSetReq>,
    context: UserContext,
) -> Result<Json<QuotaResp>, ErrorResponse> {
    // validate request
    check_admin_context(&context)?;

    // get current quota of the project from database
    let mut current_quota = quota_table::get_quota(&project_id, &context)
        .map_err(|e| map_db_id_get_delete_error("quota", &project_id, e, Some(&context)))?;

    // update values to set
    if body.max_virtual_machine != 0 {
        current_quota.max_virtual_machine = body.max_virtual_machine;
    }
    if body.max_image != 0 {
        current_quota.max_image = body.max_image;
    }
    if body.max_secret != 0 {
        current_quota.max_secret = body.max_secret;
    }
    if body.max_network != 0 {
        current_quota.max_network = body.max_network;
    }
    if body.max_floating_ip != 0 {
        current_quota.max_floating_ip = body.max_floating_ip;
    }
    if body.max_volume != 0 {
        current_quota.max_volume = body.max_volume;
    }
    if body.max_volume_size != 0 {
        current_quota.max_volume_size = body.max_volume_size;
    }
    if body.max_object != 0 {
        current_quota.max_object = body.max_object;
    }
    if body.max_object_size != 0 {
        current_quota.max_object_size = body.max_object_size;
    }

    // update values in database
    quota_table::set_quota(&project_id, &current_quota.limits(), &context)
        .map_err(|e| map_db_id_get_delete_error("quota", &project_id, e, Some(&context)))?;

    // get new quota of the project from database
    let quota = quota_table::get_quota(&project_id, &context)
        .map_err(|e| map_db_id_get_delete_error("quota", &project_id, e, Some(&context)))?;

    let resp = QuotaResp {
        project_id: quota.id,
        max_virtual_machine: quota.max_virtual_machine,
        max_image: quota.max_image,
        max_secret: quota.max_secret,
        max_network: quota.max_network,
        max_floating_ip: quota.max_floating_ip,
        max_volume: quota.max_volume,
        max_volume_size: quota.max_volume_size,
        max_object: quota.max_object,
        max_object_size: quota.max_object_size,
        created_by: quota.created_by,
        created_at: quota.created_at,
        updated_by: quota.updated_by,
        updated_at: quota.updated_at,
    };

    Ok(Json(resp))
}
