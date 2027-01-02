-- one-time recovery-codes of the multi-factor authentication. Only the sha256-hashes of the codes
-- are stored. The timestamps are unix-timestamps in seconds.
CREATE TABLE mfa_recovery_codes (
    id VARCHAR(40) NOT NULL PRIMARY KEY,
    user_id VARCHAR(256) NOT NULL,
    code_hash VARCHAR(64) NOT NULL,
    used_at BIGINT DEFAULT NULL,
    created_at BIGINT NOT NULL
);
CREATE INDEX mfa_recovery_codes_user_id ON mfa_recovery_codes (user_id);
