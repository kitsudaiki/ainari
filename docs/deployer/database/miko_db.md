# Miko

Miko stores its data either in a SQLite-database, whose file is configured with `sqlite.file_path`
(`/etc/ainari/miko_db` in the example config), or in a MySQL-database, which is configured with the
`mysql`-group. Which one is used is selected by `database_type`. The tables are created and
updated by the migrations in `src/binaries/miko/migrations/sqlite` and
`src/binaries/miko/migrations/mysql`, which are applied automatically at the start. The types
below are the ones of the SQLite-database; the MySQL-database uses `INT` for `INTEGER` and
`LONGTEXT` for `TEXT`.

## users

Users with their passphrase-hash. The projects they belong to are stored in
[user_project_mapping](#user_project_mapping).

| field         | type         | is primary | constraints          |
| ------------- | ------------ | ---------- | -------------------- |
| id            | VARCHAR(256) | x          |                      |
| name          | VARCHAR(256) |            |                      |
| is_admin      | VARCHAR(8)   |            |                      |
| token_version | BIGINT       |            | NOT NULL, default 0  |
| pw_hash       | VARCHAR(64)  |            |                      |
| salt          | VARCHAR(64)  |            |                      |
| created_at    | VARCHAR(64)  |            |                      |
| created_by    | VARCHAR(256) |            |                      |
| updated_at    | VARCHAR(64)  |            |                      |
| updated_by    | VARCHAR(256) |            |                      |

`pw_hash` is `VARCHAR(256)` in the MySQL-database, because argon2-hashes in the PHC string format
are longer than 64 characters. SQLite doesn't enforce the length of a `VARCHAR`.

`token_version` is written into every token of the user (claim `tv`). It is increased, when the
user is added to or removed from a project, its role within a project is changed or one of its
projects is deleted. Tokens with an older version are rejected and have to be renewed, which reads
the current roles. In the SQLite-database the column is at the end of the table, because SQLite
can only append new columns.

!!! note

    `id` is only the primary key for the queries, the SQL-table itself has no primary key constraint.

## projects

Projects, which group the resources of users.

When a user is created, a project with the ID `default-<USER_ID>` is created together with it. The
prefix `default-` is reserved for these default-projects, so projects with such an ID can not be
created over the API.

`locked_by_job`, `lock_reason` and `locked_at` are the lock of the project during a backup or
restore. The project is locked, while `locked_by_job` is set, and it is unlocked, when all three are
NULL. `lock_reason` is a free text, which describes, why the project is locked, like the running
backup or restore, or the description, which an admin has given for a manual lock. While a project
is locked, its users can only read its resources, and only the job in
`locked_by_job` or an admin can remove the lock. A lock of an admin has the nil-UUID in
`locked_by_job`, which the jobs are not allowed to use, so only an admin can remove it. A locked project
can not be deleted. In the SQLite-database the columns are at the end of the table, because SQLite
can only append new columns.

| field         | type         | is primary | constraints |
| ------------- | ------------ | ---------- | ----------- |
| id            | VARCHAR(256) | x          |             |
| name          | VARCHAR(256) |            |             |
| locked_by_job | VARCHAR(40)  |            |             |
| lock_reason   | TEXT         |            |             |
| locked_at     | VARCHAR(64)  |            |             |
| created_at    | VARCHAR(64)  |            |             |
| created_by    | VARCHAR(256) |            |             |
| updated_at    | VARCHAR(64)  |            |             |
| updated_by    | VARCHAR(256) |            |             |

!!! note

    `id` is only the primary key for the queries, the SQL-table itself has no primary key constraint.

## user_project_mapping

Assignment of users to projects with the role of the user within the project. A user can be
assigned to multiple projects and a project can have multiple users. When a user is created, it is
assigned to its default-project with the role `admin`.

`role` is one of `admin`, `member` or `observer`. Any other value within the column is rejected,
when the row is read.

| field      | type         | is primary | constraints |
| ---------- | ------------ | ---------- | ----------- |
| project_id | VARCHAR(256) | x          |             |
| user_id    | VARCHAR(256) | x          |             |
| role       | VARCHAR(64)  |            |             |
| created_at | VARCHAR(64)  |            |             |
| created_by | VARCHAR(256) |            |             |
| updated_at | VARCHAR(64)  |            |             |
| updated_by | VARCHAR(256) |            |             |

Unique indexes:

- `user_project_mapping_project_user`: `(project_id, user_id)`

!!! note

    `project_id` and `user_id` are only the primary key for the queries, the SQL-table itself has no
    primary key constraint. Each of the two values alone can exist multiple times.

## sessions

Sessions of the logins of users and of the jobs of the components, which act for a user. Every
access-token belongs to one session (claim `sid`) and is rejected, when its session was ended. The
timestamps are unix-timestamps in seconds.

- `kind` is `user` for the session of a login, and `job` for the session of a job, like a backup.
  A logout or a logout everywhere only ends the sessions of the kind `user`.
- `project_id` is the project of the last access-token, which is used by a refresh without a
  requested project.
- `refresh_hash` is the sha256-hash of the secret of the current refresh-token, which has the form
  `<id>.<secret>`. Every refresh replaces it and moves the old one to `previous_refresh_hash`. A
  refresh-token, which matches `previous_refresh_hash`, was used twice, so the session is ended.
- `description` is empty for the sessions of logins, and describes the job for job-sessions.
- `expires_at` is the maximal lifetime of the session (`auth.max_session_lifetime` or
  `auth.max_job_session_lifetime`). Afterwards it can't be refreshed anymore and is deleted at the
  next login.
- `revoked_at` is set, when the session was ended before, by a logout, a logout everywhere, the end
  of its job, the reuse of a refresh-token or the deletion of its user or project. NULL while it
  is active.

| field                 | type         | is primary | constraints   |
| --------------------- | ------------ | ---------- | ------------- |
| id                    | VARCHAR(40)  | x          | NOT NULL      |
| kind                  | VARCHAR(8)   |            | NOT NULL      |
| user_id               | VARCHAR(256) |            | NOT NULL      |
| project_id            | VARCHAR(256) |            | NOT NULL      |
| refresh_hash          | VARCHAR(64)  |            | NOT NULL      |
| previous_refresh_hash | VARCHAR(64)  |            |               |
| description           | TEXT         |            | NOT NULL      |
| created_at            | BIGINT       |            | NOT NULL      |
| expires_at            | BIGINT       |            | NOT NULL      |
| revoked_at            | BIGINT       |            |               |

Indexes:

- `sessions_user_id`: `(user_id)`
- `sessions_project_id`: `(project_id)`

## auth_tombstones

Users and projects, which were deleted. Tokens of a deleted user or project, which were created
before the deletion (`iat` <= `deleted_at`), are rejected, also when a user or project with the same
ID is created again. `kind` is `user` or `project`, `id` the ID of the deleted user or project.
`deleted_at` is a unix-timestamp in seconds, so it can be compared with the `iat`-claim of the
tokens. A second deletion of the same ID replaces the older entry. Entries are deleted at a login,
when all tokens, which were created before the deletion, are expired.

| field      | type         | is primary | constraints |
| ---------- | ------------ | ---------- | ----------- |
| kind       | VARCHAR(16)  | x          | NOT NULL    |
| id         | VARCHAR(256) | x          | NOT NULL    |
| deleted_at | BIGINT       |            | NOT NULL    |

## mfa_methods

One-time-password methods of the multi-factor authentication of the users. The timestamps are
unix-timestamps in seconds. The rows of a user are deleted with the user, when the MFA is disabled
or when an admin resets it.

- `kind` is `totp` (RFC 6238), the only supported method for now.
- `secret` is the secret of the method in base32. It is stored in plain text.
- `last_used` is the last accepted time-step (unix-time / 30) of TOTP, so a code can't be used
  twice. For HOTP it would be the counter.
- `failed_attempts` counts the wrong codes. At `auth.mfa_max_failed_attempts` the method is locked
  until `locked_until` (`auth.mfa_lockout_time`) and the counter starts again. A valid code resets
  it.
- `confirmed_at` is NULL, while the enrollment is not confirmed with the first code. Only a
  confirmed method is required at the login. A user has at most one method.

| field           | type         | is primary | constraints         |
| --------------- | ------------ | ---------- | ------------------- |
| id              | VARCHAR(40)  | x          | NOT NULL            |
| user_id         | VARCHAR(256) |            | NOT NULL            |
| kind            | VARCHAR(16)  |            | NOT NULL            |
| secret          | VARCHAR(256) |            | NOT NULL            |
| last_used       | BIGINT       |            | NOT NULL, default 0 |
| failed_attempts | INTEGER      |            | NOT NULL, default 0 |
| locked_until    | BIGINT       |            |                     |
| confirmed_at    | BIGINT       |            |                     |
| created_at      | BIGINT       |            | NOT NULL            |

Indexes:

- `mfa_methods_user_id_kind`: `(user_id, kind)`, unique

## mfa_recovery_codes

One-time recovery-codes of the users, which can be used instead of a one-time-password. Every
confirmation of a method and every request of new codes replaces all codes of the user.

- `code_hash` is the sha256-hash of the normalized code (lowercase, without `-` and whitespace).
  The codes themselves are only shown once.
- `used_at` is the unix-timestamp in seconds of the usage of the code, NULL while it is unused.

| field      | type         | is primary | constraints |
| ---------- | ------------ | ---------- | ----------- |
| id         | VARCHAR(40)  | x          | NOT NULL    |
| user_id    | VARCHAR(256) |            | NOT NULL    |
| code_hash  | VARCHAR(64)  |            | NOT NULL    |
| used_at    | BIGINT       |            |             |
| created_at | BIGINT       |            | NOT NULL    |

Indexes:

- `mfa_recovery_codes_user_id`: `(user_id)`

## mfa_challenges

Pending second steps of logins with multi-factor authentication. They are stored in the database
and not in memory, because multiple replicas of miko can share it. The timestamps are
unix-timestamps in seconds.

- `id` is the sha256-hash of the `mfa_token`, which is only returned to the client.
- `project_id` is the requested project of the login, NULL for the default-project of the user.
- `purpose` is `login` for the second factor, or `enroll` for the enrollment at the login, which
  `auth.mfa_required` enforces for users without a method.
- `attempts` counts the wrong codes. At `auth.mfa_max_failed_attempts` the challenge is deleted.
- `expires_at` is the end of the challenge (`auth.mfa_challenge_lifetime`). Expired challenges are
  deleted at the next login, used ones directly.

| field      | type         | is primary | constraints         |
| ---------- | ------------ | ---------- | ------------------- |
| id         | VARCHAR(64)  | x          | NOT NULL            |
| user_id    | VARCHAR(256) |            | NOT NULL            |
| project_id | VARCHAR(256) |            |                     |
| purpose    | VARCHAR(16)  |            | NOT NULL            |
| attempts   | INTEGER      |            | NOT NULL, default 0 |
| created_at | BIGINT       |            | NOT NULL            |
| expires_at | BIGINT       |            | NOT NULL            |

Indexes:

- `mfa_challenges_user_id`: `(user_id)`

## quotas

Maximum number of resources per project. `id` is the ID of the project. `max_volume` counts all
volumes of the project including the snapshot-volumes, `max_volume_size` is the size of all
volumes together in GiB. `max_object` counts the files and directories of the object store,
`max_object_size` is the size of all its files together in GiB. In the SQLite-database the
columns of the volumes and objects are at the end of the table.

| field               | type         | is primary | constraints              |
| ------------------- | ------------ | ---------- | ------------------------ |
| id                  | VARCHAR(256) | x          |                          |
| max_virtual_machine | INTEGER      |            |                          |
| max_image           | INTEGER      |            |                          |
| max_secret          | INTEGER      |            |                          |
| max_network         | INTEGER      |            |                          |
| max_floating_ip     | INTEGER      |            |                          |
| max_volume          | INTEGER      |            | `NOT NULL DEFAULT 10`    |
| max_volume_size     | INTEGER      |            | `NOT NULL DEFAULT 100`   |
| max_object          | INTEGER      |            | `NOT NULL DEFAULT 10000` |
| max_object_size     | INTEGER      |            | `NOT NULL DEFAULT 10`    |
| created_at          | VARCHAR(64)  |            |                          |
| created_by          | VARCHAR(256) |            |                          |
| updated_at          | VARCHAR(64)  |            |                          |
| updated_by          | VARCHAR(256) |            |                          |

!!! note

    `id` is only the primary key for the queries, the SQL-table itself has no primary key constraint.
