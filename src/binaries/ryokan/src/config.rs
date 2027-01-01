// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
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
/// * `object_store` - Configuration of the object store.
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
    /// Settings of the object store, which has defaults for all values
    #[serde(default)]
    pub object_store: ObjectStore,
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

/// Configuration of the object store.
#[derive(Debug, Deserialize)]
pub struct ObjectStore {
    /// Maximum size of a single uploaded file in bytes
    #[serde(default = "default_max_file_size")]
    pub max_file_size: u64,
    /// Base64-encoded 256-bit key, with which the public files are encrypted. Without it, the
    /// public access of the object store is disabled.
    #[serde(default)]
    pub public_file_key: Option<Secret>,
}

impl Default for ObjectStore {
    fn default() -> Self {
        ObjectStore {
            max_file_size: default_max_file_size(),
            public_file_key: None,
        }
    }
}

/// Default maximum size of a single file of the object store.
///
/// # Returns
/// u64 - 1 GiB
fn default_max_file_size() -> u64 {
    1 << 30
}

/// Checks the settings of the object store, so an invalid key is already detected at startup
/// and not only with the first public file.
///
/// # Arguments
/// * `object_store` - The settings of the object store
///
/// # Returns
/// `Ok(())`, or a description of the invalid setting
pub fn check_object_store(object_store: &ObjectStore) -> Result<(), String> {
    if object_store.max_file_size == 0 {
        return Err("'object_store.max_file_size' must be bigger than 0".to_string());
    }
    if let Some(key) = &object_store.public_file_key {
        let decoded = STANDARD
            .decode(key.reveal().trim())
            .map_err(|_| "'object_store.public_file_key' is not valid base64".to_string())?;
        if decoded.len() != 32 {
            return Err(
                "'object_store.public_file_key' must be a base64-encoded 256-bit key".to_string(),
            );
        }
    }
    Ok(())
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

/// Key of the public files, which is replaced in the http-tests. The outer `Option` is the
/// override itself, the inner one the key.
#[cfg(test)]
static PUBLIC_FILE_KEY_OVERRIDE: std::sync::Mutex<Option<Option<Secret>>> =
    std::sync::Mutex::new(None);

/// Returns the key, with which the public files of the object store are encrypted.
///
/// # Returns
///
/// The key of the config, or None, if the public access is disabled.
pub fn public_file_key() -> Option<Secret> {
    #[cfg(test)]
    if let Some(key) = PUBLIC_FILE_KEY_OVERRIDE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return key;
    }
    CONFIG.object_store.public_file_key.clone()
}

/// Replaces the key of the public files in a http-test.
///
/// # Arguments
///
/// * `key` - None for the key of the config, `Some(None)` to disable the public access
#[cfg(test)]
pub fn set_public_file_key(key: Option<Option<Secret>>) {
    *PUBLIC_FILE_KEY_OVERRIDE
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = key;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn object_store(max_file_size: u64, public_file_key: Option<&str>) -> ObjectStore {
        ObjectStore {
            max_file_size,
            public_file_key: public_file_key.map(Secret::from),
        }
    }

    #[test]
    fn test_check_object_store() {
        let key = STANDARD.encode([7u8; 32]);
        assert!(check_object_store(&ObjectStore::default()).is_ok());
        assert!(check_object_store(&object_store(1, Some(&key))).is_ok());

        assert!(check_object_store(&object_store(0, None)).is_err());
        assert!(check_object_store(&object_store(1, Some("not base64!"))).is_err());
        let short_key = STANDARD.encode([7u8; 16]);
        assert!(check_object_store(&object_store(1, Some(&short_key))).is_err());
    }

    #[test]
    fn test_object_store_defaults() {
        let object_store: ObjectStore = toml::from_str("").unwrap();
        assert_eq!(object_store.max_file_size, 1 << 30);
        assert!(object_store.public_file_key.is_none());
    }
}
