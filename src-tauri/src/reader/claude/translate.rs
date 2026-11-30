//! Translates a Claude Code transcript's records into messages, one line at a
//! time, in recorded order (US-02).
//!
//! What each record becomes is in fixtures/README.md ("Message count"):
//! a prompt the person typed is one person message, with its images; context
//! the person did not type is one context message (D-77); each block of a
//! reply is one agent message; each tool result is its own message until
//! [`read`](crate::reader::read) moves it into its call; a compaction is a
//! marker carrying its summary; plumbing and title records add no message;
//! and a record the reader does not know, or a line that is not a record, is
//! kept as unrecognised (D-78, NFR-08).
//!
//! Besides the messages, a read keeps only what it needs to finish them: a
//! few bytes per record of the conversation tree, to flag a rewound prompt's
//! abandoned attempt (D-55), and the ids of the replies seen, to count each
//! reply's usage once (D-106). No record is kept once read (NFR-11).

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::mem;

use serde::de::IgnoredAny;
use serde_json::{Map, Value};

use super::records::{
    AiTitle, AssistantRecord, CustomTitle, Envelope, Head, PLUMBING, SYNTHETIC_MODEL, SystemRecord,
    ToolUseResult, UserRecord,
};
use super::store::Layout;
use super::tools;
use crate::model::{
    Author, ContextKind, Image, Marker, MarkerKind, Message, MessageKind, Session, SessionKind,
    Timestamp, TokenCounts, ToolCall, ToolOutput, ToolResult, ToolStatus, Unrecognised,
    UnrecognisedReason, Usage,
};

/// The start of text Claude Code injects into a prompt, and the sort of
/// context it is (D-77). A system reminder is told apart from hook output by
/// [`is_hook_output`].
const INJECTED: &[(&str, ContextKind)] = &[
    ("<local-command-caveat>", ContextKind::CommandWrapper),
    ("<command-name>", ContextKind::CommandWrapper),
    ("<command-message>", ContextKind::CommandWrapper),
    ("<command-args>", ContextKind::CommandWrapper),
    ("<local-command-stdout>", ContextKind::CommandWrapper),
    ("<local-command-stderr>", ContextKind::CommandWrapper),
    ("<bash-input>", ContextKind::CommandWrapper),
    ("<bash-stdout>", ContextKind::CommandWrapper),
    ("<bash-stderr>", ContextKind::CommandWrapper),
    ("<user-prompt-submit-hook>", ContextKind::HookOutput),
    ("<task-notification>", ContextKind::Other),
    ("<ide_", ContextKind::Environment),
    ("[Request interrupted by user", ContextKind::Other),
];

const SYSTEM_REMINDER: &str = "<system-reminder>";

/// Marks a message that came from no record of the conversation tree.
const NO_NODE: u32 = u32::MAX;

/// A record of the conversation tree, as far as flagging an abandoned
/// attempt needs it (D-55).
struct Node {
    /// Its `parentUuid`, or for a compaction boundary its
    /// `logicalParentUuid`, hashed.
    parent: Option<u64>,
    /// Whether it is a `user` record that holds no tool result: a prompt, or
    /// context sent with one.
    prompt: bool,
}

/// What a translator read.
pub(super) struct Translated {
    /// What the records show about the session. Its kind, subagent link and
    /// branch are left for the reader, which knows the whole file.
    pub session: Session,
    /// The messages, in recorded order.
    pub messages: Vec<Message>,
    /// The first record that named what started the session (D-74).
    pub first: Option<Head>,
}

