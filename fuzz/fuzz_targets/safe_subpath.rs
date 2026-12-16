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
