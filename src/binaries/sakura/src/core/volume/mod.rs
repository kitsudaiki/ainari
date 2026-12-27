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

//! Volumes, which are stored by an onsen-host and used as disk of a virtual_machine.
//!
//! A connector makes the volume available as block-device on this host, like the NFS-connector
//! with a loop-device of the file of the volume. The block-device is opened with LUKS, so only
//! this host sees the plain data of the virtual_machine. All privileged steps are executed by the
//! neko, sakura itself stays unprivileged. Every step is idempotent, so a failed task can be
//! repeated.

pub mod luks;
pub mod nfs;
pub mod stale_volumes;
pub mod storage_network;

use std::path::Path;

use tonic::transport::Channel;
use uuid::Uuid;

use ainari_api_structs::storage_structs::VolumeConnection;
use ainari_api_structs::volume_structs::VolumeAttachInternalResp;
use ainari_clients::root_wrap::root_wrapper::neko_root_wrapper_client::NekoRootWrapperClient;
use ainari_clients::root_wrap::{
    RootCmdOutput, execute_root_cmd, init_neko_root_wrapper_client, run_root_cmd_with_output,
};
use ainari_common::error::AinariError;
use ainari_common::secret::Secret;

use crate::config;

/// Command, which is executed with root-privileges by the neko.
#[derive(Debug, Clone, PartialEq)]
pub struct RootCommand {
    /// The program
    pub program: &'static str,
    /// Arguments of the program
    pub args: Vec<String>,
}

impl RootCommand {
    /// Creates a new command.
    ///
    /// # Arguments
    /// * `program` - The program
    /// * `args` - Arguments of the program
    ///
    /// # Returns
    /// The command.
    pub fn new(program: &'static str, args: &[&str]) -> Self {
        Self {
            program,
            args: args.iter().map(|arg| arg.to_string()).collect(),
        }
    }
}

/// Connection to the neko, which executes the privileged commands.
pub struct Neko(NekoRootWrapperClient<Channel>);

impl Neko {
    /// Connects to the neko over its unix-socket.
    ///
    /// # Returns
    /// * `Ok(Neko)` - The connection
    /// * `Err(AinariError)` - The neko is not reachable
    pub async fn connect() -> Result<Self, AinariError> {
        Ok(Self(
            init_neko_root_wrapper_client(&config::CONFIG.volumes.neko_socket_path).await?,
        ))
    }

    /// Executes a command and fails, if the command fails.
    ///
    /// # Arguments
    /// * `command` - The command
    /// * `stdin` - Data for the standard-input, like the key of LUKS
    ///
    /// # Returns
    /// * `Ok(String)` - The standard-output of the command
    /// * `Err(AinariError)` - The neko rejected the command or the command failed
    pub async fn run(
        &mut self,
        command: &RootCommand,
        stdin: Option<&[u8]>,
    ) -> Result<String, AinariError> {
        let args: Vec<&str> = command.args.iter().map(String::as_str).collect();
        run_root_cmd_with_output(&mut self.0, command.program, &args, stdin).await
    }

    /// Executes a command, whose exit-code is the answer, like a check.
    ///
    /// # Arguments
    /// * `command` - The command
    ///
    /// # Returns
    /// * `Ok(RootCmdOutput)` - The result of the command, also if it failed
    /// * `Err(AinariError)` - The neko rejected the command or could not execute it
    pub async fn check(&mut self, command: &RootCommand) -> Result<RootCmdOutput, AinariError> {
        let args: Vec<&str> = command.args.iter().map(String::as_str).collect();
        execute_root_cmd(&mut self.0, command.program, &args, None).await
    }
}

/// Makes a volume available as block-device on this host. There is one connector for each type of
/// `VolumeConnection`, so the LUKS-part is the same for all storage-backends.
pub trait VolumeConnector {
    /// Makes the volume available as block-device.
    ///
    /// # Arguments
    /// * `neko` - Connection to the neko
    ///
    /// # Returns
    /// * `Ok(String)` - Path of the block-device
    /// * `Err(AinariError)` - The volume could not be connected
    async fn open(&self, neko: &mut Neko) -> Result<String, AinariError>;

    /// Removes the block-device of the volume again. A volume, which is not connected, is no
    /// error.
    ///
    /// # Arguments
    /// * `neko` - Connection to the neko
    ///
    /// # Returns
    /// * `Ok(())` - The volume is not connected anymore
    /// * `Err(AinariError)` - The block-device could not be removed
    async fn close(&self, neko: &mut Neko) -> Result<(), AinariError>;
}

/// Name of the LUKS-mapping of a volume. It is built from the name of the volume in the backend,
/// so it is the same on every host, which is required by the live migration.
///
/// # Arguments
/// * `backend_id` - Name of the volume in the storage-backend
///
/// # Returns
/// The name of the mapping.
pub fn mapper_name(backend_id: &Uuid) -> String {
    format!("ainari-vol-{backend_id}")
}