/// Translates one read of a transcript, a line at a time.
pub(super) struct Translator<'a> {
    layout: &'a Layout,
    /// Whether the read began at the start of the file.
    from_start: bool,
    session: Session,
    messages: Vec<Message>,
    /// For each message, the node of the record it came from, or [`NO_NODE`].
    origins: Vec<u32>,
    nodes: Vec<Node>,
    /// Node key → index in `nodes`, the first record with that key.
    node_index: HashMap<u64, u32>,
    /// The replies whose usage is counted, by hashed `message.id`.
    replies: HashSet<u64>,
    /// Compaction markers by their boundary's hashed `uuid`, for their summary.
    compactions: HashMap<u64, usize>,
    /// Calls whose edits their result may refine: call id → message index.
    edit_calls: HashMap<String, usize>,
    first: Option<Head>,
}

impl<'a> Translator<'a> {
    /// A translator for session `id`, laid out as `layout`, reading from the
    /// start of its file or not.
    pub fn new(id: &str, layout: &'a Layout, from_start: bool) -> Self {
        Self {
            layout,
            from_start,
            session: Session::new(super::SOURCE, id, SessionKind::Mine),
            messages: Vec::new(),
            origins: Vec::new(),
            nodes: Vec::new(),
            node_index: HashMap::new(),
            replies: HashSet::new(),
            compactions: HashMap::new(),
            edit_calls: HashMap::new(),
            first: None,
        }
    }

    /// Translates one complete line.
    pub fn line(&mut self, line: &[u8]) {
        let node = self.record(line);
        // Every message the line added came from its record.
        self.origins
            .resize(self.messages.len(), node.unwrap_or(NO_NODE));
    }

    /// Translates the record on `line`, and returns its node in the
    /// conversation tree, if it has one.
    fn record(&mut self, line: &[u8]) -> Option<u32> {
        let envelope = match envelope(line) {
            Ok(envelope) => envelope,
            Err(reason) => {
                self.unrecognised(reason, None, line, None);
                return None;
            }
        };
        let time = envelope
            .timestamp
            .as_deref()
            .and_then(|time| time.parse::<Timestamp>().ok());
        if let Some(cwd) = envelope.cwd.as_deref().filter(|cwd| !cwd.is_empty()) {
            self.session.see_folder(cwd);
        }
        if self.first.is_none() && envelope.entrypoint.is_some() {
            self.first = Some(Head {
                entrypoint: envelope.entrypoint.clone(),
                git_branch: envelope.git_branch.clone(),
            });
        }
        let uuid = envelope.uuid.as_deref().map(key);
        let parent = envelope.parent_uuid.as_deref().map(key);
        let node = uuid.map(|uuid| {
            let logical = envelope.logical_parent_uuid.as_deref().map(key);
            self.node(uuid, parent.or(logical))
        });
        match envelope.kind.as_deref() {
            Some("user") => self.user(line, time, node, parent),
            Some("assistant") => self.assistant(line, time),
            Some("system") => self.system(line, time, uuid),
            Some("custom-title") => match serde_json::from_slice::<CustomTitle>(line) {
                Ok(record) => {
                    self.session.titles.custom =
                        record.custom_title.or(self.session.titles.custom.take())
                }
                Err(_) => self.unrecognised(
                    UnrecognisedReason::Unknown,
                    Some("custom-title"),
                    line,
                    time,
                ),
            },
            Some("ai-title") => match serde_json::from_slice::<AiTitle>(line) {
                Ok(record) => {
                    self.session.titles.generated =
                        record.ai_title.or(self.session.titles.generated.take())
                }
                Err(_) => {
                    self.unrecognised(UnrecognisedReason::Unknown, Some("ai-title"), line, time)
                }
            },
            Some(kind) if PLUMBING.contains(&kind) => {}
            kind => self.unrecognised(UnrecognisedReason::Unknown, kind, line, time),
        }
        node
    }

    /// The session and messages read, with each message of an abandoned
    /// attempt flagged (D-55).
    pub fn finish(mut self) -> Translated {
        self.flag_abandoned();
        Translated {
            session: self.session,
            messages: self.messages,
            first: self.first,
        }
    }

