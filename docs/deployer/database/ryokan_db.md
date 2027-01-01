# Ryokan

Ryokan stores its data either in a SQLite-database, whose file is configured with `sqlite.file_path`
(`/etc/ainari/ryokan_db` in the example config), or in a MySQL-database, which is configured with the
`mysql`-group. Which one is used is selected by `database_type`. The tables are created and
updated by the migrations in `src/binaries/ryokan/migrations/sqlite` and
`src/binaries/ryokan/migrations/mysql`, which are applied automatically at the start. The types
below are the ones of the SQLite-database; the MySQL-database uses `INT` for `INTEGER` and
`LONGTEXT` for `TEXT`.

## hosts

Onsen-hosts, which registered themselves at ryokan and store the image-files.

`is_backup_target` marks a host, which an admin reserved for backups. Such a host never stores
normal images or snapshots: it is skipped by the host-selection for new images and adding an image
on it is rejected. A host can only be marked, while no image is stored on it, and only be unmarked,
while no backup is registered on it in `backups` and its directory `backups/` is empty. In the
SQLite-database the column is at the end of the table, because SQLite can only append new columns.

`backend_type` and `supports_volumes` describe the storage-backend of the onsen-host (`LOCAL` at
the moment) and if it provides volumes, which the sakura-hosts attach. The onsen-host reports both
on every registration, so they follow the config of the host. Existing hosts get `LOCAL` and
`FALSE` by the migration, until they register again. In the SQLite-database these columns are
appended at the end of the table as well. A host, which stores volumes, can neither be marked as
backup-target nor be deleted.

| field            | type         | is primary | constraints                    |
| ---------------- | ------------ | ---------- | ------------------------------ |
| uuid             | VARCHAR(40)  | x          |                                |
| name             | VARCHAR(256) |            |                                |
| address          | VARCHAR(256) |            |                                |
| is_backup_target | BOOLEAN      |            | `NOT NULL DEFAULT FALSE`       |
| backend_type     | VARCHAR(16)  |            | `NOT NULL DEFAULT 'LOCAL'`     |
| supports_volumes | BOOLEAN      |            | `NOT NULL DEFAULT FALSE`       |
| created_at       | VARCHAR(64)  |            |                                |
| created_by       | VARCHAR(256) |            |                                |
| updated_at       | VARCHAR(64)  |            |                                |
| updated_by       | VARCHAR(256) |            |                                |

## images

Images of virtual machines and the onsen-host, where the file is stored. Snapshots of virtual
machines are images with `is_snapshot` set.

`file_type` and `file_size` are measured on the unencrypted file, before it is encrypted. The type
is identified by the magic-bytes of the file and named like the formats of `qemu-img` (`qcow2`,
`qcow`, `qed`, `vhdx`, `vmdk`, `vdi`, `vpc`, `iso`), a file without known format is `raw`. A
snapshot is registered before its file exists, so it keeps the defaults `unknown` and `0`, until
sakura has copied the root-disk. In the SQLite-database both columns are at the end of the table,
because SQLite can only append new columns.

`image_status` is the state of the file of the image. Only a `READY` image can be used for a
virtual machine. Existing images got `READY` with the migration, because they are complete.

| image_status | meaning                                                                                   |
| ------------ | ----------------------------------------------------------------------------------------- |
| `UPLOADING`  | the encrypted file is stored in the onsen, by ryokan or by sakura for a snapshot          |
| `ENCRYPTING` | ryokan encrypts the uploaded file and stores it, or sakura copies and encrypts a snapshot |
| `READY`      | the image is complete and can be used                                                     |
| `IN_USE`     | reserved, not set at the moment                                                           |

An uploaded image is only registered, after its file was completely uploaded to ryokan. Like a
snapshot, which is created by sakura, it goes through `ENCRYPTING` → `UPLOADING` → `READY`. If the
encryption or the storing of an uploaded image fails, the image is deleted again together with its
secret.

| field         | type         | is primary | constraints                    |
| ------------- | ------------ | ---------- | ------------------------------ |
| uuid          | VARCHAR(40)  | x          |                                |
| name          | VARCHAR(256) |            |                                |
| onsen_address | VARCHAR(256) |            |                                |
| file_path     | TEXT         |            |                                |
| file_type     | VARCHAR(32)  |            | `NOT NULL DEFAULT 'unknown'`   |
| file_size     | BIGINT       |            | `NOT NULL DEFAULT 0`           |
| image_status  | VARCHAR(16)  |            | `NOT NULL DEFAULT 'READY'`     |
| secret_uuid   | VARCHAR(40)  |            |                                |
| is_snapshot   | BOOLEAN      |            | `NOT NULL DEFAULT FALSE`       |
| owner_id      | VARCHAR(256) |            |                                |
| project_id    | VARCHAR(256) |            |                                |
| created_at    | VARCHAR(64)  |            |                                |
| created_by    | VARCHAR(256) |            |                                |
| updated_at    | VARCHAR(64)  |            |                                |
| updated_by    | VARCHAR(256) |            |                                |

