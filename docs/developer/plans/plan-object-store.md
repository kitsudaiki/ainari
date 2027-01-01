# Plan: object store in ryokan

This plan adds an object store to ainari: users upload files and whole directories into a directory
tree of their project, move and delete them, and can make single files or directories accessible
over a public address for people without an account. The content is stored encrypted in the onsen,
the tree and all metadata in ryokan, and everything is part of the project-backup of isekai.

This plan implements issue #1285 (`gh issue view 1285`).

The plan is written to be worked through without any other context: everything needed is
described here or referenced by its path in this repository.

## Background

### Original request of the human

- Upload any file, as long as it is not too big.
- Create directories for the files, upload whole directories.
- Move files between directories, delete files and directories.
- Generate public addresses for files and directories, which are explicitly enabled for public
  access, so users without account can access them over the address.
- Dashboard: in the storage section beside images a new window with interactive management of the
  files.
- Backend: only ryokan, onsen and isekai should be updated (the request said "izakaya", which was
  confirmed as a mix-up: izakaya is the MLS key-exchange, isekai does the backups).
- The data is stored in an onsen instance, the files are covered by the project-backup of isekai.

### Clarifications with the human

| Question                | Answer                                   | Rejected alternatives                                 |
| ----------------------- | ---------------------------------------- | ----------------------------------------------------- |
| Encryption of the files | one secret per project                   | one secret per file (too many secrets), no encryption |
| Limits                  | quota in miko + max file size            | only ryokan config, only a max file size              |
| Public address          | path-based, flag only                    | random revocable token per link, links with expiry    |
| Key for public files    | key in the ryokan config, re-encryption  | token-less omamori endpoint, public files unencrypted |
| Clients                 | Go SDK, ainarictl, Python SDK, e2e tests | -                                                     |

- The answer "quota in miko" adds **miko** to the changed components, beside ryokan, onsen and
  isekai. The shared libs (`ainari_api`, `ainari_api_structs`, `ainari_clients`) are changed as
  well.
- **Key for public files** (revised by the human after a first implementation of step 2 with a
  token-less omamori endpoint, which was reverted):
    - The key for public files is the option `object_store.public_file_key` of the config file of
      ryokan.
    - When a file becomes public, ryokan re-encrypts it with this key and stores the new encrypted
      file in the onsen. When the public access is revoked, the file is re-encrypted with the
      secret of the project in omamori again.
    - Every request of omamori for a secret always needs the token of a user. omamori is not
      changed by this plan.
- The public download has no user token at all: ryokan decrypts with the key of its config and
  reads the file over a token-less internal endpoint of the onsen (see section 2).
- The operator (`deploy/operator`) is not changed: its template
  `deploy/operator/internal/render/templates/ryokan.toml` has no `[object_store]`, so the default of
  `max_file_size` applies and the public access is disabled (no `public_file_key`). Operator
  fields can be added later.

## Progress

Update this list at the end of every step (the human commits it with the step). A new session
checks it, `git log --oneline` and `git status` first, to find out where to continue.

- [x] Step 1: quota of the object store in miko
- [x] Step 2: token-less exceptions in `ainari_api`
- [x] Step 3: object-endpoints of onsen
- [x] Step 4: ryokan: tree, upload, download and listing
- [x] Step 5: ryokan: move and delete
- [x] Step 6: ryokan: public access
- [x] Step 7: isekai: backup and restore of the objects
- [x] Step 8: dashboard
- [x] Step 9: Go SDK and ainarictl
- [x] Step 10: Python SDK
- [x] Step 11: e2e tests, docs, OpenAPI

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
- **Checks** of a step (see section 6): `cargo fmt`, `cargo clippy --all-targets --all-features`
  and `cargo test -p <crate> -- --test-threads=1` for every crate touched in the step.
- **Database**: new tables and columns get migrations for `sqlite` and `mysql`, the matching
  `docs/deployer/database/<component>_db.md` is updated in the same step.
- **Config**: new options are documented in `docs/deployer/config/<component>_config.md` and added
  to `example_configs/ainari/<component>.toml` and `testing/local_stack/configs/<component>.toml`.
- **Changelog** (`CHANGELOG.md`, `[Unreleased]`): in every subsection the entries are grouped
  under the top-level bullet `- Object store (#1285):` with indented sub-bullets (4 spaces),
  max line length 100.
- **OpenAPI files** in `docs/user/rest_api/` are only regenerated in step 11.
- **Breaking changes are fine** (quota-structs, backup-structs, exports). No conversion of existing
  data is needed.
- **Decisions** in section 2 were made with the human and are not changed without asking.

## 1. How it works today

### ryokan and onsen

- **ryokan** (`src/binaries/ryokan/`) manages the onsen-hosts (`database/host_table.rs`), images
  (`image_table.rs`), volumes and backup-packages. Public port 11416, internal port 10416; its
  public address is known to all components over `get_endpoints` of miko
  (`EndpontsResp.ryokan.public_address`).
