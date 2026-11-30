-- The library list counts each session's subagents, found by their parent
-- (FEAT-P1-002).
CREATE INDEX sessions_by_parent ON sessions (source, parent_session_id);
