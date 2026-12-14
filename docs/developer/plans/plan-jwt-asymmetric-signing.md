# Plan: asymmetric JWTs with local verification, sessions and revocation

This plan implements issue #1086. It is written to be worked through without any other context:
everything needed is described here or referenced by its path in this repository. Related
issues: #1092 (key rotation, builds on the `kid` introduced here) and #1167 (dashboard session
timeout and "logout everywhere" UI, blocked by this issue).

## Progress

Update this list at the end of every step (the human commits it with the step). A new session
checks it, `git log --oneline` and `git status` first, to find out where to continue.

- [x] Step 1: asymmetric signing (ES384 default) and JWKS
- [x] Step 2a: token version and tombstones
- [x] Step 2b: user sessions and refresh tokens
- [x] Step 2c: job sessions
- [x] Step 3: state endpoint
- [x] Step 4: local verification
- [x] Step 5: project lock delay
- [x] Step 6a: `TokenSession` and hanami
- [x] Step 6b: job sessions in isekai
- [x] Step 6c: job sessions in sakura
- [x] Step 7a: SDKs and CLI
- [x] Step 7b: dashboard
- [x] Step 8: removal of the `PUT` renewals
- [x] Step 9: defaults, e2e tests, docs

## 0. Rules for working on this plan

The general rules (no commits, code style, checks, documentation) are in `CLAUDE.md`. In
addition:

- **Checks** of a step: `cargo test -- --test-threads=1` at least for `miko`, `ainari_api`,
  `ainari_clients` and every component touched in the step.
- **Database**: miko has migrations for `sqlite` and `mysql` (`src/binaries/miko/migrations/`),
  `docs/deployer/database/miko_db.md` is updated in the same step.
- **Start of a session**: read `CLAUDE.md`, `AI_POLICY.md` and this plan, then the files named in
  the next open step. Work on the branch, which the human has checked out; if it is `develop`,
  ask the human to create a feature branch first (`docs/developer/git_workflow.md`).
- **Steps = commits**: every step is exactly one commit of the human. It ends with all checks
  green and contains the update of the progress list above. Config and database docs are updated
  in the step, which changes them.
- **OpenAPI files** in `docs/user/rest_api/` are only regenerated once, in step 9. The steps
  before don't touch them.
- **One step at a time**: stop after each step with the summary, don't start the next one
  without the go of the human.
- **Breaking changes are fine**: old tokens, the old key file, the old config keys and the
  removed endpoints don't have to be supported. All components are updated together.

## 1. How it works today

- **Signing** (`src/binaries/miko/src/core/token_handling.rs`): HS256 with the whole content of
  the file `auth.token_key_path` (`/etc/ainari/token_key`) as secret. Claims: `user_id`,
  `project_id`, `is_admin` (string), `project_role`, `exp`, `iat`, `iss = "miko"`. Lifetime
  `auth.token_expire_time` (3600 s in the examples).
- **Token endpoints** (`src/binaries/miko/src/api/http_endpoints/auth/`, routes in
  `src/binaries/miko/src/api/routes/v1alpha.rs`):
    - `POST /v1alpha/token`: OAuth2-like form body (`grant_type=client_credentials`,
      `client_id`, `client_secret`, `token_format=jwt`, optional `project_id`).
    - `PUT /v1alpha/token`: renewal with a valid token, optional `project_id` switches the
      project. The role is read again. Can be repeated without limit.
    - `PUT /v1alpha/token/project/admin`: token of a global admin for any project.
    - `GET /v1alpha/token`: validation, returns `UserTokenValidateResp { context, project_locked }`.
- **Validation in miko** (`src/binaries/miko/src/api/miko_auth_middleware.rs`): signature +
  `check_token_against_database`, which rejects the token immediately when the user was deleted,
  its admin-flag changed, it was removed from the project, the project was deleted or its role
  changed. The renewal skips the project and role check, so it picks up a changed role.
- **Validation in all other components** (`src/libs/rust/ainari_api/src/auth_middleware.rs`,
  `check_auth_header`): every request calls `GET /v1alpha/token` at miko
  (`ainari_clients::auth::check_token`). The answer also delivers `project_locked`, which
  `check_project_lock` uses to reject writes to a project locked by a backup/restore. Used by
  hanami, ryokan, sakura, torii, izakaya, omamori, omikuji, onsen, isekai (`http_server.rs` of
  each).
- **Endpoints** read the claims without verifying again (`UserContext::from_request` in
  `src/libs/rust/ainari_api_structs/src/user_context.rs`). Components forward the user token to
  each other for follow-up calls.
- **Jobs, which keep the token of a user beyond the request** (all only in memory, none of them
  is continued after a restart of the component):
    - hanami VM migration: renews the token at half its lifetime with `PUT /v1alpha/token`
      (`src/binaries/hanami/src/core/migration/session.rs`).
    - isekai backup and restore jobs: keep the token for the whole job without renewal
      (`src/binaries/isekai/src/core/services.rs`). A restore into another project than the one
      of the token (only global admins) gets a token over `PUT /v1alpha/token/project/admin`
      (`context_for_project` in `restore/restore_backup_v1_0.rs`).
    - sakura tasks: keep the context of the user in the task (`TaskVariant` in
      `src/binaries/sakura/src/core/processing/tasks.rs`) and use its token, e.g. for omamori and
      ryokan during snapshot save/restore. Tasks can wait in the queue before they start.
- **Clients**: the dashboard keeps the token in `localStorage`
  (`src/dashboard/app/src/auth_context.ts`), logs out 30 s before `exp` (`App.vue`,
  `startTokenExpiryWatcher`) and switches the project with
  `PUT /v1alpha/token` (`components/project_switch_modal.vue`). The Go SDK
  (`src/sdk/go/ainari_sdk/token.go`, `access_context.go`) and the Python SDK
  (`src/sdk/python/ainari_sdk/ainari_sdk/login.py`, `access_context.py`) keep only the access
  token. The CLI (`src/cli/ainarictl`) uses the Go SDK.
- **Deployment**: the operator generates the secret `token-key` as a random password
  (`deploy/operator/internal/secrets/resolve.go`, `names.go`) and mounts it into miko
  (`deploy/operator/internal/render/miko.go`, `templates/miko.toml`). Local stacks use
  `testing/local_stack/configs/token_key` and `example_configs/ainari/token_key`.

