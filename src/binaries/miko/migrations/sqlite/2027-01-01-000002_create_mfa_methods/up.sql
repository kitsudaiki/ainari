-- one-time-password methods of the multi-factor authentication of the users. The timestamps are
-- unix-timestamps in seconds. `last_used` is the last accepted time-step of TOTP.
CREATE TABLE mfa_methods (
    id VARCHAR(40) NOT NULL PRIMARY KEY,
    user_id VARCHAR(256) NOT NULL,
    kind VARCHAR(16) NOT NULL,
    secret VARCHAR(256) NOT NULL,
    last_used BIGINT NOT NULL DEFAULT 0,
    failed_attempts INTEGER NOT NULL DEFAULT 0,
    locked_until BIGINT DEFAULT NULL,
    confirmed_at BIGINT DEFAULT NULL,
    created_at BIGINT NOT NULL
);
CREATE UNIQUE INDEX mfa_methods_user_id_kind ON mfa_methods (user_id, kind);
