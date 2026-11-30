//! Translating a rollout's records into the model, one line at a time (D-11,
//! D-13).
//!
//! A rollout's first line describes the session. In the current schema every
//! line is `{"timestamp", "type", "payload", "ordinal"}`, the first being
//! `session_meta`; in the 2025 schema the first line is `{"id",
//! "timestamp", "instructions"}`, response items are written bare and
//! `{"record_type": "state"}` lines are plumbing. Both schemas share the
//! response items, so one translator reads both.

use std::mem;

use serde_json::{Map, Value};

use super::tools;
use crate::model::{
    Author, ContextKind, Image, Marker, MarkerKind, Message, MessageKind, Session, SessionKind,
    Source, SubagentLink, Timestamp, TokenCounts, ToolCall, ToolResult, Unrecognised,
    UnrecognisedReason, Usage,
};

/// Top-level record types skipped by design: the same numbers as the next
/// `token_count` (`token_usage_record`), and state Codex keeps for itself
/// (D-78).
const PLUMBING_RECORDS: &[&str] = &[
    "token_usage_record",
    "world_state",
    "inter_agent_communication_metadata",
];

/// Response items skipped by design: the tool list offered to the model and
/// the snapshots Codex keeps for undo.
const PLUMBING_ITEMS: &[&str] = &["additional_tools", "ghost_snapshot"];

/// Events skipped by design. Each repeats a response item (the messages,
/// reasoning, finished items and tool results), or closes a turn whose usage
/// its `token_count` events already gave.
const PLUMBING_EVENTS: &[&str] = &[
    "task_complete",
    "user_message",
    "agent_message",
    "agent_reasoning",
    "agent_reasoning_raw_content",
    "agent_reasoning_section_break",
    "item_started",
    "item_completed",
    "context_compacted",
    "exec_command_end",
    "patch_apply_end",
    "mcp_tool_call_end",
    "web_search_end",
];

/// What a rollout's records show, translated as they are read.
pub(super) struct Rollout {
    session: Session,
    messages: Vec<Message>,
    /// Whether the next line is the rollout's first.
    first: bool,
    /// Whether the rollout is in the 2025 schema.
    legacy: bool,
    turns: Turns,
}

impl Rollout {
    /// A translation of the rollout of session `id`.
    pub(super) fn new(source: Source, id: &str) -> Self {
        Self {
            session: Session::new(source, id, SessionKind::Mine),
            messages: Vec::new(),
            first: true,
            legacy: false,
            turns: Turns::default(),
        }
    }

    /// Notes a line before the read's offset without translating it: the
    /// first line for the session's kind, and the turn's model and running
    /// token total, so the usage read after it converts to per-turn figures.
    pub(super) fn skim(&mut self, line: &[u8]) {
        if mem::take(&mut self.first)
            && let Ok(Value::Object(record)) = serde_json::from_slice::<Value>(line)
            && self.meta(&record, false)
        {
            return;
        }
        // Most lines matter to neither, and are passed over unparsed.
        let Ok(text) = std::str::from_utf8(line) else {
            return;
        };
        if !text.contains("\"turn_context\"") && !text.contains("\"token_count\"") {
            return;
        }
        let Ok(Value::Object(record)) = serde_json::from_str::<Value>(text) else {
            return;
        };
        let Some(payload) = record.get("payload") else {
            return;
        };
        match str_of(&record, "type") {
            Some("turn_context") => {
                if let Some(model) = tools::str_at(payload, "model") {
                    self.turns.see_model(model, &mut self.messages);
                }
            }
            Some("event_msg") if tools::str_at(payload, "type") == Some("token_count") => {
                self.turns.count(payload.get("info"));
            }
            _ => {}
        }
    }

