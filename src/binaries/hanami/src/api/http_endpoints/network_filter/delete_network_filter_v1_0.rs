// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use actix_web::web::Path;
use apistos::actix::NoContent;
use apistos::api_operation;

use crate::config;
use crate::core::network_filter::{
    NETWORK_FILTER_LOCK, resolve_filter_target, store_network_filter,
};

use ainari_api::error_mapping::map_ainari_error_to_api_response;
use ainari_api::errors::ErrorResponse;
use ainari_api_structs::network_filter_structs::*;
use ainari_api_structs::user_context::UserContext;
use ainari_clients::network_filter as network_filter_clients;

#[api_operation(
    tag = "network_filter",
    summary = "Delete network_filter",
    description = r###"Delete the packet filter of one direction of a virtual_machine.

Both include-lists are emptied in one step on the torii of the host of the virtual_machine, which
puts this direction back into its unrestricted default state."###,
    error_code = 400,
    error_code = 401,
    error_code = 403,
    error_code = 404,
    error_code = 500
)]
pub async fn delete_network_filter(
    path: Path<NetworkFilterPath>,
    context: UserContext,
) -> Result<NoContent, ErrorResponse> {
    let NetworkFilterPath {
        virtual_machine_uuid,
        direction,
    } = path.into_inner();

    let _lock = NETWORK_FILTER_LOCK.lock().await;
    let target = resolve_filter_target(&virtual_machine_uuid, &context).await?;

    // the torii of the host of the virtual_machine empties both include-lists of the filter
    let filter_resp = network_filter_clients::clear_filter(
        &target.torii,
        &context.token,
        &config::INTERNAL_API_KEY,
        target.vni,
        &target.ip,
        direction,
        config::CONFIG.skip_tls_verification,
    )
    .await
    .map_err(|e| map_ainari_error_to_api_response(e, Some(&context)))?;

    store_network_filter(&virtual_machine_uuid, direction, &filter_resp, &context)?;

    Ok(NoContent)
}
