//! Copying and exporting as Markdown (US-30, US-31, D-25): one message, for
//! its copy action, or a whole session — a header naming it, then each
//! message under its author — with its tool calls and thinking in or out.
//! Markdown is the only format (D-83).
//!
//! Everything the app hands out passes through [`outgoing`] last, the one
//! place that changes what leaves the app: there likely secrets are masked
//! (US-32, [`mask`]). Nothing here changes what the app keeps: the
//! transcript on screen and the archive are never touched (D-51).

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;

use chrono::{FixedOffset, Local, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::db::{DbError, FindPart, Index, SessionDetail, SubagentSummary};
use crate::model::{
    Author, ContextKind, DiffHunk, DiffLine, FileChange, FileEdit, Image, Marker, MarkerKind,
    Message, MessageKind, Session, Source, Timestamp, ToolCall, ToolName, ToolOutput, ToolResult,
    ToolStatus, Unrecognised, UnrecognisedReason,
};
use crate::reader::known;

pub mod mask;
#[cfg(test)]
mod tests;

/// What an export of a session holds besides what the person and the agent
/// said, chosen for each export (US-31, D-83).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ExportOptions {
    /// The tool calls, each with its input and output, its file edits as
    /// diffs, and the transcript of any subagent it started.
    pub tool_calls: bool,
    /// The agent's thinking.
    pub thinking: bool,
    /// Likely secrets replaced with a placeholder (US-32, D-87): on each
    /// time the dialog opens, and off only for the export it is turned off
    /// for.
    pub mask: bool,
}

/// A session as Markdown, with the name its file is proposed under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionMarkdown {
    /// The session, as it leaves the app.
    pub markdown: String,
    /// Its file's name, from its title and the day it started.
    pub file_name: String,
}

/// The offset from UTC a clock reads at a moment: the zone times are shown
/// in.
pub type Zone = fn(&Timestamp) -> FixedOffset;

/// The offset of the system's time zone at `time`, summer time included, so
/// an export reads its times as the transcript shows them; chrono reads
/// UTC where the zone cannot be told.
pub fn local(time: &Timestamp) -> FixedOffset {
    *time.with_timezone(&Local).offset()
}

/// What leaves the app, on its way out: every copied message and every
/// copied or saved session passes here last, as the Markdown it leaves as,
/// with likely secrets masked unless `mask` is off (US-32, NFR-13). What the
/// app keeps is never changed here.
pub fn outgoing(markdown: String, mask: bool) -> String {
    if !mask {
        return markdown;
    }
    match mask::mask(&markdown) {
        Cow::Borrowed(_) => markdown,
        Cow::Owned(masked) => masked,
    }
}

/// The message at `order` in the session `id` from `source` as Markdown, for
/// its copy action (US-30): what was said as written, or a tool call with its
/// input and output; context labelled as what it is, never as the person's
/// (D-77), its likely secrets masked. `None` when either is not indexed. It
/// has passed [`outgoing`].
pub fn message_markdown(
    index: &Index,
    source: &Source,
    id: &str,
    order: u64,
) -> Result<Option<String>, DbError> {
    copied(index, source, id, order, |message| {
        block(message).unwrap_or_default()
    })
}

/// The text the quick-search panel copies from the message at `order` in the
/// session `id` from `source` (US-19): that of the part `part` its hit is in
/// (see [`message_text`]), its likely secrets masked. `None` when either is
/// not indexed. It has passed [`outgoing`].
pub fn panel_copy(
    index: &Index,
    source: &Source,
    id: &str,
    order: u64,
    part: FindPart,
) -> Result<Option<String>, DbError> {
    copied(index, source, id, order, |message| {
        message_text(message, part)
    })
}

/// The message at `order` in the session `id` from `source` as `write` writes
/// it, its likely secrets masked; `None` when either is not indexed. It has
/// passed [`outgoing`].
fn copied(
    index: &Index,
    source: &Source,
    id: &str,
    order: u64,
    write: impl FnOnce(&Message) -> String,
) -> Result<Option<String>, DbError> {
    Ok(index
        .transcript_message(source, id, order)?
        .map(|message| outgoing(write(&message), true)))
}

