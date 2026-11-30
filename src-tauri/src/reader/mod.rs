//! The interface every source's reader implements (D-30, D-92).
//!
//! A reader recognises its source's files in a folder, lists the sessions
//! there, and reads one session from a position into the
//! [model](crate::model). Everything that knows a file format lives behind
//! [`Reader`]; adding a source means adding a reader, as the sample reader in
//! `sample.rs` shows. [`read`] applies the rules every source shares.

pub mod claude;
pub mod codex;
mod lines;
#[cfg(test)]
mod sample;

use std::fmt;
use std::io;
use std::ops::AddAssign;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{
    Message, MessageKind, Session, Source, Timestamp, UnrecognisedReason, pair_tool_results,
};

/// Reads one source's session files into the model.
///
/// A reader never creates, changes or deletes a file in the folders it reads
/// (NFR-01), and holds no session in memory whole: it reads records one at a
/// time (NFR-11).
pub trait Reader: Send + Sync {
    /// The source it reads.
    fn source(&self) -> Source;

    /// The source's name as people know it, such as "Claude Code".
    fn name(&self) -> &str;

    /// Whether `folder` holds this source's session files, laid out as a store
    /// or flat (D-67).
    fn recognises(&self, folder: &Path) -> Result<bool, ReadError>;

    /// The sessions in `folder`, found without reading their records. Each
    /// session is listed once, the plain, newest copy winning (D-75); a file
    /// that disappears while listing is left out.
    fn list(&self, folder: &Path) -> Result<Vec<SessionFile>, ReadError>;

    /// Translates `file` from byte `offset` of its records to the end of its
    /// last complete record; an unfinished last line is left for a later read.
    ///
    /// The messages are in recorded order, with tool calls and their results
    /// as separate messages. The session describes the records read, except
    /// its kind and subagent link, which describe the whole session whatever
    /// offset it read from. A record the reader does not recognise, and a
    /// line that is not a record, become unrecognised messages, and neither
    /// stops the read (D-78, NFR-08). Callers go through [`read`].
    fn translate(&self, file: &SessionFile, offset: u64) -> Result<Translation, ReadError>;
}

/// What a reader translated from a session file, before the shared rules.
#[derive(Debug, Clone, PartialEq)]
pub struct Translation {
    /// What the records read show about the session.
    pub session: Session,
    /// The messages read, in recorded order.
    pub messages: Vec<Message>,
    /// The end of the last complete record read: where the next read starts.
    pub offset: u64,
}

/// Reads `file` with `reader` from `from`, applying the rules every source
/// shares: each tool result moves into its call, the messages are numbered on
/// from `from.next_order`, unrecognised and malformed records are counted,
/// and the session notes what the messages show.
pub fn read(
    reader: &dyn Reader,
    file: &SessionFile,
    from: Position,
) -> Result<SessionRead, ReadError> {
    let translation = reader.translate(file, from.offset)?;
    Ok(SessionRead::assemble(
        translation.session,
        translation.messages,
        from,
        translation.offset,
    ))
}

/// A session file a reader listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionFile {
    /// The source it belongs to. With `id`, the session's identity (D-75).
    pub source: Source,
    /// The source's id for the session.
    pub id: String,
    /// Where the file is.
    pub path: PathBuf,
    /// Its size on disk, in bytes.
    pub size: u64,
    /// When it was last modified.
    pub modified: Timestamp,
    /// Whether it is stored compressed; a plain copy of the same session is
    /// preferred (D-75).
    pub compressed: bool,
}

impl SessionFile {
    /// Whether this copy of a session wins over `other`, a copy of the same
    /// session found elsewhere: the plain copy over a compressed one, then
    /// the newest (D-75).
    pub fn is_preferred_to(&self, other: &SessionFile) -> bool {
        (!self.compressed, self.modified) > (!other.compressed, other.modified)
    }
}

/// Where a read of a session file starts, and where the next one resumes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    /// The byte offset into the session's records, counted in the
    /// uncompressed stream, so a file compressed or decompressed under the
    /// reader keeps its place (D-46).
    pub offset: u64,
    /// The order the next message read is given.
    pub next_order: u64,
}

