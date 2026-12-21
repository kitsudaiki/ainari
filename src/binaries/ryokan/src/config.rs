// Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>

// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at

//     http://www.apache.org/licenses/LICENSE-2.0

// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

use once_cell::sync::Lazy;
use serde::Deserialize;
use std::env;
use std::fs;
use std::process;

use ainari_common::config as ainari_config;
use ainari_common::secret::Secret;

/// Configuration structure for the application.
/// Contains settings for various components including debug flags,
/// storage configurations, API settings, database settings, and Miko endpoint.
///
/// # Fields
/// * `debug` - Enables debug logging when true.
/// * `skip_tls_verification` - When true, skips TLS certificate verification for insecure clients.
/// * `storage` - Configuration for storage settings.
/// * `api` - Configuration for API settings from ainari_common.
/// * `database_type` - Type of the database and so the database-group, which is used.
/// * `sqlite` - Configuration of a local sqlite-database from ainari_common.
/// * `mysql` - Configuration of a remote mysql-database from ainari_common.
/// * `miko` - Configuration for Miko endpoint settings from ainari_common.
#[derive(Debug, Deserialize)]
pub struct Config {
    // general values
    pub debug: bool,
    /// Target of the log-output, `stdout` or `log_file`
    #[serde(default)]
    pub log_type: ainari_config::LogType,
    /// Directory of the log-file, if `log_type` is `log_file`
    #[serde(default = "ainari_config::default_log_path")]
    pub log_path: String,
    /// Type of the database, which also selects the database-group, which is used
    pub database_type: ainari_config::DatabaseType,
    /// When true, skips TLS certificate verification for insecure clients.
    /// Defaults to false for security reasons.
    #[serde(default = "default_insecure_clients")]
    pub skip_tls_verification: bool,
    // groups
    pub storage: Storage,
    pub api: ainari_config::Api,
    /// Local sqlite-database, required if `database_type` is `sqlite`
    pub sqlite: Option<ainari_config::SqliteDatabase>,
    /// Remote mysql-database, required if `database_type` is `mysql`
    pub mysql: Option<ainari_config::MysqlDatabase>,
    pub miko: ainari_config::MikoEndpoint,
}

/// Default value for skip_tls_verification.
/// Returns false to enforce secure connections by default.
///
/// # Returns
/// bool - Always returns false.
fn default_insecure_clients() -> bool {
    false
}

/// Configuration structure for storage settings.
///
/// # Fields
/// * `tempfile_location` - Path where temporary files should be stored.
#[derive(Debug, Deserialize)]
pub struct Storage {
    pub tempfile_location: String,
}

/// Global singleton configuration instance.
/// Loads configuration from "/etc/ainari/ryokan.toml" file.
///
/// # Panics
/// Will panic and exit the program if:
/// * The configuration file cannot be read.
/// * The configuration file cannot be parsed as TOML.
pub static CONFIG: Lazy<Config> = Lazy::new(|| {
    // the path of the config-file can be overwritten, which the containers of the
    // docker-compose-setup use to mount their config to another place
    let file_path = match env::var("CONFIG_FILE") {
        Ok(value) => value,
        Err(_) => "/etc/ainari/ryokan.toml".to_owned(),
    };
    log::debug!("read config '{file_path}'");

    match fs::read_to_string(file_path.clone()) {
        Ok(content) => {
            log::debug!("successfully read config-file '{file_path}'");
            match toml::from_str(&content) {
                Ok(v) => {
                    log::info!("successfully loaded config '{file_path}'");
                    v
                }
                Err(e) => {
                    eprintln!("Failed to parse '{e}'");
                    eprintln!("{e}");
                    process::exit(1);
                }
            }
        }
        Err(e) => {
            eprintln!("Failed read config-file '{file_path}'");
            eprintln!("{e}");
            process::exit(1);
        }
    }
});

/// Address of miko, which is replaced by a fake miko in the http-tests
#[cfg(test)]
static MIKO_OVERRIDE: std::sync::Mutex<Option<ainari_config::MikoEndpoint>> =
    std::sync::Mutex::new(None);

/// Returns the endpoint of miko, where the endpoints of the other components and the quota are
/// read from.
///
/// # Returns
///
/// The endpoint of the config, or the fake miko of a http-test.
pub fn miko_endpoint() -> ainari_config::MikoEndpoint {
    #[cfg(test)]
    if let Some(endpoint) = MIKO_OVERRIDE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return endpoint;
    }
    CONFIG.miko.clone()
}

/// Replaces the endpoint of miko in a http-test.
///
/// # Arguments
///
/// * `endpoint` - The endpoint of the fake miko, or None for the endpoint of the config
#[cfg(test)]
pub fn set_miko_endpoint(endpoint: Option<ainari_config::MikoEndpoint>) {
    *MIKO_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = endpoint;
}

/// Global singleton for internal API key.
/// Loads the key from the "INTERNAL_API_KEY" environment variable.
///
/// # Panics
/// Will panic and exit the program if the environment variable is not set.
pub static INTERNAL_API_KEY: Lazy<Secret> = Lazy::new(|| match env::var("INTERNAL_API_KEY") {
    Ok(value) => Secret::from(value),
    Err(_) => {
        log::error!("env-variable 'INTERNAL_API_KEY' was not set.)");
        process::exit(1);
    }
});

/// Global singleton for Onsen registration key.
/// Loads the key from the "ONSEN_REGISTRATION_KEY" environment variable.
///
/// # Panics
/// Will panic and exit the program if the environment variable is not set.
pub static ONSEN_REGISTRATION_KEY: Lazy<Secret> =
    Lazy::new(|| match env::var("ONSEN_REGISTRATION_KEY") {
        Ok(value) => Secret::from(value),
        Err(_) => {
            log::error!("env-variable 'ONSEN_REGISTRATION_KEY' was not set.)");
            process::exit(1);
        }
    });
