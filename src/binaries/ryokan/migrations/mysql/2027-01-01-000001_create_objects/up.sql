-- object store of the projects: the directory tree and the metadata of the files are stored here,
-- the encrypted files flat under their file_uuid on the onsen-hosts.
-- binary collation, so comparisons and unique-checks are case-sensitive like in sqlite

-- one row per project with the secret of the project, which encrypts its private files
CREATE TABLE object_stores (
    uuid VARCHAR(40) PRIMARY KEY,
    project_id VARCHAR(256) NOT NULL UNIQUE,
    secret_uuid VARCHAR(40) NOT NULL,
    created_at VARCHAR(64) NOT NULL,
    created_by VARCHAR(256) NOT NULL,
    updated_at VARCHAR(64) NOT NULL,
    updated_by VARCHAR(256) NOT NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;

-- files and directories. parent_uuid is the nil-uuid for the entries in the root, so the unique
-- name within a directory also works for them. The file-columns are empty for directories.
CREATE TABLE objects (
    uuid VARCHAR(40) PRIMARY KEY,
    project_id VARCHAR(256) NOT NULL,
    parent_uuid VARCHAR(40) NOT NULL,
    name VARCHAR(255) NOT NULL,
    is_directory BOOLEAN NOT NULL,
    is_public BOOLEAN NOT NULL DEFAULT FALSE,
    file_uuid VARCHAR(40) NOT NULL,
    onsen_address VARCHAR(256) NOT NULL,
    file_size BIGINT NOT NULL,
    content_type VARCHAR(128) NOT NULL,
    key_type VARCHAR(16) NOT NULL,
    secret_uuid VARCHAR(40) NOT NULL,
    owner_id VARCHAR(256) NOT NULL,
    created_at VARCHAR(64) NOT NULL,
    created_by VARCHAR(256) NOT NULL,
    updated_at VARCHAR(64) NOT NULL,
    updated_by VARCHAR(256) NOT NULL,
    UNIQUE INDEX objects_name_in_directory (project_id, parent_uuid, name),
    INDEX objects_directory (project_id, parent_uuid)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;

-- files, which are uploaded or re-encrypted right now. They count to the quota of the project,
-- and their files on the onsen are deleted, if the upload broke off.
CREATE TABLE object_uploads (
    uuid VARCHAR(40) PRIMARY KEY,
    project_id VARCHAR(256) NOT NULL,
    file_size BIGINT NOT NULL,
    onsen_address VARCHAR(256) NOT NULL,
    created_at VARCHAR(64) NOT NULL,
    INDEX object_uploads_project (project_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;