impl Position {
    /// The start of a session file.
    pub const START: Position = Position {
        offset: 0,
        next_order: 0,
    };
}

/// What one read of a session file found.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRead {
    /// What the records read show about the session; successive reads fold
    /// together with [`Session::merge`].
    pub session: Session,
    /// The messages read, in recorded order.
    pub messages: Vec<Message>,
    /// Where the next read resumes.
    pub position: Position,
    /// How many records the reader could not read.
    pub report: ReadReport,
}

impl SessionRead {
    /// Applies the shared rules (see [`read`]) to a translation.
    fn assemble(mut session: Session, messages: Vec<Message>, from: Position, offset: u64) -> Self {
        // Noted before pairing, so a result's own time still counts.
        session.note_messages(&messages);
        let mut messages = pair_tool_results(messages);
        let mut report = ReadReport::default();
        let mut next_order = from.next_order;
        for message in &mut messages {
            message.order = next_order;
            next_order += 1;
            report.count(message);
        }
        Self {
            session,
            messages,
            position: Position { offset, next_order },
            report,
        }
    }
}

/// How many records a read could not read. Each one is also kept, as an
/// unrecognised message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadReport {
    /// Records that parsed but that the reader does not know (D-78).
    pub unrecognised: u64,
    /// Lines that are not well-formed records (NFR-08).
    pub malformed: u64,
}

impl ReadReport {
    fn count(&mut self, message: &Message) {
        if let MessageKind::Unrecognised(record) = &message.kind {
            match record.reason {
                UnrecognisedReason::Unknown => self.unrecognised += 1,
                UnrecognisedReason::Malformed => self.malformed += 1,
            }
        }
    }
}

impl AddAssign for ReadReport {
    fn add_assign(&mut self, other: Self) {
        self.unrecognised += other.unrecognised;
        self.malformed += other.malformed;
    }
}

/// A folder or session file that could not be read: missing, not permitted,
/// or not decodable, such as a corrupt compressed file.
#[derive(Debug)]
pub struct ReadError {
    /// The folder or file.
    pub path: PathBuf,
    /// What went wrong.
    pub error: io::Error,
}

