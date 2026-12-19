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
use apistos::api_operation;

use crate::database::quota_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::quota_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "quota",
    summary = "List quotas",
    description = r###"List basic information of all quotas from the database.

This can only be done by an admin."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_quota_admin(context: UserContext) -> Result<Json<QuotaListResp>, ErrorResponse> {
    // validate request
    check_admin_context(&context)?;

    let quotas = quota_table::list_quotas(&context)
        .map_err(|e| map_db_list_error("quotas", e, Some(&context)))?;

    let mut resp = QuotaListResp { quotas: Vec::new() };

    for quota in quotas {
        let obj = QuotaBasicResp {
            project_id: quota.id,
            max_virtual_machine: quota.max_virtual_machine,
            max_image: quota.max_image,
            max_secret: quota.max_secret,
            max_network: quota.max_network,
            max_floating_ip: quota.max_floating_ip,
            max_volume: quota.max_volume,
            max_volume_size: quota.max_volume_size,
        };

        resp.quotas.push(obj);
    }

    Ok(Json(resp))
}
