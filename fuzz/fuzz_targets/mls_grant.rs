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

use ainari_api_structs::mls_structs::{
    MlsGrant, MlsGrantPayload, SigningKey, parse_signing_key, parse_verifying_key,
};
use libfuzzer_sys::fuzz_target;

const SEED: [u8; 32] = [7; 32];

fuzz_target!(|data: &[u8]| {
    let signing_key = SigningKey::from_bytes(&SEED);
    let verifying_key = signing_key.verifying_key();

    // grants arrive over the network, so broken or forged grants have to be rejected without
    // a panic
    if let Ok(grant) = serde_json::from_slice::<MlsGrant>(data) {
        let _ = grant.verify(&verifying_key);
    }

    // a signed payload has to be verified to the same payload again
    if let Ok(payload) = serde_json::from_slice::<MlsGrantPayload>(data) {
        let verified = MlsGrant::sign(&payload, &signing_key)
            .map_err(|e| e.to_string())
            .and_then(|grant| grant.verify(&verifying_key));
        assert_eq!(verified, Ok(payload));
    }

    // the keys are read from the configs
    if let Ok(encoded) = std::str::from_utf8(data) {
        let _ = parse_signing_key(encoded);
        let _ = parse_verifying_key(encoded);
    }
});
