// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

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