## 2. What is wrong with it

1. Every request to every component makes an HTTP call to miko: latency, load, and a stopped miko
   stops the whole API.
2. The shared secret can sign tokens. Every component would need it for local verification, so
   one compromised component could create tokens for any user.
3. A token can't be revoked before it expires. There is no logout and no "logout everywhere".
4. A token can be renewed forever with `PUT /v1alpha/token`, so a stolen token never ends.
5. Jobs depend on the token of the request. isekai jobs and queued sakura tasks fail, when the
   token expires during the job.

## 3. Target design

### 3.1 Signing and keys

- **Algorithms**: `auth.signing_algorithm`, default **ES384** (ECDSA P-384), also `EdDSA`
  (Ed25519) and `RS512` (RSA, at least 4096 bits, smaller keys are refused). Only asymmetric
  algorithms, never `HS*`. All are supported by `jsonwebtoken` 12 (already used by miko, feature
  `aws_lc_rs`).
- The algorithm is the enum `TokenAlgorithm` in `ainari_api_structs::auth_structs`, used by the
  config of miko, the JWKS and later the verifier (section 3.6). More algorithms are added there
  (section 3.11).
- miko reads a PKCS#8 PEM private key from `auth.signing_key_path` (replaces `token_key_path`).
  The key has to match the algorithm (e.g. P-384 for ES384). Miko exits at the start, if it
  can't be read or doesn't match.
- Every token header carries `kid` = RFC 7638 JWK thumbprint (base64url SHA-256) of the public
  key, so #1092 can publish several keys later.
- **Every key belongs to exactly one algorithm.** The verification takes the algorithm from the
  key found by `kid` and rejects a token, whose header has another `alg` (no algorithm
  confusion).
- Optional `auth.verification_keys` (list of `{ path, algorithm }`, public key PEMs): published in
  the JWKS and accepted, but not used for signing. Allows to switch the key or the algorithm
  without invalidating all tokens. Prepares rotation for #1092, nothing else of #1092 is done
  here.
- **JWKS endpoint** `GET /v1alpha/token/keys`, without token (added to the skip list of
  `miko_auth_middleware.rs`), returns `{ "keys": [ <JWK with kid, alg, use=sig> ] }`: `kty=EC`
  with `crv`, `x`, `y` for ES384, `kty=OKP` with `crv`, `x` for EdDSA, `kty=RSA` with `n`, `e`
  for RS512.

### 3.2 Claims

The existing claims stay (so `UserContext` and the dashboard parsing stay mostly unchanged), new:

- `sid`: UUID of the session, to which the token belongs (section 3.3).
- `tv`: token version of the user at creation time (section 3.4).
- `jti`: random UUID, for log correlation.

All claims are the struct `TokenClaims` in `ainari_api_structs::auth_structs`, which miko signs
and the verifier of section 3.6 decodes. `UserContext` stays unchanged: the endpoints don't need
the new claims, and a new field would have to be added to about 200 struct literals in the tests
of all components. Validation checks `alg`, `kid`, signature, `exp`, `iss == "miko"`, with a
leeway of 30 s.

### 3.3 Sessions, access and refresh tokens

Every access token belongs to exactly one session. Sessions are stored in miko, in the new table
`sessions`: `id`, `kind` (`user` | `job`), `user_id`, `project_id`, `refresh_hash`,
`previous_refresh_hash`, `created_at`, `expires_at`, `revoked_at`, `description` (for jobs:
component and job UUID). An access token never lives longer than its session (`exp` is capped at
`expires_at`).

| Kind    | Created by                                                     | Max. lifetime (from creation)               | Ended by                                                    |
| ------- | -------------------------------------------------------------- | ------------------------------------------- | ----------------------------------------------------------- |
| `user`  | login                                                          | `auth.max_session_lifetime`, default 6 h     | logout, logout everywhere, admin revocation, expiry         |
| `job`   | a component at the start of a job, with a valid user token     | `auth.max_job_session_lifetime`, default 6 h | the component at the end of the job, expiry, deletion of the user or project |

Both lifetimes are configurable in `miko.toml`, so e.g. 7 days are possible for long backups.

- **Access token**: the JWT above. `auth.access_token_expire_time`, default **300 s** (set in
  the last step, after all clients refresh).
- **Refresh token**: `<session id>.<32 random bytes base64url>`. Only the SHA-256 hash of the
  random part is stored (`refresh_hash`).
    - **Rotation**: every refresh returns a new refresh token and replaces the hash.
    - **Reuse detection**: the refresh token before the current one (`previous_refresh_hash`)
      revokes the whole session, because someone else has a copy. Also, of two refreshes with
      the same token at the same time only one succeeds (compare-and-swap on the hash), the
      other one counts as reuse. Other wrong secrets are only rejected: the session id is
      readable in every access token, so otherwise anyone, who sees an access token, could end
      its session with a made-up refresh token.
    - **Maximum lifetime**: after `expires_at` a refresh is rejected. The session can't be
      extended, the user has to log in again (user session) or the job ends (job session).
    - Rows are deleted by a cleanup at every login, when `expires_at` has passed.
