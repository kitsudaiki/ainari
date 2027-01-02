# Omamori

Omamori stores its data either in a SQLite-database, whose file is configured with `sqlite.file_path`
(`/etc/ainari/omamori_db` in the example config), or in a MySQL-database, which is configured with the
`mysql`-group. Which one is used is selected by `database_type`. The tables are created and
updated by the migrations in `src/binaries/omamori/migrations/sqlite` and
`src/binaries/omamori/migrations/mysql`, which are applied automatically at the start. The types
below are the ones of the SQLite-database; the MySQL-database uses `INT` for `INTEGER` and
`LONGTEXT` for `TEXT`.

## secrets

Metadata of secrets. The secret itself is stored encrypted in `simple_crypto`.

`owned_by` is the kind of owner of the secret and `resource_uuid` the owning resource, if the secret
doesn't belong to a user:

| owned_by | meaning                                                                                  |
| -------- | ---------------------------------------------------------------------------------------- |
| `user`   | created by a user over the public api, can only be deleted there                         |
| `image`  | encrypts the file of an image or snapshot of ryokan                                      |
| `backup` | encrypts a disk within a backup; doesn't count to the quota and doesn't block the deletion of the project, because a backup can outlive its project |

Secrets, which are owned by a resource, can only be deleted over the internal api together with
their resource.

| field         | type         | is primary | constraints               |
| ------------- | ------------ | ---------- | ------------------------- |
| uuid          | VARCHAR(40)  | x          |                           |
| name          | VARCHAR(256) |            |                           |
| owned_by      | VARCHAR(64)  |            | `NOT NULL DEFAULT 'user'` |
| resource_uuid | VARCHAR(40)  |            |                           |
| owner_id      | VARCHAR(256) |            |                           |
| project_id    | VARCHAR(256) |            |                           |
| created_at    | VARCHAR(64)  |            |                           |
| created_by    | VARCHAR(256) |            |                           |
| updated_at    | VARCHAR(64)  |            |                           |
| updated_by    | VARCHAR(256) |            |                           |

## simple_crypto

Encrypted content of the secrets, encrypted with `simple_crypto.key_b64` of the config.

| field            | type        | is primary | constraints |
| ---------------- | ----------- | ---------- | ----------- |
| secret_uuid      | VARCHAR(40) | x          |             |
| encrypted_secret | TEXT        |            |             |

## public_keys

Public keys of the users: SSH-keys, which are injected into virtual machines, and WireGuard-keys,
which are the peers of VPN servers.

| key_type    | meaning                                                                                      |
| ----------- | -------------------------------------------------------------------------------------------- |
| `SSH`       | ssh-public-key in its one-line openssh-representation, fingerprint of `ssh-keygen -l`        |
| `WIREGUARD` | base64 of a key with 32 bytes, like `wg pubkey` prints it; the fingerprint is the key itself |

| field       | type         | is primary | constraints              |
| ----------- | ------------ | ---------- | ------------------------ |
| uuid        | VARCHAR(40)  | x          |                          |
| name        | VARCHAR(256) |            |                          |
| public_key  | TEXT         |            |                          |
| fingerprint | VARCHAR(256) |            |                          |
| owner_id    | VARCHAR(256) |            |                          |
| project_id  | VARCHAR(256) |            |                          |
| created_at  | VARCHAR(64)  |            |                          |
| created_by  | VARCHAR(256) |            |                          |
| updated_at  | VARCHAR(64)  |            |                          |
| updated_by  | VARCHAR(256) |            |                          |
| key_type    | VARCHAR(16)  |            | `NOT NULL DEFAULT 'SSH'` |
