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

// The patterns are constant and valid, so the `expect` can not fail at runtime. This is ensured
// by the test below, which compiles all of them.

/// Valid name of a network-interface
#[allow(
    clippy::expect_used,
    reason = "constant pattern, which is checked by a test"
)]
pub static IFACE_NAME_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9_\-]{1,15}$").expect("Invalid interface name regex"));

/// IPv4- or IPv6-address with the length of its prefix
#[allow(
    clippy::expect_used,
    reason = "constant pattern, which is checked by a test"
)]
pub static IP_CIDR_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9a-fA-F\.\:]+/[0-9]{1,3}$").expect("Invalid IP CIDR regex"));

/// Default directory, below which the NFS-exports of the volumes are mounted
pub const DEFAULT_VOLUME_PATH: &str = "/var/lib/ainari/sakura/volumes";

/// Directory, below which the NFS-exports of the volumes are mounted. It is read from
/// `NEKO_VOLUME_PATH` and has to be the same as `volumes.mount_path` of sakura.
pub static VOLUME_PATH: LazyLock<String> = LazyLock::new(|| {
    std::env::var("NEKO_VOLUME_PATH").unwrap_or_else(|_| DEFAULT_VOLUME_PATH.to_string())
});

/// Lower-case UUID, like the ones, which ainari generates
const UUID: &str = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";

/// Builds a regex, which can only fail for an invalid pattern.
///
/// # Arguments
///
/// * `pattern` - The pattern of the regex
///
/// # Returns
///
/// The compiled regex.
#[allow(
    clippy::expect_used,
    reason = "the patterns are built from constants and an escaped path, which is checked by a test"
)]
fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("Invalid volume regex")
}

/// Mount-point of the NFS-export of an onsen-host: `<volume-path>/<uuid of the onsen-host>`
pub static VOLUME_MOUNT_POINT_REGEX: LazyLock<Regex> =
    LazyLock::new(|| regex(&format!("^{}/{UUID}$", regex::escape(&VOLUME_PATH))));

/// File of a volume within a mounted NFS-export: `<mount-point>/<backend_id>.img`
pub static VOLUME_FILE_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    regex(&format!(
        "^{}/{UUID}/{UUID}\\.img$",
        regex::escape(&VOLUME_PATH)
    ))
});

/// Source of an NFS-mount: `<server>:<absolute path>`. The server is a hostname, an IPv4-address
/// or an IPv6-address in brackets, no part of the path can start with a dot, so `..` is rejected.
/// The path `/` is the root of the pseudo-filesystem of NFSv4.
pub static NFS_SOURCE_REGEX: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"^(?:[a-zA-Z0-9][a-zA-Z0-9.\-]{0,252}|\[[0-9a-fA-F:]{2,39}\]):(?:/|(?:/[a-zA-Z0-9_\-][a-zA-Z0-9._\-]*)+)$",
    )
});

/// Loop-device
pub static LOOP_DEVICE_REGEX: LazyLock<Regex> = LazyLock::new(|| regex("^/dev/loop[0-9]{1,4}$"));

/// Name of the LUKS-mapping of a volume: `ainari-vol-<backend_id>`
pub static MAPPER_NAME_REGEX: LazyLock<Regex> =
    LazyLock::new(|| regex(&format!("^ainari-vol-{UUID}$")));

/// Device of the LUKS-mapping of a volume
pub static MAPPER_PATH_REGEX: LazyLock<Regex> =
    LazyLock::new(|| regex(&format!("^/dev/mapper/ainari-vol-{UUID}$")));

/// Numeric owner of a device: `<uid>:<gid>`
pub static OWNER_REGEX: LazyLock<Regex> = LazyLock::new(|| regex("^[0-9]{1,10}:[0-9]{1,10}$"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_regex_patterns_are_valid() {
        assert!(IFACE_NAME_REGEX.is_match("tap0"));
        assert!(!IFACE_NAME_REGEX.is_match("name-longer-than-15"));
        assert!(IP_CIDR_REGEX.is_match("10.0.0.0/24"));
        assert!(!IP_CIDR_REGEX.is_match("10.0.0.0"));
    }

    #[test]
    fn test_volume_regex_patterns() {
        let uuid = "0f6c2a3e-9b1d-4c5e-8a7f-1b2c3d4e5f60";
        let base = DEFAULT_VOLUME_PATH;

        assert!(VOLUME_MOUNT_POINT_REGEX.is_match(&format!("{base}/{uuid}")));
        assert!(!VOLUME_MOUNT_POINT_REGEX.is_match(&format!("{base}/{uuid}/..")));
        assert!(!VOLUME_MOUNT_POINT_REGEX.is_match(&format!("/etc/{uuid}")));
        assert!(!VOLUME_MOUNT_POINT_REGEX.is_match(base));

        assert!(VOLUME_FILE_REGEX.is_match(&format!("{base}/{uuid}/{uuid}.img")));
        assert!(!VOLUME_FILE_REGEX.is_match(&format!("{base}/{uuid}/../{uuid}.img")));
        assert!(!VOLUME_FILE_REGEX.is_match(&format!("{base}/{uuid}/{uuid}.img.partial")));

        assert!(NFS_SOURCE_REGEX.is_match("10.0.0.5:/var/lib/ainari/onsen/volumes"));
        assert!(NFS_SOURCE_REGEX.is_match("onsen:/tmp/onsen/volumes"));
        assert!(NFS_SOURCE_REGEX.is_match("[fd00::5]:/volumes"));
        assert!(NFS_SOURCE_REGEX.is_match("nfs:/"));
        assert!(!NFS_SOURCE_REGEX.is_match("onsen:/tmp/../etc"));
        assert!(!NFS_SOURCE_REGEX.is_match("onsen:relative/path"));
        assert!(!NFS_SOURCE_REGEX.is_match("-o:/volumes"));
        assert!(!NFS_SOURCE_REGEX.is_match("nfs://"));
        assert!(!NFS_SOURCE_REGEX.is_match("nfs:"));

        assert!(LOOP_DEVICE_REGEX.is_match("/dev/loop3"));
        assert!(!LOOP_DEVICE_REGEX.is_match("/dev/sda"));
        assert!(!LOOP_DEVICE_REGEX.is_match("/dev/loop-control"));

        assert!(MAPPER_NAME_REGEX.is_match(&format!("ainari-vol-{uuid}")));
        assert!(!MAPPER_NAME_REGEX.is_match("root"));
        assert!(MAPPER_PATH_REGEX.is_match(&format!("/dev/mapper/ainari-vol-{uuid}")));
        assert!(!MAPPER_PATH_REGEX.is_match("/dev/mapper/control"));

        assert!(OWNER_REGEX.is_match("1000:1000"));
        assert!(!OWNER_REGEX.is_match("root:root"));
    }
}