/// The text of `message` that the part `part` shows: what was said or
/// thought; a tool call's output, command or file edits for those parts and
/// otherwise its command or input; a result's output; and anything else as
/// the JSON it crosses the bridge as.
pub fn message_text(message: &Message, part: FindPart) -> String {
    match &message.kind {
        MessageKind::Text { text, .. } | MessageKind::Thinking { text } => text.clone(),
        MessageKind::ToolCall(call) => match (part, &call.command) {
            (FindPart::Output, _) => call
                .output
                .as_ref()
                .map(|output| output.text.clone())
                .unwrap_or_default(),
            (FindPart::Command, Some(command)) => command.clone(),
            (FindPart::Diff, _) if !call.edits.is_empty() => pretty_json(&call.edits),
            (_, Some(command)) => command.clone(),
            (_, None) => pretty_json(&call.input),
        },
        MessageKind::ToolResult(result) => result.output.text.clone(),
        kind => pretty_json(kind),
    }
}

/// `value` as JSON, indented two spaces a level, as the interface writes it.
fn pretty_json(value: &impl Serialize) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

/// The session `id` from `source` as Markdown (US-31): a header with its
/// title, source, project, branch, dates and models, its times in `zone`,
/// then each message under its author, holding what `options` asks for, and
/// the name to propose for its file. Context is left out, but for the
/// markers between turns (D-77). `None` when it is not indexed. It has
/// passed [`outgoing`].
pub fn session_markdown(
    index: &Index,
    source: &Source,
    id: &str,
    options: ExportOptions,
    zone: Zone,
) -> Result<Option<SessionMarkdown>, DbError> {
    let (Some(detail), Some(stored)) = (
        index.session_detail(source, id)?,
        index.session(source, id)?,
    ) else {
        return Ok(None);
    };
    let writer = Writer {
        index,
        source,
        options,
        agent: known(source).map_or("Agent", |known| known.agent),
    };
    let mut markdown = header(&detail, &stored.session, zone);
    let body = writer.transcript(stored.row_id, id, 0, &mut vec![id.to_owned()])?;
    if !body.is_empty() {
        markdown.push_str("\n\n");
        markdown.push_str(&body);
    }
    markdown.push('\n');
    let session = &stored.session;
    let day = session
        .started
        .or(session.last_active)
        .map(|time| time.with_timezone(&zone(&time)).date_naive());
    Ok(Some(SessionMarkdown {
        markdown: outgoing(markdown, options.mask),
        file_name: file_name(detail.title.as_deref(), day),
    }))
}

/// Writes `markdown` to the file at `path`, replacing any file there: the
/// save panel asked the person first. Says why when it cannot.
pub fn save(path: &Path, markdown: &str) -> Result<(), String> {
    std::fs::write(path, markdown)
        .map_err(|error| format!("It could not be saved to {}: {error}.", path.display()))
}

/// The most characters of a title a proposed file name keeps.
const FILE_TITLE_MAX_CHARS: usize = 80;

/// The name a session's file is proposed under: its title and the day it
/// started, such as `Fix search ranking 2026-11-24.md`, without the
/// characters a file name cannot hold.
pub fn file_name(title: Option<&str>, day: Option<NaiveDate>) -> String {
    let cleaned: String = title
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    // A leading dot would hide the file.
    let kept: String = words
        .trim_start_matches(['.', ' '])
        .chars()
        .take(FILE_TITLE_MAX_CHARS)
        .collect();
    let mut name = match kept.trim_end() {
        "" => "Untitled session".to_owned(),
        kept => kept.to_owned(),
    };
    if let Some(day) = day {
        name.push_str(&format!(" {}", day.format("%Y-%m-%d")));
    }
    name.push_str(".md");
    name
}

/// The header: the session's title, then what the transcript's header names
/// and when it ran.
fn header(detail: &SessionDetail, session: &Session, zone: Zone) -> String {
    let when = |time: &Timestamp| {
        time.with_timezone(&zone(time))
            .format("%Y-%m-%d %H:%M (UTC%:z)")
            .to_string()
    };
    let models = match detail.models.len() {
        0 => None,
        1 => Some(("Model", detail.models[0].clone())),
        _ => Some(("Models", detail.models.join(", "))),
    };
    let source = known(&detail.source).map_or(detail.source.id(), |known| known.tool);
    let facts = [
        Some(("Source", source.to_owned())),
        detail.project.clone().map(|project| ("Project", project)),
        detail.branch.clone().map(|branch| ("Branch", branch)),
        session.started.as_ref().map(|time| ("Started", when(time))),
        session
            .last_active
            .as_ref()
            .map(|time| ("Last active", when(time))),
        models,
    ];
    let title = detail.title.as_deref().unwrap_or("Untitled session");
    let mut header = format!("# {title}\n");
    for (label, value) in facts.into_iter().flatten() {
        header.push_str(&format!("\n- **{label}:** {value}"));
    }
    header
}