    fn node(&mut self, key: u64, parent: Option<u64>) -> u32 {
        let index = u32::try_from(self.nodes.len()).unwrap_or(NO_NODE - 1);
        self.nodes.push(Node {
            parent,
            prompt: false,
        });
        self.node_index.entry(key).or_insert(index);
        index
    }

    fn push(&mut self, message: Message) {
        self.messages.push(message);
    }

    fn context(&mut self, time: Option<Timestamp>, context: ContextKind, kind: MessageKind) {
        let mut message = Message::new(time, Author::Context, kind);
        message.context = Some(context);
        self.push(message);
    }

    fn unrecognised(
        &mut self,
        reason: UnrecognisedReason,
        record_type: Option<&str>,
        line: &[u8],
        time: Option<Timestamp>,
    ) {
        self.push(Message::new(
            time,
            Author::Context,
            MessageKind::Unrecognised(Unrecognised {
                reason,
                record_type: record_type.map(str::to_owned),
                raw: String::from_utf8_lossy(line).into_owned(),
            }),
        ));
    }

    /// A content block of a type the reader does not know, kept as recorded.
    fn unrecognised_block(&mut self, block: Value, time: Option<Timestamp>) {
        let record_type = block_type(&block).map(str::to_owned);
        self.push(Message::new(
            time,
            Author::Context,
            MessageKind::Unrecognised(Unrecognised {
                reason: UnrecognisedReason::Unknown,
                record_type,
                raw: block.to_string(),
            }),
        ));
    }

    /// A `user` record: what the person typed, context injected into the
    /// prompt, a compaction's summary, or tool results.
    fn user(
        &mut self,
        line: &[u8],
        time: Option<Timestamp>,
        node: Option<u32>,
        parent: Option<u64>,
    ) {
        let Ok(record) = serde_json::from_slice::<UserRecord>(line) else {
            return self.unrecognised(UnrecognisedReason::Unknown, Some("user"), line, time);
        };
        let content = record
            .message
            .map(|message| message.content)
            .unwrap_or_default();
        if record.is_compact_summary == Some(true) {
            let (summary, _) = tools::output(content);
            return self.compact_summary(summary, parent, time);
        }
        let context = record.is_meta == Some(true)
            || record
                .origin
                .as_ref()
                .and_then(|origin| origin.get("kind"))
                .and_then(Value::as_str)
                == Some("task-notification");
        let blocks = match content {
            Value::Null => Vec::new(),
            Value::String(text) => {
                let mut prompt = Prompt::default();
                self.prompt_text(&mut prompt, text, context, time);
                self.flush(&mut prompt, context, time);
                Vec::new()
            }
            Value::Array(blocks) => blocks,
            _ => return self.unrecognised(UnrecognisedReason::Unknown, Some("user"), line, time),
        };
        let results = blocks
            .iter()
            .filter(|block| block_type(block) == Some("tool_result"))
            .count();
        let mut structured = record.tool_use_result.filter(|_| results == 1);
        let mut prompt = Prompt::default();
        for block in blocks {
            match block_type(&block) {
                Some("text") => {
                    let text = take_string(block, "text");
                    self.prompt_text(&mut prompt, text, context, time);
                }
                Some("image") => match tools::image(&block) {
                    Some(image) => prompt.images.push(image),
                    None => {
                        self.flush(&mut prompt, context, time);
                        self.unrecognised_block(block, time);
                    }
                },
                Some("tool_result") => {
                    self.flush(&mut prompt, context, time);
                    self.tool_result(block, structured.take(), time);
                }
                _ => {
                    self.flush(&mut prompt, context, time);
                    self.unrecognised_block(block, time);
                }
            }
        }
        self.flush(&mut prompt, context, time);
        if results == 0
            && let Some(node) = node.and_then(|node| self.nodes.get_mut(node as usize))
        {
            node.prompt = true;
        }
    }

