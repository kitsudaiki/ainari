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

use ainari_api_structs::network_filter_structs::{IpRangeRule, PortRangeRule};
use libfuzzer_sys::fuzz_target;

// the ranges of the packet filters are written by the users, so any input has to be handled
// without a panic, and the canonical spec of a parsed rule has to be parsed to the same rule again
fuzz_target!(|spec: &str| {
    if let Ok(rule) = spec.parse::<IpRangeRule>() {
        assert!(rule.first <= rule.last);
        let reparsed = rule
            .spec
            .parse::<IpRangeRule>()
            .map(|r| (r.first, r.last, r.spec));
        assert_eq!(reparsed, Ok((rule.first, rule.last, rule.spec)));
    }

    if let Ok(rule) = spec.parse::<PortRangeRule>() {
        assert!(rule.first != 0 && rule.first <= rule.last);
        let reparsed = rule
            .spec
            .parse::<PortRangeRule>()
            .map(|r| (r.first, r.last, r.spec));
        assert_eq!(reparsed, Ok((rule.first, rule.last, rule.spec)));
    }
});
