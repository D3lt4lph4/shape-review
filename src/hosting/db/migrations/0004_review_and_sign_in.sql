-- Schema version 4: the reader's marks and notes of each repository (before: review.json and
-- review.<account>.json in its data folder), the sign-in settings chosen on the settings page and
-- the accounts that have signed in (before: auth.json).

-- The marks and notes of a repository for one account, as the JSON object the page sends.
-- `account` is the account's id at the provider (the token's `sub`); null for the state shared
-- without sign-in, which an account without a state of its own starts from. Not tied to the
-- `repo` table: removing a repository keeps its marks, as its data folder was kept, and adding
-- it again finds them; removing it with purge removes them.
CREATE TABLE review_state (
    repo text NOT NULL CHECK (repo ~ '^[a-z0-9][a-z0-9_-]{0,63}$'),
    account text,
    state jsonb NOT NULL CHECK (jsonb_typeof(state) = 'object'),
    -- When it was last written, UTC, as 2026-12-06T08:00:00Z.
    updated text NOT NULL,
    UNIQUE NULLS NOT DISTINCT (repo, account)
);

-- The sign-in settings chosen on the settings page, as the page sends them once checked
-- ({issuer, clientId, adminRole, sessionHours}); one row at most. The client secret is never
-- here: it only comes from the environment.
CREATE TABLE auth_settings (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    settings jsonb NOT NULL CHECK (jsonb_typeof(settings) = 'object')
);

-- The accounts that have signed in, for the settings page; the service keeps the newest 500.
CREATE SEQUENCE account_position;

CREATE TABLE account (
    -- The account's id at the provider (the token's `sub`).
    sub text PRIMARY KEY,
    -- Taken again from the sequence each time the account signs in: the accounts are listed in
    -- this order, oldest first.
    position bigint NOT NULL DEFAULT nextval('account_position'),
    -- The name shown.
    name text NOT NULL,
    -- Whether it had the admin role when it last signed in.
    admin boolean NOT NULL,
    -- When it last signed in, UTC, ISO 8601.
    last text NOT NULL
);

ALTER SEQUENCE account_position OWNED BY account.position;
