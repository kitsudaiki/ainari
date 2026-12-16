#!/bin/bash -eu
#
# Copyright 2022-2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
#
# Licensed under the Apache License, Version 2.0 (the "License")
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#    http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#
# Builds all fuzz targets of fuzz/ for ClusterFuzzLite and packs their seeds as seed-corpus.

cd "${SRC}/ainari"

# The sanitizer-flags of the C-compiler would also be used for the C-code of the proc-macros (zstd
# of actix-web within apistos-gen), which can't be loaded by rustc anymore then. The fuzzed code
# is only Rust, which is instrumented by the RUSTFLAGS.
unset CFLAGS CXXFLAGS

cargo fuzz build -O

for target in $(cargo fuzz list); do
    cp "fuzz/target/x86_64-unknown-linux-gnu/release/${target}" "${OUT}/"
    if [ -d "fuzz/seeds/${target}" ]; then
        zip -j -q "${OUT}/${target}_seed_corpus.zip" "fuzz/seeds/${target}"/*
    fi
done
