// SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
// SPDX-License-Identifier: Apache-2.0

#![no_main]

use ainari_common::functions::is_safe_subpath;
use libfuzzer_sys::fuzz_target;
use std::path::{Component, Path, PathBuf};

// paths of the file-operations of onsen come from the requests, so an accepted path must never
// leave the directory, below which it is used
fuzz_target!(|path: &str| {
    let path = Path::new(path);
    if !is_safe_subpath(path) {
        return;
    }

    let base = Path::new("/base");
    let mut resolved = PathBuf::new();
    for component in base.join(path).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
            }
            other => resolved.push(other),
        }
    }
    assert!(resolved.starts_with(base), "{path:?} leaves the base");
});
