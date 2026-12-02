-- Diagnostics (FEAT-P5-003): every version of the source's CLI that wrote a
-- session, as its records name them, as a JSON list in the order first seen.
-- Sessions indexed before it are read again by the readers' next version,
-- which records them (D-93).
ALTER TABLE sessions ADD COLUMN cli_versions TEXT NOT NULL DEFAULT '[]';