- **Image-upload** (`api/http_endpoints/image/create_image_v1_0.rs`): multipart-form, the file is
  streamed into `<storage.tempfile_location>/<uuid>/upload.bin` (`write_field_into_file`),
  encrypted with `ainari_files::file_encryption::encrypt_file`, stored with
  `ainari_clients::storage::upload_file` on an onsen picked by `onsen_functions::select_onsen`
  (random host, which is no backup-target). On failure `remove_failed_image` removes everything.
- **Keys**: every image has its own secret in omamori (`generate_new_key` in
  `api/http_endpoints/mod.rs`, `owned_by = "image"`), read with the token of the user
  (`ainari_clients::secret::get_secret_payload`).
- **Encryption format** (`src/libs/rust/ainari_files/src/file_encryption.rs`): one AES-256-GCM
  stream, `nonce | ciphertext | tag`. The tag is only checked at the end, so a file can only be
  decrypted completely (into a file), not streamed with authenticated chunks.
- **onsen** (`src/binaries/onsen/`): only internal endpoints, `FileBackend` in
  `core/backend/mod.rs` (`write_file`, `read_file`, `delete_file`, `list_directory`, ...), paths
  relative to the storage-location. Every request needs the internal API-key **and** a user token.
- **Quota**: ryokan reads the quota of the project from miko (`ainari_clients::quota::get_quota`,
  see `check_image_quota` in `api/http_endpoints/image/mod.rs`). The last added quota fields were
  `max_volume`/`max_volume_size` (migration `2026-12-18-000001_add_volumes_to_quotas` of miko);
  `grep -rln max_volume_size` lists all places, which a new quota field touches.
- **Project deletion**: miko asks every component for
  `GET /v1alpha/project/{id}/resource_count/internal` and refuses, while something exists
  (ryokan: `get_project_resource_count_internal_v1_0.rs`, counts images and volumes).

### Authorization (`src/libs/rust/ainari_api/src/auth_middleware.rs`)

- `authorization_middleware` has a fixed list of `skip_token_check |= path == ...` exceptions;
  `path` is `routed_path(&req)`, the decoded path.
- Endpoints ending with `internal` need the internal API-key and are only reachable over the
  internal port (`restrict_internal_endpoints`).
- `UserContext` (`src/libs/rust/ainari_api_structs/src/user_context.rs`) falls back to an empty,
  **not read-only** context without a token. A token-less endpoint must therefore never take a
  `UserContext` or use its `project_id`.

### Backup (isekai)

- `src/binaries/isekai/src/core/backup/run_backup.rs`: exports of all components, the image files
  are copied into the package with `copy_backup_file` (`INTO_BACKUP`, ryokan:
  `api/http_endpoints/backup/copy_backup_file_internal_v1_0.rs`), metadata is encrypted
  (`write_metadata`), `file_info` adds every file to the manifest.
- Restore: `core/restore/restore_project.rs` (`restore_images`: `OUT_OF_BACKUP` copy, then
  `import_project_images`), secrets with `import_secrets` and an id-map, secrets are filtered by
  owner in `core/restore/plan.rs` (`SECRET_OWNER_IMAGE`, ...), prune in `core/restore/prune.rs`.
- Structs: `src/libs/rust/ainari_api_structs/src/{exports,imports,backup_structs}.rs`
  (`RyokanProjectExport`, `RyokanProjectImportReq`, `BackupCopyReq`, `include_images`).
- The project is locked during a backup/restore; the middleware rejects all writes of users.

### Further facts, which were checked while writing this plan

- **Code conventions**: one endpoint per file `api/http_endpoints/<group>/<name>_v1_0.rs` with
  `#[api_operation(tag, summary, description, error_code...)]` (apistos), `pub mod` in the
  `mod.rs` of the group, routes in `api/routes/v1alpha.rs` (fixed paths before `{uuid}` paths).
  Errors: `ainari_api::errors::ErrorResponse`, helpers of `ainari_api::error_mapping`
  (`map_db_write_error`, `map_db_uuid_get_delete_error`, `map_ainari_error_to_api_response`, ...),
  internal errors with `ainari_api::report_internal_error!` and `InternalError("Internal Error")`.
- **Migrations**: `migrations/{sqlite,mysql}/<YYYY-MM-DD>-<NNNNNN>_<name>/{up,down}.sql` with a
  comment at the top of `up.sql`. MySQL: `VARCHAR(40)` for UUIDs, `VARCHAR(256)` for
  `project_id`/users, timestamps as `VARCHAR(64)`, `ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
  COLLATE=utf8mb4_bin`, indexes inline; SQLite with `CREATE INDEX`. Last migrations: ryokan
  `2026-12-18-000001_create_volumes`, miko `2026-12-18-000001_add_volumes_to_quotas`. The MySQL
  unique index `(project_id, parent_uuid, name)` is `(256 + 40 + 255) * 4 = 2204` bytes, below the
  limit of 3072.