/// Writes a session's transcript, and those of the subagents it started.
struct Writer<'a> {
    index: &'a Index,
    source: &'a Source,
    options: ExportOptions,
    /// What the session's agent is called.
    agent: &'static str,
}

impl Writer<'_> {
    /// The messages of the session at `row`, `id`, as `options` asks, each
    /// under its author: at `depth` levels inside the session exported. A
    /// rewound prompt's abandoned attempt stays in place, quoted and
    /// labelled (D-55). `path` holds the sessions being written, from the
    /// one exported down, so none is written inside itself.
    fn transcript(
        &self,
        row: i64,
        id: &str,
        depth: usize,
        path: &mut Vec<String>,
    ) -> Result<String, DbError> {
        // Context, and the kinds `options` leaves out, are never decoded.
        let mut left_out = Vec::new();
        if !self.options.thinking {
            left_out.push("thinking");
        }
        if !self.options.tool_calls {
            left_out.extend(["toolCall", "toolResult"]);
        }
        let messages: Vec<Message> = self
            .index
            .shown_messages(row, &left_out)?
            .into_iter()
            .filter(|message| self.includes(message))
            .collect();
        let subagents = if self.options.tool_calls {
            self.subagents(id)?
        } else {
            HashMap::new()
        };
        let mut parts = Vec::new();
        for run in messages.chunk_by(|a, b| a.abandoned == b.abandoned) {
            let abandoned = run[0].abandoned;
            let written = self.run(run, &subagents, depth + usize::from(abandoned), path)?;
            if written.is_empty() {
                continue;
            }
            parts.push(if abandoned {
                quoted(&format!(
                    "**Rewound attempt:** this prompt was rewound and asked again.\n\n{written}"
                ))
            } else {
                written
            });
        }
        Ok(parts.join("\n\n"))
    }

    /// Whether the export holds `message`: what the person and the agent
    /// said, the markers between turns, and the thinking and tool calls
    /// `options` asks for. Injected context never (D-77).
    fn includes(&self, message: &Message) -> bool {
        match &message.kind {
            MessageKind::Marker(marker) => !matches!(
                marker.kind,
                MarkerKind::TurnStarted | MarkerKind::TurnCompleted
            ),
            _ if message.author == Author::Context => false,
            MessageKind::Text { .. } => true,
            MessageKind::Thinking { .. } => self.options.thinking,
            MessageKind::ToolCall(_) | MessageKind::ToolResult(_) => self.options.tool_calls,
            MessageKind::Unrecognised(_) => false,
        }
    }

    /// The subagents the session `id` started, by the id of the call that
    /// spawned each.
    fn subagents(&self, id: &str) -> Result<HashMap<String, SubagentSummary>, DbError> {
        Ok(self
            .index
            .subagents(self.source, id)?
            .unwrap_or_default()
            .into_iter()
            .filter_map(|child| Some((child.call_id.clone()?, child)))
            .collect())
    }

    /// `messages`, each under its author's name where their run starts, at
    /// `depth`; a spawning call with its subagent's transcript under it.
    fn run(
        &self,
        messages: &[Message],
        subagents: &HashMap<String, SubagentSummary>,
        depth: usize,
        path: &mut Vec<String>,
    ) -> Result<String, DbError> {
        let mut blocks = Vec::new();
        let mut speaking = None;
        for message in messages {
            let Some(mut written) = block(message) else {
                continue;
            };
            if matches!(message.kind, MessageKind::Marker(_)) {
                // A boundary is no one's; whoever speaks next is named.
                blocks.push(written);
                speaking = None;
                continue;
            }
            if let MessageKind::ToolCall(call) = &message.kind
                && call.name == ToolName::Agent
            {
                written.push_str("\n\n");
                written.push_str(&match subagents.get(&call.call_id) {
                    Some(child) => self.subagent(child, depth + 1, path)?,
                    None => "*This subagent’s transcript is not in the library.*".to_owned(),
                });
            }
            if speaking != Some(message.author) {
                blocks.push(heading(depth, self.author(message.author)));
                speaking = Some(message.author);
            }
            blocks.push(written);
        }
        Ok(blocks.join("\n\n"))
    }

    /// The transcript of the subagent `child`, quoted under a label naming
    /// it, at `depth`.
    fn subagent(
        &self,
        child: &SubagentSummary,
        depth: usize,
        path: &mut Vec<String>,
    ) -> Result<String, DbError> {
        let name = [child.agent_type.as_deref(), child.description.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(": ");
        let name = if name.is_empty() { "Subagent" } else { &name };
        let mut written = format!("**Subagent transcript:** {name}");
        let row = self.index.session_row(self.source, &child.id)?;
        if let Some(row) = row.filter(|_| !path.contains(&child.id)) {
            path.push(child.id.clone());
            let body = self.transcript(row, &child.id, depth, path);
            path.pop();
            let body = body?;
            if !body.is_empty() {
                written.push_str("\n\n");
                written.push_str(&body);
            }
        }
        Ok(quoted(&written))
    }

    /// What the transcript calls `author`.
    fn author(&self, author: Author) -> &'static str {
        match author {
            Author::Person => "You",
            Author::Agent => self.agent,
            Author::Context => "Context",
        }
    }
}