impl ReadError {
    /// An error reading `path`.
    pub fn new(path: impl Into<PathBuf>, error: io::Error) -> Self {
        Self {
            path: path.into(),
            error,
        }
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "could not read {}: {}", self.path.display(), self.error)
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Author, ContextKind, SessionKind, TokenCounts, ToolCall, ToolName, ToolResult, ToolStatus,
        Unrecognised, Usage,
    };

    use crate::test_support::{TEST, at, output};

    fn text(author: Author, body: &str) -> Message {
        crate::test_support::text_at("10:00:00", author, body)
    }

    fn unrecognised(reason: UnrecognisedReason, raw: &str) -> Message {
        Message::new(
            None,
            Author::Context,
            MessageKind::Unrecognised(Unrecognised {
                reason,
                record_type: None,
                raw: raw.into(),
            }),
        )
    }

    #[test]
    fn assembling_a_read_pairs_and_numbers_model_messages_from_the_position() {
        let call = Message::new(
            Some(at("10:00:05")),
            Author::Agent,
            MessageKind::ToolCall(ToolCall::new(
                "call-1",
                ToolName::Command,
                "Bash",
                Some("bun test auth"),
                serde_json::json!({ "command": "bun test auth" }),
            )),
        );
        let result = Message::new(
            Some(at("10:00:09")),
            Author::Agent,
            MessageKind::ToolResult(ToolResult {
                call_id: "call-1".into(),
                output: output(ToolStatus::Succeeded, "3 pass"),
            }),
        );
        let from = Position {
            offset: 1_000,
            next_order: 5,
        };
        let read = SessionRead::assemble(
            Session::new(TEST, "s1", SessionKind::Mine),
            vec![
                text(Author::Person, "run the tests"),
                call,
                result,
                text(Author::Agent, "They pass."),
            ],
            from,
            1_800,
        );

        let orders: Vec<u64> = read.messages.iter().map(|m| m.order).collect();
        assert_eq!(orders, [5, 6, 7]);
        let MessageKind::ToolCall(call) = &read.messages[1].kind else {
            panic!("expected the tool call second");
        };
        assert_eq!(
            call.output.as_ref().map(|o| o.status),
            Some(ToolStatus::Succeeded)
        );
        assert_eq!(
            read.position,
            Position {
                offset: 1_800,
                next_order: 8
            }
        );
        assert_eq!(read.report, ReadReport::default());
        assert_eq!(
            read.session.last_active,
            Some(at("10:00:09")),
            "a result's own time counts after it moves into its call"
        );
    }

    #[test]
    fn assembling_a_read_counts_unrecognised_and_malformed_model_records() {
        let read = SessionRead::assemble(
            Session::new(TEST, "s1", SessionKind::Mine),
            vec![
                unrecognised(UnrecognisedReason::Unknown, r#"{"type":"new"}"#),
                text(Author::Person, "hello"),
                unrecognised(UnrecognisedReason::Malformed, "{not json"),
                unrecognised(UnrecognisedReason::Unknown, r#"{"type":"newer"}"#),
            ],
            Position::START,
            120,
        );
        assert_eq!(read.messages.len(), 4, "unrecognised records are kept");
        assert_eq!(
            read.report,
            ReadReport {
                unrecognised: 2,
                malformed: 1
            }
        );

        let mut total = ReadReport::default();
        total += read.report;
        total += read.report;
        assert_eq!(
            total,
            ReadReport {
                unrecognised: 4,
                malformed: 2
            }
        );
    }

    #[test]
    fn assembling_a_read_notes_what_the_messages_show_on_the_model_session() {
        let mut reminder = text(Author::Context, "<system-reminder>");
        reminder.context = Some(ContextKind::SystemReminder);
        let mut reply = text(Author::Agent, "On it.");
        reply.time = Some(at("10:03:00"));
        reply.usage = Some(Usage {
            model: Some("model-a".into()),
            tokens: TokenCounts {
                input: 12,
                output: 4,
                ..TokenCounts::default()
            },
        });
        let read = SessionRead::assemble(
            Session::new(TEST, "s1", SessionKind::Mine),
            vec![reminder, text(Author::Person, "fix the login loop"), reply],
            Position::START,
            300,
        );
        assert_eq!(read.session.title().as_deref(), Some("fix the login loop"));
        assert_eq!(read.session.started, Some(at("10:00:00")));
        assert_eq!(read.session.last_active, Some(at("10:03:00")));
        assert_eq!(read.session.models, ["model-a"]);
        assert_eq!(read.session.usage.len(), 1);
        assert_eq!(read.session.usage[0].tokens.input, 12);
    }

    #[test]
    fn successive_reads_continue_numbering_and_merge_into_one_model_session() {
        let first = SessionRead::assemble(
            Session::new(TEST, "s1", SessionKind::Mine),
            vec![text(Author::Person, "first"), text(Author::Agent, "one")],
            Position::START,
            200,
        );
        let second = SessionRead::assemble(
            Session::new(TEST, "s1", SessionKind::Mine),
            vec![text(Author::Person, "second")],
            first.position,
            260,
        );
        assert_eq!(second.messages[0].order, 2);
        assert_eq!(
            second.position,
            Position {
                offset: 260,
                next_order: 3
            }
        );

        let mut session = first.session;
        session.merge(second.session);
        assert_eq!(session.title().as_deref(), Some("first"));
    }

    #[test]
    fn a_read_error_names_the_file_for_the_model_reader() {
        let error = ReadError::new(
            "/store/s1.jsonl.zst",
            io::Error::new(io::ErrorKind::InvalidData, "corrupt frame"),
        );
        assert_eq!(
            error.to_string(),
            "could not read /store/s1.jsonl.zst: corrupt frame"
        );
        assert!(std::error::Error::source(&error).is_some());
    }
}
