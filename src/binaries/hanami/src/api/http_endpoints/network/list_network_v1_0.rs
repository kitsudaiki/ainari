// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::database::network_table;

use ainari_api::error_mapping::*;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::network_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "network",
    summary = "List networks",
    description = r###"List basic information of all networks from the database."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_network(context: UserContext) -> Result<Json<NetworkListResp>, ErrorResponse> {
    // get networks from db
    let networks = network_table::list_networks(&context)
        .map_err(|e| map_db_list_error("hosts", e, Some(&context)))?;

    // prepare response
    let mut resp = NetworkListResp {
        networks: Vec::new(),
    };

    // fill reponse
    for network in networks {
        // add single object to the reponse-list
        let obj = NetworkBasicResp {
            uuid: network.uuid,
            name: network.name,
            subnet: network.subnet,
            disable_encryption: network.disable_encryption,
        };

        resp.networks.push(obj);
    }

    Ok(Json(resp))
}
