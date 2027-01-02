# Plan: multi-factor authentication with OTP in miko

This plan implements issue #1283. It adds a second factor to the login of users in miko, based on
one-time passwords. Only TOTP (RFC 6238) is implemented, but behind a generic interface, so HOTP
(RFC 4226) can be added later without changes of the API or the database.

The plan is written to be worked through without any other context: everything needed is
described here or referenced by its path in this repository.

## Progress

Update this list at the end of every step (the human commits it with the step). A new session
checks it, `git log --oneline` and `git status` first, to find out where to continue.

- [x] Step 1: OTP interface, TOTP, database and config
- [x] Step 2: self-service API for the enrollment
- [x] Step 3: two-step login and enforcement
- [ ] Step 4: operator
- [ ] Step 5: Go SDK
- [ ] Step 6: Python SDK
- [ ] Step 7: ainarictl with persistent session
- [ ] Step 8: dashboard
- [ ] Step 9: e2e tests, docs, OpenAPI

## 0. Rules for working on this plan

The general rules (no commits, code style, checks, documentation) are in `CLAUDE.md`. In
addition:

- **Start of a session**: read `CLAUDE.md`, `AI_POLICY.md` and this plan, then the files named in
  the next open step. Work on the branch, which the human has checked out; if it is `develop`,
  ask the human to create a feature branch first (`docs/developer/git_workflow.md`).
- **Steps = commits**: every step is exactly one commit of the human. It ends with all checks
  green and contains the update of the progress list above. Stop after each step with the
  summary, don't start the next one without the go of the human.
- **No staging**: never `git add` or `git mv`, the human stages by hand.
- **Checks** of a step (see section 5 for the commands): `cargo fmt`, `cargo clippy --all-targets
  --all-features`, `cargo test -p miko -- --test-threads=1` and the tests of every component
  touched in the step.
- **Database**: new tables get migrations for `sqlite` and `mysql`
  (`src/binaries/miko/migrations/`), `docs/deployer/database/miko_db.md` is updated in the same
  step.
- **Config**: new options of miko are documented in `docs/deployer/config/miko_config.md` and
  added (commented or with their default) to `example_configs/ainari/miko.toml` and
  `testing/local_stack/configs/miko.toml` in the step, which adds them.
- **Changelog** (`CHANGELOG.md`, section `[Unreleased]`): in every subsection (`BREAKING-CHANGES`,
  `Added`, `Changed`, ...) the entries are grouped under the top-level bullet
  `- MFA with OTP (#1283):` with indented sub-bullets (4 spaces), max line length 100.
- **OpenAPI files** in `docs/user/rest_api/` are only regenerated in step 9.
- **Breaking changes are fine**: the response of `POST /v1alpha/token` changes, all clients are
  updated in this plan. No conversion of existing data is needed.
- **Decisions** in section 2 were made with the human and are not changed without asking.

## 1. How it works today

### Login and sessions in miko

- **Token endpoint** (`src/binaries/miko/src/api/http_endpoints/auth/create_token_v1_0.rs`):
    - `POST /v1alpha/token` with a form body (parsed with `serde_urlencoded` into
      `OAuth2Request` of `src/libs/rust/ainari_api_structs/src/auth_structs.rs`).
    - `grant_type=client_credentials` (`login`): `user_table::get_auth_user`, then
      `user_table::verify_passphrase` with argon2 inside `web::block`, an optional rehash of legacy
      hashes, then the project role (`get_project_role_for_token` in
      `src/binaries/miko/src/api/http_endpoints/auth/mod.rs`) and
      `sessions::start_user_session`.
    - `grant_type=refresh_token` (`refresh`): `sessions::refresh_session`, rotates the refresh
      token; a reused refresh token ends the whole session.
    - Every login calls `token_handling::cleanup_expired_entries()`
      (`src/binaries/miko/src/core/token_handling.rs`), which deletes expired sessions and old
      tombstones. There is no background task.
    - Response: `UserTokenResp { access_token, token_type, expires, refresh_token,
      session_expires }`.
- **Sessions** (`src/binaries/miko/src/api/http_endpoints/auth/sessions.rs`):
    - Refresh token = `<session_id>.<secret>`, the secret is 32 random bytes as base64url
      (`URL_SAFE_NO_PAD`), only `sha256_hash` (from `ainari_common::functions`) is stored.
    - Hashes are compared in constant time with `subtle::ConstantTimeEq` (`hashes_equal`).
    - Random bytes: `rand::rng().fill(&mut bytes)` with `rand::RngExt` (rand 0.10).
    - Job sessions (`POST /v1alpha/token/job/internal`, `start_job_session`) are derived from an
      existing token, no passphrase.
- **Middleware** (`src/binaries/miko/src/api/miko_auth_middleware.rs`): a list of
  `skip_check |= path == ... && method == ...` for public endpoints (`POST /v1alpha/token`,
  `DELETE /v1alpha/token`, `GET /v1alpha/token/keys`, ...). `path` is the decoded real path of
  the request, not the route template. All other requests need a valid bearer token, which is
  also checked against the database.
- **Admin endpoints** end with `/admin` and call `check_admin_context(&context)?` from
  `ainari_api::common_functions` (returns `Unauthorized` for non-admins).
- **Errors**: `ainari_api::errors::ErrorResponse` (`BadRequest`, `Unauthorized`, `Forbidden`,
  `NotFound`, `Conflict`, `InternalError`, ...). DB errors are mapped with the helpers of
  `ainari_api::error_mapping` (e.g. `map_db_id_get_delete_error`). Internal errors are reported
  with `ainari_api::report_internal_error!(context, "...")` and returned as
  `InternalError("Internal Error")`.
- **Audit log**: the middleware sends method, endpoint, user and project to omikuji, no request
  bodies, so codes in the body are not logged.

