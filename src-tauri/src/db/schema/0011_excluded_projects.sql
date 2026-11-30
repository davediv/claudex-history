-- Excluded projects (FEAT-P2-007): repositories the person keeps out of the
-- app. A session started anywhere in one, a subfolder or worktree included,
-- from either source, is never indexed or archived while it is listed here
-- (D-51). Own data, so a rebuild keeps it (NFR-10).
-- Its remote keeps out a session whose folder is gone, which the project
-- would have joined by remote (D-95).
CREATE TABLE own_excluded_projects (
    root_path TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    remote TEXT,
    excluded_at INTEGER NOT NULL
);
