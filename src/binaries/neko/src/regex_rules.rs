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
}