- **Project ids** are only validated by length (4 to 127, `ProjectCreateReq`), so they are
  percent-encoded in URLs and never used as part of an onsen path.
- **omamori** `count_secrets_of_project` (`src/binaries/omamori/src/database/secret_table.rs`)
  counts all secrets beside the ones of backups. The secret of the object store blocks the
  deletion of the project, so it must be deleted with the last object.
- **Audit log** (`src/libs/rust/ainari_api/src/omikuji_logging.rs`, `RequestInfo::from_request`):
  requests without token are logged with empty user and project, the URI (with the public path) is
  logged truncated. Nothing to change, only to document.
- **ryokan project import** (`api/http_endpoints/project/import_project_internal_v1_0.rs`): checks
  all conflicts before anything is changed, `force` overwrites the same UUID, `id_map` gives new
  UUIDs, quota is not checked on import. The object import follows the same rules.
- **isekai prune** (`core/restore/prune.rs`) deletes every resource of `plan.deleted_of(type)` with
  a single client call. Objects can be thousands, so they are pruned inside the ryokan import (one
  transaction) instead; the restore plan only gets the number of pruned objects, if it lists the
  resources per type (check `core/restore/plan.rs`, `PlannedResource`).
- **ryokan http-tests** (`api/http_tests.rs`): a `FakeMiko` verifies the tokens, a fake server
  serves miko (endpoints, quota), omamori (secrets) and onsen (volumes) and records the state
  (`FakeState`), so the tests check the cleanup after failures. Extend it for the objects.
- **onsen tests** (`api/http_server.rs`, `TestOnsen`) start a real onsen on free ports with a
  temporary storage-location and a `FakeMiko`.

### Dashboard

- Vue 3 + PrimeVue in `src/dashboard/app/src/`. Storage section in `components/sidebar.vue`
  (`StorageImage`, `StorageVolume`, `StorageBackup`), views registered in `App.vue`, components in
  `components/storage/<resource>/`. API wrappers in `api/ryokan.ts` (upload with progress and
  abort: `createImage`), types in `api/types.ts`, quota gauges in `components/overview.vue`.

## 2. Design

### Decisions (agreed with the human)

- **Components**: ryokan, onsen and isekai, plus miko (quota), and the shared libs `ainari_api`,
  `ainari_api_structs`, `ainari_clients`. omamori is not changed.
- **Encryption**: one secret per project (`owned_by = "object_store"`) in omamori. ryokan encrypts
  every file before it goes to the onsen and decrypts it on download. Every private file stores
  the `secret_uuid` it was encrypted with, so restored objects can keep the key of the backup.
- **Public files** are encrypted with the key `object_store.public_file_key` of the ryokan config
  instead of the project secret (see "Public access").
- **Quota**: in miko, new fields `max_object` (number of files and directories) and
  `max_object_size` (size of all files together in GiB). The maximum size of a single file is the
  config option `object_store.max_file_size` of ryokan.
- **Public address**: path-based, no random token:
  `<ryokan public_address>/v1alpha/public/<project_id>/<path>`. Only the `is_public` flag protects
  it. A public directory makes its whole content public, also files added later.
- **Key for public files**: option `object_store.public_file_key` in the config file of ryokan.
  A file is re-encrypted, when it becomes public or private. omamori always needs the token of a
  user for the secrets, so it has no token-less endpoint.
- **Clients**: dashboard, Go SDK, ainarictl, Python SDK, e2e tests.

### Further decisions of this plan

- The tree exists only in the ryokan database. The onsen stores the files flat under a
  `file_uuid` (`objects/<first 2 hex of file_uuid>/<file_uuid>`), which is separate from the UUID of
  the object. Every new content (upload, overwrite, re-encryption) gets a new `file_uuid`, so the
  database switches to the new file in one step and the old file is deleted afterwards. Every file
  can be on another onsen (`select_onsen` like images).
- Move and rename are database changes and only touch the onsen, when the file becomes public or
  private by the move (see "Public access").
- The API is path-based (query `path=/a/b/c`), the responses contain the UUIDs as well.
- A file upload creates missing parent directories. Uploading a whole directory is done by the
  clients file by file, so there is no size limit for directories beside the quota.
- An existing file is only replaced with `overwrite=true`, otherwise `409`.
- The root `/` can't be made public, so a project can't be published by accident.
- Public directories are listed as JSON, or as simple HTML page, if the request accepts
  `text/html` (browser).

### Non-goals

- Range-requests, resumable uploads, versioning of files, sharing between projects.
- Rotation of `public_file_key` (see section 5).
- Rate-limiting of the public endpoint (left to a reverse-proxy in front of ryokan).
- Moving between projects, copying of files or directories.

