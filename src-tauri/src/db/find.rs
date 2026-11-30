//! Find within a transcript (US-13, D-79): how often some text occurs in
//! each part of every message the transcript shows, collapsed content and
//! messages far off screen included, so the find bar can count every match
//! and step to each.

use rusqlite::params;
use serde::Serialize;

use super::transcript::shown;
use super::{DbError, Index, read_messages, select_messages};
use crate::model::{MarkerKind, Message, MessageKind, Source, ToolCall, ToolName};

/// The part of a message a match is in, as the transcript shows it: the
/// parts behind a chip open when a match in them is stepped to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum FindPart {
    /// What was said, or a marker's note.
    Text,
    /// The agent's reasoning, behind its chip.
    Thinking,
    /// The command a command call ran.
    Command,
    /// Any other call's input.
    Input,
    /// The lines a call's edits changed.
    Diff,
    /// What a tool returned, in full.
    Output,
    /// A compaction's summary.
    Summary,
    /// A record the reader could not read, as recorded.
    Raw,
}

/// Where some text occurs in a transcript: one part of one message, and how
/// often.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct FindHit {
    /// The message's place among those the transcript shows, as its pages
    /// number them.
    pub index: u32,
    /// The message's order in the session.
    pub order: u64,
    /// The part of it the text occurs in.
    pub part: FindPart,
    /// How often it occurs there.
    pub count: u32,
}

impl Index {
    /// Every place `query` occurs, ignoring case, in the transcript of the
    /// session `id` from `source`, shown with `context` or without, in
    /// recorded order. `None` when the session is not indexed.
    pub fn transcript_find(
        &self,
        source: &Source,
        id: &str,
        context: bool,
        query: &str,
    ) -> Result<Option<Vec<FindHit>>, DbError> {
        let Some(stored) = self.session(source, id)? else {
            return Ok(None);
        };
        let needle = query.to_lowercase();
        if needle.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let mut statement = self.conn.prepare_cached(&format!(
            "{} AND {} ORDER BY ord",
            select_messages!("WHERE session_id = ?1"),
            shown(context)
        ))?;
        let messages = read_messages(statement.query(params![stored.row_id])?)?;
        let mut hits = Vec::new();
        for (index, message) in (0..).zip(&messages) {
            for (part, texts) in searchable(message) {
                let count = texts.iter().map(|text| occurrences(text, &needle)).sum();
                if count > 0 {
                    hits.push(FindHit {
                        index,
                        order: message.order,
                        part,
                        count,
                    });
                }
            }
        }
        Ok(Some(hits))
    }
}

/// How often `needle`, already lower case, occurs in `text`, ignoring case.
fn occurrences(text: &str, needle: &str) -> u32 {
    text.to_lowercase().matches(needle).count() as u32
}

/// The text of each part of `message` that the transcript shows, in the
/// order it shows them.
fn searchable(message: &Message) -> Vec<(FindPart, Vec<String>)> {
    match &message.kind {
        MessageKind::Text { text, .. } => vec![(FindPart::Text, vec![text.clone()])],
        MessageKind::Thinking { text } => vec![(FindPart::Thinking, vec![text.clone()])],
        MessageKind::ToolCall(call) => {
            let mut parts = vec![call_input(call)];
            if let Some(output) = &call.output {
                parts.push((FindPart::Output, vec![output.text.clone()]));
            }
            parts
        }
        MessageKind::ToolResult(result) => {
            vec![(FindPart::Output, vec![result.output.text.clone()])]
        }
        MessageKind::Marker(marker) => match (marker.kind, &marker.text) {
            (MarkerKind::TurnStarted | MarkerKind::TurnCompleted, _) | (_, None) => Vec::new(),
            (MarkerKind::Compaction, Some(text)) => vec![(FindPart::Summary, vec![text.clone()])],
            (_, Some(text)) => vec![(FindPart::Text, vec![text.clone()])],
        },
        MessageKind::Unrecognised(record) => vec![(FindPart::Raw, vec![record.raw.clone()])],
    }
}

