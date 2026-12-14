//! A session's transcript as the transcript view reads it: a page of
//! messages at a time, so a 30 MB session shows its first content at once
//! (D-79, NFR-03), and what its header names.

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::{DbError, Index, SessionMarks, SessionState, read_messages, select_messages};
use crate::model::{Message, MessageKind, Source, ToolOutput};

/// The most characters of a tool's output a page carries; the rest is
/// loaded on request (D-79).
pub const OUTPUT_CAP: usize = 16 * 1024;

/// A session as the transcript's header names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SessionDetail {
    /// The source it was read from. With `id`, its identity (D-75).
    pub source: Source,
    /// The source's id for it.
    pub id: String,
    /// Its title (D-76); `None` when it has none.
    pub title: Option<String>,
    /// Its project's name, once placed in one.
    pub project: Option<String>,
    /// The git branch it started on.
    pub branch: Option<String>,
    /// Every model it used, in the order first seen.
    pub models: Vec<String>,
    /// How many of its records parsed but were not understood (D-78).
    pub unrecognised: u32,
    /// How many of its lines were not well-formed records (NFR-08).
    pub malformed: u32,
    /// Where its original file stands: a session whose source was deleted
    /// is read from the archive, and marked so (D-22).
    pub state: SessionState,
    /// Why it could not be read again, such as an archive copy that cannot
    /// be unpacked; what was read before is shown meanwhile.
    pub read_problem: Option<String>,
    /// The person's star and tags on it (US-33, US-34).
    #[serde(flatten)]
    pub marks: SessionMarks,
    /// Why Resume and Open in desktop app are off for it, by the rule they
    /// follow; `None` when they are on.
    pub resume_blocked: Option<String>,
}

/// One message of a transcript page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TranscriptEntry {
    /// The message, its tool output cut to [`OUTPUT_CAP`] characters.
    pub message: Message,
    /// How many characters the tool output holds in full, when it was cut.
    pub output_chars: Option<u64>,
}

/// A run of a session's transcript.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TranscriptPage {
    /// The messages from the offset asked for on, in recorded order, at most
    /// as many as asked for.
    pub rows: Vec<TranscriptEntry>,
    /// How many messages the transcript shows in all.
    pub total: u32,
}

/// Which of a session's messages its transcript shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum TranscriptView {
    /// The person's messages, the agent's, and the boundaries between them,
    /// such as a compaction. Injected text and unrecognised records wait for
    /// "Show context" (D-77).
    Conversation,
    /// Those and the context too: every message but the turn boundaries,
    /// which mark nothing a person reads.
    WithContext,
    /// Only what the person typed: their prompts, without the agent's
    /// replies and tool calls, so one is found among them.
    Prompts,
}

impl TranscriptView {
    /// Every view, for the tests that hold of each.
    #[cfg(test)]
    pub(super) const ALL: [Self; 3] = [Self::Conversation, Self::WithContext, Self::Prompts];
}

/// The messages of [`TranscriptView::Conversation`]. Word for word the
/// condition of the `messages_shown` index.
const WITHOUT_CONTEXT: &str = "(author <> 'context' OR kind = 'marker')
    AND coalesce(marker, '') NOT IN ('turnStarted', 'turnCompleted')";

/// The messages of [`TranscriptView::WithContext`].
const WITH_CONTEXT: &str = "coalesce(marker, '') NOT IN ('turnStarted', 'turnCompleted')";

/// The messages of [`TranscriptView::Prompts`]. Word for word the condition
/// of the `messages_typed` index.
const PROMPTS: &str = "author = 'person'";

/// The condition on the messages a transcript shows in `view`.
pub(super) fn shown(view: TranscriptView) -> &'static str {
    match view {
        TranscriptView::Conversation => WITHOUT_CONTEXT,
        TranscriptView::WithContext => WITH_CONTEXT,
        TranscriptView::Prompts => PROMPTS,
    }
}

