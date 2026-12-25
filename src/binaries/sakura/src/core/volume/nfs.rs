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

//! Connector of the volumes of the local storage-backend of onsen, which are files within an
//! NFS-export of the onsen-host.
//!
//! The export of an onsen-host is mounted once below `volumes.mount_path` and shared by all of its
//! volumes. The file of a volume is mapped to a loop-device with direct-io, so no data stays in the
//! page-cache of this host. The export is unmounted again, when no volume of the onsen-host is
//! open anymore.

use uuid::Uuid;

use ainari_common::error::AinariError;

use super::{Neko, RootCommand, VolumeConnector};
use crate::config;

/// Connector of a volume within the NFS-export of an onsen-host.
#[derive(Debug, Clone, PartialEq)]
pub struct NfsConnector {
    /// Source of the mount, `<server>:<export>`. It is only needed to open the volume.
    source: Option<String>,
    /// Directory, where the export of the onsen-host is mounted
    mount_point: String,
    /// File of the volume within the mounted export
    file_path: String,
}

impl NfsConnector {
    /// Creates the connector of a volume.
    ///
    /// The file of a volume is always `<backend_id>.img` within the export, like onsen creates it.
    ///
    /// # Arguments
    /// * `source` - Source of the mount, `<server>:<export>`, or None, if the volume is only closed
    /// * `onsen_host_uuid` - Onsen-host, which stores the volume
    /// * `backend_id` - Name of the volume in the storage-backend
    ///
    /// # Returns
    /// The connector.
    pub fn for_volume(source: Option<String>, onsen_host_uuid: &Uuid, backend_id: &Uuid) -> Self {
        let mount_point = mount_point(&config::CONFIG.volumes.mount_path, onsen_host_uuid);
        let file_path = format!("{mount_point}/{backend_id}.img");
        Self {
            source,
            mount_point,
            file_path,
        }
    }

    /// Mounts the export of the onsen-host, if it is not mounted yet.
    ///
    /// # Arguments
    /// * `neko` - Connection to the neko
    ///
    /// # Returns
    /// * `Ok(())` - The export is mounted
    /// * `Err(AinariError)` - The export could not be mounted
    async fn mount(&self, neko: &mut Neko) -> Result<(), AinariError> {
        if is_mounted(&self.mount_point)? {
            return Ok(());
        }
        let Some(source) = &self.source else {
            return Err(AinariError::internal(format!(
                "No NFS-export known to mount '{}'",
                self.mount_point
            )));
        };
        neko.run(&mkdir_command(&self.mount_point), None).await?;
        neko.run(&mount_command(source, &self.mount_point), None)
            .await?;
        Ok(())
    }

    /// Returns the loop-devices, which are mapped to the file of the volume.
    ///
    /// # Arguments
    /// * `neko` - Connection to the neko
    ///
    /// # Returns
    /// * `Ok(Vec<String>)` - The loop-devices
    /// * `Err(AinariError)` - The loop-devices could not be listed
    async fn loop_devices(&self, neko: &mut Neko) -> Result<Vec<String>, AinariError> {
        let output = neko
            .run(&associated_loops_command(&self.file_path), None)
            .await?;
        Ok(non_empty_lines(&output))
    }
}

impl VolumeConnector for NfsConnector {
    async fn open(&self, neko: &mut Neko) -> Result<String, AinariError> {
        self.mount(neko).await?;

        // a loop-device of an earlier try is used again
        if let Some(device) = self.loop_devices(neko).await?.into_iter().next() {
            return Ok(device);
        }
        let output = neko
            .run(&attach_loop_command(&self.file_path), None)
            .await?;
        non_empty_lines(&output).into_iter().next().ok_or_else(|| {
            AinariError::internal(format!(
                "losetup returned no loop-device for '{}'",
                self.file_path
            ))
        })
    }

    async fn close(&self, neko: &mut Neko) -> Result<(), AinariError> {
        if !is_mounted(&self.mount_point)? {
            return Ok(());
        }
        for device in self.loop_devices(neko).await? {
            neko.run(&detach_loop_command(&device), None).await?;
        }

        // the export is shared by all volumes of the onsen-host, so it is only unmounted, when
        // none of them is open anymore
        let back_files = neko.run(&list_back_files_command(), None).await?;
        if !is_export_used(&back_files, &self.mount_point) {
            neko.run(&umount_command(&self.mount_point), None).await?;
        }
        Ok(())
    }
}

