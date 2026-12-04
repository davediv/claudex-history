-- Pieces inside identifiers and text written without spaces (FEAT-P3-008,
-- D-100): a trigram index of what the person and the agent said, beside the
-- word index, finds `SessionMeta` in `parseSessionMetaRecord` and 並び順
-- inside a sentence. It holds no copy of the text: it reads the text kept
-- in `message_text`, at the same rowids. Thinking and tools, most of all
-- the text, keep word matching only, so the index does not double.
CREATE VIRTUAL TABLE message_trigram USING fts5(
    text,
    content = 'message_text',
    content_rowid = 'rowid',
    tokenize = 'trigram remove_diacritics 1'
);

-- What was said so far. Its own `rebuild` cannot read another full-text
-- table, so the rows are added as the word index holds them.
INSERT INTO message_trigram (rowid, text) SELECT rowid, text FROM message_text;

-- A session's parts go with it. The trigram index reads the text it
-- removes from `message_text`, so its rows go first (`search::delete_text`
-- does the same).
DROP TRIGGER session_text_goes;
CREATE TRIGGER session_text_goes AFTER DELETE ON sessions
WHEN old.id < 4294967296
BEGIN
    DELETE FROM message_trigram
    WHERE rowid >= (old.id << 28) AND rowid < ((old.id + 1) << 28);
    DELETE FROM message_text
    WHERE rowid >= (old.id << 28) AND rowid < ((old.id + 1) << 28);
    DELETE FROM tool_text
    WHERE rowid >= (1 << 60) + (old.id << 28) AND rowid < (1 << 60) + ((old.id + 1) << 28);
    DELETE FROM context_text
    WHERE rowid >= (2 << 60) + (old.id << 28) AND rowid < (2 << 60) + ((old.id + 1) << 28);
END;
