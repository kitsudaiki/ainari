// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

mod api;
mod config;
mod core;
mod database;

use ainari_api::omikuji_logging::OmikujiLogging;

/// Entrypoint of the hanami.
///
/// Manages the sakura-hosts, the virtual networks and the floating ip-addresses.
///
/// Sets up the logging, initializes the database and then hands over to the http-server,
/// which blocks until the service is stopped.
///
/// # Returns
///
/// `Ok(())` after a clean shutdown, or the error, which made the startup fail.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = &config::CONFIG;
    ainari_common::logger::init_logger(config.log_type, &config.log_path, "hanami", config.debug)?;

    OmikujiLogging::new(
        "hanami",
        &config.miko,
        &config::INTERNAL_API_KEY,
        config.skip_tls_verification,
    )
    .init();

    database::init_database()?;

    // the key, which signs the membership-grants, is checked at the start. Its public key is
    // what izakaya and the torii need in their configs.
    let key = &config::MLS_GRANT_SIGNING_KEY;
    log::info!(
        "MLS grant public key: {}",
        ainari_api_structs::mls_structs::encode_verifying_key(key)
    );

    // brings the grants back, if izakaya lost them, and keeps them from expiring
    core::mls::spawn_grant_refresher(config.network.mls_grant_refresh_interval);

    api::http_server::run_server()?;

    Ok(())
}
