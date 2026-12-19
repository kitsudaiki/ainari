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

use crate::config;
use crate::database::meta_virtual_machine_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::user_context::UserContext;
use ainari_api_structs::virtual_machine_structs::*;
use ainari_clients::endpoints::*;
use ainari_clients::proxy as proxy_clients;

#[api_operation(
    tag = "virtual_machine",
    summary = "List virtual_machines",
    description = r###"List basic information of all virtual_machines from the database.

The memory is given in MiB and the disk-size in GiB."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_virtual_machine(
    context: UserContext,
) -> Result<Json<VirtualMachineListResp>, ErrorResponse> {
    // get virtual_machines from db
    let virtual_machines = meta_virtual_machine_table::list_meta_virtual_machines(&context)
        .map_err(|e| map_db_list_error("hosts", e, Some(&context)))?;

    // get endpoints from miko
    let miko_endpoint = &config::CONFIG.miko;
    let endpoints = get_endpoints(miko_endpoint, config::CONFIG.skip_tls_verification)
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

    // prepare response
    let mut resp = VirtualMachineListResp {
        virtual_machines: Vec::new(),
    };

    // fill reponse
    for virtual_machine in virtual_machines {
        let uuid = virtual_machine.uuid;

        // get port of the virtual_machine from torii
        let proxy_uuid = virtual_machine.proxy_uuid;
        let proxy_resp = proxy_clients::get_proxy(
            &endpoints.torii,
            &context.token,
            &proxy_uuid,
            config::CONFIG.skip_tls_verification,
        )
        .await
        .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

        // add single object to the reponse-list
        // the number of cores comes from an i32 at the reservation, so it always fits
        let number_of_cores = i32::try_from(virtual_machine.number_of_cores).map_err(|_| {
            ainari_api::report_internal_error!(
                Some(&context),
                "Invalid number of cores of virtual_machine with UUID '{uuid}'."
            );
            ErrorResponse::InternalError("Internal Error".to_string())
        })?;

        let disk_type = virtual_machine.disk_type.parse().map_err(|e| {
            ainari_api::report_internal_error!(
                Some(&context),
                "Invalid disk-type of virtual_machine with UUID '{uuid}': {e}"
            );
            ErrorResponse::InternalError("Internal Error".to_string())
        })?;

        let obj = VirtualMachineBasicResp {
            uuid,
            name: virtual_machine.name.clone(),
            proxy_address: proxy_resp.address,
            number_of_cores,
            memory_size: virtual_machine.memory_size,
            disk_type,
            disk_size: virtual_machine.disk_size,
        };

        resp.virtual_machines.push(obj);
    }

    Ok(Json(resp))
}