/// Directory, where the export of an onsen-host is mounted.
///
/// # Arguments
/// * `mount_path` - Directory of all mounts of the volumes
/// * `onsen_host_uuid` - The onsen-host
///
/// # Returns
/// The mount-point.
fn mount_point(mount_path: &str, onsen_host_uuid: &Uuid) -> String {
    format!("{}/{onsen_host_uuid}", mount_path.trim_end_matches('/'))
}

/// Checks, if something is mounted on a directory, by the mount-table of this process.
///
/// # Arguments
/// * `mount_point` - The directory
///
/// # Returns
/// * `Ok(bool)` - True, if the directory is a mount-point
/// * `Err(AinariError)` - The mount-table could not be read
fn is_mounted(mount_point: &str) -> Result<bool, AinariError> {
    let mountinfo = std::fs::read_to_string("/proc/self/mountinfo")
        .map_err(|e| AinariError::internal(format!("Failed to read the mount-table: {e}")))?;
    Ok(mountinfo_contains(&mountinfo, mount_point))
}

/// Checks, if a mount-table in the format of `/proc/self/mountinfo` contains a mount-point.
///
/// # Arguments
/// * `mountinfo` - Content of the mount-table
/// * `mount_point` - The directory
///
/// # Returns
/// True, if the directory is a mount-point.
fn mountinfo_contains(mountinfo: &str, mount_point: &str) -> bool {
    // the mount-point is the fifth field, spaces within it are escaped as \040
    let escaped = mount_point.replace(' ', "\\040");
    mountinfo
        .lines()
        .filter_map(|line| line.split_whitespace().nth(4))
        .any(|point| point == escaped)
}

/// Checks, if one of the loop-devices still uses a file of a mounted export.
///
/// # Arguments
/// * `back_files` - The files of all loop-devices, one per line
/// * `mount_point` - Mount-point of the export
///
/// # Returns
/// True, if a file of the export is still mapped to a loop-device.
fn is_export_used(back_files: &str, mount_point: &str) -> bool {
    let prefix = format!("{mount_point}/");
    non_empty_lines(back_files)
        .iter()
        .any(|file| file.starts_with(&prefix))
}

