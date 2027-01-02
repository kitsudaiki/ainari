-- one-time-password methods of the multi-factor authentication of the users. The timestamps are
-- unix-timestamps in seconds. `last_used` is the last accepted time-step of TOTP.
-- binary collation, so comparisons are case-sensitive like in sqlite
CREATE TABLE mfa_methods (
    id VARCHAR(40) NOT NULL PRIMARY KEY,
    user_id VARCHAR(256) NOT NULL,
    kind VARCHAR(16) NOT NULL,
    secret VARCHAR(256) NOT NULL,
    last_used BIGINT NOT NULL DEFAULT 0,
    failed_attempts INT NOT NULL DEFAULT 0,
    locked_until BIGINT NULL DEFAULT NULL,
    confirmed_at BIGINT NULL DEFAULT NULL,
    created_at BIGINT NOT NULL,
    UNIQUE INDEX mfa_methods_user_id_kind (user_id, kind)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin;
