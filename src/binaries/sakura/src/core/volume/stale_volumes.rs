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

//! Releases the volumes of a previous pod of sakura: the LUKS-mappings, the loop-devices and the
//! NFS-mounts below `volumes.mount_path`.
//!
//! A NFS-mount belongs to the network-namespace, in which it was created, and keeps it alive, after
//! its pod is gone, together with the interface of the storage network, which was moved into it.
//! Its NFS-traffic can't be used by a new pod anyway. So sakura releases these volumes at its start,
//! if it runs in another network-namespace than the one of the existing mounts, which it stores in
//! a file next to the virtual_machines. A restart of the container keeps the network-namespace, so
//! the mappings stay open and the virtual_machines with a volume are started again without their
//! key, see `restart_after_host_restart`.
//!
//! The privileged steps are executed by the neko, which is only connected, if there is something to
//! release. A mapping, which is still in use, is kept together with its mount.

use std::time::Duration;

use tokio::runtime::Builder;

use ainari_common::error::AinariError;

use super::{Neko, RootCommand};
use crate::config;

/// Path of the network-namespace of this process, whose link-target identifies it
const NETNS_PATH: &str = "/proc/self/ns/net";

/// Name of the file in `storage.local_vm_storage_path` with the network-namespace of the mounts
const NETNS_FILE: &str = "volume_mounts_netns";

/// Timeout of a single command of the cleanup. A command, which accesses an NFS-mount, whose server
/// or network is gone, can block forever.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);

/// Number of tries to connect to the neko, which may start after sakura
const NEKO_CONNECT_TRIES: u32 = 30;

/// Directory of the block-devices in the sysfs
const SYS_BLOCK: &str = "/sys/block";

/// Prefix of the names of the LUKS-mappings of the volumes
const MAPPER_PREFIX: &str = "ainari-vol-";

/// NFS-mount below the mount-path of the volumes.
#[derive(Debug, PartialEq)]
struct VolumeMount {
    /// Directory of the mount
    mount_point: String,
    /// Device-number of the mount, `<major>:<minor>`
    device: String,
}

/// Loop-device together with the device-number of the file-system of its file.
#[derive(Debug, PartialEq)]
struct LoopDevice {
    /// Path of the loop-device, like `/dev/loop3`
    name: String,
    /// Device-number of the file-system of its file, `<major>:<minor>`
    backing_device: String,
}

/// Releases the volumes of a previous pod, if sakura runs in another network-namespace than the
/// one, in which the existing mounts were created.
///
/// The new network-namespace is only stored, after all volumes were released, so a failed
/// cleanup is repeated with the next start.
pub fn release_volumes_of_previous_pod() {
    let current = match std::fs::read_link(NETNS_PATH) {
        Ok(target) => target.to_string_lossy().into_owned(),
        Err(e) => {
            log::error!("Failed to read the network-namespace of sakura: {e}");
            return;
        }
    };
    let netns_file = format!(
        "{}/{NETNS_FILE}",
        config::CONFIG
            .storage
            .local_vm_storage_path
            .trim_end_matches('/')
    );
    let previous = std::fs::read_to_string(&netns_file).unwrap_or_default();
    if previous.trim() == current {
        return;
    }

    let rt = match Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            log::error!("Failed to build runtime for the release of the stale volumes: {e}");
            return;
        }
    };
    match rt.block_on(release_stale_volumes(&config::CONFIG.volumes.mount_path)) {
        Ok(0) => {}
        Ok(kept) => {
            log::warn!("{kept} stale NFS-mounts are still in use and were kept");
            return;
        }
        Err(e) => {
            log::error!("Failed to release the stale volumes: {e}");
            return;
        }
    }

    if let Err(e) = std::fs::create_dir_all(&config::CONFIG.storage.local_vm_storage_path)
        .and_then(|_| std::fs::write(&netns_file, &current))
    {
        log::error!("Failed to store the network-namespace of the volumes in '{netns_file}': {e}");
    }
}

/// Releases all volumes below the mount-path in one pass.
///
/// The loop-devices of a mount are found by the device-number of its file-system, because their
/// path is only known within the mount-namespace, which opened them, and a previous pod had
/// another one.
///
/// # Arguments
/// * `mount_path` - Directory, below which the NFS-exports of the volumes are mounted
///
/// # Returns
/// * `Ok(usize)` - The number of NFS-mounts, which are still in use and were kept
/// * `Err(AinariError)` - The mount-table or the loop-devices could not be read
async fn release_stale_volumes(mount_path: &str) -> Result<usize, AinariError> {
    let mountinfo = std::fs::read_to_string("/proc/self/mountinfo")
        .map_err(|e| AinariError::internal(format!("Failed to read the mount-table: {e}")))?;
    let mounts = parse_volume_mounts(&mountinfo, mount_path);
    if mounts.is_empty() {
        return Ok(0);
    }
    log::info!(
        "Releasing {} NFS-mounts of a previous pod below '{mount_path}'",
        mounts.len()
    );

    let mut neko = connect_neko().await?;
    let output = neko.run(&list_loops_command(), None).await?;
    let loop_devices = parse_loop_devices(&output);

    let mut kept = 0;
    for mount in &mounts {
        if !release_mount(&mut neko, mount, &loop_devices).await {
            kept += 1;
        }
    }
    Ok(kept)
}