### Code layout and conventions in miko

- `src/binaries/miko/src/`:
    - `api/http_endpoints/<group>/<name>_v1_0.rs`: one endpoint per file, with
      `#[api_operation(tag, summary, description, error_code...)]` of apistos; `pub mod` in the
      `mod.rs` of the group.
    - `api/routes/v1alpha.rs`: all routes (`scope`, `resource`, `get().to(...)`).
    - `core/`: logic (`token_handling.rs`, `token_state.rs`, `project_handling.rs`).
    - `database/<name>_table.rs`: diesel `table!` + entry struct + functions, registered in
      `database/mod.rs`. The connection is `db_handle::DB_CONN.lock()`, transactions with
      `conn.transaction(|conn| ...)`. Errors are mapped to `ainari_common::enums::DbError`
      (`NotFound`, `PermissionDenied`, `InternalError`), see `map_error` in
      `database/session_table.rs`.
    - `config.rs`: `Config` with group `Auth`, global `config::CONFIG` (`once_cell::Lazy`), read
      from `/etc/ainari/miko.toml` or the env variable `CONFIG_FILE`.
- **Timestamps**: the auth tables (`sessions`, `auth_tombstones`) use unix timestamps in seconds
  as `BIGINT`. The new tables do the same.
- **Migrations**: directories `migrations/{sqlite,mysql}/<YYYY-MM-DD>-<NNNNNN>_<name>/` with
  `up.sql` and `down.sql`, a comment at the top of `up.sql`. MySQL tables end with
  `ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin` and define indexes inline;
  SQLite uses `CREATE INDEX`. Template: `2026-12-14-000001_create_sessions`. The last existing
  migration is `2026-12-18-000001_add_volumes_to_quotas`.
- **Tests** are in `#[cfg(test)] mod tests` of the same file, with `#[serial]` from
  `serial_test`, against the real database of the example config (`/etc/ainari/miko.toml`, in CI
  copied from `example_configs/ainari/`, and a second time with MySQL). Tests use unique ids
  (e.g. `uuid::Uuid::new_v4()`) and clean up their rows. Examples:
  `api/http_endpoints/auth/sessions.rs` (`test_refresh_rotation_and_reuse`, ...),
  `database/session_table.rs`.
- `config::CONFIG` can't be changed in tests, so logic, which depends on new config values (the
  enforcement), takes them as parameters and the endpoints pass `config::CONFIG.auth.*`.
- Users: `user_table::UserEntry` (`is_admin` is the string `"true"`/`"false"`),
  `user_table::delete_user` deletes the sessions and writes a tombstone in one transaction.
- API structs: `src/libs/rust/ainari_api_structs/src/` (`auth_structs.rs`, `user_structs.rs`),
  derived with `Serialize, Deserialize, JsonSchema, ApiComponent, Validate`, validated with
  `validator`. Secrets use `ainari_common::secret::Secret`.

### Clients

- **Rust** (`src/libs/rust/ainari_clients/src/token_session.rs`): only refresh and job sessions,
  no passphrase login. It deserializes `UserTokenResp` of the refresh, which stays unchanged.
- **Go SDK** (`src/sdk/go/ainari_sdk/token.go`): `RequestContext(address, user, passphrase,
  projectId, skipTlsVerification)` posts the form, `tokenState.apply` reads the tokens, then
  `GET /v1alpha/endpoints` fills the `AccessContext` (`access_context.go`). Token refresh is
  automatic (`token()`, `refreshLocked`). Tests in `token_test.go` with a `fakeMiko` on
  `httptest`. User functions in `user.go`.
- **Python SDK** (`src/sdk/python/ainari_sdk/ainari_sdk/login.py`): `request_context(address,
  user_id, passphrase, verify_connection, project_id)`, same flow; `AccessContext` and
  `TokenSession` in `access_context.py`, exceptions in `ainari_exceptions.py`, tests in
  `src/sdk/python/ainari_sdk/tests/test_token_refresh.py`. CI only runs `flake8 src/sdk/python`.
  `src/sdk/python/ainari_sdk/build/` is an untracked build artifact, don't touch it.
- **ainarictl** (`src/cli/ainarictl/`, cobra):
    - `main.go` registers the command groups (`Init_*_Commands`) and calls
      `ainari_resources.Logout()` in `PersistentPostRun`.
    - `resources/login.go`: `Login()` logs in with `AINARI_USER`, `AINARI_PASSPHRASE`,
      `AINARI_ADDRESS`, optional `AINARI_PROJECT` for **every command**, `Logout()` ends the
      session after the command.
    - `resources/user.go`: commands like `change_passphrase` and `change_passphrase_admin
      USER_ID` (snake_case), `readPassphrase` reads without echo via `golang.org/x/term`.
    - `resources/common.go`: `token renew|revoke-all|validate`, `endpoints`, `get version`.
- **Dashboard** (`src/dashboard/app/src/`, Vue + TypeScript + axios):
    - `components/login.vue` posts the form to `/v1alpha/token` and calls
      `createAuthContext(tokens)` of `auth_context.ts`.
    - `api/miko.ts` (calls), `api/types.ts` (mirrors of the Rust structs, e.g. `UserTokenResp`).
    - `components/passphrase_change_modal.vue`, opened from `App.vue`
      (`@change-passphrase="showPassphraseChange = true"`, emitted by the topbar).
    - `components/admin/user/` (`user_overview.vue`, `user_info_modal.vue`,
      `user_passphrase_modal.vue`, ...).
- **Operator** (`deploy/operator/`): `api/v1alpha1/ainari_types.go` (`MikoSpec`,
  `MikoTokenSpec` with kubebuilder markers), template
  `internal/render/templates/miko.toml`, test `internal/render/render_test.go`, CRD
  `config/crd/bases/ainari.cloud_ainaris.yaml` generated by `make manifests`, deepcopy by
  `make generate`.
