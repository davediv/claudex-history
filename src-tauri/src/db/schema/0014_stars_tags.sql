-- Stars and tags (FEAT-P4-006): the person's own marks on sessions, kept by
-- the session's identity — its source and id — never by its row, so they
-- outlive its source file and a rebuild of the index (US-33, US-34, D-26,
-- NFR-10). Tags are free-form and match case aside (D-84).
CREATE TABLE own_stars (
    source TEXT NOT NULL,
    session_id TEXT NOT NULL,
    starred_at INTEGER NOT NULL,
    PRIMARY KEY (source, session_id)
) WITHOUT ROWID;

CREATE TABLE own_tags (
    source TEXT NOT NULL,
    session_id TEXT NOT NULL,
    tag TEXT NOT NULL COLLATE NOCASE,
    tagged_at INTEGER NOT NULL,
    PRIMARY KEY (source, session_id, tag)
) WITHOUT ROWID;

-- The sessions holding a tag, for its sidebar entry and its chip.
CREATE INDEX own_tags_by_tag ON own_tags (tag, source, session_id);