/// Connects to the neko, which may still be starting.
///
/// # Returns
/// * `Ok(Neko)` - The connection
/// * `Err(AinariError)` - The neko was not reachable within the tries
async fn connect_neko() -> Result<Neko, AinariError> {
    let mut tries = 0;
    loop {
        match Neko::connect().await {
            Ok(neko) => return Ok(neko),
            Err(e) if tries + 1 >= NEKO_CONNECT_TRIES => return Err(e),
            Err(_) => {
                tries += 1;
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
}

/// Releases the LUKS-mappings and loop-devices of a mount and unmounts it.
///
/// The mount is kept, if one of its loop-devices is still used, like by a LUKS-mapping, which
/// could not be closed.
///
/// # Arguments
/// * `neko` - Connection to the neko
/// * `mount` - The NFS-mount
/// * `loop_devices` - All loop-devices of the host
///
/// # Returns
/// True, if the mount was released, false, if it is still in use.
async fn release_mount(neko: &mut Neko, mount: &VolumeMount, loop_devices: &[LoopDevice]) -> bool {
    let loops: Vec<&LoopDevice> = loop_devices
        .iter()
        .filter(|device| device.backing_device == mount.device)
        .collect();

    for device in &loops {
        for mapping in holders(&device.name) {
            if mapping.starts_with(MAPPER_PREFIX) {
                run_with_timeout(neko, &RootCommand::new("cryptsetup", &["close", &mapping])).await;
            }
        }
    }
    if loops.iter().any(|device| !holders(&device.name).is_empty()) {
        log::warn!(
            "The volumes of '{}' are still in use, so it is kept",
            mount.mount_point
        );
        return false;
    }

    for device in &loops {
        run_with_timeout(
            neko,
            &RootCommand::new("losetup", &["--detach", &device.name]),
        )
        .await;
    }
    // forced and lazy, because the server or the network of the mount may be gone
    run_with_timeout(
        neko,
        &RootCommand::new("umount", &["--force", "--lazy", &mount.mount_point]),
    )
    .await;
    log::info!("Released the stale NFS-mount '{}'", mount.mount_point);
    true
}

/// Executes a command of the cleanup over the neko with a timeout.
///
/// # Arguments
/// * `neko` - Connection to the neko
/// * `command` - The command
///
/// # Returns
/// The standard-output of the command, or None, if it failed or timed out.
async fn run_with_timeout(neko: &mut Neko, command: &RootCommand) -> Option<String> {
    match tokio::time::timeout(COMMAND_TIMEOUT, neko.run(command, None)).await {
        Ok(Ok(output)) => Some(output),
        Ok(Err(e)) => {
            log::warn!("{} {:?} failed: {e}", command.program, command.args);
            None
        }
        Err(_) => {
            log::warn!("{} {:?} timed out", command.program, command.args);
            None
        }
    }
}

/// Returns the devices, which use a loop-device, like the LUKS-mapping of a volume.
///
/// # Arguments
/// * `loop_device` - Path of the loop-device, like `/dev/loop3`
///
/// # Returns
/// The names of the device-mapper-devices, like `ainari-vol-<backend_id>`, or the names of the
/// other devices within the sysfs.
fn holders(loop_device: &str) -> Vec<String> {
    let name = loop_device.trim_start_matches("/dev/");
    let Ok(entries) = std::fs::read_dir(format!("{SYS_BLOCK}/{name}/holders")) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .map(|entry| {
            let holder = entry.file_name().to_string_lossy().into_owned();
            std::fs::read_to_string(format!("{SYS_BLOCK}/{holder}/dm/name"))
                .map(|mapping| mapping.trim().to_string())
                .unwrap_or(holder)
        })
        .collect()
}

/// `losetup --list --noheadings --raw --output NAME,BACK-MAJ:MIN`
fn list_loops_command() -> RootCommand {
    RootCommand::new(
        "losetup",
        &[
            "--list",
            "--noheadings",
            "--raw",
            "--output",
            "NAME,BACK-MAJ:MIN",
        ],
    )
}

/// Returns the NFS-mounts below the mount-path out of a mount-table in the format of
/// `/proc/self/mountinfo`.
///
/// # Arguments
/// * `mountinfo` - Content of the mount-table
/// * `mount_path` - Directory, below which the NFS-exports of the volumes are mounted
///
/// # Returns
/// The mounts, the last mounted first, so a mount on top of another one is released first.
fn parse_volume_mounts(mountinfo: &str, mount_path: &str) -> Vec<VolumeMount> {
    let prefix = format!("{}/", mount_path.trim_end_matches('/'));
    mountinfo
        .lines()
        .rev()
        .filter_map(|line| {
            // the optional fields end with a single '-', which is followed by the file-system
            let (mount_fields, fs_fields) = line.split_once(" - ")?;
            let mut fields = mount_fields.split_whitespace();
            let device = fields.nth(2)?;
            let mount_point = unescape_mount_point(fields.nth(1)?);
            let fs_type = fs_fields.split_whitespace().next()?;
            (fs_type.starts_with("nfs") && mount_point.starts_with(&prefix)).then(|| VolumeMount {
                mount_point,
                device: device.to_string(),
            })
        })
        .collect()
}

/// Decodes the octal escapes of a mount-point of the mount-table, like `\040` for a space.
///
/// # Arguments
/// * `escaped` - Mount-point as written in the mount-table
///
/// # Returns
/// The decoded mount-point.
fn unescape_mount_point(escaped: &str) -> String {
    let bytes = escaped.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        let code = bytes
            .get(i + 1..i + 4)
            .filter(|_| byte == b'\\')
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        match code {
            Some(code) => {
                result.push(code);
                i += 4;
            }
            None => {
                result.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&result).into_owned()
}

/// Parses the loop-devices out of the output of
/// `losetup --list --noheadings --raw --output NAME,BACK-MAJ:MIN`.
///
/// # Arguments
/// * `output` - Output of losetup
///
/// # Returns
/// The loop-devices.
fn parse_loop_devices(output: &str) -> Vec<LoopDevice> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some(LoopDevice {
                name: fields.next()?.to_string(),
                backing_device: fields.next()?.to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNT_PATH: &str = "/var/lib/ainari/sakura/volumes";

    #[test]
    fn test_parse_volume_mounts() {
        let mountinfo = "\
22 1 0:21 / / rw,relatime - overlay overlay rw
30 22 8:1 /sakura_volumes /var/lib/ainari/sakura/volumes rw shared:5 - ext4 /dev/sda1 rw
31 30 0:53 / /var/lib/ainari/sakura/volumes/0f6c2a3e-9b1d-4c5e-8a7f-1b2c3d4e5f60 rw,nosuid shared:5 master:7 - nfs4 172.32.0.12:/ rw,vers=4.2
32 22 0:54 / /var/lib/ainari/other/1b2c3d4e-9b1d-4c5e-8a7f-1b2c3d4e5f60 rw - nfs4 nfs:/ rw
33 30 0:55 / /var/lib/ainari/sakura/volumes/with\\040space rw - nfs nfs:/ rw
34 30 0:56 / /var/lib/ainari/sakura/volumes/tmp rw - tmpfs tmpfs rw
35 22 0:57 / /var/lib/ainari/sakura/volumes-other/x rw - nfs4 nfs:/ rw
";
        assert_eq!(
            parse_volume_mounts(mountinfo, MOUNT_PATH),
            vec![
                VolumeMount {
                    mount_point: "/var/lib/ainari/sakura/volumes/with space".to_string(),
                    device: "0:55".to_string(),
                },
                VolumeMount {
                    mount_point:
                        "/var/lib/ainari/sakura/volumes/0f6c2a3e-9b1d-4c5e-8a7f-1b2c3d4e5f60"
                            .to_string(),
                    device: "0:53".to_string(),
                },
            ]
        );
        // a trailing slash of the mount-path doesn't matter
        assert_eq!(
            parse_volume_mounts(mountinfo, &format!("{MOUNT_PATH}/")).len(),
            2
        );
        assert!(parse_volume_mounts("", MOUNT_PATH).is_empty());
        assert!(parse_volume_mounts("broken line", MOUNT_PATH).is_empty());
    }

    #[test]
    fn test_unescape_mount_point() {
        assert_eq!(unescape_mount_point("/a\\040b"), "/a b");
        assert_eq!(unescape_mount_point("/a\\011b\\134"), "/a\tb\\");
        assert_eq!(unescape_mount_point("/plain"), "/plain");
        // an incomplete escape stays as it is
        assert_eq!(unescape_mount_point("/a\\04"), "/a\\04");
        assert_eq!(unescape_mount_point("/a\\xyz"), "/a\\xyz");
    }

    #[test]
    fn test_parse_loop_devices() {
        let output = "/dev/loop0 0:53\n/dev/loop1 259:2\n\n/dev/loop7\n";
        assert_eq!(
            parse_loop_devices(output),
            vec![
                LoopDevice {
                    name: "/dev/loop0".to_string(),
                    backing_device: "0:53".to_string(),
                },
                LoopDevice {
                    name: "/dev/loop1".to_string(),
                    backing_device: "259:2".to_string(),
                },
            ]
        );
        assert!(parse_loop_devices("").is_empty());
    }

    #[test]
    fn test_list_loops_command() {
        assert_eq!(
            list_loops_command().args,
            vec![
                "--list",
                "--noheadings",
                "--raw",
                "--output",
                "NAME,BACK-MAJ:MIN"
            ]
        );
    }

    #[test]
    fn test_holders_of_unknown_device() {
        assert!(holders("/dev/loop-does-not-exist").is_empty());
    }

    #[actix_rt::test]
    async fn test_release_without_mounts() {
        // no NFS-mount below this path, so the neko is not even connected
        assert_eq!(
            release_stale_volumes("/does/not/exist/sakura-test")
                .await
                .unwrap(),
            0
        );
    }
}
