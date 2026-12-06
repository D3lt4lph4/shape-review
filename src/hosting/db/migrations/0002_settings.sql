-- Schema version 2: the settings, that is the platforms and the repositories to follow (before:
-- shape.toml), and the last sync result of each repository (before: viewer/data/repos.json).
-- Both are listed in the order they were added: `position` grows with each new row.

CREATE TABLE platform (
    name text PRIMARY KEY CHECK (name ~ '^[a-z0-9][a-z0-9_-]{0,63}$'),
    position bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    kind text NOT NULL CHECK (kind IN ('github', 'gitlab', 'git')),
    -- With `:port` when not 443; null for the kind's public host.
    host text CHECK (host <> ''),
    -- Whether its command-line tool (gh, glab) may be used.
    cli boolean NOT NULL,
    -- The name of the environment variable holding its token, never the token.
    token_env text CHECK (token_env <> '')
);

CREATE TABLE repo (
    name text PRIMARY KEY CHECK (name ~ '^[a-z0-9][a-z0-9_-]{0,63}$'),
    position bigint GENERATED ALWAYS AS IDENTITY UNIQUE,
    source text NOT NULL CHECK (source <> ''),
    -- A platform named by a repository cannot be removed.
    platform text REFERENCES platform (name) ON UPDATE RESTRICT ON DELETE RESTRICT,
    project text CHECK (project <> ''),
    target text CHECK (target <> ''),
    lang text CHECK (lang IN ('java', 'rust', 'typescript')),
    branches boolean NOT NULL,
    enabled boolean NOT NULL,
    -- The last sync result, as the JSON object `shape sync` reports (`RepoEntry`); null when
    -- never synced.
    result jsonb CHECK (result IS NULL OR jsonb_typeof(result) = 'object'),
    -- When the row or its result was last written, UTC, as 2026-12-06T08:00:00Z.
    updated text NOT NULL
);