### Paths and names

- A path starts with `/`, segments are separated by `/`, no empty segments, no trailing `/`
  (beside the root `/` itself).
- Name of a segment: 1 to 255 bytes UTF-8, not `.` or `..`, no `/`, no `\0` and no control
  characters. Max depth 32. Comparisons are case-sensitive (`utf8mb4_bin` like the other tables).
- Implemented once in `src/binaries/ryokan/src/core/object_path.rs` (new `core` module of ryokan)
  with unit tests: `parse_path(&str) -> Result<Vec<String>, ErrorResponse>`, `join_path`.

### Database of ryokan

Template for the migrations: `2026-12-18-000001_create_volumes`. New migration
`<date>-000001_create_objects` with three tables:

- `object_stores` (one row per project, created with the first upload):
    - `uuid VARCHAR(40) PK`, `project_id VARCHAR(256) NOT NULL UNIQUE`,
      `secret_uuid VARCHAR(40) NOT NULL`, `created_at/by`, `updated_at/by`.
    - The secret is `owned_by = "object_store"` with `resource_uuid = uuid`.
    - Two concurrent first uploads: the unique `project_id` lets one insert fail; it deletes its new
      secret and uses the existing row.
- `objects`:
    - `uuid VARCHAR(40) PK`, `project_id VARCHAR(256)`, `parent_uuid VARCHAR(40) NOT NULL` (nil-UUID
      `00000000-...` for entries in the root, no `NULL`, so the unique index works in both
      databases), `name VARCHAR(255)`, `is_directory BOOL`, `is_public BOOL DEFAULT FALSE`.
    - Only for files (empty/0/nil-UUID for directories): `file_uuid VARCHAR(40)`,
      `onsen_address VARCHAR(256)`, `file_size BIGINT` (unencrypted size),
      `content_type VARCHAR(128)`, `key_type VARCHAR(16)` (`PROJECT` or `PUBLIC`),
      `secret_uuid VARCHAR(40)` (the project secret for `PROJECT`, nil-UUID for `PUBLIC`).
    - `owner_id`, `created_at/by`, `updated_at/by` like the other tables.
    - `UNIQUE (project_id, parent_uuid, name)`, index on `(project_id, parent_uuid)`.
- `object_uploads` (running uploads and re-encryptions, for the quota and the cleanup):
    - `uuid VARCHAR(40) PK` (the new `file_uuid`), `project_id`, `file_size BIGINT`,
      `onsen_address VARCHAR(256)`, `created_at`.
    - Counted by the quota check together with `objects`, so parallel uploads can't exceed it.
    - Rows older than 24 hours broke off (ryokan stopped during an upload or re-encryption). The
      onsen only deletes files with the token of a user, so they are not removed at startup, but
      at the beginning of the next upload of the project, with its token (`remove_stale_uploads`
      in `api/http_endpoints/object/mod.rs`). Step 5 does the same at the beginning of a delete.

New file `database/object_table.rs` (diesel `table!` for all three, functions with doc comments),
registered in `database/mod.rs`. All changes, which touch more than one row (move, recursive
delete, replace on overwrite, import), are done in one `conn.transaction`.

### REST-API of ryokan (public port)

All endpoints in `api/http_endpoints/object/`, tag `object`, routes in `api/routes/v1alpha.rs`.
Write-endpoints reject read-only contexts (`context.is_read_only()`), like the image-endpoints.

| Method + path                         | Description                                                                 |
| ------------------------------------- | --------------------------------------------------------------------------- |
| `GET /v1alpha/object?path=`           | Entry of a file, or a directory with its direct entries (sorted, dirs first) |
| `POST /v1alpha/object/directory`      | `{ path }`, creates the directory and missing parents, existing dir is no error |
| `POST /v1alpha/object/file`           | Multipart: `path`, optional `overwrite`, `file`; creates missing parents    |
| `GET /v1alpha/object/file?path=`      | Download of a file (decrypted), `Content-Disposition: attachment`           |
| `POST /v1alpha/object/move`           | `{ source_path, target_path }`, move and/or rename of a file or directory   |
| `DELETE /v1alpha/object?path=&recursive=` | Delete a file, or a directory (`recursive=true` if not empty)           |
| `PUT /v1alpha/object/public`          | `{ path, is_public }`, enables or disables the public access                |
| `GET /v1alpha/object/usage`           | Number of objects and used bytes of the project (for the quota gauges)      |
| `GET /v1alpha/public/{project_id}/{path:.*}` | Public download or listing, **without token** (see below)            |

- Response `ObjectResp`: `uuid`, `name`, `path`, `is_directory`, `is_public` (own flag),
  `public_url` (set, if the entry itself or a parent is public), `file_size`, `content_type`,
  `created_*`, `updated_*`; directories additionally `entries: Vec<ObjectBasicResp>`.
