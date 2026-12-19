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

//! LUKS-encryption of the volumes, which is the same for all connectors.
//!
//! The key is a random secret of omamori, so pbkdf2 with the minimal number of iterations is
//! enough, which avoids the memory and the time of argon2id at every attachment. The key is only
//! given over stdin and never written to a file.

use uuid::Uuid;

use ainari_common::error::AinariError;
use ainari_common::secret::Secret;

use super::{Neko, RootCommand, mapper_name, mapper_path};

/// Formats a block-device with LUKS, if the volume was never used before.
///
/// A volume is only formatted, if ryokan reports it as not initialized and the device has no
/// LUKS-header yet, so an existing volume is never formatted again by mistake.
///
/// # Arguments
/// * `neko` - Connection to the neko
/// * `device` - The block-device of the volume
/// * `is_initialized` - True, if ryokan knows the volume as formatted
/// * `key` - Passphrase of the LUKS-encryption
///
/// # Returns
/// * `Ok(bool)` - True, if the volume was formatted now
/// * `Err(AinariError)` - The check or the format failed, or an initialized volume has no header
pub async fn format_if_needed(
    neko: &mut Neko,
    device: &str,
    is_initialized: bool,
    key: &Secret,
) -> Result<bool, AinariError> {
    let has_header = neko.check(&is_luks_command(device)).await?.success;
    if !needs_format(is_initialized, has_header)? {
        return Ok(false);
    }
    neko.run(&format_command(device), Some(key.reveal().as_bytes()))
        .await?;
    Ok(true)
}

/// Decides, if a volume has to be formatted.
///
/// # Arguments
/// * `is_initialized` - True, if ryokan knows the volume as formatted
/// * `has_header` - True, if the device already has a LUKS-header
///
/// # Returns
/// * `Ok(bool)` - True, if the volume has to be formatted
/// * `Err(AinariError)` - The volume is initialized, but its header is missing
fn needs_format(is_initialized: bool, has_header: bool) -> Result<bool, AinariError> {
    match (is_initialized, has_header) {
        (false, false) => Ok(true),
        // the format of an earlier try, which was not confirmed to ryokan anymore
        (false, true) => Ok(false),
        (true, true) => Ok(false),
        (true, false) => Err(AinariError::internal(
            "Volume is initialized, but has no LUKS-header, so it is not formatted again."
                .to_string(),
        )),
    }
}

/// Opens the LUKS-mapping of a volume, if it is not open yet, and gives its device to the user of
/// sakura, so the hypervisor and qemu-img can use it without privileges.
///
/// # Arguments
/// * `neko` - Connection to the neko
/// * `device` - The block-device of the volume
/// * `backend_id` - Name of the volume in the storage-backend
/// * `key` - Passphrase of the LUKS-encryption
///
/// # Returns
/// * `Ok(())` - The mapping is open
/// * `Err(AinariError)` - The mapping could not be opened, like with a wrong key
pub async fn open(
    neko: &mut Neko,
    device: &str,
    backend_id: &Uuid,
    key: &Secret,
) -> Result<(), AinariError> {
    let name = mapper_name(backend_id);
    if !neko.check(&status_command(&name)).await?.success {
        neko.run(&open_command(device, &name), Some(key.reveal().as_bytes()))
            .await?;
    }
    neko.run(&chown_command(&owner(), &mapper_path(backend_id)), None)
        .await?;
    Ok(())
}

/// Closes the LUKS-mapping of a volume. A mapping, which is not open, is no error.
///
/// # Arguments
/// * `neko` - Connection to the neko
/// * `backend_id` - Name of the volume in the storage-backend
///
/// # Returns
/// * `Ok(())` - The mapping is closed
/// * `Err(AinariError)` - The mapping could not be closed, like while it is still in use
pub async fn close(neko: &mut Neko, backend_id: &Uuid) -> Result<(), AinariError> {
    let name = mapper_name(backend_id);
    if neko.check(&status_command(&name)).await?.success {
        neko.run(&close_command(&name), None).await?;
    }
    Ok(())
}

/// Owner of the devices of the volumes, which is the user of sakura itself.
fn owner() -> String {
    format!(
        "{}:{}",
        rustix::process::getuid().as_raw(),
        rustix::process::getgid().as_raw()
    )
}

/// `cryptsetup isLuks <device>`, which exits with 0, if the device has a LUKS-header
fn is_luks_command(device: &str) -> RootCommand {
    RootCommand::new("cryptsetup", &["isLuks", device])
}

/// `cryptsetup luksFormat ... --key-file=- <device>`, with the key over stdin
fn format_command(device: &str) -> RootCommand {
    RootCommand::new(
        "cryptsetup",
        &[
            "luksFormat",
            "--batch-mode",
            "--type",
            "luks2",
            "--pbkdf",
            "pbkdf2",
            "--pbkdf-force-iterations",
            "1000",
            "--key-file=-",
            device,
        ],
    )
}

/// `cryptsetup open --key-file=- <device> <name>`, with the key over stdin
fn open_command(device: &str, name: &str) -> RootCommand {
    RootCommand::new("cryptsetup", &["open", "--key-file=-", device, name])
}

/// `cryptsetup close <name>`
fn close_command(name: &str) -> RootCommand {
    RootCommand::new("cryptsetup", &["close", name])
}

/// `cryptsetup status <name>`, which exits with 0, if the mapping is open
fn status_command(name: &str) -> RootCommand {
    RootCommand::new("cryptsetup", &["status", name])
}

/// `chown <uid>:<gid> <device>`
fn chown_command(owner: &str, device: &str) -> RootCommand {
    RootCommand::new("chown", &[owner, device])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_needs_format() {
        assert!(needs_format(false, false).unwrap());
        assert!(!needs_format(false, true).unwrap());
        assert!(!needs_format(true, true).unwrap());
        // an initialized volume is never formatted again
        assert!(needs_format(true, false).is_err());
    }

    #[test]
    fn test_commands() {
        let name = "ainari-vol-x";
        let format = format_command("/dev/loop3");
        assert_eq!(format.program, "cryptsetup");
        // the key is never an argument
        assert!(format.args.contains(&"--key-file=-".to_string()));
        assert_eq!(format.args.last().map(String::as_str), Some("/dev/loop3"));
        assert_eq!(
            open_command("/dev/loop3", name).args,
            vec!["open", "--key-file=-", "/dev/loop3", name]
        );
        assert_eq!(close_command(name).args, vec!["close", name]);
        assert_eq!(status_command(name).args, vec!["status", name]);
        assert_eq!(
            is_luks_command("/dev/loop3").args,
            vec!["isLuks", "/dev/loop3"]
        );
        assert_eq!(
            chown_command("1000:1000", "/dev/mapper/ainari-vol-x").args,
            vec!["1000:1000", "/dev/mapper/ainari-vol-x"]
        );
    }

    #[test]
    fn test_owner() {
        let owner = owner();
        let parts: Vec<&str> = owner.split(':').collect();
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|part| part.parse::<u32>().is_ok()));
    }
}
