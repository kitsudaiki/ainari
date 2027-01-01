// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::core::ebpf_interface::EBPF_INTERFACE_HANDLE;
use crate::core::models::Route;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::route_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "route",
    summary = "List routes",
    description = r###"List all dynamically configured routes currently managing packet flow via eBPF."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_route_internal(
    _context: UserContext,
) -> Result<Json<RouteListResp>, ErrorResponse> {
    let ebpf_interf = EBPF_INTERFACE_HANDLE.lock().await;

    let mut routes: Vec<Route> = ebpf_interf.routes.values().cloned().collect();
    routes.sort_by_key(|route| (route.vni, route.dest_ip));

    let mut resp = RouteListResp::default();
    for route in routes {
        let converted_route = RouteResp {
            uuid: route.uuid,
            vni: route.vni,
            dest_ip: route.dest_ip,
            target_iface: route.target_iface,
            gateway_ip: route.gateway_ip,
            next_hop_ip: route.next_hop_ip,
            next_hop_mac: route.next_hop_mac,
            encrypted: route.encrypted,
        };

        resp.routes.push(converted_route);
    }

    Ok(Json(resp))
}