- **e2e tests** (`testing/ainari_test/`): suites in `suites/` (`auth.py` has `new_login(ctx,
  user_id, passphrase)`), registered in `suites/__init__.py`, run with
  `.venv/bin/python testing/ainari_test/vm_lifecycle_test.py --suite auth` against a running
  stack (`docs/developer/test_guide.md`).

## 2. Design

### Decisions (agreed with the human)

- **Methods**: TOTP only, behind a generic interface for HOTP later. One-time recovery codes as
  fallback.
- **Enforcement**: opt-in per user. `auth.mfa_required` can make it mandatory for `admins` or
  `all` users.
- **Login**: two-step challenge. The passphrase login returns an `mfa_token`, a second request
  with the code starts the session.
- **Clients**: Go and Python SDK, ainarictl with a persistent session, dashboard.
- **Storage**: the TOTP secret is stored in plain text in the database (no encryption at rest).
  Recovery codes and `mfa_token`s are only stored as sha256 hash.
- Refresh and job sessions don't ask for a code: the session was created with MFA.

### Non-goals

- HOTP, WebAuthn, email or SMS codes.
- Encryption of the TOTP secrets at rest.
- An MFA claim in the access token (e.g. `amr`) or a step-up for single endpoints.
- MFA for job sessions and internal API keys.
- Ending the other sessions of a user, when MFA is enabled.

### Generic OTP interface

New module `src/binaries/miko/src/core/otp/` (registered in `core/mod.rs`):

- `mod.rs`:
    - `enum OtpKind { Totp }` with `as_str()` (`"totp"`) and `from_str`, like `SessionKind` in
      `database/session_table.rs`. Used in the database and in the path `{kind}` of the API.
      Unknown kinds give `BadRequest`.
    - `trait OtpMethod`:
        - `fn provisioning(&self, issuer: &str, account: &str) -> OtpProvisioning`.
        - `fn verify(&self, code: &str, last_used: i64, now: i64) -> Option<i64>`: returns the new
          value of `last_used`, if the code is valid, else `None`.
    - `fn new_method(kind: OtpKind) -> (Box<dyn OtpMethod>, String)`: new random secret, returns
      the method and the secret to store.
    - `fn load_method(kind: OtpKind, secret: &str) -> Result<Box<dyn OtpMethod>, String>`.
    - The meaning of `last_used` depends on the kind: TOTP = last accepted time step
      (`unix_time / 30`), HOTP later = counter. So the same column works for both.
- `totp.rs`:
    - SHA1, 6 digits, 30 s period, 160-bit secret (base32 without padding). These are the
      defaults of all authenticator apps (Aegis, Google Authenticator, 1Password, ...).
    - `verify` checks the steps `now/30 - 1`, `now/30`, `now/30 + 1` (clock skew), but only steps
      `> last_used`, so a used code can't be replayed. The comparison is constant time.
    - Implemented with the crate `totp-rs` (current version 6.x, features `otpauth` and
      `gen_secret`, not `qr`). Check its API in the docs of the used version
      (`TOTP::new`, `generate(time)`, `get_url()`, `Secret::generate_secret()`).
