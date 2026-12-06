-- Schema version 3: each platform keeps its API token sealed (`crate::hosting::secrets`), in place
-- of the name of an environment variable holding it.

ALTER TABLE platform DROP COLUMN token_env;

-- The token sealed with the key of the home folder and bound to the platform's name: a format
-- byte, a 24-byte nonce, the ciphertext, a 16-byte tag (at least 42 bytes: a token is never
-- empty). Null when the platform has no token.
ALTER TABLE platform ADD COLUMN token bytea CHECK (length(token) > 40);

-- When the token was set, UTC, as 2026-12-06T08:00:00Z; null exactly when there is none.
ALTER TABLE platform ADD COLUMN token_set text;

ALTER TABLE platform ADD CONSTRAINT platform_token_set_with_token
    CHECK ((token IS NULL) = (token_set IS NULL));
