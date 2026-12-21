-- block-storage, which is stored in the storage-backend of an onsen-host and attached by the
-- sakura-hosts as disk of a virtual_machine. The volume keeps its uuid for its whole life, while
-- backend_id is the name of its object in the backend, which changes with a restore.
-- binary collation, so comparisons and unique-checks are case-sensitive like in sqlite
CREATE TABLE volumes (
    uuid VARCHAR(40) PRIMARY KEY,
    backend_id VARCHAR(40) NOT NULL,
    name VARCHAR(256) NOT NULL,
    host_uuid VARCHAR(40) NOT NULL,
    backend_type VARCHAR(16) NOT NULL,
    size BIGINT NOT NULL,
    secret_uuid VARCHAR(40) NOT NULL,
    is_initialized BOOLEAN NOT NULL DEFAULT FALSE,
    is_snapshot BOOLEAN NOT NULL DEFAULT FALSE,
    volume_status VARCHAR(16) NOT NULL,
    attached_vm_uuid VARCHAR(40),
    attached_host_uuid VARCHAR(40),
    migration_host_uuid VARCHAR(40),
    restore_host_uuid VARCHAR(40),
    restore_backend_id VARCHAR(40),
    restore_secret_uuid VARCHAR(40),
    restore_snapshot_uuid VARCHAR(40),
    owner_id VARCHAR(256) NOT NULL,
    project_id VARCHAR(256) NOT NULL,
    created_at VARCHAR(64) NOT NULL,
    created_by VARCHAR(256) NOT NULL,
    updated_at VARCHAR(64) NOT NULL,
    updated_by VARCHAR(256) NOT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;