- **API** (all in miko):
    - `POST /v1alpha/token` with `grant_type=client_credentials`: login, creates a user session,
      returns `{ access_token, token_type, expires, refresh_token, session_expires }`. `expires`
      and `session_expires` are seconds from now, like `expires` before.
    - `POST /v1alpha/token` with `grant_type=refresh_token&refresh_token=...[&project_id=...]`:
      for both kinds of sessions. Reads user, admin-flag, project and role again from the
      database, so a changed role is applied. `project_id` switches the project of the session:
      allowed for assigned projects (`get_project_role_for_token`), and for global admins also
      for any other project (`get_admin_role_for_token`). Returns a new pair.
    - `POST /v1alpha/token/job/internal`: internal API key + valid access token, body
      `{ project_id?, description }`. Creates a job session for the user of the token, with the
      same project rules as above. Returns the same response as the login. The token can belong
      to a user session or to a job session: hanami and isekai call internal endpoints of
      sakura with the token of their job session, and sakura creates its own job session from
      it for its task. Each job session is independent and has its own max lifetime.
    - `DELETE /v1alpha/token` with the refresh token in the body: ends its session. Used by the
      logout and by components at the end of a job. It needs no access token (skip list of the
      miko middleware), the refresh token is the proof, so a logout also works with an expired
      access token.
    - `DELETE /v1alpha/token/all`: logout everywhere, revokes all **user** sessions of the own
      user. `DELETE /v1alpha/user/{id}/tokens/admin` (suffix `/admin` like the other admin
      endpoints) the same for admins, also only for the user sessions (running jobs are aborted
      separately, if needed). #1167 only adds the dashboard button.
    - Until step 8, the `PUT` renewals created the new access token within the session of the
      old one, so they ended with the session as well.
    - A passphrase change doesn't end any session, existing tokens stay valid (as today).
    - Removed: `PUT /v1alpha/token` and `PUT /v1alpha/token/project/admin` (replaced by the
      refresh grant with `project_id` and by job sessions).

**Jobs are independent of the login**: a logout or logout everywhere only revokes user sessions.
Running isekai backups/restores, hanami migrations and sakura tasks continue with their job
sessions, until they are done or `max_job_session_lifetime` has passed.

### 3.4 Revocation

Two different things invalidate access tokens:

- **Ended sessions** (logout, logout everywhere, admin revocation, reuse detection, end of a
  job): the session gets `revoked_at`. Access tokens with its `sid` are rejected by all
  components within the sync interval (section 3.5), without waiting for their `exp`.
- **Outdated content** (role, admin-flag, project membership changed): new column
  `users.token_version` (integer, default 0), bumped when
    - the admin-flag of the user changes,
    - the user is added to, removed from or changes its role in a project,
    - a project of the user is deleted (all mapped users).

  Access tokens with an older `tv` are rejected. The session itself stays valid: the next
  refresh (of the client or of the job) reads the current role and continues. A bump affects the
  tokens of the user in all projects, which is fine, as the clients refresh anyway.
- **Deleted users and projects**: all their sessions (also job sessions) are revoked, and an
  entry is written to the new table `auth_tombstones` (`kind` = user | project, `id`,
  `deleted_at` as unix-timestamp in seconds).
    - A tombstone only rejects tokens with `iat <= deleted_at`. A user or project with the same
      ID can be created again: its new tokens work immediately, the old ones stay rejected.
    - Revoked sessions can't be refreshed, so a tombstone is only needed, until the access
      tokens, which were created before the deletion, are expired. Tombstones older than the
      access token lifetime + leeway are pruned at every login.

In miko itself `check_token_against_database` is replaced by: session not revoked, user exists,
no user tombstone newer than `iat`, `tv` matches, project exists, no project tombstone newer than
`iat`.

Adding a user to a project also bumps the version, so practically every user has a version > 0
(the default project is added at the creation of the user).

### 3.5 State feed for the other components

- Internal endpoint `GET /v1alpha/token/state/internal` (internal port, internal API key, no user
  token). Response `TokenStateResp`:

  ```json
  {
    "revision": "<sha256 of the state>",
    "sync_interval": 5,
    "token_versions": { "<user_id>": 3 },
    "revoked_sessions": ["<sid>"],
    "deleted_users": { "<user_id>": 1765600000 },
    "deleted_projects": { "<project_id>": 1765600000 },
    "locked_projects": ["..."]
  }
  ```

    - `token_versions` only contains users with a version > 0; unknown users count as 0, so a new
      user doesn't need a sync before the first request.
    - `deleted_users` and `deleted_projects` are the tombstones with their `deleted_at`, so the
      components can apply the same `iat` rule as miko.
    - `revoked_sessions` contains revoked sessions until their `expires_at` has passed (later
      their access tokens are expired anyway).
    - `revision` is the SHA-256 hash of the state (without the revision; sorted maps and
      lists). A request with `?revision=<hash>` gets `304`, if nothing changed. The full state
      is sent instead of deltas, because it is small.
    - A hash instead of a counter: it changes exactly with the content, is the same on all
      replicas of miko (which share the database), and needs no extra writes at the places,
      which change the state. miko reads the state for every request, which is cheap at one
      request per component instance and `sync_interval`.
- `sync_interval` (`auth.revocation_sync_interval`, default 5 s) is set centrally by miko, the
  components follow it. **Revoked tokens are rejected by all components after at most
  `sync_interval` + one request timeout**, while miko is reachable. This is the "defined time"
  of the acceptance criteria and is written into the docs.

### 3.6 Local verification in the components (`ainari_api`)

New module `src/libs/rust/ainari_api/src/token_verifier.rs`:

- `TokenVerifier` holds `RwLock<VerifierState { keys: HashMap<kid, (Algorithm, DecodingKey)>, state:
  TokenStateResp, last_sync: Instant }>` and is stored in `ApiValidationConfig` (as `Arc`,
  replaces `miko_address` and `skip_tls_verification` there).
- **miko address**: the `[miko] address` of the components has to reach the internal port of
  miko, because the state is an internal endpoint. The operator already renders the internal
  address; the example configs and the local stack use port 10417. isekai verifies with its
  `internal_address`.
- Background task, started in `http_server.rs` of each component with
  `ApiValidationConfig::start_token_verifier()` (an `actix_rt::spawn` task in the runtime of the
  server):
    - fetches the JWKS at startup and every 10 min,
    - fetches the state every `sync_interval`,
    - on an unknown `kid`: fetches the JWKS again, at most once per 30 s.
    - retries every second, as long as the keys or the state are missing.
- The keys are built from the JWKS with the `alg` of each JWK (`DecodingKey::from_jwk`), like in
  miko: the `alg` of the token header has to be the one of its key. JWKs with an unknown `alg` or
  `kty` are skipped with a warning, so a newer miko can publish keys of a new algorithm, before
  all components support it (`ainari_clients::auth::get_token_keys` parses every key alone).
- A token with a **newer** `tv` than the state is accepted: the state can be older than a token,
  which was refreshed directly after a change. Only older versions are rejected.
