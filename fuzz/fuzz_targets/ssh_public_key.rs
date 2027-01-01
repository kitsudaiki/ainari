// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

#![no_main]

use ainari_common::functions::{create_ssh_key_fingerprint, is_valid_ssh_public_key};
use libfuzzer_sys::fuzz_target;

// public keys are uploaded by the users, so any input has to be handled without a panic, and both
// functions have to agree, if a key is valid
fuzz_target!(|public_key: &str| {
    let fingerprint = create_ssh_key_fingerprint(public_key);
    assert_eq!(is_valid_ssh_public_key(public_key), fingerprint.is_some());
    if let Some(fingerprint) = fingerprint {
        assert!(fingerprint.starts_with("SHA256:"));
    }
});