/// What a call shows for its input: the command it ran, the lines its edits
/// changed, or its input as recorded.
fn call_input(call: &ToolCall) -> (FindPart, Vec<String>) {
    if call.name == ToolName::Command
        && let Some(command) = command_of(call)
    {
        return (FindPart::Command, vec![command]);
    }
    if !call.edits.is_empty() {
        let lines = call
            .edits
            .iter()
            .flat_map(|edit| &edit.hunks)
            .flat_map(|hunk| &hunk.lines)
            .map(|line| match line {
                crate::model::DiffLine::Context(text)
                | crate::model::DiffLine::Added(text)
                | crate::model::DiffLine::Removed(text) => text.clone(),
            })
            .collect();
        return (FindPart::Diff, lines);
    }
    let input = match &call.input {
        serde_json::Value::String(text) => text.clone(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    };
    (FindPart::Input, vec![input])
}

/// The command a command call ran: Claude Code's `command`, Codex's `cmd`,
/// or the older Codex shell's argument list; else its one-line target.
fn command_of(call: &ToolCall) -> Option<String> {
    let input = call.input.as_object();
    let command = input.and_then(|input| input.get("command").or_else(|| input.get("cmd")));
    match command {
        Some(serde_json::Value::String(command)) => Some(command.clone()),
        Some(serde_json::Value::Array(parts)) => Some(
            parts
                .iter()
                .map(|part| match part {
                    serde_json::Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => call.target.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{expected, indexed_corpus};

    const CLAUDE: Source = Source::new("claudeCode");
    const MAIN: &str = "c1a0de00-0000-4000-8000-000000000001";
    const CONTEXT: &str = "c1a0de00-0000-4000-8000-000000000002";
    const LARGE: &str = "c1a0de00-0000-4000-8000-000000000008";

    fn find(index: &Index, id: &str, context: bool, query: &str) -> Vec<FindHit> {
        index
            .transcript_find(&CLAUDE, id, context, query)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn find_counts_each_marker_phrase_where_the_corpus_planted_it() {
        let (_corpus, _data, index) = indexed_corpus();
        let markers = &expected()["markers"];
        let phrase = |key: &str| markers[key].as_str().unwrap().to_owned();
        let only = |key: &str| find(&index, MAIN, false, &phrase(key));
        // Only in a Bash tool output; in a thinking block, whatever its case;
        // in a command.
        assert_eq!(only("toolOutputOnly")[0].part, FindPart::Output);
        let thinking = find(&index, MAIN, false, &phrase("thinkingOnly").to_uppercase());
        assert_eq!(thinking[0].part, FindPart::Thinking);
        assert_eq!(only("commandOnly")[0].part, FindPart::Command);
        // Past the stored output's cut: the whole output is searched.
        let large = find(&index, LARGE, false, &phrase("largeLineOnly"));
        assert_eq!(large.len(), 1);
        assert_eq!(large[0].part, FindPart::Output);
        assert!(find(&index, MAIN, false, "no such phrase anywhere").is_empty());
        assert!(find(&index, MAIN, false, "").is_empty());
    }

    #[test]
    fn find_numbers_messages_as_the_transcript_pages_do() {
        let (_corpus, _data, index) = indexed_corpus();
        for context in [false, true] {
            let page = index
                .transcript_page(&CLAUDE, CONTEXT, context, 0, 1_000)
                .unwrap()
                .unwrap();
            for hit in find(&index, CONTEXT, context, "a") {
                let entry = &page.entries[hit.index as usize];
                assert_eq!(entry.message.order, hit.order);
            }
        }
    }

    #[test]
    fn find_searches_context_only_while_it_is_shown() {
        let (_corpus, _data, index) = indexed_corpus();
        assert!(find(&index, CONTEXT, false, "system-reminder").is_empty());
        let shown = find(&index, CONTEXT, true, "system-reminder");
        assert!(!shown.is_empty());
        assert!(shown.iter().all(|hit| hit.part == FindPart::Text));
        // A compaction's summary is found whether or not context is shown.
        let summary = find(&index, CONTEXT, false, "continued from a previous");
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].part, FindPart::Summary);
    }
}
