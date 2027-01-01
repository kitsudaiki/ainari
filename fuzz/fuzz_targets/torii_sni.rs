// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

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
