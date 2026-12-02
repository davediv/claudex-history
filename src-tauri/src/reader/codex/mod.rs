//! The Codex reader (API-P1-004): reads a Codex store into the model.
//!
//! A store is the folder Codex calls `CODEX_HOME`: rollouts in
//! `sessions/YYYY/MM/DD/` and, once archived, in `archived_sessions/`, each
//! `rollout-<time>-<id>.jsonl` while live and `.jsonl.zst` (one zstd frame)
//! once cold (D-11, D-46, D-47). A folder of rollouts laid out any other way,
//! such as a backup, is read the same (D-67). Titles come from Codex's own
//! index files when they can be read (see `titles.rs`); everything else comes
//! from the rollouts. Nothing in the store is ever created, changed or
//! deleted (NFR-01).

mod rollout;
#[cfg(test)]
mod tests;
mod titles;
mod tools;

use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use super::lines::Lines;
use super::{
    ReadError, Reader, SessionFile, Translation, Visit, find_all, finds_any, is_folder, is_uuid,
    sorted_entries, transcript_name,
};
use crate::model::{Source, TitleCandidates};
use rollout::Rollout;
use titles::Titles;

/// The Codex reader's source.
pub const SOURCE: Source = Source::new("codex");

/// The folder of a store that holds live and cold rollouts.
const SESSIONS: &str = "sessions";

/// The folder of a store that archived rollouts move to (D-47).
const ARCHIVED_SESSIONS: &str = "archived_sessions";

/// How many folders deep a listing looks for rollouts: a store's
/// `sessions/YYYY/MM/DD/` is four, and a backup holding such a tree one more.
const MAX_DEPTH: usize = 5;

/// Reads Codex rollouts, from a store or any folder of them.
///
/// It keeps the titles of each store it reads, reloading them only when
/// Codex's index files change, and checks those files once per listing (or
/// second), so reading many sessions reads them once.
#[derive(Debug, Default)]
pub struct CodexReader {
    titles: Titles,
}

impl CodexReader {
    /// A reader that takes thread titles from the state databases in
    /// `state_folder`, for a Codex whose SQLite files were moved apart from
    /// its store (`CODEX_SQLITE_HOME`, D-45), or else from the state
    /// database inside each store it reads.
    pub fn new(state_folder: Option<PathBuf>) -> Self {
        Self {
            titles: Titles::new(state_folder),
        }
    }
}

impl Reader for CodexReader {
    fn source(&self) -> Source {
        SOURCE
    }

    fn name(&self) -> &str {
        super::CODEX.tool
    }

    /// 2: records the versions of the CLI that wrote each session
    /// (FEAT-P5-003).
    fn version(&self) -> u32 {
        2
    }

    /// Whether `folder` holds a rollout: under `sessions/` or
    /// `archived_sessions/` for a store, anywhere within it otherwise.
    fn recognises(&self, folder: &Path) -> Result<bool, ReadError> {
        if !is_folder(folder)? {
            return Ok(false);
        }
        finds_any(|visit| walk_rollouts(folder, visit))
    }

    /// The rollouts of `folder`: for a store (`CODEX_HOME`), those under
    /// `sessions/` and `archived_sessions/` (D-47); for any other folder,
    /// those anywhere within it. A session's id comes from its file name. The
    /// same id found twice is listed once: the plain file over the
    /// compressed one, then the newest (D-46, D-75), in id order. A missing
    /// folder is an error.
    ///
    /// Listing has the next read of each store check Codex's index files
    /// again, so a rename made since reaches the sessions listed (D-76).
    fn list(&self, folder: &Path) -> Result<Vec<SessionFile>, ReadError> {
        self.titles.recheck();
        let mut sessions = find_all(|visit| walk_rollouts(folder, visit))?;
        sessions.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        Ok(sessions)
    }

    /// Translates the rollout from `offset`. A read from part-way first runs
    /// through the records before `offset` without translating them, for
    /// what describes the whole session: the first line's kind and parent,
    /// and the current turn's model and running token total, so the usage
    /// read next converts to per-turn figures (D-106).
    fn translate(&self, file: &SessionFile, offset: u64) -> Result<Translation, ReadError> {
        let mut lines = Lines::open(file, 0)?;
        let mut rollout = Rollout::new(&file.id);
        while lines.advance()? {
            // Lines before `offset` were read before: they are skimmed for
            // what describes the whole session.
            if lines.line_start() < offset {
                rollout.skim(lines.line());
            } else {
                rollout.read(lines.line());
            }
        }
        let (mut session, messages) = rollout.finish();
        let titles = self.titles.of(store_of(&file.path), &file.id);
        session.titles.custom = titles.custom;
        session.titles.generated = titles.generated;
        Ok(Translation {
            session,
            messages,
            offset: lines.offset(),
        })
    }

