-- Removed sessions (FEAT-P2-006): the sessions the person took out of the
-- app, and their subagents, which are never indexed or archived again while
-- listed here (D-51). Own data, so a rebuild keeps it (NFR-10). What the
-- settings list shows of each is kept, as its index entries are gone, with
-- the file it was read from, to tell whether it can still be restored
-- (D-108).
CREATE TABLE own_removed_sessions (
    source TEXT NOT NULL,
    session_id TEXT NOT NULL,
    -- The session a removed subagent belongs to; NULL for the session the
    -- person removed.
    parent_session_id TEXT,
    title TEXT,
    last_active INTEGER,
    file_path TEXT,
    removed_at INTEGER NOT NULL,
    PRIMARY KEY (source, session_id)
);
