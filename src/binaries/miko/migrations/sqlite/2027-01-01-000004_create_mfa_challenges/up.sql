-- pending second steps of the logins with multi-factor authentication. The id is the sha256-hash
-- of the mfa-token. The timestamps are unix-timestamps in seconds.
CREATE TABLE mfa_challenges (
    id VARCHAR(64) NOT NULL PRIMARY KEY,
    user_id VARCHAR(256) NOT NULL,
    project_id VARCHAR(256) DEFAULT NULL,
    purpose VARCHAR(16) NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL
);
CREATE INDEX mfa_challenges_user_id ON mfa_challenges (user_id);
