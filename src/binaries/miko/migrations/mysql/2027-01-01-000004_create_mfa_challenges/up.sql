-- pending second steps of the logins with multi-factor authentication. The id is the sha256-hash
-- of the mfa-token. The timestamps are unix-timestamps in seconds.
-- binary collation, so comparisons are case-sensitive like in sqlite
CREATE TABLE mfa_challenges (
    id VARCHAR(64) NOT NULL PRIMARY KEY,
    user_id VARCHAR(256) NOT NULL,
    project_id VARCHAR(256) NULL DEFAULT NULL,
    purpose VARCHAR(16) NOT NULL,
    attempts INT NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    INDEX mfa_challenges_user_id (user_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;