- `recovery_codes.rs`:
    - `generate() -> Vec<(String, String)>`: 10 codes with their hash. Code = 10 random base32
      characters (50 bit), shown as `xxxxx-xxxxx` in lowercase.
    - `normalize(code)`: removes `-` and whitespace, lowercase, before hashing, so typing
      variations are accepted.
    - Hash with `sha256_hash` (high entropy, argon2 isn't needed), compared in constant time.
- QR code: crate `qrcode` (current version 0.15) with `default-features = false` and the feature
  `svg`, so there is no `image` dependency. `OtpProvisioning.qr_code_svg` contains the SVG of the
  `otpauth://` URI.
- `cargo deny check` (config `deny.toml`) has to pass with the new crates.

### Database

New tables in miko. All timestamps are unix timestamps in seconds (`BIGINT`). The text types are
the ones of SQLite; in MySQL `TEXT` becomes `LONGTEXT` as described at the top of
`docs/deployer/database/miko_db.md`.

- `mfa_methods`: the OTP methods of the users. Unique index on `(user_id, kind)`; only one
  confirmed method per user is allowed by the code for now.

    | field           | type         | constraints                                         |
    | --------------- | ------------ | --------------------------------------------------- |
    | id              | VARCHAR(40)  | primary, UUID                                       |
    | user_id         | VARCHAR(256) | NOT NULL                                            |
    | kind            | VARCHAR(16)  | NOT NULL, `totp`                                    |
    | secret          | VARCHAR(256) | NOT NULL, base32                                    |
    | last_used       | BIGINT       | NOT NULL, default 0, time step or counter           |
    | failed_attempts | INTEGER      | NOT NULL, default 0                                 |
    | locked_until    | BIGINT       | NULL                                                |
    | confirmed_at    | BIGINT       | NULL, while the enrollment is not confirmed yet     |
    | created_at      | BIGINT       | NOT NULL                                            |

- `mfa_recovery_codes`: index on `user_id`.

    | field      | type         | constraints               |
    | ---------- | ------------ | ------------------------- |
    | id         | VARCHAR(40)  | primary, UUID             |
    | user_id    | VARCHAR(256) | NOT NULL                  |
    | code_hash  | VARCHAR(64)  | NOT NULL, sha256          |
    | used_at    | BIGINT       | NULL, while unused        |
    | created_at | BIGINT       | NOT NULL                  |

- `mfa_challenges`: the pending second steps of logins. In the database and not in memory,
  because several replicas of miko can share the database (like the sessions). Index on
  `user_id`.

    | field      | type         | constraints                                       |
    | ---------- | ------------ | ------------------------------------------------- |
    | id         | VARCHAR(64)  | primary, sha256 of the `mfa_token`                |
    | user_id    | VARCHAR(256) | NOT NULL                                          |
    | project_id | VARCHAR(256) | NULL for the default project of the user          |
    | purpose    | VARCHAR(16)  | NOT NULL, `login` or `enroll`                     |
    | attempts   | INTEGER      | NOT NULL, default 0                               |
    | created_at | BIGINT       | NOT NULL                                          |
    | expires_at | BIGINT       | NOT NULL                                          |

- `mfa_token`: 32 random bytes as base64url, like the secret of the refresh tokens. Only its hash
  is the id of the challenge.
- `user_table::delete_user` deletes the rows of the user in all three tables in its transaction.

### Config (`[auth]` of miko)

| option                    | type   | default  | description                                            |
| ------------------------- | ------ | -------- | ------------------------------------------------------ |
| `mfa_required`            | string | `none`   | `none`, `admins` or `all`                              |
| `mfa_issuer`              | string | `ainari` | name of the account in the authenticator app           |
| `mfa_challenge_lifetime`  | u64    | `300`    | seconds, until an `mfa_token` expires                  |
| `mfa_max_failed_attempts` | u32    | `5`      | wrong codes per challenge and per method before a lock |
| `mfa_lockout_time`        | u64    | `300`    | seconds, which a method stays locked                   |

`mfa_required` is an enum `MfaRequired { None, Admins, All }` in `config.rs` with
`#[serde(rename_all = "lowercase")]` and `#[default] None`.

### Login flow

- `POST /v1alpha/token` with `grant_type=client_credentials`, passphrase valid:
    - No confirmed method and MFA not required: tokens like today.
    - Confirmed method: `200` with `MfaChallengeResp { mfa_token, mfa_methods: ["totp",
      "recovery_code"], mfa_enrollment_required: false, expires }`, challenge purpose `login`.
    - No confirmed method, but required by `mfa_required`: `200` with `MfaChallengeResp {
      mfa_token, mfa_methods: [], mfa_enrollment_required: true, expires }`, purpose `enroll`.
    - The project access is checked before the challenge is created (same error as today), and
      the requested `project_id` is stored in the challenge.
    - The response type becomes the untagged enum `CreateTokenResp { Tokens(UserTokenResp),
      MfaChallenge(MfaChallengeResp) }` (`#[serde(untagged)]`). Clients check for `mfa_token`.
      The refresh still returns the `Tokens` variant, which serializes like `UserTokenResp`.
- `POST /v1alpha/token` with `grant_type=mfa_otp`, `mfa_token`, `otp`: checks the challenge
  (exists, not expired, purpose `login`) and the code, deletes the challenge, then reads the
  role again and starts the session with `start_user_session`.
- `POST /v1alpha/token` with `grant_type=mfa_recovery_code`, `mfa_token`, `recovery_code`: same,
  marks the code as used (`used_at`).
- New fields in `OAuth2Request`: `mfa_token` (max 512), `otp` (6 to 10 characters, so HOTP and
  other lengths fit later), `recovery_code` (max 64).
- Limits:
    - Each wrong code increases `attempts` of the challenge; at `mfa_max_failed_attempts` the
      challenge is deleted.
    - It also increases `failed_attempts` of the method, so new challenges don't reset the limit.
      At `mfa_max_failed_attempts` the method gets `locked_until = now + mfa_lockout_time` and
      `failed_attempts` is reset. While locked, every code is rejected. A valid code resets
      `failed_attempts`.
    - Wrong recovery codes count the same way.
    - All errors of the second step are the same `Unauthorized("Invalid MFA-token or code")`, so
      they don't reveal, whether the token, the code or the lock was the reason. The lock is
      logged with `log::warn!`.
- Enrollment during the login (purpose `enroll`). Public routes, authenticated by the `mfa_token`
  in the JSON body; the challenge is kept until the confirmation:
    - `POST /v1alpha/token/mfa/{kind}` with `{ mfa_token }`: starts the enrollment, returns
      `OtpProvisioning`.
    - `POST /v1alpha/token/mfa/{kind}/confirm` with `{ mfa_token, otp }`: confirms the method,
      deletes the challenge and returns `MfaLoginEnrollResp { recovery_codes, tokens:
      UserTokenResp }`, so the user doesn't need a second code.
    - The middleware skips both with `path.starts_with("/v1alpha/token/mfa/") && method ==
      POST`.
- Existing sessions stay valid, when `mfa_required` is enabled later. They end at their maximal
  lifetime.
- `mfa_required` is evaluated by `mfa_required_for(user, policy)`: `admins` matches
  `user.is_admin == "true"`.
- `cleanup_expired_entries` also deletes expired challenges.

### Self-service and admin API (normal bearer token)

| method + path                         | body                        | response               |
| ------------------------------------- | --------------------------- | ---------------------- |
| `GET /v1alpha/mfa`                    |                             | `MfaStatusResp`        |
| `POST /v1alpha/mfa/{kind}`            |                             | `OtpProvisioning`      |
| `POST /v1alpha/mfa/{kind}/confirm`    | `{ otp }`                   | `RecoveryCodesResp`    |
| `DELETE /v1alpha/mfa`                 | `{ otp }`/`{ recovery_code }` | `204`                |
| `POST /v1alpha/mfa/recovery_codes`    | `{ otp }`                   | `RecoveryCodesResp`    |
| `DELETE /v1alpha/user/{user_id}/mfa/admin` |                        | `204`                  |

- `MfaStatusResp { enabled, kind, confirmed_at, remaining_recovery_codes, required }`
  (`required` from `mfa_required_for`).
- `OtpProvisioning { kind, secret, otpauth_uri, qr_code_svg }`.
- `RecoveryCodesResp { recovery_codes: Vec<String> }`, the codes are only shown once.
- `POST /v1alpha/mfa/{kind}`: replaces an unconfirmed method of the user, `Conflict`, if a
  confirmed method exists.
- `POST .../confirm`: `BadRequest`, if no unconfirmed method exists, `Unauthorized` for a wrong
  code (counted like at the login). Creates new recovery codes (deletes old ones).
- `DELETE /v1alpha/mfa`: `Forbidden`, if `mfa_required_for` the user; deletes methods and
  recovery codes.
- `DELETE /v1alpha/user/{user_id}/mfa/admin`: `check_admin_context`, `NotFound` for unknown
  users, deletes methods, recovery codes and challenges of the user. With `mfa_required`, the
  user enrolls again at the next login.
- `UserResp` and `UserBasicResp` (`user_structs.rs`) get `mfa_enabled: bool` (confirmed method
  exists).
- Request validation: `otp` 6 to 10 characters, `recovery_code` max 64, `mfa_token` max 512.

### Sequence diagrams

These diagrams show the flows after the implementation. Step 9 copies them into
`docs/developer/sequence_diagrams/mfa_login.md`. All paths are below `/v1alpha`.

#### Login

The login of a user. Which branch is taken depends on the confirmed method of the user and
`auth.mfa_required`.

```mermaid
sequenceDiagram
    actor C as client
    participant M as miko
    participant DB as database

    C->>M: POST /token {client_credentials, client_id, client_secret, project_id?}
    M->>DB: user, passphrase-hash
    Note over M: verify passphrase (argon2), check access to the project
    M->>DB: confirmed method of the user?
    alt no confirmed method and MFA not required
        M->>DB: add session
        M-->>C: 200 UserTokenResp
    else confirmed method
        M->>DB: add challenge (purpose login, sha256 of mfa_token)
        M-->>C: 200 {mfa_token, mfa_methods: [totp, recovery_code], expires}
        C->>M: POST /token {mfa_otp, mfa_token, otp}
        M->>DB: challenge (purpose login, not expired)
        M->>DB: method (locked_until, last_used)
        alt code valid, step newer than last_used, not locked
            M->>DB: set last_used, reset failed_attempts, delete challenge
            M->>DB: read role again, add session
            M-->>C: 200 UserTokenResp
        else wrong code
            M->>DB: attempts + 1 (challenge), failed_attempts + 1 (method)
            Note over M,DB: at mfa_max_failed_attempts: delete challenge,<br/>lock method for mfa_lockout_time
            M-->>C: 401 Invalid MFA-token or code
        end
    else no confirmed method, but MFA required
        M->>DB: add challenge (purpose enroll)
        M-->>C: 200 {mfa_token, mfa_enrollment_required: true, expires}
        Note over C,M: continues with the enrollment at the login
    end
```

#### Login with a recovery code

Instead of the OTP, the client uses one of the recovery codes, for example after the loss of the
device. Each code can only be used once.

```mermaid
sequenceDiagram
    actor C as client
    participant M as miko
    participant DB as database

    C->>M: POST /token {client_credentials, ...}
    M-->>C: 200 {mfa_token, mfa_methods}
    C->>M: POST /token {mfa_recovery_code, mfa_token, recovery_code}
    Note over M: normalize code (no "-", lowercase), sha256
    M->>DB: unused recovery codes of the user
    alt hash matches (constant time)
        M->>DB: set used_at, delete challenge, add session
        M-->>C: 200 UserTokenResp
    else no match
        M->>DB: count failure like a wrong OTP
        M-->>C: 401 Invalid MFA-token or code
    end
```

#### Enrollment at the login

A user without MFA has to set it up during the login, because `auth.mfa_required` enforces it.
The confirmation directly starts the session, so no second code is needed.

```mermaid
sequenceDiagram
    actor U as user
    participant C as client
    participant M as miko
    participant DB as database

    C->>M: POST /token {client_credentials, ...}
    M-->>C: 200 {mfa_token, mfa_enrollment_required: true}
    C->>M: POST /token/mfa/totp {mfa_token}
    M->>DB: challenge (purpose enroll)
    M->>DB: add unconfirmed method (new secret)
    M-->>C: 200 {secret, otpauth_uri, qr_code_svg}
    C->>U: show QR code and secret
    U->>C: first code of the authenticator app
    C->>M: POST /token/mfa/totp/confirm {mfa_token, otp}
    M->>DB: verify code, set confirmed_at, last_used
    M->>DB: replace recovery codes (hashes)
    M->>DB: delete challenge, add session
    M-->>C: 200 {recovery_codes, tokens: UserTokenResp}
    C->>U: show recovery codes once
```

#### Self-service and admin reset

A logged-in user enables or disables MFA with the normal token. An admin can reset the MFA of a
user, who lost the device.

```mermaid
sequenceDiagram
    actor C as client (user)
    actor A as admin
    participant M as miko
    participant DB as database

    C->>M: POST /mfa/totp (bearer token)
    alt confirmed method exists
        M-->>C: 409 Conflict
    else
        M->>DB: replace unconfirmed method
        M-->>C: 200 {secret, otpauth_uri, qr_code_svg}
    end
    C->>M: POST /mfa/totp/confirm {otp}
    M->>DB: confirm method, replace recovery codes
    M-->>C: 200 {recovery_codes}

    C->>M: DELETE /mfa {otp | recovery_code}
    alt MFA required for the user
        M-->>C: 403 Forbidden
    else code valid
        M->>DB: delete methods and recovery codes
        M-->>C: 204
    end

    A->>M: DELETE /user/{user_id}/mfa/admin (admin token)
    M->>DB: delete methods, recovery codes, challenges of the user
    M-->>A: 204
```

#### ainarictl with persistent session

`ainarictl login` asks for the code once. The following commands use the session file and only
refresh the access token, so they don't need a code. The file lock keeps parallel commands from
using the same refresh token.

```mermaid
sequenceDiagram
    actor U as user
    participant CLI as ainarictl
    participant F as session file
    participant M as miko

    U->>CLI: ainarictl login
    CLI->>M: POST /token {client_credentials, ...}
    M-->>CLI: {mfa_token}
    CLI->>U: ask for code
    U->>CLI: code
    CLI->>M: POST /token {mfa_otp, mfa_token, otp}
    M-->>CLI: UserTokenResp
    CLI->>F: write tokens (0600)

    U->>CLI: ainarictl <command>
    CLI->>F: lock, read tokens
    opt access token expires soon
        CLI->>M: POST /token {refresh_token}
        M-->>CLI: UserTokenResp (rotated refresh token)
    end
    CLI->>M: request with access token
    CLI->>F: write current tokens, unlock

    U->>CLI: ainarictl logout
    CLI->>M: DELETE /token {refresh_token}
    CLI->>F: delete
```

## 3. Steps

### Step 1: OTP interface, TOTP, database and config

- `src/binaries/miko/Cargo.toml`: add `totp-rs` (features `otpauth`, `gen_secret`) and `qrcode`
  (`default-features = false`, feature `svg`), each with a comment like the other dependencies.
  Run `cargo deny check`.
- `core/otp/{mod.rs,totp.rs,recovery_codes.rs}` as in section 2, with unit tests:
    - RFC 6238 test vectors (SHA1, secret `12345678901234567890`, times 59, 1111111109, ...,
      8 digits in the RFC; test the generator with them, the method uses 6).
    - window ±1 step accepted, ±2 rejected, replay of the same step rejected.
    - `otpauth_uri` contains issuer, account and secret, `qr_code_svg` starts with `<?xml` or
      `<svg`.
    - recovery codes: 10 unique codes, normalization, hash verification.
- Migrations `2026-12-31-000001_create_mfa_methods`, `..._000002_create_mfa_recovery_codes`,
  `..._000003_create_mfa_challenges` (use the date of the day of the implementation) for `sqlite`
  and `mysql`, with `down.sql`.
- `database/mfa_method_table.rs`, `database/mfa_recovery_code_table.rs`,
  `database/mfa_challenge_table.rs` in the style of `database/session_table.rs` (doc comments
  with `# Arguments`/`# Returns`, `map_error`), with tests. Needed functions:
    - methods: add, get confirmed of user, get unconfirmed of user, confirm, update `last_used`,
      increase/reset `failed_attempts`, lock, delete of user.
    - recovery codes: replace all of user (transaction), list unused of user, mark used, count
      unused, delete of user.
    - challenges: add, get by id, increase attempts, delete, delete expired, delete of user.
- `user_table::delete_user`: delete the rows of the user in the three tables inside its
  transaction (the delete functions take `conn: &mut DbConnection` like
  `session_table::revoke_sessions_of_user`).
- `config.rs`: options and `MfaRequired` of section 2 with defaults.
- Docs: `docs/deployer/database/miko_db.md` (three new sections in the style of `sessions`),
  `docs/deployer/config/miko_config.md` (`auth` table), example configs (see rules).
- Changelog: `Added` (MFA tables, config options).

### Step 2: self-service API for the enrollment

- `core/mfa_handling.rs` (shared with step 3), functions with explicit parameters for the config
  values:
    - `mfa_required_for(user, policy) -> bool`.
    - `start_enrollment(user_id, kind, issuer) -> Result<OtpProvisioning, ErrorResponse>`.
    - `confirm_enrollment(user_id, kind, otp, limits) -> Result<Vec<String>, ErrorResponse>`.
    - `check_otp(user_id, otp, limits)` and `check_recovery_code(user_id, code, limits)`:
      check the lock, verify, update `last_used` or `used_at`, count failures, lock.
    - `disable(user, code, policy)`, `regenerate_recovery_codes(user_id, otp, limits)`,
      `status(user, policy)`, `reset(user_id)`.
    - Use `web::block` in the endpoints only if needed (sha256 and HMAC are cheap, no argon2).
- Endpoints in a new group `api/http_endpoints/mfa/` (`mod.rs`, `get_mfa_status_v1_0.rs`,
  `start_mfa_enrollment_v1_0.rs`, `confirm_mfa_enrollment_v1_0.rs`, `disable_mfa_v1_0.rs`,
  `regenerate_recovery_codes_v1_0.rs`) with tag `mfa`, and
  `api/http_endpoints/user/reset_user_mfa_admin_v1_0.rs`. Register the group in
  `api/http_endpoints/mod.rs` and the routes in `api/routes/v1alpha.rs` (new scope `/mfa`, and
  `/{user_id}/mfa/admin` in the scope `/user`).
- Structs in a new `src/libs/rust/ainari_api_structs/src/mfa_structs.rs` (registered in
  `lib.rs`): `OtpProvisioning`, `MfaConfirmReq`, `MfaCodeReq` (`otp` or `recovery_code`),
  `MfaStatusResp`, `RecoveryCodesResp`.
- `mfa_enabled` in `UserResp` and `UserBasicResp`, filled in the user endpoints
  (`get_user_admin_v1_0.rs`, `list_user_admin_v1_0.rs`, `create_user_admin_v1_0.rs`); check with
  `grep -rn "UserBasicResp\|UserResp {" src` for all places, which build them.
- Tests (in `core/mfa_handling.rs`): enrollment round trip with a code computed by the TOTP
  implementation, `Conflict` for a second enrollment, confirm with wrong code, disable with OTP
  and with a recovery code, disable blocked by the policy, regenerate, admin reset, lock after
  `mfa_max_failed_attempts`.
- Changelog: `Added` (endpoints, `mfa_enabled` in the user responses).

### Step 3: two-step login and enforcement

- `core/mfa_handling.rs`: `create_challenge(user_id, project_id, purpose, lifetime) ->
  (Secret, expires)` and `take_challenge(mfa_token, purpose, max_attempts)`.
- `create_token_v1_0.rs`:
    - `login` returns `CreateTokenResp::MfaChallenge`, if the user has a confirmed method or
      `mfa_required_for` is true; else the tokens like today.
    - new grants `mfa_otp` and `mfa_recovery_code`; update the error message with the supported
      grant types and the description of `#[api_operation]`.
    - `create_token` returns `Json<CreateTokenResp>`.
- `auth_structs.rs`: `CreateTokenResp`, `MfaChallengeResp`, `MfaLoginEnrollReq { mfa_token }`,
  `MfaLoginConfirmReq { mfa_token, otp }`, `MfaLoginEnrollResp`; new fields of `OAuth2Request`.
- Public enrollment endpoints `api/http_endpoints/auth/start_mfa_login_enrollment_v1_0.rs` and
  `confirm_mfa_login_enrollment_v1_0.rs`, routes `POST /v1alpha/token/mfa/{kind}` and
  `POST /v1alpha/token/mfa/{kind}/confirm`, skip in `miko_auth_middleware.rs`.
- `token_handling::cleanup_expired_entries`: delete expired challenges.
- Tests:
    - login without MFA returns tokens, with MFA a challenge.
    - `mfa_otp` with valid code starts the session, the `mfa_token` can't be used twice.
    - wrong code, deletion of the challenge after the limit, lock of the method across
      challenges, reset of the counter after a valid code.
    - expired `mfa_token`, `mfa_token` of purpose `enroll` rejected by `mfa_otp`.
    - recovery code only usable once.
    - enforced enrollment for `admins` and `all` (policy as parameter).
    - refresh needs no code.
- Check, that `ainari_clients` (`token_session.rs`) still deserializes the refresh responses
  (`cargo test -p ainari_clients -- --test-threads=1`).
- Changelog: `BREAKING-CHANGES` (response of `POST /v1alpha/token`), `Added` (grants, enrollment
  at login).

### Step 4: operator

- `deploy/operator/api/v1alpha1/ainari_types.go`: new `MikoMfaSpec` in `MikoSpec` (field `Mfa`
  with JSON name `mfa`, like the field `Token`) with `Required` (enum `none;admins;all`, default
  `none`) and `Issuer` (default `ainari`), kubebuilder markers like `MikoTokenSpec`.
- `internal/render/templates/miko.toml`: `mfa_required` and `mfa_issuer` in `[auth]`.
- `internal/render/render_test.go`: set and check the values.
- `make generate manifests` in `deploy/operator` for deepcopy and
  `config/crd/bases/ainari.cloud_ainaris.yaml`. Check the operator docs (`deploy/operator/
  README.md`, `docs/deployer/installation/`) for a list of the spec fields and update it.
- Checks: `go test ./...` in `deploy/operator` (or `make test`).

### Step 5: Go SDK

- `src/sdk/go/ainari_sdk/token.go`:
    - Move the part of `RequestContext` after the login (endpoints, filling the context) into a
      helper `newAccessContext(address, tokens, skipTls)`.
    - `RequestContext` returns `*MfaRequiredError { MfaToken, Methods, EnrollmentRequired }`
      (implements `error`), if the response contains `mfa_token`.
    - `CompleteMfaLogin(address, mfaToken, otp, skipTls) (AccessContext, error)` and
      `CompleteMfaLoginWithRecoveryCode(...)`.
    - `StartMfaLoginEnrollment(address, mfaToken, kind, skipTls)` and
      `ConfirmMfaLoginEnrollment(address, mfaToken, kind, otp, skipTls) (AccessContext,
      []string, error)`.
    - For the CLI session file: `ResumeContext(address string, state SessionState, skipTls
      bool)` and `(c AccessContext) SessionState() SessionState` with `SessionState {
      AccessToken, ExpiresAt, RefreshToken, SessionExpiresAt }` (exported copy of `tokenState`
      under its mutex).
- New `src/sdk/go/ainari_sdk/mfa.go`: `GetMfaStatus`, `StartMfaEnrollment`,
  `ConfirmMfaEnrollment`, `DisableMfa`, `DisableMfaWithRecoveryCode`,
  `RegenerateRecoveryCodes`, `ResetUserMfaAdmin`, in the style of `user.go`.
- Tests in `token_test.go` with an extended `fakeMiko` (challenge, `mfa_otp`, enrollment) and
  `ResumeContext`.
- Checks: `go test ./...` and `golangci-lint run` (if available) in `src/sdk/go/ainari_sdk`.

### Step 6: Python SDK

- `ainari_sdk/ainari_exceptions.py`: `MfaRequiredException` with `mfa_token`, `methods`,
  `enrollment_required`.
- `ainari_sdk/login.py`: `request_context` raises it; new `complete_mfa_login(address,
  mfa_token, otp=None, recovery_code=None, verify_connection=True)`,
  `start_mfa_login_enrollment`, `confirm_mfa_login_enrollment` (returns context and recovery
  codes). Move the shared part (endpoints, context) into a helper like in Go.
- New `ainari_sdk/mfa.py`: same functions as `mfa.go`, in the style of `user.py`.
- Tests in `tests/` like `test_token_refresh.py`; `flake8 src/sdk/python`.

### Step 7: ainarictl with persistent session

- New `resources/session.go`:
    - Path: `$XDG_CONFIG_HOME/ainari/session.json`, fallback `~/.config/ainari/session.json`;
      directory `0700`, file `0600`.
    - Content: `{ address, user, project, access_token, expires_at, refresh_token,
      session_expires_at }`.
    - Exclusive lock on a lock file next to it (`syscall.Flock`, Linux only is fine) for the whole
      command, so two parallel commands don't use the same refresh token (a reused refresh token
      ends the session at miko).