## backups

Backups, whose package is stored as one directory `backups/<uuid>` on a backup-target
(`host_uuid`). A package consists of multiple files (manifest, metadata, disks and images), but
ryokan only tracks the package as a whole and never its single files, so it stays consistent.
Name, kind and the other metadata of a backup are stored by isekai, which uses the same UUID.

`backup_status` is the state of the package. It defines, which operations are allowed on its files.
Every change of the state is a conditional update, so of two concurrent changes, like sealing and
deleting the same package, only one succeeds.

| backup_status | meaning                                                                                     |
| ------------- | ------------------------------------------------------------------------------------------- |
| `CREATING`    | the backup is created, files can only be written into the package in this state             |
| `READY`       | the package is complete and sealed, so it is read only. Its files can be read and copied.   |
| `DELETING`    | the package is deleted as a whole. A failed deletion stays in this state and is repeatable. |
| `ERROR`       | the package is incomplete, for example because it has no manifest, and can only be deleted |

`file_count`, `total_size` and `manifest_sha256` are read from the backup-target, when the package
is sealed, so a later change of the files can be detected. A package, which was copied onto a
backup-target from outside, is registered directly as `READY` with these values. The entry is only
removed in the state `DELETING`, after the package was deleted from the backup-target, so a backup
can't disappear from the database, while its files still exist.

| field           | type         | is primary | constraints          |
| --------------- | ------------ | ---------- | -------------------- |
| uuid            | VARCHAR(40)  | x          |                      |
| host_uuid       | VARCHAR(40)  |            | `NOT NULL`           |
| directory_path  | TEXT         |            | `NOT NULL`           |
| backup_status   | VARCHAR(16)  |            | `NOT NULL`           |
| file_count      | INTEGER      |            | `NOT NULL DEFAULT 0` |
| total_size      | BIGINT       |            | `NOT NULL DEFAULT 0` |
| manifest_sha256 | VARCHAR(64)  |            |                      |
| owner_id        | VARCHAR(256) |            |                      |
| project_id      | VARCHAR(256) |            |                      |
| created_at      | VARCHAR(64)  |            |                      |
| created_by      | VARCHAR(256) |            |                      |
| updated_at      | VARCHAR(64)  |            |                      |
| updated_by      | VARCHAR(256) |            |                      |

## volumes

Volumes, which are stored in the storage-backend of an onsen-host (`host_uuid`) and attached by the
sakura-hosts as disk of a virtual machine. `uuid` stays the same for the whole life of a volume,
while `backend_id` is the name of its object in the backend, which changes with a restore.

- `size` is in GiB and counts to `max_volume_size` of the quota of the project, every volume
  (also a snapshot-volume) counts to `max_volume`. Both are checked within the same transaction
  like the insert or the resize, so parallel requests can't exceed the quota.
- `secret_uuid` is the secret in omamori, which is the passphrase of the LUKS-encryption. Only the
  sakura-host, which attaches the volume, reads it, ryokan and onsen never see the plain data.
- `is_initialized` is set, after the first sakura-host formatted the volume.
- `attached_vm_uuid` and `attached_host_uuid` are the virtual machine and the sakura-host, which
  use the volume, `migration_host_uuid` is the target sakura-host during a live migration.
- `restore_*` are the location and the secret of the copy of a snapshot during a restore.
- Every change of `volume_status` is a conditional update, so for example two virtual machines can
  never attach the same volume.

| volume_status | meaning                                                                         |
| ------------- | ------------------------------------------------------------------------------- |
| `CREATING`    | the volume is created in the onsen                                              |
| `AVAILABLE`   | the volume can be attached, resized or deleted                                  |
| `ATTACHING`   | a sakura-host attaches the volume                                               |
| `IN_USE`      | the volume is the disk of a virtual machine                                     |
| `DETACHING`   | a sakura-host detaches the volume                                               |
| `RESIZING`    | the volume is grown in the onsen                                                |
| `RESTORING`   | a snapshot is restored into the volume                                          |
| `DELETING`    | the volume is deleted. A failed deletion stays in this state and is repeatable. |
| `ERROR`       | the volume is broken and can only be deleted                                    |

