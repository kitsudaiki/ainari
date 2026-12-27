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

/// Configuration structure for the Sakura service.
/// This struct contains all the necessary configuration parameters
/// for the service to function properly.
#[derive(Debug, Deserialize)]
pub struct Config {
    // general values
    /// Enable debug logging if set to true.
    pub debug: bool,
    /// Target of the log-output, `stdout` or `log_file`
    #[serde(default)]
    pub log_type: ainari_config::LogType,
    /// Directory of the log-file, if `log_type` is `log_file`
    #[serde(default = "ainari_config::default_log_path")]
    pub log_path: String,
    /// Skip TLS verification for client connections if set to true.
    /// Defaults to false for security reasons.
    #[serde(default = "default_insecure_clients")]
    pub skip_tls_verification: bool,
    /// Address where the service will be available.
    pub address: String,
    /// Address of the external api, which the proxies of the virtual_machines forward to. The
    /// proxies don't terminate tls, so the clients get the certificate of this api directly. The
    /// internal endpoints are not reachable over it. If not set, the proxies forward to `address`.
    #[serde(default)]
    pub external_address: Option<String>,
    // groups
    /// Configuration for processing-related parameters.
    pub processing: Processing,
    /// Configuration for API-related parameters.
    pub api: ainari_config::Api,
    /// Configuration for storage-related parameters.
    pub storage: Storage,
    /// Configuration of the hypervisor, which runs the virtual machines.
    #[serde(default)]
    pub hypervisor: Hypervisor,
    /// Resources of the host, which are not available for virtual machines.
    #[serde(default)]
    pub host: Host,
    /// Configuration of the volumes, which are attached as disks of the virtual machines.
    #[serde(default)]
    pub volumes: Volumes,
    /// Configuration for database-related parameters.
    pub database: ainari_config::Database,
    /// Configuration for Miko endpoint parameters.
    pub miko: ainari_config::MikoEndpoint,
}

/// Default function for skip_tls_verification configuration.
/// Returns false to ensure TLS verification is enabled by default.
///
/// # Returns
/// bool - false by default
fn default_insecure_clients() -> bool {
    false
}

/// Configuration structure for storage parameters.
/// Contains settings related to file storage.
#[derive(Debug, Deserialize)]
pub struct Storage {
    pub local_vm_storage_path: String,
    pub tempfile_location: String,
}

/// Resources of the host, which are reserved for the host itself, for example for the
/// operating-system and the services of ainari. They are subtracted from the resources of the
/// host, before these are reported to hanami, so no virtual machines are scheduled on them.
#[derive(Debug, Deserialize, Default)]
pub struct Host {
    /// Number of cpu-threads, which are reserved for the host
    #[serde(default)]
    pub reserved_cores: u64,
    /// Memory in MiB, which is reserved for the host
    #[serde(default)]
    pub reserved_memory: u64,
    /// Disk-space in GiB, which is reserved for the host
    #[serde(default)]
    pub reserved_disk: u64,
}

/// Configuration of the volumes, which are stored by the onsen-hosts and attached as disks of the
/// virtual machines. The privileged steps of the attachment are executed by the neko.
#[derive(Debug, Deserialize)]
pub struct Volumes {
    /// Directory, below which the NFS-exports of the onsen-hosts are mounted. It has to be the
    /// same as `NEKO_VOLUME_PATH` of the neko.
    #[serde(default = "default_volume_mount_path")]
    pub mount_path: String,
    /// Path of the unix-socket of the neko, which executes the privileged commands
    #[serde(default = "default_neko_socket_path")]
    pub neko_socket_path: String,
    /// Interface of the storage network, over which the NFS-exports are mounted. It is moved into
    /// the network-namespace of sakura from the outside, so sakura waits for it at its start.
    #[serde(default)]
    pub storage_iface: Option<String>,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            mount_path: default_volume_mount_path(),
            neko_socket_path: default_neko_socket_path(),
            storage_iface: None,
        }
    }
}

/// Default directory, below which the NFS-exports are mounted
fn default_volume_mount_path() -> String {
    "/var/lib/ainari/sakura/volumes".to_owned()
}

/// Default path of the unix-socket of the neko
fn default_neko_socket_path() -> String {
    "/run/ainari/neko/neko.sock".to_owned()
}

/// Configuration of the hypervisor, which runs the virtual machines.
#[derive(Debug, Deserialize)]
pub struct Hypervisor {
    /// Path of the cloud-hypervisor binary
    #[serde(default = "default_cloud_hypervisor_path")]
    pub binary_path: String,
    /// Path of the firmware, which boots the virtual machines
    #[serde(default = "default_firmware_path")]
    pub firmware_path: String,
}