    /// Translates a line read from the read's offset on.
    pub(super) fn read(&mut self, line: &[u8]) {
        let record = match serde_json::from_slice::<Value>(line) {
            Ok(Value::Object(record)) => record,
            Ok(_) => {
                self.first = false;
                return self.unrecognised(UnrecognisedReason::Unknown, None, None, raw(line));
            }
            Err(_) => {
                self.first = false;
                return self.unrecognised(UnrecognisedReason::Malformed, None, None, raw(line));
            }
        };
        if mem::take(&mut self.first) && self.meta(&record, true) {
            return;
        }
        let time = record.get("timestamp").and_then(timestamp);
        if let Some(time) = time {
            self.session.see_time(time);
        }
        let Some(kind) = str_of(&record, "type") else {
            // A 2025 `{"record_type": "state"}` line, or a record of no
            // known shape.
            let record_type = str_of(&record, "record_type");
            if record_type != Some("state") {
                self.unrecognised(UnrecognisedReason::Unknown, record_type, time, raw(line));
            }
            return;
        };
        let Some(Value::Object(payload)) = record.get("payload") else {
            // The 2025 schema writes response items bare.
            return self.item(&record, time, line);
        };
        match kind {
            "response_item" => self.item(payload, time, line),
            "event_msg" => self.event(payload, time, line),
            "turn_context" => {
                if let Some(model) = str_of(payload, "model") {
                    self.session.see_model(model);
                    self.turns.see_model(model, &mut self.messages);
                }
                if let Some(folder) = str_of(payload, "cwd") {
                    self.session.see_folder(folder);
                }
            }
            "compacted" => self.marker(MarkerKind::Compaction, str_of(payload, "message"), time),
            // A later copy of the metadata, as a forked thread may carry.
            "session_meta" => {}
            kind if PLUMBING_RECORDS.contains(&kind) => {}
            kind => self.unrecognised(UnrecognisedReason::Unknown, Some(kind), time, raw(line)),
        }
    }

    /// What the records read show, and their messages. Usage that no message
    /// of this read can carry is added to the session itself.
    pub(super) fn finish(mut self) -> (Session, Vec<Message>) {
        self.turns.close(&mut self.messages);
        for usage in mem::take(&mut self.turns.unplaced) {
            self.session.add_usage(&usage);
        }
        (self.session, self.messages)
    }

    /// Reads the session's description from the rollout's first line, when
    /// it is one; its folder, branch and time only when `reading` it.
    fn meta(&mut self, record: &Map<String, Value>, reading: bool) -> bool {
        let time = record.get("timestamp").and_then(timestamp);
        match str_of(record, "type") {
            Some("session_meta") => {
                let null = Value::Null;
                let meta = record.get("payload").unwrap_or(&null);
                let (kind, link) = kind_of(meta);
                self.session.kind = kind;
                self.session.subagent = link;
                if reading {
                    if let Some(time) = time {
                        self.session.see_time(time);
                    }
                    if let Some(folder) = tools::str_at(meta, "cwd") {
                        self.session.see_folder(folder);
                    }
                    self.session.branch = meta
                        .get("git")
                        .and_then(|git| tools::str_at(git, "branch"))
                        .map(str::to_owned);
                }
                true
            }
            // The 2025 schema: no source, so the person's own (D-74).
            None if record.contains_key("id") && !record.contains_key("record_type") => {
                self.legacy = true;
                if reading && let Some(time) = time {
                    self.session.see_time(time);
                }
                true
            }
            _ => false,
        }
    }

    /// A response item: `item` is the payload, or in the 2025 schema the
    /// record itself.
    fn item(&mut self, item: &Map<String, Value>, time: Option<Timestamp>, line: &[u8]) {
        let item_value = |key: &str| item.get(key);
        let text_of = |key: &str| str_of(item, key);
        let call_id = text_of("call_id").unwrap_or_default();
        match text_of("type") {
            Some("message") => self.message(item, time, line),
            Some("reasoning") => {
                let summary = texts(item_value("summary"));
                let thinking = if summary.is_empty() {
                    texts(item_value("content"))
                } else {
                    summary
                };
                // Reasoning kept only encrypted has nothing to read.
                if !thinking.is_empty() {
                    self.push(Message::new(
                        time,
                        Author::Agent,
                        MessageKind::Thinking {
                            text: thinking.join("\n\n"),
                        },
                    ));
                }
            }
            Some("function_call") => {
                let name = text_of("name").unwrap_or_default();
                let call = tools::function_call(call_id, name, item_value("arguments"));
                self.push(tool_call(time, call));
            }
            Some("custom_tool_call") => {
                let name = text_of("name").unwrap_or_default();
                let input = text_of("input").unwrap_or_default();
                self.push(tool_call(time, tools::custom_call(call_id, name, input)));
            }
            Some("local_shell_call") => {
                let call_id = text_of("call_id").or(text_of("id")).unwrap_or_default();
                let call = tools::local_shell_call(call_id, item_value("action"));
                self.push(tool_call(time, call));
            }
            Some("web_search_call") => {
                let call_id = text_of("call_id").or(text_of("id")).unwrap_or_default();
                self.push(tool_call(time, tools::web_search_call(call_id, item)));
            }
            Some("function_call_output" | "custom_tool_call_output") => {
                self.push(Message::new(
                    time,
                    Author::Agent,
                    MessageKind::ToolResult(ToolResult {
                        call_id: call_id.to_owned(),
                        output: tools::output(item_value("output")),
                    }),
                ));
            }
            // A message between agents, such as a parent's task or a
            // subagent's report (D-80).
            Some("agent_message") => {
                let content = Content::of(item_value("content"));
                self.push_text(time, Author::Agent, None, content);
            }
            Some(kind) if PLUMBING_ITEMS.contains(&kind) => {}
            kind => self.unrecognised(UnrecognisedReason::Unknown, kind, time, raw(line)),
        }
    }

