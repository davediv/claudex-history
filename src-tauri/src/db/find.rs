//! Find within a transcript (US-13, D-79): how often some text occurs in
//! each part of every message the transcript shows, collapsed content and
//! messages far off screen included, so the find bar can count every match
//! and step to each.

use std::borrow::Cow;

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::transcript::shown_query;
use super::{DbError, Index, TranscriptView, each_message};
use crate::model::{DiffLine, MarkerKind, Message, MessageKind, Source, ToolCall};

/// The part of a message a match is in, as the transcript shows it: the
/// parts behind a chip open when a match in them is stepped to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    /// session `id` from `source` as `view` shows it, in recorded order.
    /// Messages are read one at a time, so a long session is never held
    /// whole. `None` when the session is not indexed.
    pub fn transcript_find(
        &self,
        source: &Source,
        id: &str,
        view: TranscriptView,
        query: &str,
    ) -> Result<Option<Vec<FindHit>>, DbError> {
        let Some(row) = self.session_row(source, id)? else {
            return Ok(None);
        };
        let needle = query.to_lowercase();
        let mut hits = Vec::new();
        if needle.is_empty() {
            return Ok(Some(hits));
        }
        let mut statement = self.conn.prepare_cached(&shown_query(view))?;
        let mut index = 0;
        each_message(statement.query(params![row, -1, 0])?, |message| {
            for (part, texts) in searchable(&message) {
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
            index += 1;
        })?;
        Ok(Some(hits))
    }
}

/// How often `needle`, already lower case, occurs in `text`, ignoring case.
fn occurrences(text: &str, needle: &str) -> u32 {
    text.to_lowercase().matches(needle).count() as u32
}

/// The text of each part of `message` that the transcript shows, in the
/// order it shows them.
pub(super) fn searchable(message: &Message) -> Vec<(FindPart, Vec<Cow<'_, str>>)> {
    fn one(part: FindPart, text: &str) -> Vec<(FindPart, Vec<Cow<'_, str>>)> {
        vec![(part, vec![Cow::Borrowed(text)])]
    }
    match &message.kind {
        MessageKind::Text { text, .. } => one(FindPart::Text, text),
        MessageKind::Thinking { text } => one(FindPart::Thinking, text),
        MessageKind::ToolCall(call) => {
            let mut parts = vec![call_input(call)];
            if let Some(output) = &call.output {
                parts.push((FindPart::Output, vec![Cow::Borrowed(&output.text)]));
            }
            parts
        }
        MessageKind::ToolResult(result) => one(FindPart::Output, &result.output.text),
        MessageKind::Marker(marker) => match &marker.text {
            Some(text) if marker.kind == MarkerKind::Compaction => one(FindPart::Summary, text),
            Some(text) => one(FindPart::Text, text),
            None => Vec::new(),
        },
        MessageKind::Unrecognised(record) => one(FindPart::Raw, &record.raw),
    }
}

