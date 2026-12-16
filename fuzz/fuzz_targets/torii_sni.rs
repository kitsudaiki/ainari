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

// the binaries have no lib-target, so the self-contained module is included directly
#[path = "../../src/binaries/torii/src/core/sni.rs"]
mod sni;

use libfuzzer_sys::fuzz_target;
use sni::{SniResult, read_server_name};

// the ClientHello comes from any client of the proxy, so any input has to be handled without a
// panic, and the proxy only reads more bytes for `Incomplete`, so a decision about the first bytes
// must not change with more bytes
fuzz_target!(|data: &[u8]| {
    let result = read_server_name(data);
    if let SniResult::Found(name) = &result {
        assert!(!name.is_empty() && name.is_ascii());
    }

    let prefix = read_server_name(&data[..data.len() / 2]);
    if prefix != SniResult::Incomplete {
        assert_eq!(prefix, result);
    }
});