    /// A `message` item, attributed by its role and, for the user role, by
    /// whether it is text Codex injected rather than the person typed
    /// (D-77).
    fn message(&mut self, item: &Map<String, Value>, time: Option<Timestamp>, line: &[u8]) {
        let content = Content::of(item.get("content"));
        let (author, context) = match str_of(item, "role") {
            Some("assistant") => (Author::Agent, None),
            Some("developer" | "system") => (Author::Context, Some(ContextKind::Developer)),
            Some("user") => {
                let text = content.text.trim_start();
                if text.starts_with("<environment_context>") {
                    if self.legacy
                        && let Some(folder) = element(text, "cwd")
                    {
                        // The 2025 schema records its folder only here.
                        self.session.see_folder(folder);
                    }
                    (Author::Context, Some(ContextKind::Environment))
                } else if text.starts_with("# AGENTS.md instructions")
                    || text.starts_with("<user_instructions>")
                {
                    (Author::Context, Some(ContextKind::Developer))
                } else if self.session.kind == SessionKind::Subagent {
                    // A subagent's prompts come from the agent that started
                    // it, never from the person.
                    (Author::Agent, None)
                } else {
                    (Author::Person, None)
                }
            }
            // A role this reader does not know.
            _ => {
                return self.unrecognised(
                    UnrecognisedReason::Unknown,
                    Some("message"),
                    time,
                    raw(line),
                );
            }
        };
        self.push_text(time, author, context, content);
    }

    /// An event. Turn boundaries become markers and token counts become the
    /// turn's usage; events that repeat a response item are skipped.
    fn event(&mut self, event: &Map<String, Value>, time: Option<Timestamp>, line: &[u8]) {
        match str_of(event, "type") {
            Some("task_started") => {
                self.turns.close(&mut self.messages);
                let carrier = self.messages.len();
                self.messages
                    .push(marker_message(MarkerKind::TurnStarted, None, time));
                self.turns.open(Some(carrier));
            }
            Some("turn_aborted") => {
                self.marker(MarkerKind::TurnAborted, str_of(event, "reason"), time);
            }
            Some("token_count") => {
                if let Some(tokens) = self.turns.count(event.get("info")) {
                    self.turns.add(tokens);
                }
            }
            Some(kind) if PLUMBING_EVENTS.contains(&kind) => {}
            kind => self.unrecognised(UnrecognisedReason::Unknown, kind, time, raw(line)),
        }
    }

    fn marker(&mut self, kind: MarkerKind, text: Option<&str>, time: Option<Timestamp>) {
        self.push(marker_message(kind, text, time));
    }

    /// A text message, then each content item no reader knows, kept raw.
    fn push_text(
        &mut self,
        time: Option<Timestamp>,
        author: Author,
        context: Option<ContextKind>,
        content: Content,
    ) {
        let mut message = Message::new(
            time,
            author,
            MessageKind::Text {
                text: content.text,
                images: content.images,
            },
        );
        message.context = context;
        self.push(message);
        for (kind, item) in content.unknown {
            let record = serde_json::to_string(&item).unwrap_or_default();
            self.unrecognised(UnrecognisedReason::Unknown, kind.as_deref(), time, record);
        }
    }

    fn unrecognised(
        &mut self,
        reason: UnrecognisedReason,
        record_type: Option<&str>,
        time: Option<Timestamp>,
        raw: String,
    ) {
        self.push(Message::new(
            time,
            Author::Context,
            MessageKind::Unrecognised(Unrecognised {
                reason,
                record_type: record_type.map(str::to_owned),
                raw,
            }),
        ));
    }

