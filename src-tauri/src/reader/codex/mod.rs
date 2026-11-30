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

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use super::lines::Lines;
use super::{ReadError, Reader, SessionFile, Translation};
use crate::model::{Source, Timestamp};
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
/// Codex's index files change, so reading many sessions reads those files
/// once.
#[derive(Debug, Default)]
pub struct CodexReader {
    titles: Titles,
}

impl CodexReader {
    /// A reader that takes thread titles from the state database inside each
    /// store it reads.
    pub fn new() -> Self {
        Self::default()
    }

    /// The reader, taking thread titles from the state databases in `folder`
    /// instead, for a Codex whose SQLite files were moved apart from its
    /// store (`CODEX_SQLITE_HOME`, D-45). It applies to every folder this
    /// reader lists.
    pub fn with_state_folder(self, folder: impl Into<PathBuf>) -> Self {
        Self {
            titles: Titles::new(Some(folder.into())),
        }
    }
}

impl Reader for CodexReader {
    fn source(&self) -> Source {
        SOURCE
    }

    fn name(&self) -> &str {
        "Codex"
    }

    /// Whether `folder` holds a rollout: under `sessions/` or
    /// `archived_sessions/` for a store, anywhere within it otherwise.
    fn recognises(&self, folder: &Path) -> Result<bool, ReadError> {
        let mut found = false;
        walk_rollouts(folder, &mut |_| {
            found = true;
            ControlFlow::Break(())
        })?;
        Ok(found)
    }

    /// The rollouts of `folder`: for a store (`CODEX_HOME`), those under
    /// `sessions/` and `archived_sessions/` (D-47); for any other folder,
    /// those anywhere within it. A session's id comes from its file name. The
    /// same id found twice is listed once: the plain file over the
    /// compressed one, then the newest (D-46, D-75).
    fn list(&self, folder: &Path) -> Result<Vec<SessionFile>, ReadError> {
        let mut sessions: BTreeMap<String, SessionFile> = BTreeMap::new();
        walk_rollouts(folder, &mut |file| {
            match sessions.get(&file.id) {
                Some(kept) if !preferred(&file, kept) => {}
                _ => {
                    sessions.insert(file.id.clone(), file);
                }
            }
            ControlFlow::Continue(())
        })?;
        Ok(sessions.into_values().collect())
    }

    /// Translates the rollout from `offset`. A read from part-way first runs
    /// through the records before `offset` without translating them, for
    /// what describes the whole session: the first line's kind and parent,
    /// and the current turn's model and running token total, so the usage
    /// read next converts to per-turn figures (D-106).
    fn translate(&self, file: &SessionFile, offset: u64) -> Result<Translation, ReadError> {
        let mut lines = Lines::open(file, 0)?;
        let mut rollout = Rollout::new(SOURCE, &file.id);
        loop {
            let start = lines.offset();
            let Some(line) = lines.next_line()? else {
                break;
            };
            if start < offset {
                rollout.skim(line);
            } else {
                rollout.read(line);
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
}

/// Whether `file` is preferred over `kept`, a listing of the same session:
/// plain over compressed, then newer (D-75). On a tie the one kept stays.
fn preferred(file: &SessionFile, kept: &SessionFile) -> bool {
    (!file.compressed, file.modified) > (!kept.compressed, kept.modified)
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
fn walk_rollouts(
    folder: &Path,
    visit: &mut dyn FnMut(SessionFile) -> ControlFlow<()>,
) -> Result<(), ReadError> {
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
fn walk(
    dir: &Path,
    depth: usize,
    visit: &mut dyn FnMut(SessionFile) -> ControlFlow<()>,
) -> Result<ControlFlow<()>, ReadError> {
    let error = |error| ReadError::new(dir, error);
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(gone) if depth > 0 && gone.kind() == io::ErrorKind::NotFound => {
            return Ok(ControlFlow::Continue(()));
        }
        Err(other) => return Err(error(other)),
    };
    let mut entries = entries.collect::<Result<Vec<_>, _>>().map_err(error)?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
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
        let metadata = match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => metadata,
            Ok(_) => continue,
            Err(gone) if gone.kind() == io::ErrorKind::NotFound => continue,
            Err(other) => return Err(ReadError::new(path, other)),
        };
        let modified = metadata
            .modified()
            .map_err(|other| ReadError::new(&path, other))?;
        let file = SessionFile {
            source: SOURCE,
            id: id.to_owned(),
            path,
            size: metadata.len(),
            modified: Timestamp::from(modified),
            compressed,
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
    let (stem, compressed) = match name.strip_suffix(".jsonl.zst") {
        Some(stem) => (stem, true),
        None => (name.strip_suffix(".jsonl")?, false),
    };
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

/// Whether `text` is a UUID in its usual hyphenated form.
fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(group, len)| group.len() == len && group.bytes().all(|b| b.is_ascii_hexdigit()))
}
