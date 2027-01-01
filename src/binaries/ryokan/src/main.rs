// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::fs;

mod api;
mod config;
mod core;
mod database;
mod onsen_functions;

use ainari_api::omikuji_logging::OmikujiLogging;

use ainari_common::functions::clear_directory;

/// Entrypoint of the ryokan.
///
/// Manages the onsen-hosts together with the images stored on them.
///
/// Sets up the logging, initializes the database and then hands over to the http-server,
/// which blocks until the service is stopped.
///
/// The temporary directory is cleared on startup, so leftovers of a previous run are removed
/// before new uploads are handled.
///
/// # Returns
///
/// `Ok(())` after a clean shutdown, or the error, which made the startup fail.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = &config::CONFIG;
    ainari_common::logger::init_logger(config.log_type, &config.log_path, "ryokan", config.debug)?;

    OmikujiLogging::new(
        "ryokan",
        &config.miko,
        &config::INTERNAL_API_KEY,
        config.skip_tls_verification,
    )
    .init();

    // an invalid key for the public files is detected before anything is served
    if let Err(e) = config::check_object_store(&config.object_store) {
        log::error!("Invalid config: {e}");
        return Err(e.into());
    }

    // create directories if they not exist
    let tempfile_dir = config::CONFIG.storage.tempfile_location.clone();
    fs::create_dir_all(&tempfile_dir)?;
    let _ = clear_directory(&tempfile_dir);

    database::init_database()?;

    api::http_server::run_server()?;

    Ok(())
}