    fn push(&mut self, message: Message) {
        self.turns.claim(self.messages.len());
        self.messages.push(message);
    }
}

/// Who started a session, from its `session_meta` (D-74, D-15). `source` cli
/// or vscode is Mine; exec and mcp are Headless; a spawned thread is a
/// Subagent of its parent; any other subagent source (a guardian or other
/// review, a compaction) is Headless, even with a parent. A source this
/// reader does not know is Mine unless the thread names a parent.
pub(super) fn kind_of(meta: &Value) -> (SessionKind, Option<SubagentLink>) {
    let has_parent = tools::str_at(meta, "parent_thread_id").is_some_and(|id| !id.is_empty());
    let source = meta.get("source");
    match source {
        Some(Value::String(source)) if source == "cli" || source == "vscode" => {
            (SessionKind::Mine, None)
        }
        Some(Value::String(source)) if source == "exec" || source == "mcp" => {
            (SessionKind::Headless, None)
        }
        Some(Value::Object(source)) if source.contains_key("subagent") => {
            match source
                .get("subagent")
                .and_then(|agent| agent.get("thread_spawn"))
            {
                Some(spawn) => match link(spawn, meta) {
                    Some(link) => (SessionKind::Subagent, Some(link)),
                    // A subagent with no parent to open it from.
                    None => (SessionKind::Headless, None),
                },
                None => (SessionKind::Headless, None),
            }
        }
        _ if has_parent => (SessionKind::Subagent, link(&Value::Null, meta)),
        _ => (SessionKind::Mine, None),
    }
}

/// The link from a spawned thread to its parent, from the source's
/// `thread_spawn` and the metadata beside it. Codex records the agent's role
/// (its sort) and nickname (its name), but not the call that spawned it: the
/// child's `agent_path` matches the `task_name` the parent's `spawn_agent`
/// call returned, not the call's id, so `spawned_by` stays empty (D-80).
fn link(spawn: &Value, meta: &Value) -> Option<SubagentLink> {
    let field = |key: &str| {
        tools::str_at(spawn, key)
            .or_else(|| tools::str_at(meta, key))
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    Some(SubagentLink {
        parent_id: field("parent_thread_id")?,
        spawned_by: None,
        agent_type: field("agent_role"),
        description: field("agent_nickname"),
    })
}

/// The text and images of a message's content, and the items this reader
/// does not know.
struct Content {
    text: String,
    images: Vec<Image>,
    unknown: Vec<(Option<String>, Value)>,
}

impl Content {
    fn of(content: Option<&Value>) -> Self {
        let mut texts = Vec::new();
        let mut images = Vec::new();
        let mut unknown = Vec::new();
        match content {
            Some(Value::String(text)) => texts.push(text.as_str()),
            Some(Value::Array(items)) => {
                for item in items {
                    match tools::str_at(item, "type") {
                        Some("input_text" | "output_text" | "text") => {
                            texts.extend(tools::str_at(item, "text"));
                        }
                        Some("input_image") => match tools::image(item) {
                            Some(image) => images.push(image),
                            None => unknown.push((Some("input_image".to_owned()), item.clone())),
                        },
                        kind => unknown.push((kind.map(str::to_owned), item.clone())),
                    }
                }
            }
            _ => {}
        }
        Self {
            text: texts.join("\n"),
            images,
            unknown,
        }
    }
}

/// The `text` of each item in a list, such as a reasoning summary.
fn texts(items: Option<&Value>) -> Vec<String> {
    items
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| tools::str_at(item, "text"))
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// The text of the first `<name>` element in `text`.
fn element<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let start = text.find(&format!("<{name}>"))? + name.len() + 2;
    let end = start + text[start..].find(&format!("</{name}>"))?;
    Some(text[start..end].trim()).filter(|value| !value.is_empty())
}

fn marker_message(kind: MarkerKind, text: Option<&str>, time: Option<Timestamp>) -> Message {
    Message::new(
        time,
        Author::Context,
        MessageKind::Marker(Marker {
            kind,
            text: text
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned),
        }),
    )
}

fn tool_call(time: Option<Timestamp>, call: ToolCall) -> Message {
    Message::new(time, Author::Agent, MessageKind::ToolCall(call))
}

fn timestamp(value: &Value) -> Option<Timestamp> {
    value.as_str()?.parse().ok()
}

/// The string at `key` of a record or payload, when it is one.
fn str_of<'a>(fields: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    fields.get(key)?.as_str()
}

