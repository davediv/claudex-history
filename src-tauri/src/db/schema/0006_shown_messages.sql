-- Shown messages (FEAT-P1-004, FEAT-P1-007, FEAT-P1-008): what each marker
-- marks, so the turn boundaries no transcript shows are left out where
-- messages are queried (D-77), and the indexes that keep paging, counting
-- and finding to the messages shown (D-79, NFR-03). A marker small enough
-- to be stored plain (every turn boundary is) has it filled in from its
-- content.
ALTER TABLE messages ADD COLUMN marker TEXT;
UPDATE messages SET marker = json_extract(CAST(content AS TEXT), '$.kind')
WHERE kind = 'marker' AND compressed = 0;

-- The messages a transcript shows while context is hidden, in order: pages,
-- counts and find read them without touching the rest. The condition is
-- `transcript::WITHOUT_CONTEXT`, word for word, so SQLite can use it.
CREATE INDEX messages_shown ON messages (session_id, ord)
WHERE (author <> 'context' OR kind = 'marker')
    AND coalesce(marker, '') NOT IN ('turnStarted', 'turnCompleted');

-- The library counts the sessions of each kind from an index alone.
CREATE INDEX sessions_by_kind ON sessions (kind, last_active DESC);

-- The library lists sessions newest first, ties in one order by source and
-- id: an index in exactly that order lets a page stop where it ends.
DROP INDEX sessions_by_last_active;
CREATE INDEX sessions_by_last_active ON sessions (last_active DESC, source, session_id);
DROP INDEX sessions_by_project;
CREATE INDEX sessions_by_project ON sessions (project_id, last_active DESC, source, session_id);
