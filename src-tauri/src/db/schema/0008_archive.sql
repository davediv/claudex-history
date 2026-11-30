-- The archive (FEAT-P2-001): which session file each session's archive copy
-- was made from, as it was then. A copy whose file has changed since is
-- behind, and is copied again (D-50).
ALTER TABLE sessions ADD COLUMN archived_path TEXT;
ALTER TABLE sessions ADD COLUMN archived_size INTEGER;
ALTER TABLE sessions ADD COLUMN archived_modified INTEGER;