- `resources/login.go`:
    - `Login()`: if the session file matches `AINARI_ADDRESS` and `AINARI_USER` (if set) and is
      not expired, `ResumeContext`; else the env-var login like today. On `MfaRequiredError`
      without a session file: error `MFA is enabled for this user, run 'ainarictl login'`.
    - `Logout()`: for a session from the file, write the current `SessionState` back and release
      the lock instead of ending the session; else end it like today.
- New commands (snake_case like `change_passphrase`):
    - `ainarictl login`: reads `AINARI_ADDRESS`, `AINARI_USER`, optional `AINARI_PROJECT`, the
      passphrase from `AINARI_PASSPHRASE` or `readPassphrase`, and the code from the terminal.
      Enforced enrollment: prints the secret and the `otpauth://` URI, asks for the first code,
      prints the recovery codes once with a warning. Writes the session file.
    - `ainarictl logout`: ends the session at miko and deletes the file.
    - `ainarictl mfa status|enable|disable|new_recovery_codes` (new `resources/mfa.go`,
      `Init_Mfa_Commands` in `main.go`). `enable` prints secret and URI, asks for the code and
      prints the recovery codes.
    - `ainarictl user reset_mfa_admin USER_ID` in `resources/user.go`.
    - `login`/`logout` must not be wrapped by the `PersistentPostRun` logout in a way that ends
      the new session.
