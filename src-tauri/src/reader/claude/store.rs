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

use std::fs::DirEntry;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use super::SOURCE;
use crate::reader::{
    ReadError, SessionFile, Visit, find_all, finds_any, is_folder, is_uuid, sorted_entries,
    transcript_name,
};

/// The folder of a store that holds its sessions.
const PROJECTS: &str = "projects";

/// The folder beside a session that holds its subagent transcripts.
const SUBAGENTS: &str = "subagents";

/// The prefix of a subagent transcript's file name.
const AGENT: &str = "agent-";

/// Where the files that belong with one transcript are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Layout {
    /// The session's own folder, `<session id>/`, beside its transcript:
    /// it holds the session's stored tool outputs and its subagents.
    pub session_folder: PathBuf,
    /// For a transcript in a `subagents/` folder, a subagent's (D-74), the
    /// files that tie it to its parent session.
    pub subagent: Option<SubagentFiles>,
}

/// What ties a subagent transcript to its parent session (D-06).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SubagentFiles {
    /// The id of the session it belongs to: the name of the session folder
    /// its `subagents/` folder is in.
    pub parent: Option<String>,
    /// Its metadata file, `agent-<agent id>.meta.json`.
    pub meta: PathBuf,
}

impl Layout {
    /// The layout around the transcript at `path`.
    pub fn of(path: &Path) -> Self {
        let folder = path.parent().unwrap_or(Path::new(""));
        let stem = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| transcript_name(name).map(|(stem, _)| stem))
            .unwrap_or_default();
        match session_above(folder) {
            Some(session) => Self {
                session_folder: session.to_owned(),
                subagent: Some(SubagentFiles {
                    parent: session
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_owned),
                    meta: folder.join(format!("{stem}.meta.json")),
                }),
            },
            None => Self {
                session_folder: folder.join(stem),
                subagent: None,
            },
        }
    }
}

/// When `folder`, which holds a transcript, is a `subagents/` folder, the
/// session folder it is in; `None` when it holds sessions' transcripts.
fn session_above(folder: &Path) -> Option<&Path> {
    if folder.file_name()? == SUBAGENTS {
        folder.parent()
    } else {
        None
    }
}

/// The folders that may hold transcripts directly: the project folders of a
/// store (`<folder>/projects/*`), or for any other folder (D-67) the folder
/// itself and its subfolders, which covers a copy of `projects/`, one
/// project folder, and a flat folder of transcripts.
fn project_folders(folder: &Path) -> Result<Vec<PathBuf>, ReadError> {
    let projects = folder.join(PROJECTS);
    if projects.is_dir() {
        return Ok(subfolders(sorted_entries(&projects, false)?));
    }
    // The folder itself must be there: a missing folder, or a file, is an
    // error, not an empty folder.
    let mut folders = subfolders(sorted_entries(folder, true)?);
    folders.insert(0, folder.to_owned());
    Ok(folders)
}

/// The paths of the folders among `entries`, in their order.
fn subfolders(entries: Vec<DirEntry>) -> Vec<PathBuf> {
    entries
        .into_iter()
        .filter(leads_to_folder)
        .map(|entry| entry.path())
        .collect()
}

/// Whether `entry` is a folder, or a link to one.
fn leads_to_folder(entry: &DirEntry) -> bool {
    match entry.file_type() {
        Ok(file_type) if file_type.is_symlink() => entry.path().is_dir(),
        Ok(file_type) => file_type.is_dir(),
        Err(_) => false,
    }
}

/// Calls `visit` with each transcript under `folder`, in path order, until
/// it breaks. Only names and file metadata are read; a transcript that has
/// gone since it was found is left out.
fn walk(folder: &Path, visit: &mut Visit<'_>) -> Result<(), ReadError> {
    for project in project_folders(folder)? {
        // A project folder may have gone while listing.
        for entry in sorted_entries(&project, false)? {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let flow = match transcript_name(name) {
                Some((id, compressed)) if is_uuid(id) => visit_file(&entry, id, compressed, visit)?,
                _ if is_uuid(name) && leads_to_folder(&entry) => {
                    visit_subagents(&entry.path(), visit)?
                }
                _ => ControlFlow::Continue(()),
            };
            if flow.is_break() {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Calls `visit` with each subagent transcript in the `subagents/` folder
/// of the session folder `session`, by its agent id, until it breaks. A
/// session may have no `subagents/` folder, or it may have gone while
/// listing.
fn visit_subagents(session: &Path, visit: &mut Visit<'_>) -> Result<ControlFlow<()>, ReadError> {
    for entry in sorted_entries(&session.join(SUBAGENTS), false)? {
        let name = entry.file_name();
        let Some((id, compressed)) = name
            .to_str()
            .and_then(transcript_name)
            .and_then(|(stem, compressed)| Some((stem.strip_prefix(AGENT)?, compressed)))
            .filter(|(id, _)| !id.is_empty())
        else {
            continue;
        };
        if visit_file(&entry, id, compressed, visit)?.is_break() {
            return Ok(ControlFlow::Break(()));
        }
    }
    Ok(ControlFlow::Continue(()))
}

/// Calls `visit` with the transcript `entry` as session `id`, unless it is
/// not a file or has gone.
fn visit_file(
    entry: &DirEntry,
    id: &str,
    compressed: bool,
    visit: &mut Visit<'_>,
) -> Result<ControlFlow<()>, ReadError> {
    let Some(file) = SessionFile::stat(SOURCE, id, entry.path(), compressed)? else {
        return Ok(ControlFlow::Continue(()));
    };
    Ok(visit(file))
}

/// Whether `folder` holds a Claude Code transcript; `false` when it does not
/// exist or is not a folder.
pub(super) fn recognises(folder: &Path) -> Result<bool, ReadError> {
    if !is_folder(folder)? {
        return Ok(false);
    }
    finds_any(|visit| walk(folder, visit))
}

/// The folder whose changes mean the sessions under `folder` changed: its
/// `projects/` folder when it is a store, else the folder itself.
pub(super) fn watched(folder: &Path) -> PathBuf {
    let projects = folder.join(PROJECTS);
    if projects.is_dir() {
        projects
    } else {
        folder.to_owned()
    }
}

/// The files read with the transcript at `path`: for a session, every
/// file in its own folder but its `subagents/` folder, whose transcripts are
/// sessions of their own; for a subagent, its metadata file. In path order;
/// a file that has gone is left out.
pub(super) fn companions(path: &Path) -> Result<Vec<PathBuf>, ReadError> {
    let layout = Layout::of(path);
    if let Some(subagent) = layout.subagent {
        return Ok(Vec::from_iter(
            subagent.meta.is_file().then_some(subagent.meta),
        ));
    }
    let session = layout.session_folder;
    let mut files = Vec::new();
    let mut folders = vec![session.clone()];
    while let Some(folder) = folders.pop() {
        for entry in sorted_entries(&folder, false)? {
            let path = entry.path();
            if leads_to_folder(&entry) {
                if !(folder == session && entry.file_name() == SUBAGENTS) {
                    folders.push(path);
                }
            } else if path.is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The transcripts under `folder`, each session once (D-75), in path order
/// with each session's subagents after it: by session folder
/// (`<project>/<session id>`), each session before its subagents, then by
/// path.
pub(super) fn list(folder: &Path) -> Result<Vec<SessionFile>, ReadError> {
    let mut files = find_all(|visit| walk(folder, visit))?;
    files.sort_by_cached_key(|file| {
        let layout = Layout::of(&file.path);
        (
            layout.session_folder,
            layout.subagent.is_some(),
            file.path.clone(),
        )
    });
    Ok(files)
}
