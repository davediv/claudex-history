//! Where Claude Code keeps its sessions, found from file names alone (D-06).
//!
//! ```text
//! <store>/projects/<encoded folder>/<session id>.jsonl
//! <store>/projects/<encoded folder>/<session id>/subagents/agent-<agent id>.jsonl
//! <store>/projects/<encoded folder>/<session id>/subagents/agent-<agent id>.meta.json
//! <store>/projects/<encoded folder>/<session id>/tool-results/<tool use id>.txt
//! ```
//!
//! The encoded folder name is never decoded: it is lossy, and the real folder
//! is in the records (D-45). A session id is a UUID, which is what tells a
//! Claude Code transcript from any other `.jsonl` file, such as a Codex
//! rollout (`rollout-<time>-<id>.jsonl`). A transcript may also be stored
//! zstd-compressed, as a backup might hold it (D-46, D-75).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::SOURCE;
use crate::model::Timestamp;
use crate::reader::{ReadError, SessionFile};

/// The folder of a store that holds its sessions.
const PROJECTS: &str = "projects";

/// The folder beside a session that holds its subagent transcripts.
const SUBAGENTS: &str = "subagents";

/// The prefix of a subagent transcript's file name.
const AGENT: &str = "agent-";

/// The file names a transcript is stored under, and whether each is
/// compressed.
const TRANSCRIPT: [(&str, bool); 2] = [(".jsonl", false), (".jsonl.zst", true)];

/// Where the files that belong with one transcript are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Layout {
    /// For a subagent transcript, the id of the session it belongs to, from
    /// the `<session id>/subagents/` folder it is in.
    pub parent: Option<String>,
    /// Whether the transcript is in a `subagents/` folder (D-74).
    pub subagent: bool,
    /// For a subagent transcript, its metadata file.
    pub meta: Option<PathBuf>,
    /// The folder of the session's stored tool outputs.
    pub tool_results: PathBuf,
}

impl Layout {
    /// The layout around the transcript at `path`.
    pub fn of(path: &Path) -> Self {
        let folder = path.parent().unwrap_or(Path::new(""));
        let stem = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| transcript_stem(name).map(|(stem, _)| stem))
            .unwrap_or_default();
        if folder.file_name().is_some_and(|name| name == SUBAGENTS) {
            let session = folder.parent().unwrap_or(Path::new(""));
            Self {
                parent: session
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_owned),
                subagent: true,
                meta: Some(folder.join(format!("{stem}.meta.json"))),
                tool_results: session.join("tool-results"),
            }
        } else {
            Self {
                parent: None,
                subagent: false,
                meta: None,
                tool_results: folder.join(stem).join("tool-results"),
            }
        }
    }
}

/// The name of a transcript file without its extension, and whether it is
/// compressed; `None` for any other file.
fn transcript_stem(name: &str) -> Option<(&str, bool)> {
    TRANSCRIPT
        .iter()
        .find_map(|(extension, compressed)| Some((name.strip_suffix(extension)?, *compressed)))
}

