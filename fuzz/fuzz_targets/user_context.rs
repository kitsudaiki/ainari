// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

#![no_main]

use ainari_api_structs::user_context::UserContext;
use libfuzzer_sys::fuzz_target;

// the payload of the token is read from the authorization-header of the requests, so any input
// has to be handled without a panic
fuzz_target!(|token: &str| {
    if let Ok(context) = UserContext::from_token(token) {
        assert_eq!(context.token, token);
    }
});