    /// Adds a text block of a prompt: injected text becomes a context message
    /// of its own, and what the person typed joins the prompt.
    fn prompt_text(
        &mut self,
        prompt: &mut Prompt,
        text: String,
        context: bool,
        time: Option<Timestamp>,
    ) {
        match context_kind(&text).filter(|_| !context) {
            Some(kind) => {
                self.flush(prompt, context, time);
                self.context(
                    time,
                    kind,
                    MessageKind::Text {
                        text,
                        images: Vec::new(),
                    },
                );
            }
            None => prompt.texts.push(text),
        }
    }

    /// Emits the prompt gathered so far, if any: the person's, or in a
    /// subagent transcript the parent agent's; or context, when the whole
    /// record is.
    fn flush(&mut self, prompt: &mut Prompt, context: bool, time: Option<Timestamp>) {
        if prompt.texts.is_empty() && prompt.images.is_empty() {
            return;
        }
        let text = match prompt.texts.len() {
            1 => prompt.texts.pop().unwrap_or_default(),
            _ => mem::take(&mut prompt.texts).join("\n\n"),
        };
        let label = context.then(|| context_kind(&text).unwrap_or(ContextKind::Other));
        let kind = MessageKind::Text {
            images: mem::take(&mut prompt.images),
            text,
        };
        if let Some(label) = label {
            self.context(time, label, kind);
        } else if self.layout.subagent {
            self.push(Message::new(time, Author::Agent, kind));
        } else {
            self.push(Message::new(time, Author::Person, kind));
        }
    }

    /// A `tool_result` block, with the record's structured result when the
    /// block is the record's only result.
    fn tool_result(
        &mut self,
        block: Value,
        structured: Option<ToolUseResult>,
        time: Option<Timestamp>,
    ) {
        let Value::Object(mut block) = block else {
            return self.unrecognised_block(block, time);
        };
        let Some(Value::String(call_id)) = block.remove("tool_use_id") else {
            return self.unrecognised_block(Value::Object(block), time);
        };
        let failed = block.get("is_error").and_then(Value::as_bool) == Some(true);
        let (mut text, images) = tools::output(block.remove("content").unwrap_or_default());
        let structured = structured.unwrap_or_default();
        if let Some(stored) = tools::stored_output(
            &text,
            &call_id,
            structured.persisted_output_path.as_deref(),
            &self.layout.tool_results,
        ) {
            text = stored;
        }
        if let Some(index) = self.edit_calls.remove(&call_id)
            && let Some(MessageKind::ToolCall(call)) = self
                .messages
                .get_mut(index)
                .map(|message| &mut message.kind)
        {
            tools::refine(
                &mut call.edits,
                failed,
                structured.kind.as_deref(),
                structured.structured_patch.as_ref(),
            );
        }
        let status = if failed {
            ToolStatus::Failed
        } else {
            ToolStatus::Succeeded
        };
        self.push(Message::new(
            time,
            Author::Agent,
            MessageKind::ToolResult(ToolResult {
                call_id,
                output: ToolOutput {
                    status,
                    text,
                    images,
                },
            }),
        ));
    }

    /// The summary written after a compaction boundary: it becomes the text
    /// of the boundary's marker (D-77). When the boundary is not in this read,
    /// the summary is a marker of its own, so it is never lost.
    fn compact_summary(&mut self, summary: String, parent: Option<u64>, time: Option<Timestamp>) {
        let marker = parent
            .and_then(|parent| self.compactions.get(&parent).copied())
            .or_else(|| {
                self.messages.iter().rposition(|message| {
                    matches!(
                        &message.kind,
                        MessageKind::Marker(Marker {
                            kind: MarkerKind::Compaction,
                            text: None
                        })
                    )
                })
            });
        match marker.and_then(|index| self.messages.get_mut(index)) {
            Some(Message {
                kind: MessageKind::Marker(marker),
                ..
            }) => marker.text = Some(summary),
            _ => self.context(
                time,
                ContextKind::Other,
                MessageKind::Marker(Marker {
                    kind: MarkerKind::Compaction,
                    text: Some(summary),
                }),
            ),
        }
    }

