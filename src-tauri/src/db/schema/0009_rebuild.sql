-- Rebuilding (FEAT-P2-004): the version of the reader that last read each
-- session, so a newer reader reads again what an older one read, and a
-- rebuild, which clears it, reads every session again even across a
-- relaunch (D-50, D-93); and why a session could not be read again, such as
-- an archive copy that cannot be unpacked.
ALTER TABLE sessions ADD COLUMN reader_version INTEGER;
ALTER TABLE sessions ADD COLUMN read_problem TEXT;

-- Every session indexed so far was read by the first version of its reader.
UPDATE sessions SET reader_version = 1;