/// What a call shows for its input: the command it ran, the lines its edits
/// changed, or its input as recorded.
fn call_input(call: &ToolCall) -> (FindPart, Vec<Cow<'_, str>>) {
    if let Some(command) = &call.command {
        return (FindPart::Command, vec![Cow::Borrowed(command)]);
    }
    if !call.edits.is_empty() {
        let lines = call
            .edits
            .iter()
            .flat_map(|edit| &edit.hunks)
            .flat_map(|hunk| &hunk.lines)
            .map(|line| match line {
                DiffLine::Context(text) | DiffLine::Added(text) | DiffLine::Removed(text) => {
                    Cow::Borrowed(text.as_str())
                }
            })
            .collect();
        return (FindPart::Diff, lines);
    }
    let input = match &call.input {
        serde_json::Value::String(text) => Cow::Borrowed(text.as_str()),
        other => Cow::Owned(serde_json::to_string_pretty(other).unwrap_or_default()),
    };
    (FindPart::Input, vec![input])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{MAIN, expected, indexed_corpus};

    const CLAUDE: Source = Source::new("claudeCode");
    const CONTEXT: &str = "c1a0de00-0000-4000-8000-000000000002";
    const LARGE: &str = "c1a0de00-0000-4000-8000-000000000008";

    const CONVERSATION: TranscriptView = TranscriptView::Conversation;

    fn find(index: &Index, id: &str, view: TranscriptView, query: &str) -> Vec<FindHit> {
        index
            .transcript_find(&CLAUDE, id, view, query)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn find_counts_each_marker_phrase_where_the_corpus_planted_it() {
        let (_corpus, _data, index) = indexed_corpus();
        let markers = &expected()["markers"];
        let phrase = |key: &str| markers[key].as_str().unwrap().to_owned();
        let only = |key: &str| find(&index, MAIN, CONVERSATION, &phrase(key));
        // Only in a Bash tool output; in a thinking block, whatever its case;
        // in a command.
        assert_eq!(only("toolOutputOnly")[0].part, FindPart::Output);
        let thinking = find(
            &index,
            MAIN,
            CONVERSATION,
            &phrase("thinkingOnly").to_uppercase(),
        );
        assert_eq!(thinking[0].part, FindPart::Thinking);
        assert_eq!(only("commandOnly")[0].part, FindPart::Command);
        // Past the stored output's cut: the whole output is searched.
        let large = find(&index, LARGE, CONVERSATION, &phrase("largeLineOnly"));
        assert_eq!(large.len(), 1);
        assert_eq!(large[0].part, FindPart::Output);
        assert!(find(&index, MAIN, CONVERSATION, "no such phrase anywhere").is_empty());
        assert!(find(&index, MAIN, CONVERSATION, "").is_empty());
    }

    #[test]
    fn find_numbers_messages_as_the_transcript_pages_do() {
        let (_corpus, _data, index) = indexed_corpus();
        for view in TranscriptView::ALL {
            let page = index
                .transcript_page(&CLAUDE, CONTEXT, view, 0, 1_000)
                .unwrap()
                .unwrap();
            let hits = find(&index, CONTEXT, view, "a");
            assert!(!hits.is_empty());
            for hit in hits {
                let entry = &page.rows[hit.index as usize];
                assert_eq!(entry.message.order, hit.order);
            }
        }
    }

    #[test]
    fn find_searches_context_only_while_it_is_shown() {
        let (_corpus, _data, index) = indexed_corpus();
        assert!(find(&index, CONTEXT, CONVERSATION, "system-reminder").is_empty());
        let shown = find(
            &index,
            CONTEXT,
            TranscriptView::WithContext,
            "system-reminder",
        );
        assert!(!shown.is_empty());
        assert!(shown.iter().all(|hit| hit.part == FindPart::Text));
        // A compaction's summary is found whether or not context is shown.
        let summary = find(&index, CONTEXT, CONVERSATION, "continued from a previous");
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].part, FindPart::Summary);
    }

    #[test]
    fn find_searches_only_the_prompts_while_only_they_are_shown() {
        let (_corpus, _data, index) = indexed_corpus();
        let everywhere = find(&index, MAIN, CONVERSATION, "ranking");
        let typed = find(&index, MAIN, TranscriptView::Prompts, "ranking");
        assert!(!typed.is_empty());
        assert!(typed.len() < everywhere.len(), "the agent said it too");
        assert!(typed.iter().all(|hit| hit.part == FindPart::Text));
        // Each is one of the conversation's hits, in a message of the
        // person's, numbered by its place among the prompts.
        let orders = |hits: &[FindHit]| hits.iter().map(|hit| hit.order).collect::<Vec<_>>();
        assert!(
            orders(&typed)
                .iter()
                .all(|order| orders(&everywhere).contains(order))
        );
        assert!(typed.windows(2).all(|pair| pair[0].index < pair[1].index));
        // Nothing the agent ran is found among them.
        let markers = &expected()["markers"];
        let command = markers["commandOnly"].as_str().unwrap();
        assert!(find(&index, MAIN, TranscriptView::Prompts, command).is_empty());
    }
}
