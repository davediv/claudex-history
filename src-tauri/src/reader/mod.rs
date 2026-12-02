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

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
use std::fs::{self, DirEntry};
use std::io;
use std::ops::{AddAssign, ControlFlow};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{
    Message, MessageKind, Session, Source, Timestamp, TitleCandidates, UnrecognisedReason,
    pair_tool_results,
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
    /// or flat (D-67); `false` when it is missing or is a file.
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

    /// The titles the source keeps for a session outside its file, such as
    /// Codex's index files (D-76): they can change while the file does not.
    /// `None` when the source keeps none, so every title is in the file and
    /// comes with [`translate`](Reader::translate).
    fn titles(&self, _file: &SessionFile) -> Option<TitleCandidates> {
        None
    }

    /// The version of what this reader understands of its format, raised
    /// whenever a new version reads more of it: a session an older version
    /// read is read again, from its source or its archive copy, without the
    /// person asking (D-50, D-93).
    fn version(&self) -> u32 {
        1
    }

    /// The folder under the store or extra folder `store` whose changes mean
    /// its sessions changed: the app watches it (D-94). The whole folder by
    /// default.
    fn watched(&self, store: &Path) -> PathBuf {
        store.to_owned()
    }

    /// The files besides `file` that reading it reads, such as a Claude Code
    /// session's stored tool results, in path order: the archive keeps them
    /// with it (D-50). None by default.
    fn companions(&self, _file: &SessionFile) -> Result<Vec<PathBuf>, ReadError> {
        Ok(Vec::new())
    }
}

/// What a source the app has a reader of its own for is called (see
/// [`known`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Known {
    /// What the source is called, as people know it, such as "Claude
    /// Code".
    pub name: &'static str,
    /// Its agent, as a transcript names it and as its desktop app is
    /// called, such as "Claude".
    pub agent: &'static str,
}

/// Claude Code's names.
pub(crate) const CLAUDE_CODE: Known = Known {
    name: "Claude Code",
    agent: "Claude",
};

/// Codex's names.
pub(crate) const CODEX: Known = Known {
    name: "Codex",
    agent: "Codex",
};

/// What `source` and its agent are called: the one table the readers,
/// resuming and exporting all name a source from. `None` for a source the
/// app has no reader of its own for.
pub(crate) fn known(source: &Source) -> Option<Known> {
    match source {
        source if *source == claude::SOURCE => Some(CLAUDE_CODE),
        source if *source == codex::SOURCE => Some(CODEX),
        _ => None,
    }
}

/// What the person calls `source`: its name, or its id for a source the app
/// has no reader of its own for.
pub(crate) fn source_name(source: &Source) -> &str {
    known(source).map_or(source.id(), |known| known.name)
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
    /// The session file at `path`, as it is on disk now; `None` when it is
    /// not a file, or has gone since it was found.
    pub fn stat(
        source: Source,
        id: impl Into<String>,
        path: PathBuf,
        compressed: bool,
    ) -> Result<Option<Self>, ReadError> {
        let metadata = match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => metadata,
            Ok(_) => return Ok(None),
            Err(gone) if gone.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(other) => return Err(ReadError::new(path, other)),
        };
        let modified = metadata
            .modified()
            .map_err(|error| ReadError::new(&path, error))?;
        Ok(Some(Self {
            source,
            id: id.into(),
            path,
            size: metadata.len(),
            modified: Timestamp::from(modified),
            compressed,
        }))
    }

    /// Whether this copy of a session wins over `other`, a copy of the same
    /// session found elsewhere: the plain copy over a compressed one, then
    /// the newest (D-75).
    pub fn is_preferred_to(&self, other: &SessionFile) -> bool {
        (!self.compressed, self.modified) > (!other.compressed, other.modified)
    }
}

/// Keeps one copy of each session among `items`: the one
/// [preferred](SessionFile::is_preferred_to) (D-75). `file` finds an item's
/// session file. The kept items stay in the order each session was first
/// met.
pub fn keep_preferred<T>(
    items: impl IntoIterator<Item = T>,
    file: impl Fn(&T) -> &SessionFile,
) -> Vec<T> {
    let mut kept: Vec<T> = Vec::new();
    let mut at: HashMap<(Source, String), usize> = HashMap::new();
    for item in items {
        let found = file(&item);
        match at.entry((found.source.clone(), found.id.clone())) {
            Entry::Occupied(slot) => {
                let index = *slot.get();
                if found.is_preferred_to(file(&kept[index])) {
                    kept[index] = item;
                }
            }
            Entry::Vacant(slot) => {
                slot.insert(kept.len());
                kept.push(item);
            }
        }
    }
    kept
}

/// Called with each session file a listing finds, until it breaks.
pub type Visit<'a> = dyn FnMut(SessionFile) -> ControlFlow<()> + 'a;

