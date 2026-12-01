-- Activity (FEAT-P4-008): when the person typed each prompt, and its
-- session, in an index of its own, so the stats screen counts prompts by day,
-- hour and weekday without reading every message. Context is never a prompt
-- (D-77).
CREATE INDEX messages_prompts ON messages (time, session_id) WHERE author = 'person';