/// The heading naming an author at `depth` levels inside the session
/// exported, under its title's.
fn heading(depth: usize, name: &str) -> String {
    format!("{} {name}", "#".repeat((2 + depth).min(6)))
}

/// `message` as Markdown, alone; `None` when it holds nothing to write.
fn block(message: &Message) -> Option<String> {
    let written = match &message.kind {
        MessageKind::Text { text, images } if message.author == Author::Context => {
            let mut parts = vec![
                format!("**{}**", context_label(message.context)),
                fenced("", text),
            ];
            parts.extend(images.iter().map(image));
            parts.join("\n\n")
        }
        MessageKind::Text { text, images } => {
            let text = text.trim_end();
            let mut parts: Vec<String> = Vec::new();
            if !text.is_empty() {
                parts.push(text.to_owned());
            }
            parts.extend(images.iter().map(image));
            parts.join("\n\n")
        }
        MessageKind::Thinking { text } if text.trim().is_empty() => String::new(),
        MessageKind::Thinking { text } => quoted(&format!("**Thinking**\n\n{}", text.trim_end())),
        MessageKind::ToolCall(call) => tool_call(call),
        MessageKind::ToolResult(result) => tool_result(result),
        MessageKind::Marker(marker) => self::marker(marker),
        MessageKind::Unrecognised(record) => unrecognised(record),
    };
    (!written.is_empty()).then_some(written)
}

/// What a context message is labelled as (D-77): its sort, never the
/// person.
fn context_label(kind: Option<ContextKind>) -> &'static str {
    match kind {
        Some(ContextKind::SystemReminder) => "System reminder",
        Some(ContextKind::HookOutput) => "Hook output",
        Some(ContextKind::CommandWrapper) => "Command",
        Some(ContextKind::Environment) => "Environment",
        Some(ContextKind::Developer) => "Developer message",
        Some(ContextKind::Other) | None => "Context",
    }
}

/// A tool call as its transcript chip and detail show it (US-10): the tool's
/// name and target, then the command it ran, the diff of each file it
/// changed or its input, then its output.
fn tool_call(call: &ToolCall) -> String {
    let mut parts = vec![match (&call.command, &call.target) {
        // The command follows in full.
        (None, Some(target)) => format!("**Tool call: {}** {}", call.source_name, code(target)),
        _ => format!("**Tool call: {}**", call.source_name),
    }];
    if let Some(command) = &call.command {
        parts.push("Command:".to_owned());
        parts.push(fenced("sh", command));
    } else if !call.edits.is_empty() {
        for edit in &call.edits {
            parts.push(format!("{}:", edit_label(edit)));
            let diff = diff(edit);
            if !diff.is_empty() {
                parts.push(fenced("diff", &diff));
            }
        }
    } else {
        parts.push("Input:".to_owned());
        parts.push(match &call.input {
            serde_json::Value::String(text) => fenced("", text),
            input => fenced("json", &pretty_json(input)),
        });
    }
    parts.extend(output(call.output.as_ref()));
    parts.join("\n\n")
}

/// A tool result whose call the session does not hold.
fn tool_result(result: &ToolResult) -> String {
    let mut parts = vec![format!(
        "**Result of an earlier call** {}",
        code(&result.call_id)
    )];
    parts.extend(output(Some(&result.output)));
    parts.join("\n\n")
}

/// A tool's output, whole, and whether it failed.
fn output(output: Option<&ToolOutput>) -> Vec<String> {
    let Some(output) = output else {
        return vec!["Output: *none recorded*".to_owned()];
    };
    let label = match output.status {
        ToolStatus::Succeeded => "Output:",
        ToolStatus::Failed => "Output (failed):",
    };
    if output.text.is_empty() && output.images.is_empty() {
        return vec![format!("{label} *empty*")];
    }
    let mut parts = vec![label.to_owned()];
    if !output.text.is_empty() {
        parts.push(fenced("", &output.text));
    }
    parts.extend(output.images.iter().map(image));
    parts
}

