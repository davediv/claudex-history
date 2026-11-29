-- The base tables of the index (D-93).
--
-- Two kinds of table live here, told apart by name:
--   * derived tables (no prefix) hold what was read from the stores and the
--     archive; `Index::clear_derived` empties them and a rebuild refills them;
--   * own-data tables (prefixed `own_`) hold the person's own data — settings,
--     stars, tags, removals, exclusions — and survive a rebuild (NFR-10).
-- `migrations` records the schema's own history and is neither.
--
-- Times are milliseconds since the Unix epoch, UTC. Lists and usage are JSON
-- in the shape the bridge uses.

CREATE TABLE stores (
    id INTEGER PRIMARY KEY,
    source TEXT NOT NULL,
    path TEXT NOT NULL,
    origin TEXT NOT NULL CHECK (origin IN ('default', 'relocated', 'extraFolder')),
    state TEXT NOT NULL CHECK (state IN ('found', 'missing')),
    UNIQUE (source, path)
);

CREATE TABLE projects (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    root_path TEXT NOT NULL UNIQUE,
    remote TEXT
);

CREATE TABLE sessions (
    id INTEGER PRIMARY KEY,
    source TEXT NOT NULL,
    session_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('mine', 'headless', 'subagent')),
    state TEXT NOT NULL DEFAULT 'sourcePresent'
        CHECK (state IN ('sourcePresent', 'sourceDeleted', 'removed')),
    store_id INTEGER REFERENCES stores (id) ON DELETE SET NULL,
    project_id INTEGER REFERENCES projects (id) ON DELETE SET NULL,
    parent_session_id TEXT,
    spawned_by TEXT,
    agent_type TEXT,
    agent_description TEXT,
    custom_title TEXT,
    generated_title TEXT,
    first_prompt TEXT,
    folder TEXT,
    folders TEXT NOT NULL DEFAULT '[]',
    branch TEXT,
    models TEXT NOT NULL DEFAULT '[]',
    started INTEGER,
    last_active INTEGER,
    usage TEXT NOT NULL DEFAULT '[]',
    -- Where the session was last read from, and how far (Position).
    file_path TEXT,
    file_size INTEGER,
    file_modified INTEGER,
    read_offset INTEGER NOT NULL DEFAULT 0,
    next_order INTEGER NOT NULL DEFAULT 0,
    unrecognised_count INTEGER NOT NULL DEFAULT 0,
    malformed_count INTEGER NOT NULL DEFAULT 0,
    UNIQUE (source, session_id)
);

CREATE INDEX sessions_by_last_active ON sessions (last_active DESC);
CREATE INDEX sessions_by_project ON sessions (project_id, last_active DESC);

CREATE TABLE messages (
    id INTEGER PRIMARY KEY,
    session_id INTEGER NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    ord INTEGER NOT NULL,
    time INTEGER,
    author TEXT NOT NULL CHECK (author IN ('person', 'agent', 'context')),
    context TEXT,
    kind TEXT NOT NULL CHECK (
        kind IN ('text', 'thinking', 'toolCall', 'toolResult', 'marker', 'unrecognised')
    ),
    abandoned INTEGER NOT NULL DEFAULT 0,
    -- The message's kind and content as JSON, zstd-compressed when large.
    content BLOB NOT NULL,
    compressed INTEGER NOT NULL DEFAULT 0,
    usage_model TEXT,
    input_tokens INTEGER,
    cache_read_tokens INTEGER,
    cache_write_tokens INTEGER,
    output_tokens INTEGER,
    reasoning_tokens INTEGER,
    UNIQUE (session_id, ord)
);
