-- Usage (API-P4-001): the token counts of the messages that carry usage, in
-- an index of their own, so stats add them up from it alone without reading
-- a message's content. The condition is the one `usage.rs` queries with,
-- word for word, so SQLite can use it.
CREATE INDEX messages_usage ON messages (
    session_id, usage_model, time, input_tokens, cache_read_tokens, cache_write_tokens,
    output_tokens, reasoning_tokens
)
WHERE input_tokens IS NOT NULL;
