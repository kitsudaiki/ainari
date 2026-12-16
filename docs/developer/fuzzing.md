# Fuzzing

The Rust code, which handles untrusted input, is fuzzed with
[cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) (libFuzzer), the Go code with the
[native fuzzing](https://go.dev/doc/security/fuzz/) of Go.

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
| `torii_sni`      | server name of the TLS ClientHello in the proxies of torii                  |
| `torii_mac`      | mac-addresses of the interfaces in torii                                    |
| `isekai_manifest` | manifest of a backup of isekai, before and after its authentication        |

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

- [ClusterFuzzLite](https://google.github.io/clusterfuzzlite/) fuzzes all targets on each
  pull-request to `develop` (`.github/workflows/cflite_pr.yml`) for 10 minutes in total
    - `.clusterfuzzlite/` contains the image and `build.sh`, which builds the targets and packs
      `fuzz/seeds/<target>/` as their seed-corpus
    - this is also required for the check `Fuzzing` of the OpenSSF Scorecard

## New targets

- Add a file to `fuzz/fuzz_targets/` and a `[[bin]]`-entry to `fuzz/Cargo.toml`
- Besides "no panic", check properties of the result, where possible, e.g. that a roundtrip
  gives the same value again
- Add a few small seeds to `fuzz/seeds/<target>/`

## Code of the binaries

- The binaries have no lib-target, so the fuzz targets include single source-files of them with
  `#[path = "..."] mod ...;`
- This only works for files, which use nothing of their binary except other included files.
  If such a file uses another module of its binary later, the fuzz build fails and the code has
  to be moved into a library crate.
- Dependencies of the included files are added to `fuzz/Cargo.toml`

## Go

| Test                     | Module                          | Fuzzed code                                       |
| ------------------------ | ------------------------------- | ------------------------------------------------- |
| `FuzzTomlString`         | `deploy/operator`               | values of the CRD within the TOML-configs         |
| `FuzzKeyValidation`      | `deploy/operator`               | validation of the keys in existing secrets        |
| `FuzzLogListFilterQuery` | `src/sdk/go/ainari_sdk`         | filters of the log-lists within the query-string  |

- The seeds (`f.Add(...)`) run with every `go test`
- Fuzzing within the directory of the package, here for 60 seconds:

    ```bash
    go test -run '^$' -fuzz=FuzzTomlString -fuzztime=60s
    ```

- A failing input is stored in `testdata/fuzz/<test>/` of the package and is checked in together
  with the fix, so it runs with every `go test` afterwards