impl Index {
    /// The session `id` from `source` as its transcript's header names it,
    /// if indexed.
    pub fn session_detail(
        &self,
        source: &Source,
        id: &str,
    ) -> Result<Option<SessionDetail>, DbError> {
        let Some(stored) = self.session(source, id)? else {
            return Ok(None);
        };
        let (project, unrecognised, malformed, read_problem) = self
            .conn
            .prepare_cached(
                "SELECT projects.name, sessions.unrecognised_count, sessions.malformed_count,
                    sessions.read_problem
                FROM sessions LEFT JOIN projects ON projects.id = sessions.project_id
                WHERE sessions.id = ?1",
            )?
            .query_row([stored.row_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?;
        let (session, state) = (stored.session, stored.state);
        Ok(Some(SessionDetail {
            title: session.title(),
            marks: self.marks(&session.source, &session.id)?,
            resume_blocked: crate::resume::blocked(
                &session.source,
                &session.id,
                session.kind,
                state,
            ),
            source: session.source,
            id: session.id,
            project,
            branch: session.branch,
            models: session.models,
            unrecognised,
            malformed,
            state,
            read_problem,
        }))
    }

    /// The messages of the session at `row` that its transcript shows
    /// without context (D-77), whole, in recorded order, but for those of
    /// the kinds `left_out` names as [`MessageKind::tag`] does: what is left
    /// out is never decoded.
    pub fn shown_messages(&self, row: i64, left_out: &[&str]) -> Result<Vec<Message>, DbError> {
        let sql = format!(
            "{} AND {} AND kind NOT IN (SELECT value FROM json_each(?2)) ORDER BY ord",
            select_messages!("WHERE session_id = ?1"),
            shown(TranscriptView::Conversation)
        );
        let mut statement = self.conn.prepare_cached(&sql)?;
        read_messages(statement.query(params![row, serde_json::to_string(left_out)?])?)
    }

    /// Where the message at `order` in the session `id` from `source` is
    /// among the messages its transcript shows in `view`: how many shown
    /// come before it. `None` when the session is not indexed.
    pub fn transcript_position(
        &self,
        source: &Source,
        id: &str,
        view: TranscriptView,
        order: u64,
    ) -> Result<Option<u32>, DbError> {
        let Some(row) = self.session_row(source, id)? else {
            return Ok(None);
        };
        let sql = format!(
            "SELECT count(*) FROM messages WHERE session_id = ?1 AND ord < ?2 AND {}",
            shown(view)
        );
        let before = self
            .conn
            .prepare_cached(&sql)?
            .query_row(params![row, order], |row| row.get(0))?;
        Ok(Some(before))
    }

    /// Up to `limit` of the messages the transcript of the session `id`
    /// from `source` shows in `view`, from `offset` on, and how many it
    /// shows in all. `None` when the session is not indexed.
    pub fn transcript_page(
        &self,
        source: &Source,
        id: &str,
        view: TranscriptView,
        offset: u32,
        limit: u32,
    ) -> Result<Option<TranscriptPage>, DbError> {
        let Some(row) = self.session_row(source, id)? else {
            return Ok(None);
        };
        let mut statement = self.conn.prepare_cached(&shown_query(view))?;
        let messages = read_messages(statement.query(params![row, limit, offset])?)?;
        let total = self
            .conn
            .prepare_cached(&format!(
                "SELECT count(*) FROM messages WHERE session_id = ?1 AND {}",
                shown(view)
            ))?
            .query_row([row], |row| row.get(0))?;
        Ok(Some(TranscriptPage {
            rows: messages.into_iter().map(cap_output).collect(),
            total,
        }))
    }

    /// The records of the session `id` from `source` that its reader could
    /// not read, in recorded order, exactly as recorded, for "View raw"
    /// (D-78). `None` when the session is not indexed.
    pub fn unrecognised_records(
        &self,
        source: &Source,
        id: &str,
    ) -> Result<Option<Vec<Message>>, DbError> {
        let Some(row) = self.session_row(source, id)? else {
            return Ok(None);
        };
        let mut statement = self.conn.prepare_cached(select_messages!(
            "WHERE session_id = ?1 AND kind = 'unrecognised' ORDER BY ord"
        ))?;
        Ok(Some(read_messages(statement.query([row])?)?))
    }

    /// The message at `order` in the session `id` from `source`, whole: its
    /// tool output uncut, for "Show all" (D-79). `None` when either is not
    /// indexed.
    pub fn transcript_message(
        &self,
        source: &Source,
        id: &str,
        order: u64,
    ) -> Result<Option<Message>, DbError> {
        let Some(row) = self.session_row(source, id)? else {
            return Ok(None);
        };
        let mut statement = self
            .conn
            .prepare_cached(select_messages!("WHERE session_id = ?1 AND ord = ?2"))?;
        let message = read_messages(statement.query(params![row, order])?)?;
        Ok(message.into_iter().next())
    }
}

/// The query for the messages a transcript shows in `view`, in recorded
/// order: the session's row is `?1`, and `?2` and `?3` limit and skip (`-1`
/// and `0` for all of them). Pages and find share it, so a match's index is
/// its message's place in the pages.
pub(super) fn shown_query(view: TranscriptView) -> String {
    format!(
        "{} AND {} ORDER BY ord LIMIT ?2 OFFSET ?3",
        select_messages!("WHERE session_id = ?1"),
        shown(view)
    )
}

/// `message` with its tool output cut to [`OUTPUT_CAP`] characters.
fn cap_output(mut message: Message) -> TranscriptEntry {
    let output: Option<&mut ToolOutput> = match &mut message.kind {
        MessageKind::ToolCall(call) => call.output.as_mut(),
        MessageKind::ToolResult(result) => Some(&mut result.output),
        _ => None,
    };
    let output_chars = output.and_then(|output| {
        // Fewer bytes than the cap means fewer characters too.
        if output.text.len() <= OUTPUT_CAP {
            return None;
        }
        let (end, _) = output.text.char_indices().nth(OUTPUT_CAP)?;
        let chars = OUTPUT_CAP + output.text[end..].chars().count();
        output.text.truncate(end);
        Some(chars as u64)
    });
    TranscriptEntry {
        message,
        output_chars,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::model::{Author, MarkerKind};
    use crate::test_support::{
        GENERATED_PROJECT, MAIN, expected_sessions, indexed_corpus, stores_at, temp_index,
        write_claude_session,
    };

    const CLAUDE: Source = Source::new("claudeCode");
    const LARGE: &str = "c1a0de00-0000-4000-8000-000000000008";

    fn page(index: &Index, id: &str, offset: u32, limit: u32) -> TranscriptPage {
        page_of(index, id, TranscriptView::Conversation, offset, limit)
    }

    fn page_of(
        index: &Index,
        id: &str,
        view: TranscriptView,
        offset: u32,
        limit: u32,
    ) -> TranscriptPage {
        index
            .transcript_page(&CLAUDE, id, view, offset, limit)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn a_messages_position_is_how_many_shown_messages_come_before_it() {
        let (_corpus, _data, index) = indexed_corpus();
        for view in TranscriptView::ALL {
            let rows = page_of(&index, MAIN, view, 0, 500).rows;
            for (at, entry) in rows.iter().enumerate() {
                let position = index
                    .transcript_position(&CLAUDE, MAIN, view, entry.message.order)
                    .unwrap();
                assert_eq!(position, Some(at as u32));
            }
        }
        assert_eq!(
            index
                .transcript_position(&CLAUDE, "nope", TranscriptView::Conversation, 0)
                .unwrap(),
            None
        );
    }

    #[test]
    fn the_prompts_view_shows_only_what_the_person_typed() {
        let (_corpus, _data, index) = indexed_corpus();
        for figure in expected_sessions(None) {
            let source = Source::from(figure["source"].as_str().unwrap().to_owned());
            let id = figure["id"].as_str().unwrap();
            let prompts = index
                .transcript_page(&source, id, TranscriptView::Prompts, 0, 1_000)
                .unwrap()
                .unwrap();
            let typed = figure["messages"]["person"].as_u64().unwrap();
            assert_eq!(prompts.total as u64, typed, "{}", figure["key"]);
            assert_eq!(prompts.rows.len() as u64, typed);
            // They are the conversation's own, in its order, with nothing
            // of the agent's or the context's between them.
            let conversation = index
                .transcript_page(&source, id, TranscriptView::Conversation, 0, 1_000)
                .unwrap()
                .unwrap();
            let persons: Vec<_> = conversation
                .rows
                .into_iter()
                .filter(|entry| entry.message.author == Author::Person)
                .collect();
            assert_eq!(prompts.rows, persons, "{}", figure["key"]);
        }
    }

    #[test]
    fn a_reply_is_placed_after_the_prompt_it_answers_in_the_prompts_view() {
        let (_corpus, _data, index) = indexed_corpus();
        let conversation = page(&index, MAIN, 0, 500).rows;
        let mut typed = 0;
        for entry in &conversation {
            let position = index
                .transcript_position(&CLAUDE, MAIN, TranscriptView::Prompts, entry.message.order)
                .unwrap();
            // How many prompts come before it: its own place, if it is one.
            assert_eq!(position, Some(typed));
            if entry.message.author == Author::Person {
                typed += 1;
            }
        }
        assert!(typed > 1, "the session holds several prompts");
    }

    #[test]
    fn a_transcript_shows_the_person_and_the_agent_in_recorded_order() {
        let (_corpus, _data, index) = indexed_corpus();
        for figure in expected_sessions(None) {
            let source = Source::from(figure["source"].as_str().unwrap().to_owned());
            let id = figure["id"].as_str().unwrap();
            let shown = figure["messages"]["person"].as_u64().unwrap()
                + figure["messages"]["agent"].as_u64().unwrap();
            let page = index
                .transcript_page(&source, id, TranscriptView::Conversation, 0, 1_000)
                .unwrap()
                .unwrap();
            // Turn boundaries are never shown: count them from the index.
            let row = index.session_row(&source, id).unwrap().unwrap();
            let turns = index
                .messages(row)
                .unwrap()
                .iter()
                .filter(|message| is_turn(&message.kind))
                .count() as u64;
            let markers = figure["messages"]["marker"].as_u64().unwrap() - turns;
            assert_eq!(page.total as u64, shown + markers, "{}", figure["key"]);
            assert_eq!(page.rows.len() as u64, shown + markers);
            assert!(page.rows.iter().all(|entry| {
                entry.message.author != Author::Context
                    || matches!(entry.message.kind, MessageKind::Marker(_))
            }));
            let all = index
                .transcript_page(&source, id, TranscriptView::WithContext, 0, 1_000)
                .unwrap()
                .unwrap();
            assert!(all.rows.iter().all(|entry| !is_turn(&entry.message.kind)));
            // With context, every message, and the malformed lines kept as
            // records to show raw (NFR-08), but the turn boundaries.
            let kept = figure["messageCount"].as_u64().unwrap()
                + figure["malformedLines"].as_u64().unwrap()
                - turns;
            assert_eq!(all.total as u64, kept, "{}", figure["key"]);
            assert!(
                page.rows
                    .windows(2)
                    .all(|pair| pair[0].message.order < pair[1].message.order)
            );
        }
    }

    fn is_turn(kind: &MessageKind) -> bool {
        matches!(kind, MessageKind::Marker(marker)
            if matches!(marker.kind, MarkerKind::TurnStarted | MarkerKind::TurnCompleted))
    }

    #[test]
    fn transcript_pages_follow_one_another() {
        let (_corpus, _data, index) = indexed_corpus();
        let whole = page(&index, MAIN, 0, 1_000);
        let mut paged = Vec::new();
        for offset in (0..whole.total).step_by(4) {
            let part = page(&index, MAIN, offset, 4);
            assert_eq!(part.total, whole.total);
            paged.extend(part.rows);
        }
        assert_eq!(paged, whole.rows);
    }

    #[test]
    fn a_transcript_cuts_a_long_tool_output_and_says_how_long_it_is() {
        let (_corpus, _data, index) = indexed_corpus();
        let page = page(&index, LARGE, 0, 100);
        let cut: Vec<_> = page
            .rows
            .iter()
            .filter(|entry| entry.output_chars.is_some())
            .collect();
        assert_eq!(cut.len(), 1);
        let MessageKind::ToolCall(call) = &cut[0].message.kind else {
            panic!("the long output is a tool call's");
        };
        let text = &call.output.as_ref().unwrap().text;
        assert_eq!(text.chars().count(), OUTPUT_CAP);
        assert!(cut[0].output_chars.unwrap() > 1_000_000);
        assert!(!text.contains("ultramarinefinch"), "the end is cut off");
    }

    #[test]
    fn a_transcript_message_arrives_whole_for_show_all() {
        let (_corpus, _data, index) = indexed_corpus();
        let cut = page(&index, LARGE, 0, 100)
            .rows
            .into_iter()
            .find(|entry| entry.output_chars.is_some())
            .unwrap();
        let whole = index
            .transcript_message(&CLAUDE, LARGE, cut.message.order)
            .unwrap()
            .unwrap();
        let MessageKind::ToolCall(call) = whole.kind else {
            panic!("the long output is a tool call's");
        };
        let text = call.output.unwrap().text;
        assert_eq!(text.chars().count() as u64, cut.output_chars.unwrap());
        assert!(text.contains("ultramarinefinch"));
        assert_eq!(
            index.transcript_message(&CLAUDE, LARGE, 9_999).unwrap(),
            None
        );
    }

    #[test]
    fn a_transcript_counts_and_serves_its_unrecognised_records_as_recorded() {
        let (_corpus, _data, index) = indexed_corpus();
        const ROBUST: &str = "c1a0de00-0000-4000-8000-000000000007";
        let detail = index.session_detail(&CLAUDE, ROBUST).unwrap().unwrap();
        assert_eq!((detail.unrecognised, detail.malformed), (1, 1));
        let records = index
            .unrecognised_records(&CLAUDE, ROBUST)
            .unwrap()
            .unwrap();
        assert_eq!(records.len(), 2);
        let MessageKind::Unrecognised(unknown) = &records[0].kind else {
            panic!("an unrecognised record");
        };
        assert_eq!(unknown.record_type.as_deref(), Some("x-fixture-unknown"));
        assert!(unknown.raw.starts_with('{'));
        let main = index.session_detail(&CLAUDE, MAIN).unwrap().unwrap();
        assert_eq!((main.unrecognised, main.malformed), (0, 0));
        assert!(
            index
                .unrecognised_records(&CLAUDE, MAIN)
                .unwrap()
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_transcript_header_names_the_session() {
        let (_corpus, _data, index) = indexed_corpus();
        let detail = index.session_detail(&CLAUDE, MAIN).unwrap().unwrap();
        assert_eq!(detail.title.as_deref(), Some("Fix search ranking"));
        assert_eq!(detail.project.as_deref(), Some("quartz-app"));
        assert_eq!(detail.branch.as_deref(), Some("main"));
        assert_eq!(detail.models, ["claude-opus-4-5-20251101"]);
        assert_eq!(
            index.session_detail(&CLAUDE, "no-such-session").unwrap(),
            None
        );
        assert_eq!(
            index
                .transcript_page(
                    &CLAUDE,
                    "no-such-session",
                    TranscriptView::Conversation,
                    0,
                    10
                )
                .unwrap(),
            None
        );
    }

    #[test]
    fn a_30_mb_transcript_serves_its_first_page_within_budget() {
        let stores = tempfile::tempdir().unwrap();
        let project = stores
            .path()
            .join("claude/projects")
            .join(GENERATED_PROJECT);
        std::fs::create_dir_all(&project).unwrap();
        let id = "c1a0de00-0000-4000-8000-0000000000c1";
        let generated = write_claude_session(&project.join(format!("{id}.jsonl")), 30 << 20);
        let (_data, mut index) = temp_index();
        let claude = stores.path().join("claude");
        let stores = stores_at(&claude, &claude.with_file_name("codex"));
        crate::test_support::run(&mut index, &stores);

        let started = Instant::now();
        let detail = index.session_detail(&CLAUDE, id).unwrap().unwrap();
        let first = page(&index, id, 0, 50);
        let elapsed = started.elapsed();
        eprintln!(
            "A {} MB transcript served its header and first page in {elapsed:?}",
            generated.bytes >> 20
        );
        assert!(detail.title.is_some());
        assert_eq!(first.rows.len(), 50);
        assert!(u64::from(first.total) >= generated.messages / 2);
        assert!(elapsed.as_millis() < 500, "{elapsed:?}");
    }
}
