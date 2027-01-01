// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Json;
use apistos::api_operation;

use crate::core::ebpf_interface::EBPF_INTERFACE_HANDLE;
use crate::core::filter::filter_resp;

use ainari_api::errors::ErrorResponse;
use ainari_api_structs::network_filter_structs::*;
use ainari_api_structs::user_context::UserContext;

#[api_operation(
    tag = "network_filter",
    summary = "List filters",
    description = r###"List every packet filter of the gateway.

Addresses without any include-list are left out: they carry everything and have
no entry in the eBPF filter maps either."###,
    error_code = 401,
    error_code = 500
)]
pub async fn list_filter_internal(
    _context: UserContext,
) -> Result<Json<FilterListResponse>, ErrorResponse> {
    let ebpf_interf = EBPF_INTERFACE_HANDLE.lock().await;

    let mut filters: Vec<FilterResp> = ebpf_interf
        .filters
        .keys()
        .map(|key| filter_resp(&ebpf_interf, *key))
        .collect();
    filters.sort_by_key(|entry| (entry.vni, entry.ip, entry.direction));

    Ok(Json(FilterListResponse { filters }))
}
