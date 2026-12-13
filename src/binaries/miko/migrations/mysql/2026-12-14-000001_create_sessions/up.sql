-- sessions of users and jobs, to which the access-tokens belong. The timestamps are unix-timestamps
-- in seconds, so they can be compared with the claims of the tokens. Only the sha256-hashes of the
-- refresh-tokens are stored.
-- binary collation, so comparisons are case-sensitive like in sqlite
CREATE TABLE sessions (
    id VARCHAR(40) NOT NULL PRIMARY KEY,
    kind VARCHAR(8) NOT NULL,
    user_id VARCHAR(256) NOT NULL,
    project_id VARCHAR(256) NOT NULL,
    refresh_hash VARCHAR(64) NOT NULL,
    previous_refresh_hash VARCHAR(64) NULL DEFAULT NULL,
    description TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    revoked_at BIGINT NULL DEFAULT NULL,
    INDEX sessions_user_id (user_id),
    INDEX sessions_project_id (project_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;