- `verify(token) -> Result<(UserContext, project_locked), VerifyError>`: signature, claims
  (decoded as `TokenClaims`), `sid` not revoked, `tv`, tombstones (with the `iat` rule of section
  3.4), lock.
- **miko unreachable**: the last keys and state are kept, tokens are accepted until `exp` (test 2
  of the issue). When the state is older than 3 × `sync_interval`, a warning is logged and
  writes of users are rejected (section 3.7). As
  access tokens live 5 min and can't be refreshed while miko is down, the exposure is bounded.
- **No keys yet** (component started while miko was down): requests with a token get `503`
  (new `ErrorResponse::ServiceUnavailable`), the task retries.
- `check_auth_header` in `auth_middleware.rs` calls the verifier instead of
  `ainari_clients::auth::check_token`; `check_token` and the miko-call are removed.
  `GET /v1alpha/token` stays for the CLI/SDKs (`ainarictl token validate`).
- Tests use the fake miko of `ainari_api::testing` (feature `testing`): it serves the JWKS and a
  changeable state with `sync_interval = 1` and signs tokens with a test key.

### 3.7 Project lock

The lock now reaches the components with a delay of up to `sync_interval`. A write, which was
accepted just before the lock arrived, could still change the project during the first seconds
of a backup. Therefore:

- the lock endpoint of miko returns `effective_after` (= 2 × `sync_interval` seconds),
- isekai waits this time after `lock_project` (`src/binaries/isekai/src/core/services.rs`),
  before it reads the state of the project. Each backup and restore takes about 10 s longer.
  The wait is in the job, not in the request: `Services::lock` returns the time, from which the
  lock applies (`Job.lock_effective_at`), and `process_job` waits until then with a visible job
  step. So the request, which starts a backup or restore, returns immediately.
- **Stale state**: a component, whose state is older than 3 × `sync_interval` (e.g. it can't
  reach miko, but users can still reach it), can't know about new locks. It rejects writes of
  users with `503` and still serves reads. Like `check_project_lock`, this doesn't apply to
  requests with the internal API-key and to services with `ignore_project_lock`.

Alternatives, which were rejected: a synchronous lock check at miko for every write (brings back
the dependency on miko and its latency), and isekai polling all components for their synced
`revision` (isekai would have to know every instance of every component, including replicas).

The sequence diagrams `docs/developer/sequence_diagrams/backup_create.md` and
`backup_restore.md` get this wait.

### 3.8 Job sessions in the components

