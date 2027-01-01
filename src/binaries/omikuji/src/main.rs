// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

mod api;
mod config;
mod database;

use ainari_api::omikuji_logging::OmikujiLogging;

/// Entrypoint of the omikuji.
///
/// Central collection of the error-messages and audit-logs of all components.
///
/// Sets up the logging, initializes the database and then hands over to the http-server,
/// which blocks until the service is stopped.
///
/// # Returns
///
/// `Ok(())` after a clean shutdown, or the error, which made the startup fail.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = &config::CONFIG;
    ainari_common::logger::init_logger(config.log_type, &config.log_path, "omikuji", config.debug)?;

    // the entries are added over the internal endpoints, so they are not logged themselves,
    // because else each added entry would add another entry
    OmikujiLogging::new(
        "omikuji",
        &config.miko,
        &config::INTERNAL_API_KEY,
        config.skip_tls_verification,
    )
    .skip_internal_endpoints()
    .init();

    database::init_database()?;

    api::http_server::run_server()?;

    Ok(())
}
