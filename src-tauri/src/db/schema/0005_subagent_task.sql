-- Subagents (FEAT-P1-006): a Codex subagent keeps the name its parent's
-- spawning call gave it, which links it to that call (D-80).
ALTER TABLE sessions ADD COLUMN agent_task TEXT;

-- Codex sessions read before the name was kept are read again, from the
-- start, on the next run.
UPDATE sessions SET file_path = NULL, file_size = NULL, file_modified = NULL
WHERE source = 'codex';