/// Whether `id` is shaped like a Claude Code session id: a UUID in its
/// hyphenated form.
pub(super) fn is_session_id(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(index, c)| match index {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// A transcript found by name.
struct Found {
    path: PathBuf,
    id: String,
    compressed: bool,
}

/// The folders that may hold transcripts directly: the project folders of a
/// store (`<folder>/projects/*`), or for any other folder (D-67) the folder
/// itself and its subfolders, which covers a copy of `projects/`, one
/// project folder, and a flat folder of transcripts.
fn project_folders(folder: &Path) -> Result<Vec<PathBuf>, ReadError> {
    let projects = folder.join(PROJECTS);
    if projects.is_dir() {
        return subfolders(&projects);
    }
    let mut folders = subfolders(folder)?;
    folders.insert(0, folder.to_owned());
    Ok(folders)
}

/// The folders in `folder`, sorted; none when it has gone.
fn subfolders(folder: &Path) -> Result<Vec<PathBuf>, ReadError> {
    let mut folders: Vec<PathBuf> = entries(folder)?
        .into_iter()
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    Ok(folders)
}

/// The paths in `folder`, sorted; none when it has gone while listing.
fn entries(folder: &Path) -> Result<Vec<PathBuf>, ReadError> {
    let error = |error| ReadError::new(folder, error);
    let read = match fs::read_dir(folder) {
        Ok(read) => read,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(other) => return Err(error(other)),
    };
    let mut paths = Vec::new();
    for entry in read {
        paths.push(entry.map_err(error)?.path());
    }
    paths.sort();
    Ok(paths)
}

/// Calls `found` with each transcript under `folder`, in path order, until
/// it returns `false`. Only names are read.
fn walk(folder: &Path, found: &mut dyn FnMut(Found) -> bool) -> Result<(), ReadError> {
    // A missing folder, or a file, is an error, not an empty folder.
    let metadata = fs::metadata(folder).map_err(|error| ReadError::new(folder, error))?;
    if !metadata.is_dir() {
        return Err(ReadError::new(
            folder,
            io::Error::from(io::ErrorKind::NotADirectory),
        ));
    }
    for project in project_folders(folder)? {
        for path in entries(&project)? {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if let Some((id, compressed)) = transcript_stem(name)
                && is_session_id(id)
                && path.is_file()
            {
                let id = id.to_owned();
                if !found(Found {
                    path,
                    id,
                    compressed,
                }) {
                    return Ok(());
                }
            } else if is_session_id(name) && path.is_dir() {
                for path in entries(&path.join(SUBAGENTS))? {
                    let Some((id, compressed)) = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .and_then(transcript_stem)
                        .and_then(|(stem, compressed)| {
                            Some((stem.strip_prefix(AGENT)?, compressed))
                        })
                        .filter(|(id, _)| !id.is_empty())
                    else {
                        continue;
                    };
                    let id = id.to_owned();
                    if path.is_file()
                        && !found(Found {
                            path,
                            id,
                            compressed,
                        })
                    {
                        return Ok(());
                    }
                }
            }
        }
    }
    Ok(())
}

/// Whether `folder` holds a Claude Code transcript; `false` when it does not
/// exist or is not a folder.
pub(super) fn recognises(folder: &Path) -> Result<bool, ReadError> {
    let mut any = false;
    match walk(folder, &mut |_| {
        any = true;
        false
    }) {
        Ok(()) => Ok(any),
        Err(error)
            if matches!(
                error.error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) && error.path == folder =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// The transcripts under `folder`, each session once (D-75), in path order
/// with each session's subagents after it.
pub(super) fn list(folder: &Path) -> Result<Vec<SessionFile>, ReadError> {
    let mut sessions: HashMap<String, SessionFile> = HashMap::new();
    let mut failed = None;
    walk(folder, &mut |found| {
        let metadata = match fs::metadata(&found.path) {
            Ok(metadata) => metadata,
            // Gone while listing: left out.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return true,
            Err(error) => {
                failed = Some(ReadError::new(&found.path, error));
                return false;
            }
        };
        let modified = match metadata.modified() {
            Ok(modified) => Timestamp::from(modified),
            Err(error) => {
                failed = Some(ReadError::new(&found.path, error));
                return false;
            }
        };
        let file = SessionFile {
            source: SOURCE,
            id: found.id,
            path: found.path,
            size: metadata.len(),
            modified,
            compressed: found.compressed,
        };
        match sessions.entry(file.id.clone()) {
            Entry::Vacant(entry) => {
                entry.insert(file);
            }
            Entry::Occupied(mut entry) => {
                if preferred(&file, entry.get()) {
                    entry.insert(file);
                }
            }
        }
        true
    })?;
    if let Some(error) = failed {
        return Err(error);
    }
    let mut files: Vec<SessionFile> = sessions.into_values().collect();
    files.sort_by_cached_key(|file| {
        let layout = Layout::of(&file.path);
        let folder = file.path.parent().unwrap_or(Path::new(""));
        // A session's subagents follow it.
        let session = match &layout.parent {
            Some(parent) => folder.parent().unwrap_or(folder).with_file_name(parent),
            None => folder.join(&file.id),
        };
        (session, layout.subagent, file.path.clone())
    });
    Ok(files)
}

/// Whether `file` is the copy of a session to read over `other`: the plain
/// copy over a compressed one, then the newest (D-75). Ties keep the first in
/// path order.
fn preferred(file: &SessionFile, other: &SessionFile) -> bool {
    match (file.compressed, other.compressed) {
        (false, true) => true,
        (true, false) => false,
        _ => file.modified > other.modified,
    }
}
