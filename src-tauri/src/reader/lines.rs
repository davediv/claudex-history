//! Reads a session file's records one line at a time from a byte offset,
//! whether the file is stored plain or zstd-compressed (D-46, NFR-11).
//!
//! Only the line being read is held in memory, so a large session never sits
//! in memory whole. Offsets count bytes of the uncompressed records, so a file
//! compressed or decompressed under a reader keeps its place. A last line with
//! no line ending yet is still being written: it is left unread, and the
//! offset stays before it until a later read finds it complete.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::{ReadError, SessionFile};

/// How much of a file is read from disk at a time.
const READ_BUFFER: usize = 64 * 1024;

/// A line buffer that grew past this for an unusually long line is released
/// after it, so that line does not keep its memory for the rest of the file;
/// up to this, it is kept, so a run of long lines does not regrow it each
/// time.
const KEEP_CAPACITY: usize = 4 * 1024 * 1024;

/// The complete lines of a session file, from a byte offset.
pub struct Lines {
    path: PathBuf,
    input: BufReader<Box<dyn Read + Send>>,
    line: Vec<u8>,
    /// Where the line last returned starts.
    start: u64,
    offset: u64,
    done: bool,
}

impl Lines {
    /// Opens a listed session file at byte `offset` of its records.
    pub fn open(file: &SessionFile, offset: u64) -> Result<Self, ReadError> {
        Self::open_path(&file.path, file.compressed, offset)
    }

    /// Opens the file at `path`, zstd-compressed when `compressed`, at byte
    /// `offset` of its records. An offset past the end of the records starts
    /// at their end.
    pub fn open_path(path: &Path, compressed: bool, offset: u64) -> Result<Self, ReadError> {
        let error = |error| ReadError::new(path, error);
        let mut file = File::open(path).map_err(error)?;
        let (input, offset): (Box<dyn Read + Send>, u64) = if compressed {
            let mut decoder = zstd::Decoder::new(file).map_err(error)?;
            // A compressed stream cannot seek: decode up to the offset.
            let skipped =
                io::copy(&mut (&mut decoder).take(offset), &mut io::sink()).map_err(error)?;
            (Box::new(decoder), skipped)
        } else {
            let start = offset.min(file.metadata().map_err(error)?.len());
            file.seek(SeekFrom::Start(start)).map_err(error)?;
            (Box::new(file), start)
        };
        Ok(Self {
            path: path.to_owned(),
            input: BufReader::with_capacity(READ_BUFFER, input),
            line: Vec::new(),
            start: offset,
            offset,
            done: false,
        })
    }

    /// The next complete, non-blank line, without its line ending; `None`
    /// once the complete lines are read. An unfinished last line is not
    /// returned and [`offset`](Self::offset) stays before it.
    ///
    /// An error means the file could not be read or decoded past this point,
    /// such as a corrupt or truncated compressed file.
    pub fn next_line(&mut self) -> Result<Option<&[u8]>, ReadError> {
        Ok(self.advance()?.then(|| self.line()))
    }

    /// Moves to the next complete, non-blank line, as
    /// [`next_line`](Self::next_line) does; `false` once the complete lines
    /// are read. [`line`](Self::line) and [`line_start`](Self::line_start)
    /// then describe it.
    pub fn advance(&mut self) -> Result<bool, ReadError> {
        loop {
            if self.done {
                return Ok(false);
            }
            if self.line.capacity() > KEEP_CAPACITY {
                self.line = Vec::new();
            }
            self.line.clear();
            self.start = self.offset;
            let read = self
                .input
                .read_until(b'\n', &mut self.line)
                .map_err(|error| ReadError::new(&self.path, error))?;
            if read == 0 || self.line.last() != Some(&b'\n') {
                self.done = true;
                return Ok(false);
            }
            self.offset += read as u64;
            if !self.line.iter().all(u8::is_ascii_whitespace) {
                return Ok(true);
            }
        }
    }

    /// The line [`advance`](Self::advance) moved to, without its line ending.
    pub fn line(&self) -> &[u8] {
        without_line_ending(&self.line)
    }

    /// The end of the last complete line read: where the next read starts.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Where the line [`next_line`](Self::next_line) last returned starts,
    /// after any blank lines before it.
    pub fn line_start(&self) -> u64 {
        self.start
    }
}