- Replace `Session` from `src/binaries/hanami/src/core/migration/session.rs` by
  `ainari_clients::token_session::TokenSession`:
    - `TokenSession::start(miko_address, internal_api_key, context, project_id, description,
      insecure)` creates a job session over `POST /v1alpha/token/job/internal`. The context of the
      session is read from its new token (`UserContext::from_token`), as its project can differ.
      The errors are `AinariError` (`ainari_clients` can't use `ErrorResponse`).
    - `context()` returns a context with a valid access token: refreshes at half the lifetime of
      the access token, and `refresh()` is called once by the caller on a `401` (a role change
      makes the token outdated before it expires).
    - `end()` ends the session with `DELETE /v1alpha/token`. Called at the end of the job, also
      on errors. A job, which is lost by a crash or restart, leaves a session, which ends at its
      max lifetime.
    - The refresh token is kept only in memory (in a `Secret`), as jobs aren't continued after
      a restart anyway.
- **hanami**: the VM migration uses `TokenSession` instead of its own `Session`.
- **isekai**: `Services` keeps a `TokenSession` instead of `token: String`. `context_for_project`
  starts the session with the target project instead of calling
  `PUT /v1alpha/token/project/admin`. The unlock at the end uses the session as well.
  Implemented as `Credentials` (`Request(token)` for the endpoints, `Session(TokenSession)` for
  the jobs) with the async `Services::token()`. The session is started in the endpoint, which
  queues the job (so a queued job doesn't depend on the request), is part of the `Job`, and is
  ended by `process_job`, also after a failure.
- **sakura**: the session is started, when the task is created (not when it starts), so a task
  waiting in the queue doesn't depend on the token of the request. Tasks are created in the
  endpoints, which build a `TaskVariant` (`create_virtual_machine_v1_0.rs`,
  `snapshot_save_v1_0.rs`, `snapshot_restore_v1_0.rs`, `delete_virtual_machine_internal_v1_0.rs`,
  `backup_virtual_machine_internal_v1_0.rs` and the `migration/*_internal_v1_0.rs`), all go
  through `task::add_task`. The task keeps the
  `TokenSession` instead of the plain `UserContext` and ends it, when the task is finished.
  Implemented as `TaskSession` in the `Task` (started by the now async `add_task`), which is
  passed to the handlers, which call other components, so they take a fresh token for every
  call, also after long operations like the upload of a disk. Only the tasks, which call other
  components with the token (create, snapshot/backup-disk, restore, migration-import), get a
  session; start, stop, reboot, delete and the other migration-steps only act locally.
- Search for other places, which keep a user token beyond one request (fields and spawned tasks
  with `UserContext` or `token`), and switch them as well. Found: the delete-watcher of hanami
  (`core/delete_watcher.rs`), which polls sakura for up to an hour; it got a `TokenSession` too.
  The other background-threads use an empty token with the internal API-key.

### 3.9 Clients

- **Go SDK**: `AccessContext` gets `refreshToken` and `expiresAt`. Before each request, if the
  access token expires within 30 s, refresh it; on a `401`, refresh once and repeat the request.
  `RenewToken` uses the refresh grant, `RenewTokenForProjectAdmin` becomes `SwitchProject`.
  New: `Logout`, `LogoutEverywhere`. The CLI needs no own logic, it logs in per call.
  Implemented with the token state behind a pointer (`tokens *tokenState`) and `withToken`, which
  wraps all `Send*` functions and `UploadFile` (the file is opened again for the repeated
  request). The login sends its form with `Content-Type: application/x-www-form-urlencoded`.
- **CLI**: every command ends its session after the command (`PersistentPostRun` of the root
  command), so the CLI doesn't leave a session per call in miko. New: `ainarictl token
  revoke-all` for the logout everywhere.
- **Python SDK**: same as Go. `ainari_test` uses it, so the e2e tests exercise the refresh.
  `AccessContext.session` (`TokenSession` with the refresh-token) is shared by the copies of
  `dataclasses.replace`; `session=None` is a context without refresh, which the e2e tests use for
  deliberately invalid or outdated tokens. New: `switch_project`, `logout`, `logout_everywhere`.
  Unit tests in `src/sdk/python/ainari_sdk/tests/` (`python3 -m unittest discover tests`).
- The e2e tests (`suites/auth.py`, `projects.py`, `backups.py`) and the login- and token-parts of
  `docs/user/cli_sdk/cli_sdk_docu.md` are adapted in step 7a, because the behaviour of the SDKs
  changes there.
- Since step 4 the components learn deletions, locks and unlocks only with their next sync. The
  e2e tests wait for it (`AINARI_PROPAGATION_TIME`, default 10 s = `effective_after`): reads are
  polled until they are rejected (`waiting.wait_for_rejection`), writes to a locked project are
  checked after `effective_after`, and `check_unlocked` waits after an unlock.
- **Dashboard**: `AuthContext` stores `refresh_token` and `session_expires` as well. A timer
  refreshes the access token 30 s before `exp`; the logout happens only, if the refresh fails or
  the session has reached its max lifetime. The axios interceptor refreshes once on `401`. The
  project switch modal uses the refresh grant with `project_id`. The logout button calls
  `DELETE /v1alpha/token`. Inactivity timeout and the "logout everywhere" button stay in #1167.
  Both tokens stay in `localStorage` for now; moving the refresh token into an `HttpOnly` cookie
  behind a same-origin proxy is #1222.
  Implemented in `auth_context.ts` (`refreshSession`, `endSession`) and the interceptor of
  `api/client.ts`. The refreshes of all tabs are serialized with the Web Locks API, because two
  refreshes with the same refresh-token would end the session (reuse detection); a token, which
  was already replaced, is not refreshed again. A failed refresh dispatches the
  `ainari-session-ended` event, which makes `App.vue` show the login again.
- **Backups of other projects**: the dashboard created them with a token of
  `PUT /v1alpha/token/project/admin`. Instead, `POST /v1alpha/backup` of isekai gets an optional
  `project_id`, only for global admins (like `target_project_id` of the restore). isekai starts
  the job-session for this project and stores the backup and the job with its context.

### 3.10 Config and deployment

- miko config (`src/binaries/miko/src/config.rs`, struct `Auth`): `token_key_path` and
  `token_expire_time` are removed (`token_expire_time` is renamed to
  `access_token_expire_time`). New:

  | Key                         | Default    | Meaning                                         |
  | --------------------------- | ---------- | ----------------------------------------------- |
  | `signing_key_path`          | _required_ | private key (PKCS#8 PEM)                        |
  | `signing_algorithm`         | `ES384`    | `ES384`, `EdDSA` or `RS512`, matches the key    |
  | `verification_keys`         | `[]`       | `{ path, algorithm }`, only for verification    |
  | `access_token_expire_time`  | `300`      | lifetime of access tokens in seconds            |
  | `max_session_lifetime`      | `21600`    | max lifetime of a user session in seconds       |
  | `max_job_session_lifetime`  | `21600`    | max lifetime of a job session in seconds        |
  | `revocation_sync_interval`  | `5`        | how often components fetch the state, seconds   |

  The other components need no new config.
- Operator: the secret `token-key` is replaced by `token-signing-key`, generated as an ECDSA
  P-384 PKCS#8 PEM (`crypto/ecdsa`, `x509.MarshalPKCS8PrivateKey`) in
  `deploy/operator/internal/secrets/`. The operator always uses the default ES384; a CRD field
  for the algorithm is only added, when another algorithm is needed in Kubernetes. The CRD field
  for the expire time is replaced by fields for the access token lifetime and both session
  lifetimes. Mount path `/etc/ainari/token_signing_key.pem`. Until step 9 the CRD field
  `expireTime` is written as `access_token_expire_time`, the new CRD fields follow in step 9.
- `example_configs/ainari/` and `testing/local_stack/configs/`: a test key instead of
  `token_key` (created with `openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-384`),
  `docker-compose.yml`, `.vscode/Readme.md` and `docs/developer/development.md` updated.

### 3.11 More algorithms later (ML-DSA)

The algorithm is configurable, so miko can switch to a post-quantum algorithm like ML-DSA, as
soon as the libraries support it. State at the time of writing:

- JOSE format: RFC 9964, `kty=AKP` with the public key in `pub`, `alg` = `ML-DSA-44`, `-65` or
  `-87`.
- `jsonwebtoken` 12 has no ML-DSA (such a JWK is parsed as `AlgorithmParameters::Other`).
  `aws-lc-rs` (its crypto backend) has ML-DSA, but only behind its `unstable` feature.
- ES512 (ECDSA P-521) is also missing in `jsonwebtoken` 12 (no `Algorithm::ES512`, only the
  curve `P521` in the `jwk` module), although `aws-lc-rs` supports it. It is added the same way.
- The alternative, an own JWS implementation on top of `aws-lc-rs`, was rejected for now: it
  would move the security-critical parsing and validation into our code.
- Only the Rust code verifies signatures (miko and `ainari_api`). The SDKs, the CLI and the
  dashboard only read the claims, so a new algorithm doesn't affect them.

To add an algorithm later: a variant in `TokenAlgorithm`, the key loading and JWK conversion in
`token_handling.rs` (miko) and `token_verifier.rs` (`ainari_api`), optional fields in the `Jwk`
struct (e.g. `pub`), and the docs. The switch itself works without downtime: first all components
are updated, then the new key is used for signing and the old public key is kept in
`verification_keys`, until the old tokens have expired. Not part of this plan.

## 4. Steps

Each step leaves a working system with all checks green. Every step is reviewed and committed by
the human before the next one starts.

### Step 1: asymmetric signing (ES384 default) and JWKS (miko, operator, configs)

**Summary:** miko signs the tokens asymmetrically (ES384 by default, also EdDSA and RS512) with a
`kid` in every token. The public keys are published at `GET /v1alpha/token/keys`. The operator, the
example configs and the local stack get a new key.

Sections 3.1, 3.10 (only the key). Components still validate through miko.

- `token_handling.rs`: ES384, EdDSA and RS512 with `kid`, key from `signing_key_path`,
  `signing_algorithm`, `verification_keys`.
- `GET /v1alpha/token/keys` + skip-list entry + `TokenAlgorithm`, `Jwk` and `JwkSet` in
  `ainari_api_structs::auth_structs`.
- Config, operator secret (P-384), example and local stack keys,
  `docs/deployer/config/token_key.md` → `token_signing_key.md` (+ `zensical.toml`),
  `miko_config.md`.
- Done when: for each algorithm a token has its `alg` and a `kid`, which is in the JWKS; a token
  signed by a key not in the JWKS, or with another `alg` than its key, is rejected; a key, which
  doesn't match its algorithm or an RSA key below 4096 bits, is refused (miko unit tests);
  operator tests generate a valid P-384 PEM.

### Step 2a: token version and tombstones (miko)

**Summary:** Every user gets a token version, which is increased, when its projects or roles change,
so its older tokens are rejected. Deleted users and projects leave a tombstone, which rejects the
tokens created before the deletion.

Section 3.4 without sessions.

- Migrations: `users.token_version`, `auth_tombstones`; `miko_db.md`.
- `tv` and `jti` claims in `TokenClaims` (`ainari_api_structs::auth_structs`), which replaces
  the `Claims` of miko. `UserContext` is not changed (section 3.2), also not for `sid` in step
  2b.
- Bumps at all places of section 3.4 and tombstones on deletion of users and projects, each in
  one transaction with the change.
- miko middleware: `tv` and tombstone checks replace the role and admin-flag checks of
  `check_token_against_database`. The `PUT` renewals (`/v1alpha/token` and
  `/v1alpha/token/project/admin`) still accept an outdated `tv`, as they re-read the role.
- Done when: unit tests show for each trigger, that an older token is rejected by miko and a
  renewal or new login works.

### Step 2b: user sessions and refresh tokens (miko)

**Summary:** A login starts a session with a maximal lifetime and returns a refresh token, which is
rotated with every refresh and ends the session, when it is reused. Sessions can be ended by a
logout, a logout everywhere or an admin, and every access token is rejected together with its
session.

Section 3.3 for user sessions. The `PUT` endpoints stay until step 8.

- Migration `sessions`, `sid` claim, login creates a session, refresh grant (rotation, reuse
  detection, max lifetime, `project_id` with the admin rules), `DELETE /v1alpha/token`,
  `DELETE /v1alpha/token/all`, `DELETE /v1alpha/user/{id}/tokens`, deletion of users/projects
  revokes their sessions, cleanup, config.
- The default access lifetime stays at 3600 s for now. The kind `job` and its config follow in
  step 2c.
- Done when: unit tests for rotation, reuse detection, max lifetime, project switch (assigned
  project, admin in foreign project, refused for non-admins), and that a revoked session is
  rejected by miko.

### Step 2c: job sessions (miko)

**Summary:** Components can start their own job sessions with the token of a user, which are not
ended by a logout of the user. They have their own maximal lifetime and end with the job or with the
deletion of the user or project.

`POST /v1alpha/token/job/internal`, `max_job_session_lifetime`.

- Besides the middleware, `start_job_session` checks the token against the database itself, so
  an outdated token or one of an ended session can never start a job session.

- Done when: unit tests show, that logout and logout everywhere don't revoke job sessions,
  deletion of the user or project does; a job session can't be created with an outdated or
  revoked user token.

### Step 3: state endpoint (miko)

**Summary:** miko provides the revocation state (token versions, ended sessions, tombstones, locked
projects) as an internal endpoint with a revision hash. The other components use it in step 4 to
verify tokens without asking miko.

Section 3.5. `GET /v1alpha/token/state/internal`, `revision` counter, `304` handling,
`TokenStateResp` in `ainari_api_structs`. The miko middleware has to allow this internal endpoint
with the API key alone (as `authorize_internal_endpoints_by_api_key` does for the others).
`effective_after` in the lock response (section 3.7).

- `effective_after` is part of `ProjectLockResp`, so it is in the responses of all lock and
  unlock endpoints.
- Done when: the revision changes on each trigger of steps 2a–2c and on lock/unlock, and not
  otherwise.

### Step 4: local verification (ainari_api, all components)

**Summary:** All components verify the tokens locally with the public keys of miko and the synced
revocation state, instead of calling miko for every request. They keep working with the last state,
if miko is down, but reject writes, when the state is too old.

Section 3.6.

- `token_verifier.rs`, start of the task in every `http_server.rs`.
- `auth_middleware.rs` uses it; `ainari_clients::auth::check_token` is removed.
- Rewrite the tests, which use a fake miko on `/v1alpha/token` (`auth_middleware.rs`,
  `src/binaries/onsen/src/api/http_server.rs`): the fake serves the JWKS and the state, the test
  signs tokens with a test key.
- Done when: middleware tests show: valid token accepted; wrong key, expired, outdated `tv`,
  revoked `sid`, deleted user/project rejected; locked project rejects writes; after the fake
  miko is stopped, a valid token is still accepted for reads, and writes are rejected with
  `503` after 3 × `sync_interval`; a revocation is applied after one sync.

### Step 5: project lock delay (isekai)

**Summary:** isekai waits after locking a project, until all components know about the lock, before
it reads the project for a backup or restore.

Section 3.7. isekai waits `effective_after` after locking. Sequence diagrams updated. (The
stale-state rule is part of step 4.)

### Step 6a: `TokenSession` and hanami (ainari_clients, hanami)

**Summary:** A shared `TokenSession` starts a job session, refreshes its tokens and ends it at the
end of the job. The VM migration of hanami is the first user of it.

Section 3.8, first part. The `PUT` renewals still exist, so isekai and sakura keep working
unchanged until their steps.

- `ainari_clients::token_session::TokenSession`, the VM migration of hanami uses it, the old
  `Session` in `src/binaries/hanami/src/core/migration/session.rs` is removed.
- Done when: unit tests of `TokenSession` with a fake miko (refresh at half the lifetime, refresh
  on `401`, `end()`). Manual test with `access_token_expire_time = 60` in the local stack: a VM
  migration, which takes longer than 60 s, finishes.

### Step 6b: job sessions in isekai

**Summary:** Backups and restores of isekai run with their own job session, so they don't fail, when
the token of the user expires or the user logs out.

Section 3.8, isekai. `Services` keeps a `TokenSession`, `context_for_project` starts the session
with the target project instead of calling `PUT /v1alpha/token/project/admin`.

- Done when: manual test with `access_token_expire_time = 60`: a backup and a restore (also into
  another project as admin), which take longer than 60 s, finish, also when the user logs out
  everywhere during the job.

### Step 6c: job sessions in sakura

**Summary:** Every task of sakura starts its own job session when it is created, so tasks waiting in
the queue don't depend on the token of the request.

Section 3.8, sakura. Every task starts its own job session at creation and ends it, when it is
finished.

- Done when: manual test with `access_token_expire_time = 60`: a snapshot of a VM, which waits in
  the queue or takes longer than 60 s, finishes, also when the user logs out everywhere during
  the task.

### Step 7a: SDKs and CLI (Go, Python)

**Summary:** The Go and Python SDKs keep the refresh token and refresh the access token before it
expires or after a `401`. They get functions for the project switch, the logout and the logout
everywhere.

Section 3.9, Go SDK, CLI and Python SDK.

- Done when: SDK unit tests with a fake server: refresh before expiry, refresh on `401` with one
  retry, no endless loop when the refresh fails. `ainarictl token renew` uses the refresh grant.

### Step 7b: dashboard

**Summary:** The dashboard refreshes its access token instead of logging out, switches projects with
the refresh and ends its session at the logout.

Section 3.9, dashboard.

- Done when: manual test with `access_token_expire_time = 60`: the dashboard keeps working for
  several minutes, logout ends the session, project switch works, after `max_session_lifetime`
  (set to a few minutes) the login appears.

### Step 8: removal of the `PUT` renewals

**Summary:** The old renewal endpoints, which allowed to extend a token forever, are removed,
because nothing uses them anymore.

Remove `PUT /v1alpha/token`, `PUT /v1alpha/token/project/admin`, their structs and
`ainari_clients::auth::renew_token*`. Nothing should use them anymore after steps 6a–7b.

- With them, the `is_renewal`-exception of `check_token_against_database` and
  `sessions::session_of_context` are removed.
- `refresh_token` and `session_expires` of `UserTokenResp` are required now (Rust, `TokenSession`
  and the dashboard), because the login and the refresh always set them.
- `RenewToken` (Go), `renew_token` (Python) and `ainarictl token renew` stay, they use the
  refresh-grant since step 7a.

### Step 9: defaults, e2e tests, docs

**Summary:** The access tokens get their short default lifetime of 300 s and the operator gets the
new lifetime fields. End-to-end tests cover the refresh, the revocation and a stopped miko, and the
user and deployer docs are updated.

- Default `access_token_expire_time` 300 s in the code, operator, example configs. Operator CRD:
  `expireTime` is replaced by fields for the access token lifetime and both session lifetimes
  (`make generate` and `make manifests`).
- e2e (`testing/ainari_test/suites/auth.py`): refresh, project switch, logout, reused refresh
  token rejected, `DELETE /v1alpha/token/all` makes the old access token fail at hanami within
  `sync_interval + 2 s`. In `backups.py`: a backup started before a logout everywhere finishes.
- Script in `testing/local_stack/` (like `restart_torii_test.py`): stop miko, a request to hanami
  with an existing token still works, start miko again.
- Docs: `docs/home/security_concpets.md` (tokens, sessions, revocation time, miko not a single
  point of failure anymore), `docs/home/architecture_overview.md`,
  `docs/user/cli_sdk/cli_sdk_docu.md`, `miko_config.md`,
  `docs/deployer/installation/kubernetes_installation.md` and `resource_overview.md` (secret
  name), `deploy/operator/README.md`. `CHANGELOG.md` entry with the breaking changes (token
  format, config keys, secret name, removed endpoints).
- OpenAPI files: regenerate or list as "to regenerate".
- Implemented: the logout-everywhere tests use own users, because a logout everywhere would also
  end the session of the main context of the e2e tests. The script is
  `testing/local_stack/miko_down_test.py`, described in `docs/developer/test_guide.md`. The
  OpenAPI files were regenerated from a local stack with the state of step 8 (step 9 changes no
  API).

## 5. Tests (summary)

| Requirement                                   | Covered by                                       |
| --------------------------------------------- | ------------------------------------------------ |
| signed asymmetrically and verified locally    | steps 1, 4 (unit), step 9 (miko stopped)         |
| refresh tokens work                           | steps 2b, 7a (unit), step 9 (e2e)                |
| revoked tokens rejected within defined time   | steps 2a–2c, 4 (unit), step 9 (e2e with timing)  |
| renewal only until the max session lifetime   | step 2b (unit), step 7b (manual)                 |
| logout doesn't break running jobs             | step 2c (unit), steps 6b, 6c (manual), step 9 (e2e) |
| tests and docs updated                        | step 9                                           |

## 6. Decisions

All open questions are decided:

- ES384 (ECDSA P-384) as default instead of Ed25519, decided by the maintainer; P-384 is also
  the curve of the NSA CNSA suite. EdDSA and RS512 (RSA with at least 4096 bits) are
  selectable. ES256 is not supported, decided by the maintainer.
- The algorithm is configurable and bound to each key, so a post-quantum algorithm (ML-DSA) can
  be added, when the libraries support it (section 3.11).
- Sessions with a fixed max lifetime (default 6 h, configurable for users and jobs separately)
  instead of endless renewals.
- Jobs get their own sessions, so a logout doesn't break them.
- Token version per user for outdated content, revoked session IDs for ended sessions. A version
  bump also affects the other projects of the user, which is fine with refresh tokens.
- Full state instead of deltas in the feed; fine for the expected number of users.
- With miko down, components keep accepting tokens for reads until `exp` (availability over
  revocation), as required by test 2 of the issue.
- Job refresh tokens only in memory, as jobs aren't continued after a restart.
- A passphrase change doesn't revoke any session, existing tokens stay valid.
- The admin revocation of a user (`DELETE /v1alpha/user/{id}/tokens`) only ends the user
  sessions, not the job sessions.
- The dashboard keeps the tokens in `localStorage`. The `HttpOnly` cookie with a same-origin
  proxy follows in #1222.
- Project lock: isekai waits `effective_after` after locking, components with a stale state
  reject writes of users (section 3.7).

## 7. Hints for the implementation

Facts about the code, which were checked while writing this plan, so they don't have to be
searched again. Verify them anyway, if the code has changed in the meantime.

### Rust crates

- `jsonwebtoken` 12 is only a dependency of miko, with `features = ["aws_lc_rs"]`. Exactly one
  crypto backend must be enabled (see the comment in `src/binaries/miko/Cargo.toml`), so
  `ainari_api` has to use the same version and feature.
- Check the API in the sources of the crate (`~/.cargo/registry/src/*/jsonwebtoken-12*`):
  `EncodingKey::from_ec_pem` / `from_ed_pem` / `from_rsa_pem`, the same for `DecodingKey`,
  `DecodingKey::from_jwk`, `Algorithm::{ES384, EdDSA, RS512}`, `Header { kid, .. }`, the `jwk`
  module (`Jwk`, `JwkSet`).
- The `kid` thumbprint (RFC 7638) is `jwk::Jwk::thumbprint(ThumbprintHash::SHA256)` (EC:
  `{"crv","kty","x","y"}`, OKP: `{"crv","kty","x"}`, RSA: `{"e","kty","n"}`).
  `Jwk::from_encoding_key` and `from_decoding_key` give the public JWK of a key.
  `EncodingKey::from_ec_pem` / `from_ed_pem` and `Jwk::from_encoding_key` fail, if a key
  doesn't match the algorithm. The size of an RSA key is not checked by `jsonwebtoken`; miko
  checks it with the decoded modulus `n` of the JWK.
- The test keys of miko are PEM files in `src/binaries/miko/src/core/test_keys/`, loaded with
  `include_str!`. New private keys have to be added to `.secrets.baseline` (CI job
  `detect-sectets`), like the example and local stack keys.
- `sha2` is already a dependency of `ainari_common`, `base64` of `ainari_api` and
  `ainari_clients`, `rand` of miko.
- Secrets are wrapped in `ainari_common::secret::Secret` (also for refresh tokens in memory).

### miko

- Database: one file per table in `src/binaries/miko/src/database/` with a diesel `table!`,
  the global `db_handle::DB_CONN` mutex, and migrations in
  `migrations/{sqlite,mysql}/<date>-<nr>_<name>/{up,down}.sql`. A small template for a new
  column is `2026-10-25-000001_add_lock_to_projects`.
- Places for the `tv` bump (section 3.4), all in `src/binaries/miko/src/database/`:
  `user_project_mapping_table.rs` (`add_new_mapping`, `set_mapping_role`, `delete_mapping`,
  `delete_mappings_of_project`), `project_table.rs` (`delete_project`), `user_table.rs`
  (`delete_user`). The admin-flag can't be changed by any endpoint today (only set by
  `add_new_user` / `init_admin`), so there is nothing to bump for it yet.
- Endpoints: one file per endpoint in `src/api/http_endpoints/<area>/`, with the
  `#[api_operation]` macro of `apistos`, registered in `src/api/routes/v1alpha.rs`. Request and
  response structs are in `src/libs/rust/ainari_api_structs/src/auth_structs.rs`.
- miko has its own middleware (`src/api/miko_auth_middleware.rs`) with its own skip list. The
  JWKS endpoint and the state endpoint (API key only) have to be added there explicitly.
- Lock endpoints: `project/lock_project_internal_v1_0.rs` (used by isekai) and
  `lock_project_admin_v1_0.rs`, database in `project_table.rs` (`lock_project`,
  `unlock_project`).
- Tests with the database use `#[serial]` and clean up afterwards, see the tests in
  `src/api/http_endpoints/auth/mod.rs`.

### Other components

- `ApiValidationConfig::new` is called in the `src/api/http_server.rs` of hanami, ryokan,
  sakura, torii, izakaya, omamori, omikuji, onsen, isekai and miko. The tests in
  `auth_middleware.rs` build it as struct literal, so a new field has to be added there too.
- Background threads, which call other components, need their own actix runtime, because the
  `awc` client is bound to it. Pattern: `spawn_grant_refresher` in
  `src/binaries/hanami/src/core/mls.rs` (`thread::spawn` + `actix_rt::System::new()` +
  `block_on`).
- isekai locks the project in `Services::lock` (`src/binaries/isekai/src/core/services.rs`);
  the wait of section 3.7 is in `process_job` (`core/processing/jobs.rs`).

### Clients

- Go SDK: requests in `src/sdk/go/ainari_sdk/http_request.go` (`sendGenericRequest`,
  `sendAuthRequest`), token in the unexported field `AccessContext.token`. `AccessContext` is
  passed by value (e.g. `RenewToken(context AccessContext)`), so a refreshed token would be
  lost. Keep the token state behind a pointer inside `AccessContext` (e.g.
  `tokens *tokenState` with a mutex), so the signatures of the SDK functions can stay.
- Python SDK: requests in `src/sdk/python/ainari_sdk/ainari_sdk/ainari_request.py`
  (`send_*_request`), `AccessContext` is a dataclass in `access_context.py`.
- Dashboard: the axios instance for miko is created in `src/dashboard/app/src/auth_context.ts`
  (`createAuthContext`), errors in `handleAxiosError.ts`, the token watcher in `App.vue`.
- Operator: the token settings are `MikoTokenSpec` in
  `deploy/operator/api/v1alpha1/ainari_types.go`. After changing it, run `make generate` and
  `make manifests` in `deploy/operator` (`make test` does both).

### Testing

- Local stack and e2e tests: `docs/developer/test_guide.md` and
  `docs/developer/local_testing/`. The e2e suites are in `testing/ainari_test/suites/`, run by
  `testing/ainari_test/vm_lifecycle_test.py`.
- The manual tests of steps 6a–7b need a short `access_token_expire_time` (e.g. 60) in
  `testing/local_stack/configs/miko.toml`. Reset it afterwards.