- Structs in a new `src/libs/rust/ainari_api_structs/src/object_structs.rs`, validated with
  `validator` like the other structs.
- **Upload**:
    1. Stream the file into the temp-directory and abort with `400`, as soon as it exceeds
       `object_store.max_file_size` (counted while streaming, `PayloadConfig` doesn't cover the
       multipart-stream).
    2. Quota check (count + bytes of `objects` and `object_uploads` against `max_object` and
       `max_object_size` of miko) and insert into `object_uploads`, in one transaction.
    3. Encrypt with the key of the target: the public key of the config, if the target directory
       is public (see "Public access"), otherwise the project key (get or create the
       `object_stores` row). Store it on the onsen under `objects/xx/<file_uuid>` (new
       onsen-endpoint, see below).
    4. In one transaction: create the missing parents, insert the file (or replace the old one with
       `overwrite`), delete the `object_uploads` row. Afterwards delete the old onsen-file.
    5. On any error: remove the onsen-file and the `object_uploads` row (pattern of
       `remove_failed_image`), always remove the temp-directory.
    - `content_type` from the header of the multipart-field, checked against `type/subtype`
      (max 127 chars), otherwise `application/octet-stream`.
- **Download**: read the encrypted file from the onsen into the temp-directory, decrypt it there
  with the key of its `key_type` (the tag is checked before anything is sent), stream it and
  delete the temp-files, when the stream ends or is dropped.
- **Move**: the target must not exist (`409`), its parent must exist and be a directory, a
  directory can't be moved into itself or its own subtree (walk the parents of the target). Only
  `parent_uuid` and `name` of one row change. If the moved entry becomes public or private by the
  move, its files are re-encrypted afterwards (see "Public access").
- **Delete**: collect the subtree (breadth-first over `parent_uuid`), delete the onsen-files grouped
  by `onsen_address` (batch-endpoint of onsen, not existing files are no error), then delete the
  rows in one transaction. A failure in between leaves the rows, so the delete can be repeated.
  When the last file with `key_type = PROJECT` of a project is gone, the `object_stores` row and
  its secret are deleted as well, so the project can be deleted in miko. This waits, while an
  upload of the project runs (it may already use the secret), and is also done after a failed
  upload, which may have created the secret. Before the rows are deleted, the subtree is collected
  again within the transaction; if it changed (upload into a deleted directory), the delete
  returns `409` and can be repeated. Secrets of restored
  objects (other `secret_uuid` than the current one) are deleted, when no object references them
  anymore.
- **Resource count**: `get_project_resource_count_internal` additionally counts `object`.

### Public access

- `ApiValidationConfig` of `ainari_api` gets a generic exception:
  `allow_without_token(predicate: fn(&Method, &str) -> bool)`. The middleware skips the token check
  (and with it the project lock) for matching requests; the internal API-key is still checked for
  internal endpoints. This replaces nothing of the existing fixed exceptions.
- ryokan allows `GET` on paths starting with `/v1alpha/public/` (`HEAD` was left out, the
  route only has `GET`).
- **Key**: `object_store.public_file_key` of the ryokan config, a base64-encoded 256-bit key
  (`openssl rand -base64 32`), read and validated at startup. Without it the public access is
  disabled: `PUT /object/public` with `is_public = true` returns `409`, the public endpoint `404`.
- **Rule**: a file is encrypted with the public key (`key_type = PUBLIC`) exactly when it is
  effectively public (its own flag or the flag of a parent), otherwise with the project secret.
- **Re-encryption** of one file, in a request of the user (with its token):
    1. Read the encrypted file from the onsen into the temp-directory and decrypt it with the old
       key (project secret from omamori with the token of the user, or the public key).
    2. Encrypt it with the new key (public key, or the project secret, created if missing), insert
       a new `object_uploads` row and store it on an onsen under a new `file_uuid`.
    3. In one transaction: switch `file_uuid`, `onsen_address`, `key_type` and `secret_uuid` of the
       object, delete the `object_uploads` row. Afterwards delete the old onsen-file.
    4. On error: delete the new onsen-file and the `object_uploads` row, the object is unchanged.
    - The temp-files are always removed. The quota counts the re-encrypted file twice for a short
      time, like an overwrite.
- **`PUT /object/public`** changes the flag and then re-encrypts all files, whose effective
  publicity changed (the file itself, or all files of the subtree of a directory):
    - Making public: the flag is set first, the public endpoint only serves files with
      `key_type = PUBLIC`, so files, which are not re-encrypted yet, stay unreachable.
    - Revoking: the flag is removed first, so the public access ends immediately, then the files
      are re-encrypted with the project secret.
    - A failure in between returns `500` and leaves some files with the old key. The request is
      idempotent: repeating it re-encrypts the remaining files, whose `key_type` doesn't match the
      rule.
    - Uploads into a public directory are encrypted with the public key directly. A move, which
      changes the effective publicity, re-encrypts the moved files the same way.