/// Path of the device of the LUKS-mapping of a volume, which is the root-disk of its
/// virtual_machine.
///
/// # Arguments
/// * `backend_id` - Name of the volume in the storage-backend
///
/// # Returns
/// The path of the device.
pub fn mapper_path(backend_id: &Uuid) -> String {
    format!("/dev/mapper/{}", mapper_name(backend_id))
}

/// Checks, if the LUKS-mapping of a volume is still open on this host, like after a restart of
/// sakura, which doesn't end the mappings of the kernel.
///
/// # Arguments
/// * `root_disk_path` - Path of the device of the mapping
///
/// # Returns
/// True, if the device exists.
pub fn is_open(root_disk_path: &str) -> bool {
    Path::new(root_disk_path).exists()
}

/// Volume, which is open on this host.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenedVolume {
    /// Path of the device of the LUKS-mapping
    pub device_path: String,
    /// True, if the volume was formatted by this call
    pub formatted: bool,
}

/// Opens a volume, which was attached in ryokan, on this host.
///
/// The volume is connected as block-device, formatted with LUKS, if it was never used before,
/// and opened with its key. The device of the mapping is given to the user of sakura, so the
/// hypervisor and qemu-img can use it without privileges.
///
/// # Arguments
/// * `attachment` - The attached volume with its connection
/// * `key` - Passphrase of the LUKS-encryption, which is only given over stdin
///
/// # Returns
/// * `Ok(OpenedVolume)` - The open volume
/// * `Err(AinariError)` - A step failed
pub async fn open_volume(
    attachment: &VolumeAttachInternalResp,
    key: &Secret,
) -> Result<OpenedVolume, AinariError> {
    let volume = &attachment.volume;
    open_object(
        &attachment.connection,
        &volume.host_uuid,
        &volume.backend_id,
        volume.is_initialized,
        key,
    )
    .await
}

/// Opens an object of the storage-backend on this host, like a volume or the copy of a snapshot
/// during a restore, which replaces the content of a volume.
///
/// # Arguments
/// * `connection` - Connection of the object, which is given by ryokan
/// * `onsen_host_uuid` - Onsen-host, which stores the object
/// * `backend_id` - Name of the object in the storage-backend
/// * `is_initialized` - True, if the object was already formatted by a sakura-host
/// * `key` - Passphrase of the LUKS-encryption, which is only given over stdin
///
/// # Returns
/// * `Ok(OpenedVolume)` - The open object
/// * `Err(AinariError)` - A step failed
pub async fn open_object(
    connection: &VolumeConnection,
    onsen_host_uuid: &Uuid,
    backend_id: &Uuid,
    is_initialized: bool,
    key: &Secret,
) -> Result<OpenedVolume, AinariError> {
    let mut neko = Neko::connect().await?;

    let connector = connector(connection, onsen_host_uuid, backend_id);
    let block_device = connector.open(&mut neko).await?;

    let formatted = luks::format_if_needed(&mut neko, &block_device, is_initialized, key).await?;
    luks::open(&mut neko, &block_device, backend_id, key).await?;

    Ok(OpenedVolume {
        device_path: mapper_path(backend_id),
        formatted,
    })
}

/// Closes a volume on this host, so it can be attached by another host.
///
/// # Arguments
/// * `onsen_host_uuid` - Onsen-host, which stores the volume
/// * `backend_id` - Name of the volume in the storage-backend
///
/// # Returns
/// * `Ok(())` - The volume is closed, also if it was not open
/// * `Err(AinariError)` - A step failed
pub async fn close_volume(onsen_host_uuid: &Uuid, backend_id: &Uuid) -> Result<(), AinariError> {
    let mut neko = Neko::connect().await?;
    luks::close(&mut neko, backend_id).await?;
    nfs::NfsConnector::for_volume(None, onsen_host_uuid, backend_id)
        .close(&mut neko)
        .await
}

/// Selects the connector for the connection of a volume.
///
/// # Arguments
/// * `connection` - Connection of the volume, which is given by ryokan
/// * `onsen_host_uuid` - Onsen-host, which stores the volume
/// * `backend_id` - Name of the volume in the storage-backend
///
/// # Returns
/// The connector.
fn connector(
    connection: &VolumeConnection,
    onsen_host_uuid: &Uuid,
    backend_id: &Uuid,
) -> nfs::NfsConnector {
    match connection {
        VolumeConnection::Nfs { server, export, .. } => nfs::NfsConnector::for_volume(
            Some(format!("{server}:{export}")),
            onsen_host_uuid,
            backend_id,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mapper_names() {
        let backend_id = Uuid::new_v4();
        assert_eq!(mapper_name(&backend_id), format!("ainari-vol-{backend_id}"));
        assert_eq!(
            mapper_path(&backend_id),
            format!("/dev/mapper/ainari-vol-{backend_id}")
        );
        assert!(!is_open(&mapper_path(&backend_id)));
    }

    #[test]
    fn test_root_command() {
        let command = RootCommand::new("cryptsetup", &["close", "ainari-vol-x"]);
        assert_eq!(command.program, "cryptsetup");
        assert_eq!(command.args, vec!["close", "ainari-vol-x"]);
    }
}