impl Default for Hypervisor {
    fn default() -> Self {
        Self {
            binary_path: default_cloud_hypervisor_path(),
            firmware_path: default_firmware_path(),
        }
    }
}

/// Default path of the cloud-hypervisor binary
fn default_cloud_hypervisor_path() -> String {
    "/usr/local/bin/cloud-hypervisor".to_owned()
}

/// Default path of the firmware of the virtual machines
fn default_firmware_path() -> String {
    "/usr/local/share/CLOUDHV.fd".to_owned()
}

/// Configuration structure for processing parameters.
/// Contains settings related to the processing pipeline.
#[derive(Debug, Deserialize)]
pub struct Processing {
    /// Maximum number of threads to use for processing.
    /// Defaults to 0 which typically means using all available cores.
    #[serde(default = "default_max_number_of_threads")]
    pub max_number_of_threads: usize,
}

/// Default function for max_number_of_threads configuration.
/// Returns 0 which typically means the system will determine the optimal number of threads.
///
/// # Returns
/// usize - 0 by default
fn default_max_number_of_threads() -> usize {
    0
}

/// Global singleton config virtual_machine.
/// This is initialized once when first accessed and remains available throughout the program's lifetime.
///
/// The configuration is loaded from a TOML file at "/etc/ainari/sakura.toml".
/// If the file cannot be read or parsed, the program will exit with an error.
///
/// # Panics
/// This will panic if the configuration file cannot be read or parsed.
pub static CONFIG: Lazy<Config> = Lazy::new(|| {
    // the path of the config-file can be overwritten, which the containers of the
    // docker-compose-setup use to mount their config to another place
    let file_path = match env::var("CONFIG_FILE") {
        Ok(value) => value,
        Err(_) => "/etc/ainari/sakura.toml".to_owned(),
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

/// Global singleton for the internal API key.
/// This key is used for internal API authentication and is loaded from the INTERNAL_API_KEY environment variable.
///
/// # Panics
/// This will panic if the INTERNAL_API_KEY environment variable is not set.
pub static INTERNAL_API_KEY: Lazy<Secret> = Lazy::new(|| match env::var("INTERNAL_API_KEY") {
    Ok(value) => Secret::from(value),
    Err(_) => {
        log::error!("env-variable 'INTERNAL_API_KEY' was not set.)");
        process::exit(1);
    }
});

/// Global singleton for the Sakura registration key.
/// This key is used for Sakura service registration and is loaded from the SAKURA_REGISTRATION_KEY environment variable.
///
/// # Panics
/// This will panic if the SAKURA_REGISTRATION_KEY environment variable is not set.
pub static SAKURA_REGISTRATION_KEY: Lazy<Secret> =
    Lazy::new(|| match env::var("SAKURA_REGISTRATION_KEY") {
        Ok(value) => Secret::from(value),
        Err(_) => {
            log::error!("env-variable 'SAKURA_REGISTRATION_KEY' was not set.)");
            process::exit(1);
        }
    });

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE_CONFIG: &str = include_str!("../../../../example_configs/ainari/sakura.toml");

    /// Removes the `[host]`-section from the example-config.
    fn example_config_without_host_section() -> String {
        let start = EXAMPLE_CONFIG.find("[host]").unwrap();
        let end = EXAMPLE_CONFIG.find("[hypervisor]").unwrap();
        format!("{}{}", &EXAMPLE_CONFIG[..start], &EXAMPLE_CONFIG[end..])
    }

    #[test]
    fn test_host_section_is_read() {
        let config: Config = toml::from_str(EXAMPLE_CONFIG).unwrap();
        assert_eq!(config.host.reserved_cores, 2);
        assert_eq!(config.host.reserved_memory, 4096);
        assert_eq!(config.host.reserved_disk, 20);
    }

    #[test]
    fn test_missing_host_section_defaults_to_0() {
        let config: Config = toml::from_str(&example_config_without_host_section()).unwrap();
        assert_eq!(config.host.reserved_cores, 0);
        assert_eq!(config.host.reserved_memory, 0);
        assert_eq!(config.host.reserved_disk, 0);
    }

    #[test]
    fn test_missing_host_values_default_to_0() {
        let content = format!(
            "{}\n[host]\nreserved_memory = 1024\n",
            example_config_without_host_section()
        );
        let config: Config = toml::from_str(&content).unwrap();
        assert_eq!(config.host.reserved_cores, 0);
        assert_eq!(config.host.reserved_memory, 1024);
        assert_eq!(config.host.reserved_disk, 0);
    }
}