- `GET /v1alpha/public/{project_id}/{path:.*}` (no `UserContext`!):
    1. Resolve the path in the project; `404` if it doesn't exist **or** neither the entry nor a
       parent is public (no difference, so private names can't be probed).
    2. File: `404` unless `key_type = PUBLIC`. Read the file over the token-less onsen-endpoint,
       decrypt it with the public key of the config and stream it like the normal download.
    3. Directory: JSON listing of the direct entries, or a minimal HTML page with escaped names and
       links, if `Accept` contains `text/html`. The public endpoint never calls omamori.
    - Security headers on all public responses: `X-Content-Type-Options: nosniff`,
      `Content-Security-Policy: sandbox`; `text/html`, `image/svg+xml` and unknown types are sent as
      `attachment`, other types `inline`.
- `public_url` is built from the public address of ryokan out of `get_endpoints` of miko, with
  the project id and every path-segment percent-encoded.
- `send_audit_log` handles requests without token (empty user and project, checked in step 6),
  documented in the description of the public endpoint.

### onsen

New endpoint group `api/http_endpoints/object/`, the path in the onsen is computed by the onsen
from the `file_uuid` (`objects/<first 2 hex>/<file_uuid>`), so no caller can reach other files:

- `PUT /v1alpha/object/{file_uuid}/internal`: upload (like `upload_file_internal`), with token.
- `GET /v1alpha/object/{file_uuid}/internal`: download, **without token**, only internal API-key
  and internal port (`allow_without_token` for `GET` on `/v1alpha/object/<uuid>/internal`).
- `POST /v1alpha/object/delete/internal`: `{ file_uuids: [...] }` (1 to 1000), deletes many
  files, missing files are no error, with token.
- Client functions in `src/libs/rust/ainari_clients/src/object_storage.rs`:
  `upload_object_file`, `download_object_file` (without token), `delete_object_files`.
- Tests in `api/http_server.rs` (`TestOnsen`), including the request without token, a request
  without API-key and one over the public port.

### omamori

- Not changed: every request for a secret or its payload needs the token of a user. ryokan only
  reads the project secret within requests of users (upload, download, re-encryption).
- New constant `SECRET_OWNER_OBJECT_STORE` in
  `src/libs/rust/ainari_api_structs/src/secret_structs.rs` (used by ryokan and the restore plan of
  isekai).
- Users can't delete these secrets already (`delete_secret_v1_0.rs` only allows `owned_by ==
  "user"`). The project export of omamori contains them without changes.

### Backup and restore (isekai)

- `RyokanProjectExport` gets `objects: Vec<ObjectExport>` (`uuid`, `parent_uuid`, `name`,
  `is_directory`, `is_public`, `file_uuid`, `file_size`, `content_type`, `key_type`,
  `secret_uuid`) and
  `object_secret_uuid: Option<Uuid>` (key of `object_stores`), both `#[serde(default)]`.
- `BackupCopyReq` gets `resource: BackupResource { IMAGE, OBJECT }`, `image_uuid` becomes
  `resource_uuid`. `OBJECT` copies `objects/xx/<uuid>` into the package or out to a normal onsen.
- Package layout: `objects/<file_uuid>.enc`, the encrypted files unchanged (helper `object_path`
  in `core/bundle.rs` next to `image_path`). ryokan computes the path of a file on the onsen with
  `onsen_file_path` in `core/object_path.rs`, which is the same as `object_file_path` of onsen.
- `RyokanMetadata` of isekai gets `objects`, `object_secret_uuid` and `objects_included` (all
  `#[serde(default)]`). Without `include_objects` the object store is left out completely, because
  its entries can't be restored without their files, and a restore doesn't touch it.
- `ProjectBackupCreateReq` gets `include_objects` (default `true`), VM-backups never contain
  objects. `BackupJob`/`BackupJobOptions` get the flag as well.
- Backup: `collect_images` is joined by `collect_objects` (copy every file, `file_info` for the
  manifest). `check_references` also checks the secrets of the objects.
- Restore:
    - `plan.rs`: secrets with owner `object_store` are only restored, when objects are restored;
      the id-map gives their secrets new UUIDs, where needed. The objects themselves always get
      new UUIDs in ryokan (the API is path-based), so they are not part of the id-map. The plan
      compares the paths of the backup and the project: warnings with the number of skipped,
      replaced and pruned entries and the quota-rows `object` and `object_size` (bytes).
    - `restore_project.rs`: `restore_objects` copies the files out of the package to new UUIDs and
      imports the tree with `RyokanProjectImportReq.objects` and `object_secret_uuid`.
    - ryokan import: without `force` an existing entry with the same path is kept and the backup
      entry is skipped (message in the job); directories with the same path are merged. With
      `force` the existing entry is replaced (a replaced directory together with its content). The
      content of a skipped directory is skipped as well. With `prune` all objects of the project,
      which are not in the backup, are deleted. All in one transaction, the onsen-files of
      replaced/pruned objects and the copies of skipped files are deleted afterwards, like the
      secrets, which no file uses anymore. If the project has no `object_stores` row yet, the
      restored key becomes the project key. The tree of the backup is checked first (parents,
      names, duplicates, cycles, depth, locations of the files).
- Restored objects keep the `secret_uuid` of the backup, so they work also if the project already
  has another key.
- Public files are stored in the backup encrypted with `public_file_key`. They are restored
  unchanged and can only be read, if ryokan still has the same key (see the rotation in section 5).
  The restore doesn't re-encrypt them.

### miko

- Migration `<date>-000001_add_objects_to_quotas`: `max_object INT NOT NULL DEFAULT 10000`,
  `max_object_size INT NOT NULL DEFAULT 10` (GiB), after `max_volume_size`.
- Add both fields wherever `max_volume_size` is used (see section 1), incl. `QuotaExport`.

### Config of ryokan

- New section `[object_store]`:
    - `max_file_size` (bytes, default `1073741824` = 1 GiB).
    - `public_file_key` (optional, base64-encoded 256-bit key for the public files, see "Public
      access"). The example and local-stack configs get a generated test-key, the docs say to
      generate an own one and to keep it secret like the database-password.

## 3. Steps

### Step 1: quota of the object store in miko

- Migration, `quota_table.rs`, the quota endpoints, `project_table.rs`, import of miko.
- `quota_structs.rs`, `QuotaExport` in `exports.rs`, isekai `plan.rs` (tests with quotas).
- Clients with the quota-structs: Go SDK `quota.go`, Python SDK `quota.py`, ainarictl `quota.go`,
  dashboard `api/types.ts`, `quota_update_modal.vue`, `quota_overview.vue`.
- `docs/deployer/database/miko_db.md`, changelog.

### Step 2: token-less exceptions in `ainari_api`

- `allow_without_token` in `auth_middleware.rs` with unit tests (matching and not matching path,
  internal endpoint still needs the API-key and the internal port).
- `SECRET_OWNER_OBJECT_STORE` in `secret_structs.rs`.

### Step 3: object-endpoints of onsen

- The three endpoints, path computation from the UUID, `allow_without_token` for the download.
- `ainari_clients::object_storage`, tests in `http_server.rs`.

### Step 4: ryokan: tree, upload, download and listing

- `core/object_path.rs`, migration and `database/object_table.rs`, config `[object_store]`
  (incl. `public_file_key`, validated at startup, only stored in this step).
- `object_structs.rs`, endpoints `GET /object`, `POST /object/directory`, `POST /object/file`,
  `GET /object/file`, `GET /object/usage`, quota check, cleanup of stale `object_uploads`,
  resource count.
- Reuse the multipart-helpers of `create_image_v1_0.rs` (move `read_text_field` and
  `write_field_into_file` into a shared module and add the size limit), don't copy them.
- Tests: path parsing, table functions (`#[serial]`, unique project ids), multipart-form.
- `docs/deployer/database/ryokan_db.md`, `docs/deployer/config/ryokan_config.md`, configs.

### Step 5: ryokan: move and delete

- `POST /object/move`, `DELETE /object`, batch-delete on the onsens, removal of the project key
  and of unused restored secrets, `remove_stale_uploads` at the beginning of a delete. The
  re-encryption of moved files follows in step 6, until then a move only changes the database
  (there are no public files before step 6).
- Tests: move into own subtree, target exists, rename in place, recursive delete, delete of a
  non-empty directory without `recursive`.

### Step 6: ryokan: public access

- Re-encryption of files, `PUT /object/public`, encryption of uploads into public directories
  with the public key, re-encryption on moves, `public_url` in the responses,
  `GET /v1alpha/public/...` with JSON and HTML listing and the security headers.
- Tests: public file, file in a public directory, private file (`404`), not existing path
  (`404`), root can't be public, HTML escaping, token-less request reaches the endpoint
  (`http_tests.rs`), the onsen-file changes its `file_uuid` and `key_type` on publish and revoke
  (the fake onsen records the files), failure during a re-encryption leaves the object unchanged,
  repeated `PUT /object/public` after a failure, move into and out of a public directory, public
  access disabled without `public_file_key`.

### Step 7: isekai: backup and restore of the objects

- Struct changes (`exports.rs`, `imports.rs`, `backup_structs.rs`), ryokan export/import/copy,
  isekai backup, restore, prune, `include_objects`.
- Tests in isekai (`plan.rs`, `collect_metadata.rs`) and ryokan import (force, prune, merge of
  directories).

### Step 8: dashboard

- Sidebar entry `{ view: "StorageObject", label: "Files", icon: "pi-folder" }` after `Image`,
  view in `App.vue`.
- `components/storage/object/`:
    - `object_overview.vue`: breadcrumb of the current directory, table (name, size, type,
      modified, public badge), double-click opens a directory, toolbar with upload files, upload
      directory, new directory, refresh; drag and drop of files and directories onto the table.
    - `object_upload_modal.vue` / progress panel: one request per file, max 3 in parallel, total
      progress, abort; directory-uploads with `webkitdirectory` and `webkitGetAsEntry`, the
      relative path of every file is appended to the current directory.
    - `object_directory_create_modal.vue`, `object_move_modal.vue` (new name and target directory
      picker), `object_delete_modal.vue` (warns about the content of directories),
      `object_public_modal.vue` (toggle, address with copy button and the warning, that the whole
      content of a directory becomes public).
    - Download over the API as blob (files are limited by `max_file_size`).
- `api/ryokan.ts` and `api/types.ts` for all endpoints.
- `overview.vue`: gauges for the number of objects and the used size.
- `backup_create_modal.vue`: checkbox `include_objects`.
- `npm run build`.

### Step 9: Go SDK and ainarictl

- `src/sdk/go/ainari_sdk/object.go`: list, create directory, upload file, upload directory (walks a
  local directory), download, move, delete, set public, usage; tests with `httptest` like
  `token_test.go`.
- `src/cli/ainarictl/resources/object.go` (pattern of `image.go`), registered in `main.go`:
  `object list|mkdir|upload [-r]|download|move|delete [-r]|public <path> --enable/--disable`.
- `include_objects` in backup of SDK and CLI.

### Step 10: Python SDK

- `src/sdk/python/ainari_sdk/ainari_sdk/object.py` with the same functions, `include_objects` in
  `backup.py`. `flake8 src/sdk/python`.

### Step 11: e2e tests, docs, OpenAPI

- `testing/ainari_test/suites/objects.py`: upload of files and a directory, listing, move,
  delete, quota, public access with plain HTTP without token, private path `404`, backup and
  restore of a project with objects. The backup and restore is part of the suite `objects` and not
  of `backups.py`, because the suite of the backups depends on the virtual machines, while the
  project of the object store has none, so its restore is really run and not only as dry-run.
- Docs (short, bullet points): `docs/user/dashboard/dashboard.md`,
  `docs/user/cli_sdk/cli_sdk_docu.md`, `docs/home/architecture_overview.md` (ryokan/onsen),
  `docs/home/features.md`.
- Regenerate the OpenAPI files of ryokan, onsen, miko and isekai with
  `scripts/collect-api-specs.sh`, or list them as "to regenerate" in the summary.
- `make lint-docs`.

## 4. Key files

| Area                 | Files                                                                                  |
| -------------------- | -------------------------------------------------------------------------------------- |
| Auth middleware      | `src/libs/rust/ainari_api/src/auth_middleware.rs`, `ainari_api_structs/src/user_context.rs` |
| Shared structs       | `src/libs/rust/ainari_api_structs/src/{quota,secret,exports,imports,backup}_structs.rs`  |
| Clients              | `src/libs/rust/ainari_clients/src/{storage,secret,quota,backup,exports,imports}.rs`      |
| Encryption           | `src/libs/rust/ainari_files/src/file_encryption.rs`                                    |
| ryokan upload        | `src/binaries/ryokan/src/api/http_endpoints/image/{create_image_v1_0,mod}.rs`          |
| ryokan keys, hosts   | `src/binaries/ryokan/src/api/http_endpoints/mod.rs`, `src/onsen_functions.rs`          |
| ryokan backup/project | `src/binaries/ryokan/src/api/http_endpoints/{backup,project}/`                        |
| onsen                | `src/binaries/onsen/src/{api,core/backend}/`                                           |
| miko quota           | `src/binaries/miko/src/{database/quota_table.rs,api/http_endpoints/quota/}`            |
| isekai               | `src/binaries/isekai/src/core/{backup,restore}/`, `core/bundle.rs`                     |
| Dashboard            | `src/dashboard/app/src/{App.vue,components/sidebar.vue,components/storage/,api/}`      |

## 5. Open points for later

- Streaming decryption without temp-file (needs a chunked encryption format).
- Range-requests for large public media files.
- Batch-copy of many small files into a backup package.
- Operator fields for `object_store.max_file_size` and `object_store.public_file_key`.
- Rotation of `public_file_key`: re-encrypt all public files with a new key (today a changed key
  makes the existing public files unreadable).

## 6. Commands

```bash
cargo fmt
cargo clippy --all-targets --all-features
cargo test -p <crate> -- --test-threads=1       # miko, onsen, ryokan, isekai, ainari_api, ...
(cd src/sdk/go/ainari_sdk && go test ./...)
(cd src/cli/ainarictl && go test ./...)
flake8 src/sdk/python
(cd src/dashboard/app && npm run build)
make lint-docs
```
