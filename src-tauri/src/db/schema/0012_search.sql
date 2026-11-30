-- Search (FEAT-P3-001): the text of every part of every message, in a
-- full-text index of words with prefix matching (D-34, D-100). Each part is
-- one row whose rowid is its message's id times 16 plus the part's place,
-- so a message's rows are found, and deleted, by range. `kind` says whose
-- words they are (the person's, the agent's, thinking, a tool's input or
-- output, context), and `part` where the transcript shows them. Derived,
-- so a rebuild refills it.
CREATE VIRTUAL TABLE message_text USING fts5(
    text,
    kind UNINDEXED,
    part UNINDEXED,
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3'
);

-- A message's text goes with it, however it is deleted.
CREATE TRIGGER message_text_goes AFTER DELETE ON messages BEGIN
    DELETE FROM message_text WHERE rowid BETWEEN old.id * 16 AND old.id * 16 + 15;
END;

-- Every session indexed before search is read again, from the start, so
-- its text is indexed.
UPDATE sessions SET reader_version = NULL;