- Go tests for `session.go` (permissions, matching, expiry, lock).
- Checks: `go test ./...` in `src/cli/ainarictl`.

### Step 8: dashboard

- `api/types.ts`: `MfaChallengeResp`, `OtpProvisioning`, `MfaStatusResp`, `RecoveryCodesResp`,
  `MfaLoginEnrollResp`, `mfa_enabled` in the user types.
- `api/miko.ts`: calls for all endpoints of section 2 (the public login-enrollment ones without
  token, like the login in `login.vue`).
- `components/login.vue`:
    - If the response contains `mfa_token`: second view with the code input (6 digits,
      `autocomplete="one-time-code"`) and a switch to a recovery code; then `mfa_otp` /
      `mfa_recovery_code` and `createAuthContext`.
    - `mfa_enrollment_required`: view with the QR code (`<img>` with
      `data:image/svg+xml;base64,...` of `qr_code_svg`, never `v-html`), the secret as text, the
      code input, then the recovery codes with a copy button and a confirmation, that they were
      saved, before `createAuthContext`.
- New `components/mfa_modal.vue` in the style of `passphrase_change_modal.vue`, opened from
  `App.vue` with a new topbar event: status, enable (QR, confirm, recovery codes), disable, new
  recovery codes.
- `components/admin/user/`: column "MFA" in `user_overview.vue`, info in `user_info_modal.vue`
  and a reset action with confirmation.
