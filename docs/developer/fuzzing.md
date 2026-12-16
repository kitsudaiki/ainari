# Fuzzing

The Rust code, which handles untrusted input, is fuzzed with
[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) (libFuzzer).

## Structure

- `fuzz/` is its own cargo-workspace with its own `Cargo.lock`, so it doesn't affect the builds of
  the main workspace
- `fuzz/fuzz_targets/`: one file per fuzz target
- `fuzz/seeds/<target>/`: seed-corpus, which is checked in. It must not contain high-entropy
  strings like real keys, because of the secret-scan.
- `fuzz/corpus/` and `fuzz/artifacts/` are created by the fuzzer and ignored by git

| Target           | Fuzzed code                                                                 |
| ---------------- | --------------------------------------------------------------------------- |
| `ssh_public_key` | validation and fingerprint of the uploaded ssh-public-keys (`ainari_common`) |
| `decrypt_bytes`  | in-memory encryption and decryption (`ainari_common`)                       |
| `filter_ranges`  | ip- and port-ranges of the packet filters (`ainari_api_structs`)            |
| `mls_grant`      | membership-grants of the MLS key-exchange and their keys (`ainari_api_structs`) |
| `safe_subpath`   | check of the paths of the file-operations of onsen (`ainari_common`)        |
| `user_context`   | payload of the token in the authorization-header (`ainari_api_structs`)     |

## Run locally

- Install cargo-fuzz once (requires a nightly toolchain):

    ```bash
    rustup toolchain install nightly
    cargo install cargo-fuzz --locked
    ```

- List the targets and run one of them in the root of the repository, here for 60 seconds:

    ```bash
    cargo +nightly fuzz list
    mkdir -p fuzz/corpus/<target>
    cargo +nightly fuzz run <target> fuzz/corpus/<target> fuzz/seeds/<target> -- -max_total_time=60
    ```

- A crash is stored in `fuzz/artifacts/<target>/` and can be reproduced with:

    ```bash
    cargo +nightly fuzz run <target> fuzz/artifacts/<target>/<crash-file>
    ```

- Fixed crashes are added as unit-test to the crate of the fuzzed code.

## CI

- The job `Cargo Fuzz` of `.github/workflows/build_test.yml` runs every target for 60 seconds
  (`FUZZ_TIME`) on each push, on the same level as `Cargo Test`
- The crashes of a failed run are uploaded as artifact `fuzz_artifacts`

## New targets

- Add a file to `fuzz/fuzz_targets/` and a `[[bin]]`-entry to `fuzz/Cargo.toml`
- Besides "no panic", check properties of the result, where possible, e.g. that a roundtrip
  gives the same value again
- Add a few small seeds to `fuzz/seeds/<target>/`