    /// An `assistant` record: one block of a reply, or several.
    fn assistant(&mut self, line: &[u8], time: Option<Timestamp>) {
        let Ok(AssistantRecord {
            message: Some(message),
            api_block_index,
        }) = serde_json::from_slice::<AssistantRecord>(line)
        else {
            return self.unrecognised(UnrecognisedReason::Unknown, Some("assistant"), line, time);
        };
        let blocks = match message.content {
            Value::Null => Vec::new(),
            Value::Array(blocks) => blocks,
            Value::String(text) => vec![Value::Object(Map::from_iter([
                ("type".to_owned(), Value::from("text")),
                ("text".to_owned(), Value::String(text)),
            ]))],
            _ => {
                return self.unrecognised(
                    UnrecognisedReason::Unknown,
                    Some("assistant"),
                    line,
                    time,
                );
            }
        };
        // A reply Claude Code wrote itself, such as an API error, is neither
        // the person's nor the model's: context, with no model or usage.
        let synthetic = message.model.as_deref() == Some(SYNTHETIC_MODEL);
        let model = message
            .model
            .filter(|model| !model.is_empty() && !synthetic);
        if let Some(model) = &model {
            self.session.see_model(model);
        }
        let usage = if synthetic {
            None
        } else {
            self.reply_usage(
                message.id.as_deref(),
                api_block_index,
                message.usage.as_ref(),
                model,
            )
        };
        let start = self.messages.len();
        for block in blocks {
            match block_type(&block) {
                Some("text") => {
                    let text = MessageKind::Text {
                        text: take_string(block, "text"),
                        images: Vec::new(),
                    };
                    if synthetic {
                        self.context(time, ContextKind::Other, text);
                    } else {
                        self.push(Message::new(time, Author::Agent, text));
                    }
                }
                Some("thinking") => {
                    let text = take_string(block, "thinking");
                    // Thinking recorded without its text has nothing to show.
                    if !text.trim().is_empty() {
                        self.push(Message::new(
                            time,
                            Author::Agent,
                            MessageKind::Thinking { text },
                        ));
                    }
                }
                Some("redacted_thinking") => {}
                Some("tool_use" | "server_tool_use") => self.tool_call(block, time),
                Some(kind)
                    if kind.ends_with("_tool_result") && block.get("tool_use_id").is_some() =>
                {
                    self.tool_result(block, None, time);
                }
                _ => self.unrecognised_block(block, time),
            }
        }
        // On the record's first message that stays one: a result moves into
        // its call when the read is assembled, and its usage would go with it.
        if let Some(usage) = usage {
            match self.messages[start..]
                .iter_mut()
                .find(|message| !matches!(message.kind, MessageKind::ToolResult(_)))
            {
                Some(first) => first.usage = Some(usage),
                None => self.session.add_usage(&usage),
            }
        }
    }

    /// The usage of a reply, once per reply (D-106). Every record of a reply
    /// shares its `message.id` and repeats its usage, so the usage goes on
    /// the reply's first record in this read. A read that began part way
    /// through the file leaves out a reply whose first block (`apiBlockIndex`
    /// 0) is not in it: the read that had that block counted it.
    fn reply_usage(
        &mut self,
        id: Option<&str>,
        block_index: Option<u64>,
        usage: Option<&Value>,
        model: Option<String>,
    ) -> Option<Usage> {
        let tokens = token_counts(usage?)?;
        if let Some(id) = id {
            let first_in_read = self.replies.insert(key(id));
            let begun_before = !self.from_start && block_index.is_some_and(|index| index > 0);
            if !first_in_read || begun_before {
                return None;
            }
        }
        Some(Usage { model, tokens })
    }