fn without_line_ending(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// Every line `lines` returns, with the offset after each.
    fn all(lines: &mut Lines) -> Vec<(String, u64)> {
        let mut read = Vec::new();
        while let Some(line) = lines.next_line().unwrap() {
            let line = String::from_utf8(line.to_vec()).unwrap();
            read.push((line, lines.offset()));
        }
        read
    }

    fn plain(dir: &Path, contents: &[u8]) -> PathBuf {
        let path = dir.join("s1.jsonl");
        fs::write(&path, contents).unwrap();
        path
    }

    fn compressed(dir: &Path, contents: &[u8]) -> PathBuf {
        let path = dir.join("s1.jsonl.zst");
        fs::write(&path, zstd::encode_all(contents, 3).unwrap()).unwrap();
        path
    }

    const RECORDS: &[u8] = b"{\"a\":1}\n\n  \r\n{\"b\":2}\r\n{\"c\":3}\n";

    #[test]
    fn session_lines_are_read_whole_with_the_offset_after_each_and_blank_lines_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let mut lines = Lines::open_path(&plain(dir.path(), RECORDS), false, 0).unwrap();
        assert_eq!(
            all(&mut lines),
            [
                (r#"{"a":1}"#.to_owned(), 8),
                (r#"{"b":2}"#.to_owned(), 22),
                (r#"{"c":3}"#.to_owned(), 30),
            ]
        );
        assert_eq!(lines.offset(), 30);
        assert_eq!(lines.next_line().unwrap(), None, "the end stays the end");
    }

    #[test]
    fn a_session_line_after_blank_lines_starts_after_them() {
        let dir = tempfile::tempdir().unwrap();
        let mut lines = Lines::open_path(&plain(dir.path(), RECORDS), false, 0).unwrap();
        lines.next_line().unwrap();
        assert_eq!(lines.line_start(), 0);
        lines.next_line().unwrap();
        assert_eq!(lines.line_start(), 13, "after the blank lines it skipped");
        assert_eq!(lines.offset(), 22);
    }

    #[test]
    fn session_lines_resume_from_an_offset() {
        let dir = tempfile::tempdir().unwrap();
        let path = plain(dir.path(), RECORDS);
        let mut lines = Lines::open_path(&path, false, 22).unwrap();
        assert_eq!(all(&mut lines), [(r#"{"c":3}"#.to_owned(), 30)]);

        let past_the_end = Lines::open_path(&path, false, 1_000).unwrap();
        assert_eq!(past_the_end.offset(), 30);
    }

    #[test]
    fn an_unfinished_last_session_line_is_left_for_a_later_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = plain(dir.path(), b"{\"a\":1}\n{\"b\":");
        let mut lines = Lines::open_path(&path, false, 0).unwrap();
        assert_eq!(all(&mut lines), [(r#"{"a":1}"#.to_owned(), 8)]);
        assert_eq!(
            lines.offset(),
            8,
            "the offset stops before the unfinished line"
        );

        fs::write(&path, b"{\"a\":1}\n{\"b\":2}\n").unwrap();
        let mut later = Lines::open_path(&path, false, lines.offset()).unwrap();
        assert_eq!(all(&mut later), [(r#"{"b":2}"#.to_owned(), 16)]);
    }

    #[test]
    fn compressed_session_lines_match_plain_ones_with_uncompressed_offsets() {
        let dir = tempfile::tempdir().unwrap();
        let plain_path = plain(dir.path(), RECORDS);
        let compressed_path = compressed(dir.path(), RECORDS);
        for offset in [0, 8, 22] {
            let mut plain = Lines::open_path(&plain_path, false, offset).unwrap();
            let mut compressed = Lines::open_path(&compressed_path, true, offset).unwrap();
            assert_eq!(compressed.offset(), offset);
            assert_eq!(all(&mut compressed), all(&mut plain));
        }
        let past_the_end = Lines::open_path(&compressed_path, true, 1_000).unwrap();
        assert_eq!(past_the_end.offset(), 30);
    }

    #[test]
    fn a_truncated_compressed_session_file_is_a_read_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = compressed(dir.path(), RECORDS);
        let mut bytes = fs::read(&path).unwrap();
        bytes.truncate(bytes.len() - 4);
        fs::write(&path, bytes).unwrap();

        let mut lines = Lines::open_path(&path, true, 0).unwrap();
        let error = loop {
            match lines.next_line() {
                Ok(Some(_)) => continue,
                Ok(None) => panic!("a truncated file must not read as complete"),
                Err(error) => break error,
            }
        };
        assert_eq!(error.path, path);
        assert_eq!(error.error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_long_session_line_is_read_whole_and_its_buffer_released() {
        let dir = tempfile::tempdir().unwrap();
        let long = "x".repeat(KEEP_CAPACITY + 1);
        let contents = format!("{long}\nshort\n");
        let mut lines =
            Lines::open_path(&plain(dir.path(), contents.as_bytes()), false, 0).unwrap();
        assert_eq!(
            lines.next_line().unwrap().map(<[u8]>::len),
            Some(long.len())
        );
        assert_eq!(lines.next_line().unwrap(), Some(&b"short"[..]));
        assert!(lines.line.capacity() <= KEEP_CAPACITY);
    }

    #[test]
    fn a_missing_session_file_is_a_read_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gone.jsonl");
        let error = Lines::open_path(&path, false, 0).err().unwrap();
        assert_eq!(error.path, path);
        assert_eq!(error.error.kind(), io::ErrorKind::NotFound);
    }
}
