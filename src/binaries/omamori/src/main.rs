// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

mod api;
mod config;
mod core;
mod database;

use ainari_api::omikuji_logging::OmikujiLogging;

/// Entrypoint of the omamori.
///
/// Manages the public-keys and the secrets of the users.
///
/// Sets up the logging, initializes the database and then hands over to the http-server,
/// which blocks until the service is stopped.
///
/// # Returns
///
/// `Ok(())` after a clean shutdown, or the error, which made the startup fail.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = &config::CONFIG;
    ainari_common::logger::init_logger(config.log_type, &config.log_path, "omamori", config.debug)?;

    OmikujiLogging::new(
        "omamori",
        &config.miko,
        &config::INTERNAL_API_KEY,
        config.skip_tls_verification,
    )
    .init();

    database::init_database()?;

    api::http_server::run_server()?;

    Ok(())
}