fn raw(line: &[u8]) -> String {
    String::from_utf8_lossy(line).into_owned()
}

/// Token counts as Codex records them: `input_tokens` includes the cached
/// input, and `output_tokens` the reasoning.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct RawTokens {
    input: u64,
    cached: u64,
    cache_write: u64,
    output: u64,
    reasoning: u64,
}

impl RawTokens {
    fn of(value: Option<&Value>) -> Option<Self> {
        let value = value.filter(|value| value.is_object())?;
        let count = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
        Some(Self {
            input: count("input_tokens"),
            cached: count("cached_input_tokens"),
            cache_write: count("cache_write_input_tokens"),
            output: count("output_tokens"),
            reasoning: count("reasoning_output_tokens"),
        })
    }

    /// What was added since `earlier`; `None` when a count went down.
    fn since(self, earlier: Self) -> Option<Self> {
        Some(Self {
            input: self.input.checked_sub(earlier.input)?,
            cached: self.cached.checked_sub(earlier.cached)?,
            cache_write: self.cache_write.checked_sub(earlier.cache_write)?,
            output: self.output.checked_sub(earlier.output)?,
            reasoning: self.reasoning.checked_sub(earlier.reasoning)?,
        })
    }

    /// In the model's disjoint types: input not read from cache, and cached
    /// input apart (D-106).
    fn normalised(self) -> TokenCounts {
        TokenCounts {
            input: self.input.saturating_sub(self.cached),
            cache_read: self.cached,
            cache_write: self.cache_write,
            output: self.output,
            reasoning: self.reasoning,
        }
    }
}

/// Converts Codex's running token totals into per-turn usage (D-106).
///
/// Each `token_count` carries the thread's running total; the tokens it adds
/// are the difference from the total before it, so a count repeated with an
/// unchanged total adds nothing. A turn's usage, with the model of its
/// `turn_context`, is carried by the marker that starts it. A read that
/// starts part-way through a turn puts the rest of that turn's usage on its
/// first message, and usage no message of the read can carry goes to the
/// session itself, so every token is counted once across reads.
#[derive(Debug, Default)]
struct Turns {
    /// The model of the current turn.
    model: Option<String>,
    /// The last running total seen.
    total: Option<RawTokens>,
    /// The usage gathered for the current turn.
    bucket: Bucket,
    /// Usage no message of the read could carry.
    unplaced: Vec<Usage>,
}

#[derive(Debug, Default)]
struct Bucket {
    model: Option<String>,
    tokens: TokenCounts,
    /// The message that carries the usage.
    carrier: Option<usize>,
}

impl Turns {
    /// Starts gathering a turn's usage, carried by message `carrier`, or by
    /// the next message when `None`.
    fn open(&mut self, carrier: Option<usize>) {
        self.bucket = Bucket {
            model: self.model.clone(),
            tokens: TokenCounts::default(),
            carrier,
        };
    }

    /// Puts the gathered usage on its carrier.
    fn close(&mut self, messages: &mut [Message]) {
        let bucket = mem::take(&mut self.bucket);
        self.open(None);
        if bucket.tokens == TokenCounts::default() {
            return;
        }
        let usage = Usage {
            model: bucket.model,
            tokens: bucket.tokens,
        };
        match bucket
            .carrier
            .and_then(|index| messages.get_mut(index))
            .filter(|message| message.usage.is_none())
        {
            Some(message) => message.usage = Some(usage),
            None => self.unplaced.push(usage),
        }
    }

    /// Message `index` was read: it carries the usage gathered so far when
    /// nothing else does.
    fn claim(&mut self, index: usize) {
        self.bucket.carrier.get_or_insert(index);
    }

    /// The turn's model, from its `turn_context`. Usage already gathered for
    /// another model is closed first, as one message carries one model's.
    fn see_model(&mut self, model: &str, messages: &mut [Message]) {
        let gathered = self.bucket.tokens != TokenCounts::default();
        if gathered
            && self
                .bucket
                .model
                .as_deref()
                .is_some_and(|earlier| earlier != model)
        {
            self.close(messages);
        }
        self.model = Some(model.to_owned());
        self.bucket.model = Some(model.to_owned());
    }

