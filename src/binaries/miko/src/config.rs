// SPDX-FileCopyrightText: 2025 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

use once_cell::sync::Lazy;
use serde::Deserialize;
use std::env;
use std::fs;
use std::process;

use ainari_api_structs::auth_structs::TokenAlgorithm;
use ainari_common::config as ainari_config;
use ainari_common::secret::Secret;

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
    /// Flag to skip TLS verification (insecure) for the requests against the other components
    #[serde(default)]
    pub skip_tls_verification: bool,
    // groups
    pub auth: Auth,
    pub api: ainari_config::Api,
    /// Local sqlite-database, required if `database_type` is `sqlite`
    pub sqlite: Option<ainari_config::SqliteDatabase>,
    /// Remote mysql-database, required if `database_type` is `mysql`
    pub mysql: Option<ainari_config::MysqlDatabase>,
    pub endpoints: ainari_config::Endpoints,
}

#[derive(Debug, Deserialize)]
pub struct Auth {
    /// Path to the private key (PKCS#8 PEM), with which the tokens are signed
    pub signing_key_path: String,
    /// Algorithm of the tokens, which has to match the type of the signing-key
    #[serde(default)]
    pub signing_algorithm: TokenAlgorithm,
    /// Additional public keys, which are only used to verify tokens
    #[serde(default)]
    pub verification_keys: Vec<VerificationKey>,
    /// Lifetime of the access-tokens in seconds
    #[serde(default = "default_access_token_expire_time")]
    pub access_token_expire_time: u64,
    /// Maximal lifetime of a user-session in seconds, after which a new login is required
    #[serde(default = "default_max_session_lifetime")]
    pub max_session_lifetime: u64,
    /// Maximal lifetime of a job-session in seconds, after which the job can't refresh its tokens
    /// anymore
    #[serde(default = "default_max_session_lifetime")]
    pub max_job_session_lifetime: u64,
    /// Seconds between two requests of the revocation-state by the other components
    #[serde(default = "default_revocation_sync_interval")]
    pub revocation_sync_interval: u64,
    /// Users, for which the multi-factor authentication is mandatory
    #[serde(default)]
    pub mfa_required: MfaRequired,
    /// Name of the service in the authenticator apps of the users
    #[serde(default = "default_mfa_issuer")]
    pub mfa_issuer: String,
    /// Lifetime of an mfa-token of the second step of a login in seconds
    #[serde(default = "default_mfa_challenge_lifetime")]
    pub mfa_challenge_lifetime: u64,
    /// Number of wrong codes per challenge and per method, before the challenge is deleted and
    /// the method is locked
    #[serde(default = "default_mfa_max_failed_attempts")]
    pub mfa_max_failed_attempts: u32,
    /// Seconds, which a method stays locked after too many wrong codes
    #[serde(default = "default_mfa_lockout_time")]
    pub mfa_lockout_time: u64,
}

/// Users, for which the multi-factor authentication is mandatory. Users without a confirmed
/// method have to enroll at their next login.
#[derive(Debug, Deserialize, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum MfaRequired {
    /// Optional for all users
    #[default]
    None,
    /// Mandatory for the global admins
    Admins,
    /// Mandatory for all users
    All,
}

fn default_access_token_expire_time() -> u64 {
    300
}

fn default_max_session_lifetime() -> u64 {
    6 * 3600
}

fn default_revocation_sync_interval() -> u64 {
    5
}

fn default_mfa_issuer() -> String {
    "ainari".to_string()
}

fn default_mfa_challenge_lifetime() -> u64 {
    300
}

fn default_mfa_max_failed_attempts() -> u32 {
    5
}

fn default_mfa_lockout_time() -> u64 {
    300
}

/// Public key, which is accepted for the verification of tokens, but not used for signing.
#[derive(Debug, Deserialize)]
pub struct VerificationKey {
    /// Path to the public key (PEM)
    pub path: String,
    /// Algorithm of the tokens, which are verified with this key
    pub algorithm: TokenAlgorithm,
}

// Global singleton config
pub static CONFIG: Lazy<Config> = Lazy::new(|| {
    // the path of the config-file can be overwritten, which the containers of the
    // docker-compose-setup use to mount their config to another place
    let file_path = match env::var("CONFIG_FILE") {
        Ok(value) => value,
        Err(_) => "/etc/ainari/miko.toml".to_owned(),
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

pub static INTERNAL_API_KEY: Lazy<Secret> = Lazy::new(|| match env::var("INTERNAL_API_KEY") {
    Ok(value) => Secret::from(value),
    Err(_) => {
        log::error!("env-variable 'INTERNAL_API_KEY' was not set.)");
        process::exit(1);
    }
});
