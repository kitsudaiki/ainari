// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

mod api;
mod config;
mod core;
mod database;

use ainari_api::omikuji_logging::OmikujiLogging;

/// Entrypoint of the torii.
///
/// Gateway with its routes, proxies, packet-filters and NAT-configuration.
///
/// Sets up the logging, initializes the database and then hands over to the http-server,
/// which blocks until the service is stopped.
///
/// The proxy-handler and the routing-state (interfaces, TAP-devices, routes, packet-filters and
/// floating IPs) are restored from the database on startup, so the gateway serves the
/// connections, which already existed before the restart.
///
/// # Returns
///
/// `Ok(())` after a clean shutdown, or the error, which made the startup fail.
#[actix_web::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = &config::CONFIG;
    ainari_common::logger::init_logger(config.log_type, &config.log_path, "torii", config.debug)?;

    OmikujiLogging::new(
        "torii",
        &config.miko,
        &config::INTERNAL_API_KEY,
        config.skip_tls_verification,
    )
    .init();

    database::init_database()?;

    // restarts the proxies, loads the eBPF-datapath and re-programs everything, which was
    // configured over the endpoints before the restart
    core::restore::restore_gateway_state().await?;

    // takes part in the MLS-groups of the networks, which need encryption on this gateway
    core::mls_key_exchange::agent::spawn_agent();

    api::http_server::run_server().await?;

    Ok(())
}