    /// The tokens a `token_count` event's `info` adds: its running total less
    /// the one before. With no earlier total, the total is all new; when a
    /// count went down the total restarted, and the event's
    /// `last_token_usage` is what it adds.
    fn count(&mut self, info: Option<&Value>) -> Option<TokenCounts> {
        let info = info.filter(|info| info.is_object())?;
        let total = RawTokens::of(info.get("total_token_usage"));
        let last = RawTokens::of(info.get("last_token_usage"));
        let added = match (total, self.total) {
            (Some(total), Some(earlier)) if total == earlier => None,
            (Some(total), Some(earlier)) => total.since(earlier).or(last).or(Some(total)),
            (Some(total), None) => Some(total),
            (None, _) => last,
        };
        if total.is_some() {
            self.total = total;
        }
        added.map(RawTokens::normalised)
    }

    fn add(&mut self, tokens: TokenCounts) {
        if self.bucket.model.is_none() {
            self.bucket.model.clone_from(&self.model);
        }
        self.bucket.tokens += tokens;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn codex_kinds_follow_the_source_mapping() {
        let kind = |meta: Value| kind_of(&meta).0;
        assert_eq!(kind(json!({ "source": "cli" })), SessionKind::Mine);
        assert_eq!(kind(json!({ "source": "vscode" })), SessionKind::Mine);
        assert_eq!(kind(json!({ "source": "exec" })), SessionKind::Headless);
        assert_eq!(kind(json!({ "source": "mcp" })), SessionKind::Headless);
        assert_eq!(
            kind(
                json!({ "source": { "subagent": { "other": "guardian" } }, "parent_thread_id": "p" })
            ),
            SessionKind::Headless,
            "a guardian review is Headless even with a parent"
        );
        assert_eq!(
            kind(json!({ "source": { "subagent": "review" } })),
            SessionKind::Headless
        );
        assert_eq!(kind(json!({})), SessionKind::Mine, "no source is Mine");
        assert_eq!(
            kind(json!({ "source": "some-new-surface" })),
            SessionKind::Mine
        );
        assert_eq!(
            kind(json!({ "source": "some-new-surface", "parent_thread_id": "p" })),
            SessionKind::Subagent
        );
        assert_eq!(
            kind(json!({ "source": { "subagent": { "thread_spawn": { "depth": 1 } } } })),
            SessionKind::Headless,
            "a spawned thread that names no parent cannot open from one"
        );

        let (kind, link) = kind_of(&json!({
            "source": { "subagent": { "thread_spawn": {
                "parent_thread_id": "parent",
                "agent_path": "/root/indexer",
                "agent_nickname": "Indexer",
                "agent_role": "worker"
            } } }
        }));
        assert_eq!(kind, SessionKind::Subagent);
        assert_eq!(
            link,
            Some(SubagentLink {
                parent_id: "parent".into(),
                spawned_by: None,
                agent_type: Some("worker".into()),
                description: Some("Indexer".into()),
            })
        );
    }

    #[test]
    fn codex_running_totals_become_what_each_count_adds() {
        let info = |input: u64, cached: u64, output: u64| {
            json!({
                "total_token_usage": {
                    "input_tokens": input,
                    "cached_input_tokens": cached,
                    "output_tokens": output,
                    "reasoning_output_tokens": 0
                },
                "last_token_usage": { "input_tokens": 7, "output_tokens": 1 }
            })
        };
        let mut turns = Turns::default();
        assert_eq!(
            turns.count(Some(&Value::Null)),
            None,
            "info is null at first"
        );
        let first = turns.count(Some(&info(100, 60, 10))).unwrap();
        assert_eq!((first.input, first.cache_read, first.output), (40, 60, 10));
        assert_eq!(
            turns.count(Some(&info(100, 60, 10))),
            None,
            "a repeat adds nothing"
        );
        let second = turns.count(Some(&info(150, 90, 15))).unwrap();
        assert_eq!(
            (second.input, second.cache_read, second.output),
            (20, 30, 5)
        );
        let restarted = turns.count(Some(&info(20, 0, 2))).unwrap();
        assert_eq!(
            (restarted.input, restarted.output),
            (7, 1),
            "a total that went down restarted: the last usage is what it adds"
        );
    }

    #[test]
    fn a_codex_environment_element_is_read() {
        let text = "<environment_context>\n  <cwd>/tmp/a</cwd>\n</environment_context>";
        assert_eq!(element(text, "cwd"), Some("/tmp/a"));
        assert_eq!(element(text, "shell"), None);
        assert_eq!(element("<cwd></cwd>", "cwd"), None);
    }
}