    /// The names Codex keeps in its index files, which a rename changes
    /// without touching the rollout (D-76).
    fn titles(&self, file: &SessionFile) -> Option<TitleCandidates> {
        Some(self.titles.of(store_of(&file.path), &file.id))
    }
}

/// The store a rollout belongs to: the folder holding `sessions/` or
/// `archived_sessions/` above it, else the folder it is in.
fn store_of(rollout: &Path) -> &Path {
    let parent = rollout.parent().unwrap_or(rollout);
    if parent
        .file_name()
        .is_some_and(|name| name == ARCHIVED_SESSIONS)
        && let Some(store) = parent.parent()
    {
        return store;
    }
    // sessions/YYYY/MM/DD/rollout-….
    let mut ancestors = rollout.ancestors().skip(4);
    if let Some(sessions) = ancestors.next()
        && sessions.file_name().is_some_and(|name| name == SESSIONS)
        && let Some(store) = ancestors.next()
    {
        return store;
    }
    parent
}

/// Calls `visit` with each rollout in `folder`, in name order, until it
/// breaks: under `sessions/` and `archived_sessions/` when `folder` is a
/// store, anywhere within it otherwise.
fn walk_rollouts(folder: &Path, visit: &mut Visit<'_>) -> Result<(), ReadError> {
    let store: Vec<PathBuf> = [SESSIONS, ARCHIVED_SESSIONS]
        .iter()
        .map(|name| folder.join(name))
        .filter(|path| path.is_dir())
        .collect();
    if store.is_empty() {
        return walk(folder, 0, visit).map(|_| ());
    }
    for root in store {
        if walk(&root, 1, visit)?.is_break() {
            break;
        }
    }
    Ok(())
}

/// Calls `visit` with each rollout in `dir`, `depth` folders below the
/// folder listed. A folder or file that disappears while listing is left
/// out; symbolic links to folders are not followed.
fn walk(dir: &Path, depth: usize, visit: &mut Visit<'_>) -> Result<ControlFlow<()>, ReadError> {
    // The folder listed must be there; a subfolder may go while listing.
    for entry in sorted_entries(dir, depth == 0)? {
        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(gone) if gone.kind() == io::ErrorKind::NotFound => continue,
            Err(other) => return Err(ReadError::new(path, other)),
        };
        if file_type.is_dir() {
            if depth < MAX_DEPTH && walk(&path, depth + 1, visit)?.is_break() {
                return Ok(ControlFlow::Break(()));
            }
            continue;
        }
        let name = entry.file_name();
        let Some((id, compressed)) = name.to_str().and_then(rollout_name) else {
            continue;
        };
        let Some(file) = SessionFile::stat(SOURCE, id, path, compressed)? else {
            continue;
        };
        if visit(file).is_break() {
            return Ok(ControlFlow::Break(()));
        }
    }
    Ok(ControlFlow::Continue(()))
}

/// The session id in a rollout's file name, `rollout-<time>-<id>.jsonl` or
/// `.jsonl.zst`, and whether it is compressed. The id is the UUID that ends
/// the name; failing that, whatever follows the `YYYY-MM-DDTHH-MM-SS` time.
fn rollout_name(name: &str) -> Option<(&str, bool)> {
    let (stem, compressed) = transcript_name(name)?;
    let rest = stem.strip_prefix("rollout-")?;
    const UUID_LEN: usize = 36;
    if let Some(split) = rest.len().checked_sub(UUID_LEN + 1)
        && rest.as_bytes()[split] == b'-'
        && let Some(id) = rest.get(split + 1..)
        && is_uuid(id)
    {
        return Some((id, compressed));
    }
    const TIME_LEN: usize = "YYYY-MM-DDTHH-MM-SS".len();
    let id = rest.get(TIME_LEN + 1..)?;
    (rest.as_bytes().get(TIME_LEN) == Some(&b'-') && !id.is_empty()).then_some((id, compressed))
}
