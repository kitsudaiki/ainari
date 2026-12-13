# Token-Signing-Key

[Miko](miko_config.md) signs the tokens of the users with a private key in PKCS#8 PEM format.

- Path: `auth.signing_key_path` in the config of Miko, e.g. `/etc/ainari/token_signing_key.pem`.
  If the file can not be read, Miko exits.
- Algorithm: `auth.signing_algorithm`, the key has to match it:

    | Algorithm         | Key                          |
    | ----------------- | ---------------------------- |
    | `ES384` (default) | ECDSA with curve P-384       |
    | `EdDSA`           | Ed25519                      |
    | `RS512`           | RSA with at least 4096 bits  |

- Every token has the `kid` of the key in its header (RFC 7638 thumbprint of the public key).
- The public keys are published without authentication at `GET /v1alpha/token/keys` (JWKS).
- Additional public keys (PEM) in `auth.verification_keys` are published and accepted, but not
  used for signing, e.g. the old key while switching the key or the algorithm.
- All tokens become invalid, when the key is replaced and the old public key is not in
  `auth.verification_keys`.

!!! warning

    The key of the example is public and only meant for local testing. Always create a new key for
    a deployment, for example with

    ```bash
    # ES384
    openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-384 -out /etc/ainari/token_signing_key.pem
    # EdDSA
    openssl genpkey -algorithm ed25519 -out /etc/ainari/token_signing_key.pem
    # RS512
    openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:4096 -out /etc/ainari/token_signing_key.pem
    ```

    The public key for `auth.verification_keys` is created with
    `openssl pkey -in token_signing_key.pem -pubout -out token_verification_key.pem`.

## Example

!!! info

    example file can be found in the repository under `example_configs/ainari/`

```text
--8<-- "example_configs/ainari/token_signing_key.pem"
```
