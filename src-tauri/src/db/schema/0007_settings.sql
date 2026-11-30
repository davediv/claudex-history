-- Settings (UI-P2-001): the person's choices, one row per setting, each value
-- JSON in the shape the bridge uses. Own data, so a rebuild keeps it
-- (NFR-10). A setting with no row has its default.
CREATE TABLE own_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
