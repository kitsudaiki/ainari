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