    /// A `tool_use` block: an action the agent took.
    fn tool_call(&mut self, block: Value, time: Option<Timestamp>) {
        let Value::Object(mut block) = block else {
            return self.unrecognised_block(block, time);
        };
        let (Some(Value::String(id)), Some(Value::String(name))) =
            (block.get("id").cloned(), block.get("name").cloned())
        else {
            return self.unrecognised_block(Value::Object(block), time);
        };
        let input = block.remove("input").unwrap_or_default();
        let target = tools::target(&name, &input).map(str::to_owned);
        let edits = tools::edits(&name, &input);
        let mut call = ToolCall::new(
            id.clone(),
            tools::tool_name(&name),
            name,
            target.as_deref(),
            input,
        );
        if !edits.is_empty() {
            call.edits = edits;
            self.edit_calls.insert(id, self.messages.len());
        }
        self.push(Message::new(
            time,
            Author::Agent,
            MessageKind::ToolCall(call),
        ));
    }

    /// A `system` record: a compaction boundary, hook output, or a turn's
    /// timing, which is skipped.
    fn system(&mut self, line: &[u8], time: Option<Timestamp>, uuid: Option<u64>) {
        let Ok(record) = serde_json::from_slice::<SystemRecord>(line) else {
            return self.unrecognised(UnrecognisedReason::Unknown, Some("system"), line, time);
        };
        match record.subtype.as_deref() {
            Some("compact_boundary") => {
                if let Some(uuid) = uuid {
                    self.compactions.insert(uuid, self.messages.len());
                }
                self.context(
                    time,
                    ContextKind::Other,
                    MessageKind::Marker(Marker {
                        kind: MarkerKind::Compaction,
                        text: None,
                    }),
                );
            }
            Some("stop_hook_summary") => {
                if record.has_output == Some(true) {
                    let text = hook_output(record);
                    self.context(
                        time,
                        ContextKind::HookOutput,
                        MessageKind::Text {
                            text,
                            images: Vec::new(),
                        },
                    );
                }
            }
            Some("turn_duration") => {}
            _ => self.unrecognised(UnrecognisedReason::Unknown, Some("system"), line, time),
        }
    }

    /// Flags the messages of each abandoned attempt (D-55).
    ///
    /// The active path is the chain from the last record read that has a
    /// `uuid` back to the root, crossing a compaction boundary through its
    /// `logicalParentUuid`. A record off that path is abandoned when its
    /// branch begins with a prompt: that is a prompt rewound and asked again.
    /// A branch that begins with a tool result or a reply, such as the
    /// results of parallel tool calls, is part of the conversation and stays
    /// unflagged. A read part way through a file sees the tree from its start
    /// offset on, so an attempt abandoned after an earlier read is flagged
    /// only by a read that includes it.
    fn flag_abandoned(&mut self) {
        let count = self.nodes.len();
        let Some(leaf) = count.checked_sub(1) else {
            return;
        };
        let parent = |nodes: &[Node], i: usize| {
            nodes[i]
                .parent
                .and_then(|parent| self.node_index.get(&parent))
                .map(|&j| j as usize)
        };
        let mut on_path = vec![false; count];
        let mut at = Some(leaf);
        while let Some(i) = at {
            if on_path[i] {
                break;
            }
            on_path[i] = true;
            at = parent(&self.nodes, i);
        }
        let mut abandoned = vec![false; count];
        for i in 0..count {
            if !on_path[i] {
                abandoned[i] = match parent(&self.nodes, i) {
                    Some(j) if j < i && !on_path[j] => abandoned[j],
                    _ => self.nodes[i].prompt,
                };
            }
        }
        if !abandoned.contains(&true) {
            return;
        }
        for (message, &origin) in self.messages.iter_mut().zip(&self.origins) {
            if abandoned.get(origin as usize) == Some(&true) {
                message.abandoned = true;
            }
        }
    }
}

