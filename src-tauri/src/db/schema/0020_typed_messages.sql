-- Only my prompts: the messages the person typed in each session, in order,
-- in an index of their own, so a transcript that shows nothing else pages,
-- counts and finds among them without reading what the agent said and did.
-- The condition is `transcript::PROMPTS`, word for word, so SQLite can use
-- it.
CREATE INDEX messages_typed ON messages (session_id, ord) WHERE author = 'person';