- Checks: `npm run build` in `src/dashboard/app`.

### Step 9: e2e tests, docs, OpenAPI

- `testing/ainari_test/suites/auth.py` (or a new `suites/mfa.py`, registered in
  `suites/__init__.py`), with a new test user, so the main login stays without MFA:
    - enroll, login with OTP, replay of the same code rejected, login with recovery code,
      recovery code reused rejected, disable, admin reset.
    - TOTP computed with `hmac`, `hashlib`, `base64`, `struct` of the standard library (small
      helper in the test), no new dependency. Wait for the next 30 s step between two logins.
- Docs:
    - `docs/user/cli_sdk/cli_sdk_docu.md`: `ainarictl login`/`logout` and the session file, `mfa`
      commands, `user reset_mfa_admin`, SDK examples for Go and Python.
    - `docs/user/dashboard/dashboard.md`: login with code, enrollment, MFA modal, admin reset.
    - New `docs/developer/sequence_diagrams/mfa_login.md` with the mermaid diagrams of section 2
      ("Sequence diagrams"), updated to the final implementation, with a short "Components"
      section in the style of `volume_attach.md`; add it to the navigation, if `zensical.toml`
      lists the files.
- Regenerate the OpenAPI files with `scripts/collect-api-specs.sh` against a running stack; if
  that's not possible, list them as "to regenerate" in the summary.