/// The text and images of a prompt being gathered from its blocks.
#[derive(Default)]
struct Prompt {
    texts: Vec<String>,
    images: Vec<Image>,
}

/// The fields every record shares, or why the line is not a record: it is
/// not JSON, or not an object (malformed), or its shared fields have shapes
/// the reader does not know (unknown).
fn envelope(line: &[u8]) -> Result<Envelope, UnrecognisedReason> {
    if line.trim_ascii_start().first() != Some(&b'{') {
        return Err(UnrecognisedReason::Malformed);
    }
    serde_json::from_slice::<Envelope>(line).map_err(|_| {
        match serde_json::from_slice::<IgnoredAny>(line) {
            Ok(_) => UnrecognisedReason::Unknown,
            Err(_) => UnrecognisedReason::Malformed,
        }
    })
}

/// The sort of context `text` is, when Claude Code injected it (D-77);
/// `None` for text the person typed.
pub(super) fn context_kind(text: &str) -> Option<ContextKind> {
    let text = text.trim_start();
    if let Some(body) = text.strip_prefix(SYSTEM_REMINDER) {
        return Some(if is_hook_output(body) {
            ContextKind::HookOutput
        } else {
            ContextKind::SystemReminder
        });
    }
    INJECTED
        .iter()
        .find(|(start, _)| text.starts_with(start))
        .map(|&(_, kind)| kind)
}

/// Whether a system reminder carries a hook's output, as Claude Code words
/// it: "UserPromptSubmit hook success: …", "SessionStart:startup hook …".
fn is_hook_output(reminder: &str) -> bool {
    let mut words = reminder.split_whitespace();
    words.next().is_some()
        && words
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("hook"))
}

/// What a stop hook printed: the context it added and its errors, else why
/// it stopped the turn, else the hooks that ran.
fn hook_output(record: SystemRecord) -> String {
    let strings = |value: Option<Value>| -> Vec<String> {
        match value {
            Some(Value::Array(items)) => items
                .into_iter()
                .map(|item| match item {
                    Value::String(text) => text,
                    other => other.to_string(),
                })
                .collect(),
            Some(Value::String(text)) => vec![text],
            _ => Vec::new(),
        }
    };
    let mut lines = strings(record.hook_additional_context);
    lines.extend(strings(record.hook_errors));
    if lines.is_empty()
        && let Some(reason) = record.stop_reason.filter(|reason| !reason.is_empty())
    {
        lines.push(reason);
    }
    if lines.is_empty()
        && let Some(Value::Array(hooks)) = record.hook_infos
    {
        lines.extend(
            hooks
                .iter()
                .filter_map(|hook| hook.get("command").and_then(Value::as_str))
                .map(str::to_owned),
        );
    }
    lines.join("\n")
}

/// A reply's token counts by type (D-106); `None` when its usage is not an
/// object.
fn token_counts(usage: &Value) -> Option<TokenCounts> {
    let usage = usage.as_object()?;
    let count = |value: Option<&Value>| value.and_then(Value::as_u64).unwrap_or(0);
    Some(TokenCounts {
        input: count(usage.get("input_tokens")),
        cache_read: count(usage.get("cache_read_input_tokens")),
        cache_write: count(usage.get("cache_creation_input_tokens")),
        output: count(usage.get("output_tokens")),
        reasoning: count(
            usage
                .get("output_tokens_details")
                .and_then(|details| details.get("thinking_tokens")),
        ),
    })
}

/// A content block's `type`.
fn block_type(block: &Value) -> Option<&str> {
    block.get("type").and_then(Value::as_str)
}

/// Takes the string `field` out of `block`, or an empty string.
fn take_string(block: Value, field: &str) -> String {
    match block {
        Value::Object(mut block) => match block.remove(field) {
            Some(Value::String(text)) => text,
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// A short, fixed key for a record or reply id.
fn key(id: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}
