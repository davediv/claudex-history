//! What diagnostics read from the index (US-44, D-96): for each session, only
//! its source, kind, state, the CLI versions that wrote it, and how many of
//! its records were not recognised or not well formed. Never a title, folder
//! or message.

use super::{DbError, Index, SessionState, from_json, from_text};
use crate::model::Source;

/// One session as diagnostics count it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTally {
    /// Its source.
    pub source: Source,
    /// Its kind, as the index stores it and the bridge names it, such as
    /// `mine`.
    pub kind: String,
    pub state: SessionState,
    /// The versions of the source's CLI that wrote it, in the order first
    /// seen.
    pub cli_versions: Vec<String>,
    /// How many of its records the reader did not recognise (NFR-08).
    pub unrecognised: u64,
    /// How many of its lines were not a well-formed record.
    pub malformed: u64,
}

impl Index {
    /// Every session the library holds, as diagnostics count it; those the
    /// person removed are not counted.
    pub fn session_tallies(&self) -> Result<Vec<SessionTally>, DbError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT source, kind, state, cli_versions, unrecognised_count, malformed_count
            FROM sessions WHERE state <> 'removed'",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(SessionTally {
                source: Source::from(row.get::<_, String>(0)?),
                kind: row.get(1)?,
                state: from_text(row.get(2)?)?,
                cli_versions: from_json(row.get(3)?)?,
                unrecognised: row.get(4)?,
                malformed: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}
