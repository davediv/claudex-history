-- One definition of where a session's search text is kept (FEAT-P3-008):
-- the trigram index of what was said keeps the part beside the text it
-- reads, as the word index does, so a snippet from either reads the same
-- columns; and a session's parts leave every full-text table by one
-- trigger, which the app's re-reads and a deleted session's trigger share.

-- The trigram index again, with the part, read from `message_text` too. It
-- keeps no text of its own, so it is filled as the word index holds them.
DROP TRIGGER session_text_goes;
DROP TABLE message_trigram;
CREATE VIRTUAL TABLE message_trigram USING fts5(
    text,
    part UNINDEXED,
    content = 'message_text',
    content_rowid = 'rowid',
    tokenize = 'trigram remove_diacritics 1'
);
INSERT INTO message_trigram (rowid, text, part)
SELECT rowid, text, part FROM message_text;

-- A session's parts leave every full-text table when its row is added to
-- this view: when its messages are read again (`search::delete_text`), and
-- when it is deleted. Each table holds them as a range of rowids
-- (`schema/0017_search_places.sql`); a session past the rows the layout has
-- room for has none. The trigram index reads the text it removes from
-- `message_text`, so its rows go first.
CREATE VIEW session_text (session_row) AS SELECT NULL WHERE 0;

CREATE TRIGGER session_text_leaves INSTEAD OF INSERT ON session_text
WHEN new.session_row < 4294967296
BEGIN
    DELETE FROM message_trigram
    WHERE rowid >= (new.session_row << 28) AND rowid < ((new.session_row + 1) << 28);
    DELETE FROM message_text
    WHERE rowid >= (new.session_row << 28) AND rowid < ((new.session_row + 1) << 28);
    DELETE FROM tool_text
    WHERE rowid >= (1 << 60) + (new.session_row << 28)
        AND rowid < (1 << 60) + ((new.session_row + 1) << 28);
    DELETE FROM context_text
    WHERE rowid >= (2 << 60) + (new.session_row << 28)
        AND rowid < (2 << 60) + ((new.session_row + 1) << 28);
END;

CREATE TRIGGER session_text_goes AFTER DELETE ON sessions
BEGIN
    INSERT INTO session_text (session_row) VALUES (old.id);
END;
