#!/bin/bash -eu
#
# SPDX-FileCopyrightText: 2026 Tobias Anker <tobias.anker@kitsunemimi.moe>
# SPDX-License-Identifier: Apache-2.0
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
