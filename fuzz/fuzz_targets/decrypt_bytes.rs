// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

#![no_main]

use ainari_common::encryption::{ENCRYPTION_KEY_LEN, decrypt_bytes, encrypt_bytes};
use libfuzzer_sys::fuzz_target;

const KEY: &[u8; ENCRYPTION_KEY_LEN] = &[7; ENCRYPTION_KEY_LEN];

fuzz_target!(|input: (&[u8], &[u8])| {
    let (data, aad) = input;

    // encrypted data can be broken or tampered, so it has to be rejected without a panic
    let _ = decrypt_bytes(data, KEY, aad);

    // everything, which was encrypted, has to be decrypted to the same data again
    let decrypted = encrypt_bytes(data, KEY, aad)
        .and_then(|encrypted| decrypt_bytes(&encrypted, KEY, aad))
        .ok();
    assert_eq!(decrypted.as_deref(), Some(data));
});
