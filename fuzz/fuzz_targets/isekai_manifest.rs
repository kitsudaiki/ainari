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

// the binaries have no lib-target, so the self-contained modules are included directly
#[allow(dead_code)]
#[path = "../../src/binaries/isekai/src/core/keys.rs"]
mod keys;
#[allow(dead_code)]
#[path = "../../src/binaries/isekai/src/core/manifest.rs"]
mod manifest;

use ainari_common::kdf::{KDF_MIN_ITERATIONS, KDF_MIN_MEMORY_KIB, KDF_MIN_PARALLELISM, KdfParams};
use ainari_common::secret::Secret;
use keys::BackupKeys;
use libfuzzer_sys::fuzz_target;
use manifest::{FORMAT_VERSION, Manifest, UnverifiedManifest};
use std::sync::OnceLock;

/// The derivation of the keys is expensive on purpose, so the keys are only derived once.
fn keys() -> &'static BackupKeys {
    static KEYS: OnceLock<BackupKeys> = OnceLock::new();
    KEYS.get_or_init(|| {
        let params = KdfParams {
            memory_kib: KDF_MIN_MEMORY_KIB,
            iterations: KDF_MIN_ITERATIONS,
            parallelism: KDF_MIN_PARALLELISM,
        };
        match BackupKeys::derive(&Secret::from("fuzzing passphrase"), &[7; 16], &params) {
            Ok(keys) => keys,
            Err(e) => panic!("failed to derive the keys: {e}"),
        }
    })
}

fuzz_target!(|data: &[u8]| {
    // the manifest is read from the backup-storage before it is authenticated, so any input has
    // to be handled without a panic, and a manifest without the right HMAC must not be accepted
    if let Ok(unverified) = UnverifiedManifest::parse(data) {
        let _ = unverified.verify(keys());
    }

    // a sealed manifest has to be read and authenticated to the same manifest again
    if let Ok(manifest) = serde_json::from_slice::<Manifest>(data) {
        let sealed = match manifest.seal(keys()) {
            Ok(sealed) => sealed,
            Err(e) => panic!("failed to seal the manifest: {e}"),
        };
        let verified = UnverifiedManifest::parse(&sealed).and_then(|m| m.verify(keys()));
        match verified {
            Ok(verified) => assert_eq!(verified, manifest),
            // an unknown format-version is rejected, before the manifest is authenticated
            Err(_) => {
                assert!(manifest.format_version == 0 || manifest.format_version > FORMAT_VERSION)
            }
        }
    }
});
