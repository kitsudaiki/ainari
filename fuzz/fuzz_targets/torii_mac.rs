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

#![no_main]

// the binaries have no lib-target, so the module is included directly. Only `parse_mac` is used.
#[allow(dead_code)]
#[path = "../../src/binaries/torii/src/core/utils.rs"]
mod utils;

use libfuzzer_sys::fuzz_target;
use utils::parse_mac;

// the mac-address of an interface comes from the requests, so any input has to be handled without
// a panic, and a parsed address has to be parsed to the same address again from its usual notation
fuzz_target!(|mac: &str| {
    if let Some(parsed) = parse_mac(mac) {
        let notation = parsed
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(":");
        assert_eq!(parse_mac(&notation), Some(parsed));
    }
});