- Checks: `make lint-docs`, the e2e suite against the local stack (`docs/developer/test_guide.md`).

## 4. Security notes

- The `mfa_token` only allows the second step, never other endpoints.
- A user with a confirmed method can't log in without the second factor, also not with the
  enrollment routes (they only accept purpose `enroll`, which is only created without a
  confirmed method).
- Replay: a TOTP step is only accepted once per method (`last_used`), recovery codes only once
  (`used_at`).
- Brute force: 6 digits = 10^6 codes, ±1 step = 3 valid codes. With 5 attempts per 300 s, the
  chance of a guess within a day is about 0.4 %; the passphrase is needed for every challenge.
- The secret is shown only at the enrollment, the recovery codes only at their creation.
- Log no codes, secrets or `mfa_token`s.

## 5. Commands

```bash
cargo fmt
cargo clippy --all-targets --all-features
cargo test -p miko -- --test-threads=1
cargo test -p ainari_api_structs -p ainari_clients -- --test-threads=1
cargo deny check
(cd deploy/operator && go test ./...)
(cd src/sdk/go/ainari_sdk && go test ./...)
(cd src/cli/ainarictl && go test ./...)
flake8 src/sdk/python
(cd src/dashboard/app && npm run build)
make lint-docs
```

The miko tests need `/etc/ainari/miko.toml` and its directory writable for the SQLite file (in
CI copied from `example_configs/ainari/`).