/// A changed file's path, with how it changed when it was not edited.
fn edit_label(edit: &FileEdit) -> String {
    let path = code(&edit.path);
    match &edit.change {
        FileChange::Modified => path,
        FileChange::Created => format!("{path} (created)"),
        FileChange::Deleted => format!("{path} (deleted)"),
        FileChange::Moved { to } => format!("{path} → {}", code(to)),
    }
}

/// The changed lines of `edit` as a unified diff, hunk by hunk.
fn diff(edit: &FileEdit) -> String {
    let mut lines = Vec::new();
    for hunk in &edit.hunks {
        lines.push(hunk_header(hunk));
        for line in &hunk.lines {
            lines.push(match line {
                DiffLine::Context(text) => format!(" {text}"),
                DiffLine::Added(text) => format!("+{text}"),
                DiffLine::Removed(text) => format!("-{text}"),
            });
        }
    }
    lines.join("\n")
}

/// A hunk's `@@` line: where it starts and how many lines it spans before
/// and after the change, when its source recorded where.
fn hunk_header(hunk: &DiffHunk) -> String {
    let (Some(old_start), Some(new_start)) = (hunk.old_start, hunk.new_start) else {
        return "@@".to_owned();
    };
    let count = |kept: fn(&DiffLine) -> bool| hunk.lines.iter().filter(|line| kept(line)).count();
    let before = count(|line| !matches!(line, DiffLine::Added(_)));
    let after = count(|line| !matches!(line, DiffLine::Removed(_)));
    format!("@@ -{old_start},{before} +{new_start},{after} @@")
}

/// A boundary in the session: a compaction with its summary (D-77), or a
/// turn that was stopped.
fn marker(marker: &Marker) -> String {
    let text = marker.text.as_deref().map(str::trim_end);
    match (marker.kind, text) {
        (MarkerKind::Compaction, Some(summary)) if !summary.is_empty() => {
            quoted(&format!("**Conversation compacted**\n\n{summary}"))
        }
        (MarkerKind::Compaction, _) => "*Conversation compacted.*".to_owned(),
        (MarkerKind::TurnAborted, Some(reason)) if !reason.is_empty() => {
            format!("*Turn stopped:* {reason}")
        }
        (MarkerKind::TurnAborted, _) => "*Turn stopped.*".to_owned(),
        (MarkerKind::TurnStarted, _) => "*Turn started.*".to_owned(),
        (MarkerKind::TurnCompleted, _) => "*Turn completed.*".to_owned(),
    }
}

/// A record the reader could not read, as recorded (D-78).
fn unrecognised(record: &Unrecognised) -> String {
    let label = match (record.reason, &record.record_type) {
        (UnrecognisedReason::Malformed, _) => "Malformed line".to_owned(),
        (UnrecognisedReason::Unknown, Some(kind)) => format!("Unknown record · {kind}"),
        (UnrecognisedReason::Unknown, None) => "Unknown record".to_owned(),
    };
    format!("**{label}**\n\n{}", fenced("", &record.raw))
}

/// An image, by address when it has one. One held in the session is named,
/// not written out.
fn image(image: &Image) -> String {
    match image {
        Image::Inline { media_type, .. } => format!("*[Image: {media_type}, not included]*"),
        Image::Remote { url } => format!("![Image](<{url}>)"),
    }
}

/// The longest run of `mark` in `text`.
fn longest_run(text: &str, mark: char) -> usize {
    let (mut longest, mut run) = (0, 0);
    for c in text.chars() {
        run = if c == mark { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

/// `text` in a fenced code block tagged `info`, its fence longer than any
/// run of backticks inside, so the block holds `text` whole.
fn fenced(info: &str, text: &str) -> String {
    let fence = "`".repeat(longest_run(text, '`').max(2) + 1);
    let body = text.trim_end_matches(['\n', '\r']);
    format!("{fence}{info}\n{body}\n{fence}")
}

/// `text` as inline code, its backticks longer than any run inside.
fn code(text: &str) -> String {
    let ticks = "`".repeat(longest_run(text, '`') + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{ticks}{pad}{text}{pad}{ticks}")
}

/// `markdown` as a block quote: nested under what comes before it.
fn quoted(markdown: &str) -> String {
    markdown
        .lines()
        .map(|line| {
            if line.is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