| field                 | type         | is primary | constraints              |
| --------------------- | ------------ | ---------- | ------------------------ |
| uuid                  | VARCHAR(40)  | x          |                          |
| backend_id            | VARCHAR(40)  |            | `NOT NULL`               |
| name                  | VARCHAR(256) |            | `NOT NULL`               |
| host_uuid             | VARCHAR(40)  |            | `NOT NULL`               |
| backend_type          | VARCHAR(16)  |            | `NOT NULL`               |
| size                  | BIGINT       |            | `NOT NULL`               |
| secret_uuid           | VARCHAR(40)  |            | `NOT NULL`               |
| is_initialized        | BOOLEAN      |            | `NOT NULL DEFAULT FALSE` |
| is_snapshot           | BOOLEAN      |            | `NOT NULL DEFAULT FALSE` |
| volume_status         | VARCHAR(16)  |            | `NOT NULL`               |
| attached_vm_uuid      | VARCHAR(40)  |            |                          |
| attached_host_uuid    | VARCHAR(40)  |            |                          |
| migration_host_uuid   | VARCHAR(40)  |            |                          |
| restore_host_uuid     | VARCHAR(40)  |            |                          |
| restore_backend_id    | VARCHAR(40)  |            |                          |
| restore_secret_uuid   | VARCHAR(40)  |            |                          |
| restore_snapshot_uuid | VARCHAR(40)  |            |                          |
| owner_id              | VARCHAR(256) |            | `NOT NULL`               |
| project_id            | VARCHAR(256) |            | `NOT NULL`               |
| created_at            | VARCHAR(64)  |            | `NOT NULL`               |
| created_by            | VARCHAR(256) |            | `NOT NULL`               |
| updated_at            | VARCHAR(64)  |            | `NOT NULL`               |
| updated_by            | VARCHAR(256) |            | `NOT NULL`               |

## object_stores

Object store of a project, created with its first private file. `secret_uuid` is the secret of the
project in omamori (owner `object_store`), which encrypts the private files. The row and the secret
are deleted, when no file uses the secret anymore and no upload of the project runs.

| field       | type         | is primary | constraints       |
| ----------- | ------------ | ---------- | ----------------- |
| uuid        | VARCHAR(40)  | x          |                   |
| project_id  | VARCHAR(256) |            | `NOT NULL UNIQUE` |
| secret_uuid | VARCHAR(40)  |            | `NOT NULL`        |
| created_at  | VARCHAR(64)  |            | `NOT NULL`        |
| created_by  | VARCHAR(256) |            | `NOT NULL`        |
| updated_at  | VARCHAR(64)  |            | `NOT NULL`        |
| updated_by  | VARCHAR(256) |            | `NOT NULL`        |

## objects

Files and directories of the object store. The files are stored encrypted on an onsen under
`objects/<xx>/<file_uuid>`.

- `parent_uuid` is the nil-UUID for the entries in the root.
- The names are unique within a directory (`UNIQUE (project_id, parent_uuid, name)`), the
  comparison is case-sensitive.
- `file_uuid` changes with every new content of a file, it is the nil-UUID for directories.
- `key_type` is `PROJECT` (encrypted with `secret_uuid`) or `PUBLIC` (encrypted with
  `object_store.public_file_key` of the config, `secret_uuid` is the nil-UUID).
- The file-columns are empty or `0` for directories.

| field         | type         | is primary | constraints              |
| ------------- | ------------ | ---------- | ------------------------ |
| uuid          | VARCHAR(40)  | x          |                          |
| project_id    | VARCHAR(256) |            | `NOT NULL`               |
| parent_uuid   | VARCHAR(40)  |            | `NOT NULL`               |
| name          | VARCHAR(255) |            | `NOT NULL`               |
| is_directory  | BOOLEAN      |            | `NOT NULL`               |
| is_public     | BOOLEAN      |            | `NOT NULL DEFAULT FALSE` |
| file_uuid     | VARCHAR(40)  |            | `NOT NULL`               |
| onsen_address | VARCHAR(256) |            | `NOT NULL`               |
| file_size     | BIGINT       |            | `NOT NULL`               |
| content_type  | VARCHAR(128) |            | `NOT NULL`               |
| key_type      | VARCHAR(16)  |            | `NOT NULL`               |
| secret_uuid   | VARCHAR(40)  |            | `NOT NULL`               |
| owner_id      | VARCHAR(256) |            | `NOT NULL`               |
| created_at    | VARCHAR(64)  |            | `NOT NULL`               |
| created_by    | VARCHAR(256) |            | `NOT NULL`               |
| updated_at    | VARCHAR(64)  |            | `NOT NULL`               |
| updated_by    | VARCHAR(256) |            | `NOT NULL`               |

## object_uploads

Files of the object store, which are uploaded right now. They count to the quota of the project
together with `objects`. `uuid` is the new `file_uuid`.

- An upload, which is older than 24 hours, broke off. It is removed together with its file on the
  onsen at the beginning of the next upload of the project, because the onsen only deletes files
  with the token of a user.

| field         | type         | is primary | constraints |
| ------------- | ------------ | ---------- | ----------- |
| uuid          | VARCHAR(40)  | x          |             |
| project_id    | VARCHAR(256) |            | `NOT NULL`  |
| file_size     | BIGINT       |            | `NOT NULL`  |
| onsen_address | VARCHAR(256) |            | `NOT NULL`  |
| created_at    | VARCHAR(64)  |            | `NOT NULL`  |
