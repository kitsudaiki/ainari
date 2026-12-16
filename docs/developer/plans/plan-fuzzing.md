# Plan: fuzzing with cargo-fuzz and Go native fuzzing

This plan implements issue #1232. Goals:

- find panics, overflows and crashes in code, which handles untrusted input
- pass the `Fuzzing` check of the OpenSSF Scorecard

## Progress

- [x] Step 1: cargo-fuzz crate with targets for the library crates
- [ ] Step 2: fuzz targets for parsers in the binaries
- [ ] Step 3: ClusterFuzzLite in the CI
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

- candidates:
    - `isekai`: `Manifest::parse` (`src/binaries/isekai/src/core/manifest.rs`)
    - `torii`: `parse_mac` and `decode_key_package`
    - `miko`: token verification (`src/binaries/miko/src/core/token_handling.rs`)
- either move the parsers into a library crate or add a lib-target to the binary; decide per
  binary with the smallest change

## Step 3: ClusterFuzzLite in the CI

- `.clusterfuzzlite/Dockerfile`, `build.sh` and `project.yaml` (language `rust`)
- `build.sh` builds all targets of `fuzz/` and zips `fuzz/seeds/<target>/` to
  `<target>_seed_corpus.zip`
- workflow `.github/workflows/cflite_pr.yml`: `build_fuzzers` and `run_fuzzers` of
  `google/clusterfuzzlite` (actions pinned by hash) for pull-requests, a few minutes per run
- optional: scheduled batch-run with a longer fuzzing time

## Step 4: Go native fuzz tests

- fuzz tests for the input parsing in `src/sdk/go`, `src/cli/ainarictl` and `deploy/operator`
- the seed-corpus runs with the normal `go test` in the CI, longer runs locally with
  `go test -fuzz=FuzzXxx -fuzztime=60s`
