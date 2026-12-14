-- version of the content of the tokens of a user. It is increased, when the admin-flag or the
-- projects or roles of the user change, so all tokens with an older version are rejected.
ALTER TABLE users ADD COLUMN token_version BIGINT NOT NULL DEFAULT 0 AFTER is_admin;
