-- Projects (FEAT-P1-003): a session keeps the remote its source recorded, so
-- one whose folder is gone can join its project by remote (D-95).
ALTER TABLE sessions ADD COLUMN remote TEXT;

-- Codex sessions read before the remote was kept are read again, from the
-- start, on the next run.
UPDATE sessions SET file_path = NULL, file_size = NULL, file_modified = NULL
WHERE source = 'codex';
