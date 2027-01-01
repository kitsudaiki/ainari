// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;

use env_logger::{Builder, Target};
use log::LevelFilter;

use crate::config::LogType;

/// Initializes the global logger of a service
///
/// The log-level can still be overwritten with the env-variable `RUST_LOG`.
///
/// # Arguments
///
/// * `log_type` - Target of the log-output
/// * `log_path` - Directory of the log-file, only used for `LogType::LogFile`
/// * `service_name` - Name of the service, which is used as name of the log-file
/// * `debug` - Enables debug-logs if true
///
/// # Returns
///
/// `Ok(())` if successful, otherwise the error of creating or opening the log-file
pub fn init_logger(
    log_type: LogType,
    log_path: &str,
    service_name: &str,
    debug: bool,
) -> Result<(), io::Error> {
    let mut builder = Builder::from_default_env();
    match log_type {
        LogType::Stdout => {
            builder.target(Target::Stdout);
        }
        LogType::LogFile => {
            fs::create_dir_all(log_path)?;
            let file_path = Path::new(log_path).join(format!("{service_name}.log"));
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(file_path)?;
            builder.target(Target::Pipe(Box::new(file)));
        }
    }
    builder.init();

    if !debug {
        log::set_max_level(LevelFilter::Info);
    }
    Ok(())
}
