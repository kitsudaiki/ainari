// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use super::backend_type_of;
use crate::database::host_table;

use ainari_api::common_functions::*;
use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::host_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "host",
    summary = "List hosts",
    description = r###"List basic information of all hosts from the database."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_host_admin(context: UserContext) -> Result<Json<HostListResp>, ErrorResponse> {
    check_admin_context(&context)?;

    let hosts = host_table::list_hosts(&context)
        .map_err(|e| map_db_list_error("onsen-hosts", e, Some(&context)))?;

    let mut resp = HostListResp { hosts: Vec::new() };

    for host in hosts {
        let uuid = host.uuid;
        let backend_type = backend_type_of(&host)?;
        let obj = HostBasicResp {
            uuid,
            name: host.name,
            host_address: host.address,
            is_backup_target: host.is_backup_target,
            backend_type,
            supports_volumes: host.supports_volumes,
        };

        resp.hosts.push(obj);
    }

    Ok(Json(resp))
}
