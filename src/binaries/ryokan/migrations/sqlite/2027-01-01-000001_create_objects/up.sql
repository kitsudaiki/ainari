-- object store of the projects: the directory tree and the metadata of the files are stored here,
-- the encrypted files flat under their file_uuid on the onsen-hosts.

-- one row per project with the secret of the project, which encrypts its private files
CREATE TABLE object_stores (
    uuid VARCHAR(40) PRIMARY KEY,
    project_id VARCHAR(256) NOT NULL UNIQUE,
    secret_uuid VARCHAR(40) NOT NULL,
    created_at VARCHAR(64) NOT NULL,
    created_by VARCHAR(256) NOT NULL,
    updated_at VARCHAR(64) NOT NULL,
    updated_by VARCHAR(256) NOT NULL
);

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
    updated_by VARCHAR(256) NOT NULL
);
CREATE UNIQUE INDEX objects_name_in_directory ON objects (project_id, parent_uuid, name);
CREATE INDEX objects_directory ON objects (project_id, parent_uuid);

-- files, which are uploaded or re-encrypted right now. They count to the quota of the project,
-- and their files on the onsen are deleted, if the upload broke off.
CREATE TABLE object_uploads (
    uuid VARCHAR(40) PRIMARY KEY,
    project_id VARCHAR(256) NOT NULL,
    file_size BIGINT NOT NULL,
    onsen_address VARCHAR(256) NOT NULL,
    created_at VARCHAR(64) NOT NULL
);
CREATE INDEX object_uploads_project ON object_uploads (project_id);
