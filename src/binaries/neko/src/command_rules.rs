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

use regex::Regex;
use std::sync::LazyLock;

use crate::regex_rules::*;

/// Defines how a single argument-position of a command is evaluated.
pub enum ArgMatcher {
    /// The argument has to be exactly this string.
    Exact(&'static str),
    /// The argument has to match this regex, which is used for the values, that can not be
    /// known in advance, like the paths and devices of the volumes.
    Regex(&'static Regex),
}

/// One entry of the allow-list, which describes a command together with the exact number and
/// shape of its arguments.
pub struct CommandRule {
    pub command: &'static str,
    pub args: Vec<ArgMatcher>,
}

impl CommandRule {
    /// Checks if a requested command is covered by this rule.
    ///
    /// The number of arguments has to match exactly, so no additional argument can be smuggled
    /// into an otherwise allowed command.
    ///
    /// # Arguments
    ///
    /// * `cmd` - Command of the request
    /// * `args` - Arguments of the request
    ///
    /// # Returns
    ///
    /// True, if the command and all of its arguments are matched by this rule, else false.
    pub fn matches(&self, cmd: &str, args: &[String]) -> bool {
        if self.command != cmd || self.args.len() != args.len() {
            return false;
        }

        for (matcher, arg) in self.args.iter().zip(args.iter()) {
            let valid = match matcher {
                ArgMatcher::Exact(expected) => *expected == arg,
                ArgMatcher::Regex(re) => re.is_match(arg),
            };

            if !valid {
                return false;
            }
        }
        true
    }
}

pub static COMMAND_RULES: LazyLock<Vec<CommandRule>> = LazyLock::new(|| {
    vec![
        // the volumes of the virtual-machines: an NFS-export of an onsen-host is mounted, the file
        // of a volume is mapped to a loop-device and opened with LUKS. The key of LUKS is only
        // given over stdin.
        // 1. mkdir -p <mount-point>
        CommandRule {
            command: "mkdir",
            args: vec![
                ArgMatcher::Exact("-p"),
                ArgMatcher::Regex(&VOLUME_MOUNT_POINT_REGEX),
            ],
        },
        // 2. mount -t nfs4 -o hard,noatime,nosuid,nodev,noexec <server>:<export> <mount-point>
        //    the export never provides setuid-binaries, device-files or executables to the host
        CommandRule {
            command: "mount",
            args: vec![
                ArgMatcher::Exact("-t"),
                ArgMatcher::Exact("nfs4"),
                ArgMatcher::Exact("-o"),
                ArgMatcher::Exact("hard,noatime,nosuid,nodev,noexec"),
                ArgMatcher::Regex(&NFS_SOURCE_REGEX),
                ArgMatcher::Regex(&VOLUME_MOUNT_POINT_REGEX),
            ],
        },
        // 3. umount <mount-point>
        CommandRule {
            command: "umount",
            args: vec![ArgMatcher::Regex(&VOLUME_MOUNT_POINT_REGEX)],
        },
        // 4. umount --force --lazy <mount-point>, which sakura uses for the stale mounts of a
        //    previous pod, whose server or network may be gone
        CommandRule {
            command: "umount",
            args: vec![
                ArgMatcher::Exact("--force"),
                ArgMatcher::Exact("--lazy"),
                ArgMatcher::Regex(&VOLUME_MOUNT_POINT_REGEX),
            ],
        },
        // 5. losetup --direct-io=on --find --show <volume-file>
        CommandRule {
            command: "losetup",
            args: vec![
                ArgMatcher::Exact("--direct-io=on"),
                ArgMatcher::Exact("--find"),
                ArgMatcher::Exact("--show"),
                ArgMatcher::Regex(&VOLUME_FILE_REGEX),
            ],
        },
        // 6. losetup --noheadings --output NAME --associated <volume-file>
        CommandRule {
            command: "losetup",
            args: vec![
                ArgMatcher::Exact("--noheadings"),
                ArgMatcher::Exact("--output"),
                ArgMatcher::Exact("NAME"),
                ArgMatcher::Exact("--associated"),
                ArgMatcher::Regex(&VOLUME_FILE_REGEX),
            ],
        },
        // 7. losetup --list --noheadings --output BACK-FILE
        CommandRule {
            command: "losetup",
            args: vec![
                ArgMatcher::Exact("--list"),
                ArgMatcher::Exact("--noheadings"),
                ArgMatcher::Exact("--output"),
                ArgMatcher::Exact("BACK-FILE"),
            ],
        },
        // 8. losetup --list --noheadings --raw --output NAME,BACK-MAJ:MIN, which sakura uses to
        //    find the loop-devices of the stale mounts by the device of their file-system
        CommandRule {
            command: "losetup",
            args: vec![
                ArgMatcher::Exact("--list"),
                ArgMatcher::Exact("--noheadings"),
                ArgMatcher::Exact("--raw"),
                ArgMatcher::Exact("--output"),
                ArgMatcher::Exact("NAME,BACK-MAJ:MIN"),
            ],
        },
        // 9. losetup --detach <loop-device>
        CommandRule {
            command: "losetup",
            args: vec![
                ArgMatcher::Exact("--detach"),
                ArgMatcher::Regex(&LOOP_DEVICE_REGEX),
            ],
        },
        // 10. cryptsetup isLuks <loop-device>
        CommandRule {
            command: "cryptsetup",
            args: vec![
                ArgMatcher::Exact("isLuks"),
                ArgMatcher::Regex(&LOOP_DEVICE_REGEX),
            ],
        },
        // 11. cryptsetup luksFormat --batch-mode --type luks2 --pbkdf pbkdf2
        //     --pbkdf-force-iterations 1000 --key-file=- <loop-device>
        //     The key is always a random 256-bit key of the omamori, so a slow key-derivation
        //     doesn't add any security and only the minimal number of iterations is used, which
        //     avoids the memory and time of argon2id at every attachment. A key with less
        //     entropy, like a secret uploaded by a user, must never be used here.
        CommandRule {
            command: "cryptsetup",
            args: vec![
                ArgMatcher::Exact("luksFormat"),
                ArgMatcher::Exact("--batch-mode"),
                ArgMatcher::Exact("--type"),
                ArgMatcher::Exact("luks2"),
                ArgMatcher::Exact("--pbkdf"),
                ArgMatcher::Exact("pbkdf2"),
                ArgMatcher::Exact("--pbkdf-force-iterations"),
                ArgMatcher::Exact("1000"),
                ArgMatcher::Exact("--key-file=-"),
                ArgMatcher::Regex(&LOOP_DEVICE_REGEX),
            ],
        },
        // 12. cryptsetup open --key-file=- <loop-device> <mapping>
        CommandRule {
            command: "cryptsetup",
            args: vec![
                ArgMatcher::Exact("open"),
                ArgMatcher::Exact("--key-file=-"),
                ArgMatcher::Regex(&LOOP_DEVICE_REGEX),
                ArgMatcher::Regex(&MAPPER_NAME_REGEX),
            ],
        },
        // 13. cryptsetup close <mapping>
        CommandRule {
            command: "cryptsetup",
            args: vec![
                ArgMatcher::Exact("close"),
                ArgMatcher::Regex(&MAPPER_NAME_REGEX),
            ],
        },
        // 14. cryptsetup status <mapping>
        CommandRule {
            command: "cryptsetup",
            args: vec![
                ArgMatcher::Exact("status"),
                ArgMatcher::Regex(&MAPPER_NAME_REGEX),
            ],
        },
        // 15. chown <uid>:<gid> <mapping-device>, so the unprivileged hypervisor can open it
        CommandRule {
            command: "chown",
            args: vec![
                ArgMatcher::Regex(&OWNER_REGEX),
                ArgMatcher::Regex(&MAPPER_PATH_REGEX),
            ],
        },
    ]
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regex_rules::DEFAULT_VOLUME_PATH;

    fn allowed(cmd: &str, args: &[&str]) -> bool {
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        COMMAND_RULES.iter().any(|rule| rule.matches(cmd, &args))
    }

    #[test]
    fn test_volume_rules() {
        let uuid = "0f6c2a3e-9b1d-4c5e-8a7f-1b2c3d4e5f60";
        let mount_point = format!("{DEFAULT_VOLUME_PATH}/{uuid}");
        let file = format!("{mount_point}/{uuid}.img");
        let mapping = format!("ainari-vol-{uuid}");

        assert!(allowed("mkdir", &["-p", &mount_point]));
        assert!(allowed(
            "mount",
            &[
                "-t",
                "nfs4",
                "-o",
                "hard,noatime,nosuid,nodev,noexec",
                "onsen:/volumes",
                &mount_point
            ]
        ));
        assert!(allowed("umount", &[&mount_point]));
        assert!(allowed("umount", &["--force", "--lazy", &mount_point]));
        assert!(allowed(
            "losetup",
            &[
                "--list",
                "--noheadings",
                "--raw",
                "--output",
                "NAME,BACK-MAJ:MIN"
            ]
        ));
        assert!(allowed(
            "losetup",
            &["--direct-io=on", "--find", "--show", &file]
        ));
        assert!(allowed("losetup", &["--detach", "/dev/loop7"]));
        assert!(allowed("cryptsetup", &["isLuks", "/dev/loop7"]));
        assert!(allowed(
            "cryptsetup",
            &["open", "--key-file=-", "/dev/loop7", &mapping]
        ));
        assert!(allowed("cryptsetup", &["close", &mapping]));
        assert!(allowed(
            "chown",
            &["1000:1000", &format!("/dev/mapper/{mapping}")]
        ));

        // other options, paths and devices are rejected, also a mount, which would allow
        // setuid-binaries, device-files or executables of the export
        for options in [
            "hard,noatime",
            "hard,noatime,exec",
            "hard,noatime,nosuid,nodev,exec",
        ] {
            assert!(!allowed(
                "mount",
                &["-t", "nfs4", "-o", options, "onsen:/volumes", &mount_point]
            ));
        }
        assert!(!allowed(
            "mount",
            &[
                "-t",
                "nfs4",
                "-o",
                "hard,noatime,nosuid,nodev,noexec",
                "onsen:/volumes",
                "/etc"
            ]
        ));
        assert!(!allowed("umount", &["/"]));
        assert!(!allowed("umount", &["--force", "--lazy", "/"]));
        assert!(!allowed("umount", &["--lazy", "--force", &mount_point]));
        assert!(!allowed(
            "losetup",
            &[
                "--list",
                "--noheadings",
                "--raw",
                "--output",
                "NAME,BACK-FILE,BACK-MAJ:MIN"
            ]
        ));
        assert!(!allowed(
            "losetup",
            &["--direct-io=on", "--find", "--show", "/etc/shadow"]
        ));
        assert!(!allowed(
            "cryptsetup",
            &["open", "--key-file=/etc/key", "/dev/loop7", &mapping]
        ));
        assert!(!allowed(
            "cryptsetup",
            &["open", "--key-file=-", "/dev/sda", &mapping]
        ));
        assert!(!allowed("cryptsetup", &["close", "root"]));
        assert!(!allowed("chown", &["1000:1000", "/dev/sda"]));
        // an additional argument doesn't match any rule
        assert!(!allowed("cryptsetup", &["close", &mapping, "--debug"]));
    }

    #[test]
    fn test_network_commands_are_rejected() {
        // the network of the host is not changed over neko
        assert!(!allowed("ip", &["tuntap", "add", "mode", "tap", "tap0"]));
        assert!(!allowed("ip", &["link", "set", "eth0", "up"]));
        assert!(!allowed(
            "ip",
            &["addr", "add", "10.0.0.1/32", "dev", "eth0"]
        ));
        assert!(!allowed(
            "ethtool",
            &["-K", "eth0", "tx", "off", "rx", "off"]
        ));
    }
}
