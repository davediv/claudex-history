-- Search within 100 ms (FEAT-P3-007, NFR-02): each part's rowid in the
-- full-text index says where the part is, so a search ranks, filters and
-- groups its matches from the index alone, without reading a part or its
-- message for each match. The rowid is
--
--     group << 60 | session's row << 28 | message's order << 4 | kind
--
-- where the kind says whose words the part holds (0 the person's, 1 the
-- agent's, 2 thinking, 3 a tool's input, 4 a tool's output, 5 context) and
-- the group which of those a search reads together. A message holds at most
-- one part of each kind, and a session's parts are next to each other.
--
-- Each group has a table of its own: `message_text` what the person and the
-- agent said, which a default search reads; `tool_text` thinking and tools,
-- which it reads with tools switched on; `context_text` context. What was
-- said is a small part of all the text, most of it tool output, and the
-- first letters of a word still being typed are expanded over the text of
-- the tables read alone. `part` says where the transcript shows the text,
-- for the hits a search lists.
DROP TRIGGER message_text_goes;
DROP TABLE message_text;

CREATE VIRTUAL TABLE message_text USING fts5(
    text,
    part UNINDEXED,
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3'
);

CREATE VIRTUAL TABLE tool_text USING fts5(
    text,
    part UNINDEXED,
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3'
);

CREATE VIRTUAL TABLE context_text USING fts5(
    text,
    part UNINDEXED,
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3'
);

-- A session's parts go with it, and with its messages when they are read
-- again (`search::delete_text`), as the range of rowids its parts hold in
-- each table.
CREATE TRIGGER session_text_goes AFTER DELETE ON sessions
WHEN old.id < 4294967296
BEGIN
    DELETE FROM message_text
    WHERE rowid >= (old.id << 28) AND rowid < ((old.id + 1) << 28);
    DELETE FROM tool_text
    WHERE rowid >= (1 << 60) + (old.id << 28) AND rowid < (1 << 60) + ((old.id + 1) << 28);
    DELETE FROM context_text
    WHERE rowid >= (2 << 60) + (old.id << 28) AND rowid < (2 << 60) + ((old.id + 1) << 28);
END;

-- Every session is read again, from the start, so its text is indexed in
-- the new places.
UPDATE sessions SET reader_version = NULL;