/// Splits an output into its trimmed, non-empty lines.
fn non_empty_lines(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `mkdir -p <mount-point>`
fn mkdir_command(mount_point: &str) -> RootCommand {
    RootCommand::new("mkdir", &["-p", mount_point])
}

/// `mount -t nfs4 -o hard,noatime,nosuid,nodev,noexec <source> <mount-point>`. With `hard` a not
/// reachable onsen-host blocks the virtual_machine instead of returning errors, which would corrupt
/// its file-system. The export only contains the files of the volumes, so setuid-binaries,
/// device-files and executables of it are never used, also not, if it was prepared by an attacker.
fn mount_command(source: &str, mount_point: &str) -> RootCommand {
    RootCommand::new(
        "mount",
        &[
            "-t",
            "nfs4",
            "-o",
            "hard,noatime,nosuid,nodev,noexec",
            source,
            mount_point,
        ],
    )
}

/// `umount <mount-point>`
fn umount_command(mount_point: &str) -> RootCommand {
    RootCommand::new("umount", &[mount_point])
}

/// `losetup --direct-io=on --find --show <file>`
fn attach_loop_command(file_path: &str) -> RootCommand {
    RootCommand::new(
        "losetup",
        &["--direct-io=on", "--find", "--show", file_path],
    )
}

/// `losetup --noheadings --output NAME --associated <file>`
fn associated_loops_command(file_path: &str) -> RootCommand {
    RootCommand::new(
        "losetup",
        &[
            "--noheadings",
            "--output",
            "NAME",
            "--associated",
            file_path,
        ],
    )
}

/// `losetup --list --noheadings --output BACK-FILE`
fn list_back_files_command() -> RootCommand {
    RootCommand::new(
        "losetup",
        &["--list", "--noheadings", "--output", "BACK-FILE"],
    )
}

/// `losetup --detach <device>`
fn detach_loop_command(device: &str) -> RootCommand {
    RootCommand::new("losetup", &["--detach", device])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mount_point() {
        let host = Uuid::new_v4();
        assert_eq!(
            mount_point("/var/lib/ainari/sakura/volumes/", &host),
            format!("/var/lib/ainari/sakura/volumes/{host}")
        );
    }

    #[test]
    fn test_commands() {
        let mount_point = "/var/lib/ainari/sakura/volumes/host";
        let file = format!("{mount_point}/volume.img");
        assert_eq!(
            mount_command("onsen:/volumes", mount_point).args,
            vec![
                "-t",
                "nfs4",
                "-o",
                "hard,noatime,nosuid,nodev,noexec",
                "onsen:/volumes",
                mount_point
            ]
        );
        assert_eq!(
            attach_loop_command(&file).args,
            vec!["--direct-io=on", "--find", "--show", file.as_str()]
        );
        assert_eq!(
            associated_loops_command(&file).args,
            vec![
                "--noheadings",
                "--output",
                "NAME",
                "--associated",
                file.as_str()
            ]
        );
        assert_eq!(
            detach_loop_command("/dev/loop3").args,
            vec!["--detach", "/dev/loop3"]
        );
        assert_eq!(umount_command(mount_point).program, "umount");
        assert_eq!(mkdir_command(mount_point).args, vec!["-p", mount_point]);
        assert_eq!(list_back_files_command().program, "losetup");
    }

    #[test]
    fn test_mountinfo_contains() {
        let mountinfo = "\
36 35 98:0 / /mnt1 rw,noatime master:1 - ext3 /dev/root rw
37 35 0:52 / /var/lib/ainari/sakura/volumes/host rw - nfs4 onsen:/volumes rw
38 35 0:53 / /mnt\\040with\\040space rw - tmpfs tmpfs rw";
        assert!(mountinfo_contains(
            mountinfo,
            "/var/lib/ainari/sakura/volumes/host"
        ));
        assert!(mountinfo_contains(mountinfo, "/mnt with space"));
        assert!(!mountinfo_contains(
            mountinfo,
            "/var/lib/ainari/sakura/volumes"
        ));
    }

    #[test]
    fn test_is_export_used() {
        let mount_point = "/var/lib/ainari/sakura/volumes/host";
        let back_files = "\n/var/lib/ainari/sakura/volumes/host/a.img\n/other/file.img\n";
        assert!(is_export_used(back_files, mount_point));
        assert!(!is_export_used("/other/file.img\n", mount_point));
        // another onsen-host with the same prefix doesn't count
        assert!(!is_export_used(
            "/var/lib/ainari/sakura/volumes/host-2/a.img",
            mount_point
        ));
        assert!(!is_export_used("", mount_point));
    }

    /// Formats, opens, writes and closes a volume over a running neko, without NFS, on a file
    /// below `volumes.mount_path`. The neko needs root-privileges and the same path as
    /// `NEKO_VOLUME_PATH`, the directory has to be writable for the user of the test.
    #[actix_rt::test]
    #[ignore = "needs a running neko with root-privileges"]
    async fn test_luks_volume_with_neko() {
        use std::io::{Read, Write};

        use super::super::{luks, mapper_path};
        use ainari_common::secret::Secret;

        let host = Uuid::new_v4();
        let backend_id = Uuid::new_v4();
        let connector = NfsConnector::for_volume(None, &host, &backend_id);
        std::fs::create_dir_all(&connector.mount_point).unwrap();
        std::fs::File::create(&connector.file_path)
            .unwrap()
            .set_len(64 << 20)
            .unwrap();
        let key = Secret::from(Uuid::new_v4().to_string());
        let plain = b"ainari-plain-text-which-must-not-appear-in-the-file";

        let mut neko = Neko::connect().await.unwrap();
        let output = neko
            .run(&attach_loop_command(&connector.file_path), None)
            .await
            .unwrap();
        let device = output.trim().to_string();

        assert!(
            luks::format_if_needed(&mut neko, &device, false, &key)
                .await
                .unwrap()
        );
        // a formatted volume is never formatted again
        assert!(
            !luks::format_if_needed(&mut neko, &device, false, &key)
                .await
                .unwrap()
        );
        luks::open(&mut neko, &device, &backend_id, &key)
            .await
            .unwrap();
        {
            let mut mapping = std::fs::OpenOptions::new()
                .write(true)
                .open(mapper_path(&backend_id))
                .unwrap();
            mapping.write_all(plain).unwrap();
            mapping.sync_all().unwrap();
        }
        luks::close(&mut neko, &backend_id).await.unwrap();
        neko.run(&detach_loop_command(&device), None).await.unwrap();

        // the file only contains cipher-text
        let mut content = Vec::new();
        std::fs::File::open(&connector.file_path)
            .unwrap()
            .read_to_end(&mut content)
            .unwrap();
        assert!(content.starts_with(b"LUKS"));
        assert!(!content.windows(plain.len()).any(|window| window == plain));

        std::fs::remove_dir_all(&connector.mount_point).unwrap();
    }
}