/// Whether `walk`, a reader's listing, finds any session file; it stops at
/// the first.
pub fn finds_any(
    walk: impl FnOnce(&mut Visit<'_>) -> Result<(), ReadError>,
) -> Result<bool, ReadError> {
    let mut found = false;
    walk(&mut |_| {
        found = true;
        ControlFlow::Break(())
    })?;
    Ok(found)
}

/// Every session file `walk`, a reader's listing, finds, each session once
/// (D-75), in the order each session was first found.
pub fn find_all(
    walk: impl FnOnce(&mut Visit<'_>) -> Result<(), ReadError>,
) -> Result<Vec<SessionFile>, ReadError> {
    let mut found = Vec::new();
    walk(&mut |file| {
        found.push(file);
        ControlFlow::Continue(())
    })?;
    Ok(keep_preferred(found, |file| file))
}

/// Whether `folder` is a folder there to list: `false` when it is missing or
/// is a file, as [`Reader::recognises`] reports them.
pub fn is_folder(folder: &Path) -> Result<bool, ReadError> {
    match fs::metadata(folder) {
        Ok(metadata) => Ok(metadata.is_dir()),
        Err(missing)
            if matches!(
                missing.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(false)
        }
        Err(other) => Err(ReadError::new(folder, other)),
    }
}

/// The entries of `folder`, in name order. A folder that is not there is an
/// error when `required`, and otherwise has no entries, as a subfolder that
/// has gone while listing.
pub fn sorted_entries(folder: &Path, required: bool) -> Result<Vec<DirEntry>, ReadError> {
    let error = |error| ReadError::new(folder, error);
    let read = match fs::read_dir(folder) {
        Err(gone) if !required && gone.kind() == io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        read => read.map_err(error)?,
    };
    let mut entries = read.collect::<Result<Vec<_>, _>>().map_err(error)?;
    entries.sort_by_key(DirEntry::file_name);
    Ok(entries)
}

/// The string at `key` in a JSON object, if it is one.
pub fn str_at<'a>(value: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

/// A session file's name without its extension, and whether it is stored
/// compressed: `<stem>.jsonl` or `<stem>.jsonl.zst` (D-46). `None` for any
/// other file.
pub fn transcript_name(name: &str) -> Option<(&str, bool)> {
    match name.strip_suffix(".jsonl.zst") {
        Some(stem) => Some((stem, true)),
        None => Some((name.strip_suffix(".jsonl")?, false)),
    }
}

/// Whether `text` is a UUID in its usual hyphenated form, as both sources
/// name their sessions.
pub fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(index, c)| match index {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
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
        Author, ContextKind, SessionKind, TokenCounts, ToolCall, ToolName, ToolOutput, ToolResult,
        ToolStatus, Usage,
    };

    use crate::test_support::{TEST, at};

    fn text(author: Author, body: &str) -> Message {
        crate::test_support::text_at("10:00:00", author, body)
    }

    fn unrecognised(reason: UnrecognisedReason, raw: &str) -> Message {
        Message::unrecognised(None, reason, None, raw.into())
    }

    fn file(id: &str, path: &str, compressed: bool, modified: &str) -> SessionFile {
        SessionFile {
            source: TEST,
            id: id.into(),
            path: path.into(),
            size: 1,
            modified: at(modified),
            compressed,
        }
    }

    #[test]
    fn one_copy_of_each_model_session_is_kept_the_plain_newest_winning() {
        let files = vec![
            file("s1", "/a/s1.jsonl.zst", true, "10:00:09"),
            file("s2", "/a/s2.jsonl", false, "10:00:00"),
            file("s1", "/b/s1.jsonl", false, "10:00:01"),
            file("s2", "/b/s2.jsonl", false, "10:00:05"),
            file("s1", "/c/s1.jsonl", false, "10:00:00"),
        ];
        let kept: Vec<String> = keep_preferred(files, |file| file)
            .into_iter()
            .map(|file| file.path.to_string_lossy().into_owned())
            .collect();
        assert_eq!(kept, ["/b/s1.jsonl", "/b/s2.jsonl"]);
    }

    #[test]
    fn model_session_file_names_and_ids_are_recognised() {
        assert_eq!(transcript_name("s1.jsonl"), Some(("s1", false)));
        assert_eq!(transcript_name("s1.jsonl.zst"), Some(("s1", true)));
        assert_eq!(transcript_name("s1.json"), None);
        assert!(is_uuid("c1a0de00-0000-4000-8000-000000000001"));
        assert!(!is_uuid("c1a0de00-0000-4000-8000-00000000000"));
        assert!(!is_uuid("c1a0de00_0000-4000-8000-000000000001"));
        assert!(!is_uuid("g1a0de00-0000-4000-8000-000000000001"));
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
                output: ToolOutput::text(ToolStatus::Succeeded, "3 pass"),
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
