//! The Claude Code reader (API-P1-003): reads a Claude Code store into the
//! [model](crate::model), every session and subagent transcript, complete,
//! attributed and classified, and tolerant of anything it does not recognise
//! (US-02, US-04, D-78).
//!
//! **Folders.** [`ClaudeReader::list`] takes a store root, the folder
//! `CLAUDE_CONFIG_DIR` names (`~/.claude` by default), whose sessions are
//! under `projects/` (D-06, D-45). Any other folder is read as an extra
//! folder (D-67): a copy of `projects/`, one project folder, or a flat folder
//! of `<session id>.jsonl` transcripts, each with its `<session id>/`
//! folder of subagents and stored outputs beside it. Listing reads names
//! and file metadata only, never records; see `store.rs`.
//!
//! **Reading.** A transcript is read a line at a time from a byte offset
//! (NFR-11): a growing session is read on from where the last read stopped,
//! and an unfinished last line is left for a later read. What each record
//! becomes is in `translate.rs`.
//!
//! **Kind** (D-74). A transcript in a `subagents/` folder is a Subagent,
//! linked to its parent session by that folder and to the tool call that
//! started it by its `.meta.json` (D-06). Any other session's kind follows
//! the `entrypoint` of its first record that has one: [`HEADLESS`] values are
//! print-mode and SDK runs; `cli`, `claude-desktop`, `claude-vscode` and any
//! value not known are Mine.
//!
//! **Branch.** The branch a session started on: the `gitBranch` of the same
//! first record, as for the starting folder (fixtures/README.md, "Starting
//! folder"). Kind, subagent link and branch are reported for the whole
//! session whatever offset a read starts from; a read part way through a
//! file finds that first record by reading the file's start up to it.

mod records;
mod store;
mod tools;
mod translate;

#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use self::records::{Head, SubagentMeta};
use self::store::Layout;
use self::translate::Translator;
use super::lines::Lines;
use super::{ReadError, Reader, SessionFile, Translation};
use crate::model::{SessionKind, Source, SubagentLink};

/// The Claude Code reader's source.
pub const SOURCE: Source = Source::new("claudeCode");

/// The `entrypoint` values of sessions a script or another program started
/// (D-74), as Claude Code sets `CLAUDE_CODE_ENTRYPOINT`.
///
/// None of them was seen on the author's machine, where every session's
/// entrypoint is `cli` or `claude-desktop`, so they were confirmed before
/// being relied on (2026-11-30):
///
/// - `sdk-cli` is what print mode (`claude -p`) records: the CLI maps its
///   non-interactive flag (`-p`, or output that is not a terminal) to
///   `sdk-cli`, else `cli` (anthropics/claude-code issue #59105, against
///   2.1.141).
/// - `sdk-ts` and `sdk-py` are the Agent SDKs: the Python SDK sets
///   `CLAUDE_CODE_ENTRYPOINT=sdk-py` when it starts the CLI
///   (anthropics/claude-agent-sdk-python, `subprocess_cli.py`), and Claude
///   Code's own client-type table lists `sdk-ts`, `sdk-py`, `sdk-cli`,
///   `claude-vscode`, `local-agent` and `claude-desktop`
///   (anthropics/claude-code, `client-type-by-entrypoint.ts`).
/// - `claude-code-github-action` is the GitHub Action, which runs Claude
///   Code through the SDK (anthropics/claude-code-action,
///   `parse-sdk-options.ts`).
///
/// `claude-vscode` (the IDE extension) and `local-agent` are interactive
/// hosts, and are Mine like any value not listed here.
pub const HEADLESS: &[&str] = &["sdk-cli", "sdk-ts", "sdk-py", "claude-code-github-action"];

/// Reads Claude Code's session transcripts (D-06, D-08).
#[derive(Debug, Clone, Copy, Default)]
pub struct ClaudeReader;

impl Reader for ClaudeReader {
    fn source(&self) -> Source {
        SOURCE
    }

