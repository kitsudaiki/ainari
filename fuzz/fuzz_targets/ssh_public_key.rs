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
