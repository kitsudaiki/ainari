-- one-time recovery-codes of the multi-factor authentication. Only the sha256-hashes of the codes
-- are stored. The timestamps are unix-timestamps in seconds.
-- binary collation, so comparisons are case-sensitive like in sqlite
CREATE TABLE mfa_recovery_codes (
    id VARCHAR(40) NOT NULL PRIMARY KEY,
    user_id VARCHAR(256) NOT NULL,
    code_hash VARCHAR(64) NOT NULL,
    used_at BIGINT NULL DEFAULT NULL,
    created_at BIGINT NOT NULL,
    INDEX mfa_recovery_codes_user_id (user_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;
