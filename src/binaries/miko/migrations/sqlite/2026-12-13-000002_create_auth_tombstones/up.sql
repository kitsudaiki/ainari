-- deleted users and projects. Tokens, which were created before the deletion, are rejected, also
-- when a user or project with the same ID is created again. deleted_at is a unix-timestamp in
-- seconds, so it can be compared with the iat-claim of the tokens.
CREATE TABLE auth_tombstones (
    kind VARCHAR(16) NOT NULL,
    id VARCHAR(256) NOT NULL,
    deleted_at BIGINT NOT NULL,
    PRIMARY KEY (kind, id)
);
