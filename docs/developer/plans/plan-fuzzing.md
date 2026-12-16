# Plan: fuzzing with cargo-fuzz and Go native fuzzing

This plan implements issue #1232. Goals:

- find panics, overflows and crashes in code, which handles untrusted input
- pass the `Fuzzing` check of the OpenSSF Scorecard

## Progress

- [x] Step 1: cargo-fuzz crate with targets for the library crates
- [x] Step 2: fuzz targets for parsers in the binaries
- [x] Step 3: ClusterFuzzLite in the CI
- [ ] Step 4: Go native fuzz tests

## Background

- Scorecard detects Go fuzz functions (`func FuzzXxx(f *testing.F)`) directly, but not
  `cargo-fuzz`. Rust fuzzing only counts, when it runs via ClusterFuzzLite (`.clusterfuzzlite/`)
  or OSS-Fuzz.
- `cargo-fuzz` requires a nightly toolchain, which is already used in the CI for clippy.
- The binaries have no lib-targets, so their code can't be called by a fuzz target directly.

## Step 1: cargo-fuzz crate with targets for the library crates

- `fuzz/` in the root of the repository as its own workspace (own `[workspace]` and
  `Cargo.lock`), so the main workspace, its profiles and its builds are not affected
- targets:
    - `ssh_public_key`: `is_valid_ssh_public_key` and `create_ssh_key_fingerprint`
      (`ainari_common`), both have to agree
    - `decrypt_bytes`: `decrypt_bytes` with arbitrary data and the roundtrip with
      `encrypt_bytes` (`ainari_common`)
    - `filter_ranges`: `IpRangeRule` and `PortRangeRule` (`ainari_api_structs`), the canonical
      spec of a parsed rule has to be parsed to the same range again
    - `mls_grant`: `MlsGrant` from JSON, `MlsGrant::verify` and `parse_verifying_key`
      (`ainari_api_structs`)
    - `safe_subpath`: `is_safe_subpath` (`ainari_common`), an accepted path must not leave its
      base directory
    - `user_context`: `UserContext::from_token` (`ainari_api_structs`)
- seed-corpus in `fuzz/seeds/<target>/`, the generated corpus and crashes are ignored by git
- seeds must not contain high-entropy strings like real keys, because of the secret-scan
- documentation in `docs/developer/fuzzing.md`

## Step 2: fuzz targets for parsers in the binaries

- targets:
    - `torii_sni`: `read_server_name` (`src/binaries/torii/src/core/sni.rs`), raw bytes of any
      client of the proxies
    - `torii_mac`: `parse_mac` (`src/binaries/torii/src/core/utils.rs`)
    - `isekai_manifest`: `UnverifiedManifest::parse` and `verify` and the roundtrip with `seal`
      (`src/binaries/isekai/src/core/manifest.rs` and `keys.rs`)
- the fuzz targets include the source-files with `#[path]`, so the binaries are not changed:
    - a lib-target of torii would run its `build.rs`, which requires bpf-linker
    - the included files only use std, the library crates and each other
- not fuzzed:
    - token verification of miko: the parsing is done by `jsonwebtoken`, and the keys are part of
      the database-code of miko
    - `decode_key_package` and the MLS-messages of torii: the parsing is done by `openmls`, and a
      complete MLS-state is required
    - `unwrap_payload` of omamori: only base64 and `decrypt_bytes`, which is already fuzzed
    - routing of hanami: the addresses come from the internal config

## Step 3: ClusterFuzzLite in the CI

- `.clusterfuzzlite/Dockerfile`, `build.sh` and `project.yaml` (language `rust`)
- `build.sh` builds all targets of `fuzz/` and zips `fuzz/seeds/<target>/` to
  `<target>_seed_corpus.zip`
- workflow `.github/workflows/cflite_pr.yml`: `build_fuzzers` and `run_fuzzers` of
  `google/clusterfuzzlite` (actions pinned by hash) for pull-requests, a few minutes per run
- no scheduled batch-run for now: it requires a corpus-pruning job and a separate
  storage-repository with an access-token to keep the corpus between the runs

## Step 4: Go native fuzz tests

- fuzz tests for the input parsing in `src/sdk/go`, `src/cli/ainarictl` and `deploy/operator`
- the seed-corpus runs with the normal `go test` in the CI, longer runs locally with
  `go test -fuzz=FuzzXxx -fuzztime=60s`