    fn name(&self) -> &str {
        super::CLAUDE_CODE.name
    }

    /// 2: records the versions of the CLI that wrote each session
    /// (FEAT-P5-003).
    fn version(&self) -> u32 {
        2
    }

    /// Whether `folder` holds a Claude Code transcript, as a store or as an
    /// extra folder (D-67); `false` when it does not exist.
    fn recognises(&self, folder: &Path) -> Result<bool, ReadError> {
        store::recognises(folder)
    }

    /// Every session and subagent transcript under `folder`, a store root
    /// or an extra folder (D-67), in path order. A subagent is listed by its
    /// agent id. A missing folder is an error.
    fn list(&self, folder: &Path) -> Result<Vec<SessionFile>, ReadError> {
        store::list(folder)
    }

    /// The store's `projects/` folder, where every session is; the rest of a
    /// store changes all the time without touching one. A folder without
    /// one, such as a flat extra folder, whole.
    fn watched(&self, store: &Path) -> PathBuf {
        store::watched(store)
    }

    /// A session's own folder but its subagents, which are sessions of
    /// their own: its stored tool results, and whatever else a later version
    /// keeps there. For a subagent, its metadata file.
    fn companions(&self, file: &SessionFile) -> Result<Vec<PathBuf>, ReadError> {
        store::companions(&file.path)
    }

    fn translate(&self, file: &SessionFile, offset: u64) -> Result<Translation, ReadError> {
        let layout = Layout::of(&file.path);
        let mut lines = Lines::open(file, offset)?;
        let start = lines.offset();
        let mut translator = Translator::new(&file.id, &layout, start == 0);
        while let Some(line) = lines.next_line()? {
            translator.line(line);
        }
        let end = lines.offset();
        drop(lines);

        let translated = translator.finish();
        let first = match start {
            0 => translated.first,
            _ => head(file, start)?.or(translated.first),
        };
        let mut session = translated.session;
        let (entrypoint, branch) =
            first.map_or((None, None), |head| (head.entrypoint, head.git_branch));
        session.kind = if layout.subagent.is_some() {
            SessionKind::Subagent
        } else {
            kind(entrypoint.as_deref())
        };
        session.branch = branch.filter(|branch| !branch.is_empty());
        session.subagent = subagent_link(&layout);
        Ok(Translation {
            session,
            messages: translated.messages,
            offset: end,
        })
    }
}

/// The kind of a top-level session started from `entrypoint` (D-74).
fn kind(entrypoint: Option<&str>) -> SessionKind {
    match entrypoint {
        Some(entrypoint) if HEADLESS.contains(&entrypoint) => SessionKind::Headless,
        _ => SessionKind::Mine,
    }
}

/// The first record before byte `before` of `file` that names what started
/// the session, read from the start of the file.
fn head(file: &SessionFile, before: u64) -> Result<Option<Head>, ReadError> {
    let mut lines = Lines::open(file, 0)?;
    while lines.offset() < before {
        let Some(line) = lines.next_line()? else {
            break;
        };
        if let Ok(head) = serde_json::from_slice::<Head>(line)
            && head.entrypoint.is_some()
        {
            return Ok(Some(head));
        }
    }
    Ok(None)
}

/// What ties a subagent transcript to its parent session (D-06): the
/// `<session id>/subagents/` folder it is in, and its metadata file. A
/// missing or unreadable metadata file leaves the call, agent type and
/// description unknown.
fn subagent_link(layout: &Layout) -> Option<SubagentLink> {
    let files = layout.subagent.as_ref()?;
    let parent_id = files.parent.clone()?;
    let meta = fs::read(&files.meta)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SubagentMeta>(&bytes).ok())
        .unwrap_or_default();
    Some(SubagentLink {
        parent_id,
        spawned_by: meta.tool_use_id,
        agent_type: meta.agent_type,
        description: meta.description,
        task: None,
    })
}
