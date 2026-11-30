//! The archive: the app's own compressed copy of every session's original
//! files, kept beside the index so a session stays readable after the vendor
//! deletes it (US-21, D-22, D-50, D-93).
//!
//! Each session's copy is one zstd-compressed tar file,
//! `<data>/archive/<source>/<session id>.tar.zst`, holding the session's
//! transcript and the files read with it — a Claude Code session's stored
//! tool results, a subagent's metadata — at their paths inside the store, so
//! the copy unpacks into a store its reader can read again (D-93), and any
//! tar can open it. A file already stored compressed is kept as it is.
//!
//! A new copy is written beside the old one and renamed over it only once
//! whole, so a write that is interrupted leaves the previous copy intact.
//! The archive only ever reads the stores (NFR-01).

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use crate::model::Source;

/// The archive's folder in the data folder.
pub const FOLDER: &str = "archive";

/// The extension of a session's copy.
const EXTENSION: &str = ".tar.zst";

/// What marks a copy still being written.
const PARTIAL: &str = ".partial";

/// The zstd level copies are written at (D-50).
const LEVEL: i32 = 3;

/// The archive in one data folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Archive {
    root: PathBuf,
}

impl Archive {
    /// The archive in the data folder `data_dir`.
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self {
            root: data_dir.join(FOLDER),
        }
    }

    /// The archive's folder.
    #[cfg(test)]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where the copy of the session `id` from `source` is, or would be.
    pub fn path(&self, source: &Source, id: &str) -> PathBuf {
        self.root
            .join(file_name(source.id()))
            .join(format!("{}{EXTENSION}", file_name(id)))
    }

    /// Whether the session `id` from `source` has a copy.
    #[cfg(test)]
    pub fn has(&self, source: &Source, id: &str) -> bool {
        self.path(source, id).is_file()
    }

    /// Makes `files`, which are in the store at `store`, the copy of the
    /// session `id` from `source`, replacing its copy only once the new one
    /// is whole. Returns the copy's size in bytes. On an error the copy
    /// before, if any, is left as it was.
    pub fn store(
        &self,
        source: &Source,
        id: &str,
        store: &Path,
        files: &[PathBuf],
    ) -> io::Result<u64> {
        let path = self.path(source, id);
        let folder = path.parent().expect("a copy is inside its source's folder");
        fs::create_dir_all(folder)?;
        let partial = partial_path(&path);
        let written = write_copy(&partial, store, files).and_then(|()| {
            let size = fs::metadata(&partial)?.len();
            fs::rename(&partial, &path)?;
            Ok(size)
        });
        if written.is_err() {
            let _ = fs::remove_file(&partial);
        }
        written
    }

    /// Unpacks the copy of the session `id` from `source` into `into`, each
    /// file at its path inside the store, and returns those paths, under
    /// `into`, in the order they were copied: the transcript first.
    pub fn extract(&self, source: &Source, id: &str, into: &Path) -> io::Result<Vec<PathBuf>> {
        let decoder = zstd::Decoder::new(File::open(self.path(source, id))?)?;
        let mut tar = tar::Archive::new(decoder);
        let mut paths = Vec::new();
        for entry in tar.entries()? {
            let mut entry = entry?;
            let inside = entry.path()?.into_owned();
            // A copy only holds paths inside its store.
            if !inside
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "The archive copy holds an unsafe path: {}",
                        inside.display()
                    ),
                ));
            }
            let target = into.join(&inside);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            entry.unpack(&target)?;
            paths.push(target);
        }
        Ok(paths)
    }

    /// How long ago the copy of the session `id` from `source` was written;
    /// `None` without one.
    pub fn age(&self, source: &Source, id: &str) -> Option<std::time::Duration> {
        let written = fs::metadata(self.path(source, id)).ok()?.modified().ok()?;
        Some(written.elapsed().unwrap_or_default())
    }

    /// Deletes the copy of the session `id` from `source`, if there is one.
    pub fn remove(&self, source: &Source, id: &str) -> io::Result<()> {
        gone_already(fs::remove_file(self.path(source, id)))
    }

    /// Deletes the copies of each session in `sessions`: every one that can
    /// be, then the first error, if one could not be.
    pub fn remove_all<'a>(
        &self,
        sessions: impl IntoIterator<Item = (&'a Source, &'a str)>,
    ) -> io::Result<()> {
        let mut first_error = None;
        for (source, id) in sessions {
            if let Err(error) = self.remove(source, id) {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// How many bytes the copies take, by source id. Copies still being
    /// written are not counted.
    pub fn sizes(&self) -> io::Result<BTreeMap<String, u64>> {
        let mut sizes = BTreeMap::new();
        for folder in entries(&self.root)? {
            if !folder.file_type()?.is_dir() {
                continue;
            }
            let mut total = 0;
            for copy in entries(&folder.path())? {
                if is_copy(&copy.file_name()) {
                    total += copy.metadata()?.len();
                }
            }
            sizes.insert(folder.file_name().to_string_lossy().into_owned(), total);
        }
        Ok(sizes)
    }

    /// Deletes every copy (D-86).
    pub fn purge(&self) -> io::Result<()> {
        gone_already(fs::remove_dir_all(&self.root))
    }

    /// Deletes what an interrupted write left behind: copies never finished.
    pub fn clean_partials(&self) -> io::Result<()> {
        for folder in entries(&self.root)? {
            if !folder.file_type()?.is_dir() {
                continue;
            }
            for entry in entries(&folder.path())? {
                if entry.file_name().to_string_lossy().contains(PARTIAL) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        Ok(())
    }
}

/// The entries of `folder`; none when it is not there.
fn entries(folder: &Path) -> io::Result<Vec<fs::DirEntry>> {
    match fs::read_dir(folder) {
        Ok(entries) => entries.collect(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn is_copy(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| name.ends_with(EXTENSION))
}

/// A name for a new copy of `path` while it is written, unique within the
/// process so two writes never share one.
fn partial_path(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut name = path.as_os_str().to_owned();
    name.push(format!(
        "{PARTIAL}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    PathBuf::from(name)
}

/// `id` as a file name: kept as it is when it is plain letters, digits,
/// dots, dashes and underscores, and does not start with a dot; otherwise
/// each other byte is written `%XX`.
fn file_name(id: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.');
    let mut name = String::with_capacity(id.len());
    for (at, byte) in id.bytes().enumerate() {
        if plain(byte) && !(at == 0 && byte == b'.') {
            name.push(byte as char);
        } else {
            name.push_str(&format!("%{byte:02X}"));
        }
    }
    name
}

/// Writes `files`, from the store at `store`, as one compressed tar at
/// `path`.
fn write_copy(path: &Path, store: &Path, files: &[PathBuf]) -> io::Result<()> {
    let encoder = zstd::Encoder::new(BufWriter::new(File::create(path)?), LEVEL)?;
    let mut tar = tar::Builder::new(encoder);
    for file in files {
        append(&mut tar, store, file)?;
    }
    tar.into_inner()?
        .finish()?
        .into_inner()
        .map_err(|error| error.into_error())?;
    Ok(())
}

/// Adds `file` to `tar` at its path inside `store`, with the size and time
/// it has now. A file that grows meanwhile is copied as it was.
fn append<W: io::Write>(tar: &mut tar::Builder<W>, store: &Path, file: &Path) -> io::Result<()> {
    let source = File::open(file)?;
    let metadata = source.metadata()?;
    let inside = file
        .strip_prefix(store)
        .ok()
        .filter(|inside| !inside.as_os_str().is_empty())
        .map_or_else(
            || PathBuf::from(file.file_name().unwrap_or_default()),
            Path::to_owned,
        );
    let mut header = tar::Header::new_gnu();
    header.set_size(metadata.len());
    header.set_mode(0o644);
    header.set_entry_type(tar::EntryType::Regular);
    let modified = metadata
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    header.set_mtime(modified);
    tar.append_data(&mut header, inside, source.take(metadata.len()))
}

/// `deleted`, a deletion that found nothing to delete counting as done.
pub(crate) fn gone_already(deleted: io::Result<()>) -> io::Result<()> {
    match deleted {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_id_becomes_a_safe_file_name() {
        assert_eq!(
            file_name("c1a0de00-0000-4000-8000-000000000001"),
            "c1a0de00-0000-4000-8000-000000000001"
        );
        assert_eq!(file_name("a/b"), "a%2Fb");
        assert_eq!(file_name(".."), "%2E.");
        assert_eq!(file_name("agent_x.1"), "agent_x.1");
    }

    #[test]
    fn an_archive_copy_unpacks_to_the_same_bytes_at_the_same_paths() {
        let store = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let transcript = store.path().join("projects/p/s.jsonl");
        let result = store.path().join("projects/p/s/tool-results/t.txt");
        fs::create_dir_all(result.parent().unwrap()).unwrap();
        fs::write(&transcript, "{\"a\":1}\n").unwrap();
        fs::write(&result, vec![7u8; 100_000]).unwrap();

        let archive = Archive::in_data_dir(data.path());
        let source = Source::new("test");
        let size = archive
            .store(
                &source,
                "s",
                store.path(),
                &[transcript.clone(), result.clone()],
            )
            .unwrap();
        assert!(size > 0 && size < 100_000, "compressed: {size}");
        assert_eq!(archive.sizes().unwrap()["test"], size);

        let out = tempfile::tempdir().unwrap();
        let paths = archive.extract(&source, "s", out.path()).unwrap();
        assert_eq!(
            paths,
            [
                out.path().join("projects/p/s.jsonl"),
                out.path().join("projects/p/s/tool-results/t.txt")
            ]
        );
        assert_eq!(fs::read(&paths[0]).unwrap(), fs::read(&transcript).unwrap());
        assert_eq!(fs::read(&paths[1]).unwrap(), fs::read(&result).unwrap());
    }

    #[test]
    fn an_interrupted_write_leaves_the_previous_copy_intact() {
        let store = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let transcript = store.path().join("s.jsonl");
        fs::write(&transcript, "first\n").unwrap();
        let archive = Archive::in_data_dir(data.path());
        let source = Source::new("test");
        archive
            .store(
                &source,
                "s",
                store.path(),
                std::slice::from_ref(&transcript),
            )
            .unwrap();
        let before = fs::read(archive.path(&source, "s")).unwrap();

        // The second copy fails part-way: its second file cannot be read.
        fs::write(&transcript, "first\nsecond\n").unwrap();
        let gone = store.path().join("gone.txt");
        let failed = archive.store(&source, "s", store.path(), &[transcript.clone(), gone]);
        assert!(failed.is_err());
        assert_eq!(fs::read(archive.path(&source, "s")).unwrap(), before);
        let left: Vec<_> = fs::read_dir(archive.root().join("test")).unwrap().collect();
        assert_eq!(left.len(), 1, "no partial copy is left behind");

        // A partial copy a crash left is cleared, and never counted.
        let stray = partial_path(&archive.path(&source, "s"));
        fs::write(&stray, "half").unwrap();
        assert_eq!(archive.sizes().unwrap()["test"], before.len() as u64);
        archive.clean_partials().unwrap();
        assert!(!stray.exists());
        let out = tempfile::tempdir().unwrap();
        let paths = archive.extract(&source, "s", out.path()).unwrap();
        assert_eq!(fs::read(&paths[0]).unwrap(), b"first\n");
    }

    #[test]
    fn removing_a_copy_that_is_not_there_is_not_an_error() {
        let data = tempfile::tempdir().unwrap();
        let archive = Archive::in_data_dir(data.path());
        archive.remove(&Source::new("test"), "nothing").unwrap();
        assert!(archive.sizes().unwrap().is_empty());
    }
}
