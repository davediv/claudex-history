//! Privacy controls: sessions the person took out of the app (US-38,
//! US-40, D-51, D-108). A removed session and its subagents leave the index,
//! and are listed in an own-data table that keeps them out of every later
//! run, relaunch and rebuild until restored.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::{DbError, Index, now_ms, to_time};
use crate::model::{Source, Timestamp, TitleCandidates};

/// A session the person removed, as settings list it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct RemovedSession {
    /// The source it came from. With `id`, its identity (D-75).
    pub source: Source,
    /// The source's id for it.
    pub id: String,
    /// Its title when it was removed.
    pub title: Option<String>,
    /// When its last record was written.
    pub last_active: Option<Timestamp>,
    /// When it was removed.
    pub removed_at: Option<Timestamp>,
    /// Whether its source file is still there to index it again from; a
    /// session whose file is gone cannot be restored (D-108).
    pub restorable: bool,
}

/// A session leaving the index as it is removed.
struct Leaving {
    id: String,
    parent: Option<String>,
    titles: TitleCandidates,
    last_active: Option<i64>,
    file: Option<String>,
}

impl Index {
    /// Takes the session `id` from `source` out of the app with its
    /// subagents: their index entries are deleted, and they are listed as
    /// removed so no run indexes them again (D-51). Returns the ids taken
    /// out, the session's first, so their archive copies can be deleted;
    /// `None` when the session is not indexed.
    pub fn remove_session(
        &mut self,
        source: &Source,
        id: &str,
    ) -> Result<Option<Vec<String>>, DbError> {
        let now = now_ms();
        let tx = self.conn.transaction()?;
        let leaving: Vec<Leaving> = tx
            .prepare(
                "SELECT session_id, parent_session_id, custom_title, generated_title,
                    first_prompt, last_active, file_path
                FROM sessions
                WHERE source = ?1 AND (session_id = ?2
                    OR (parent_session_id = ?2 AND kind = 'subagent'))
                ORDER BY session_id = ?2 DESC, session_id",
            )?
            .query_map(params![source.id(), id], |row| {
                Ok(Leaving {
                    id: row.get(0)?,
                    parent: row.get(1)?,
                    titles: TitleCandidates {
                        custom: row.get(2)?,
                        generated: row.get(3)?,
                        first_prompt: row.get(4)?,
                    },
                    last_active: row.get(5)?,
                    file: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        if leaving.first().is_none_or(|first| first.id != id) {
            return Ok(None);
        }
        let mut removed = Vec::with_capacity(leaving.len());
        for session in leaving {
            let parent = if session.id == id {
                None
            } else {
                session.parent
            };
            tx.execute(
                "INSERT INTO own_removed_sessions (source, session_id, parent_session_id, title,
                    last_active, file_path, removed_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                ON CONFLICT (source, session_id) DO UPDATE SET removed_at = excluded.removed_at",
                params![
                    source.id(),
                    session.id,
                    parent,
                    session.titles.title(),
                    session.last_active,
                    session.file,
                    now
                ],
            )?;
            tx.execute(
                "DELETE FROM sessions WHERE source = ?1 AND session_id = ?2",
                params![source.id(), session.id],
            )?;
            removed.push(session.id);
        }
        tx.commit()?;
        Ok(Some(removed))
    }

    /// The sessions the person removed, most recently removed first; their
    /// subagents go with them and are not listed.
    pub fn removed_sessions(&self) -> Result<Vec<RemovedSession>, DbError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT source, session_id, title, last_active, removed_at, file_path
            FROM own_removed_sessions WHERE parent_session_id IS NULL
            ORDER BY removed_at DESC, source, session_id",
        )?;
        let removed = statement
            .query_map([], |row| {
                let file: Option<String> = row.get(5)?;
                Ok(RemovedSession {
                    source: Source::from(row.get::<_, String>(0)?),
                    id: row.get(1)?,
                    title: row.get(2)?,
                    last_active: to_time(row.get(3)?),
                    removed_at: to_time(row.get(4)?),
                    restorable: file.is_some_and(|file| Path::new(&file).is_file()),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(removed)
    }

    /// Every session removed, with every subagent removed with one, by
    /// source and id: what runs leave unread.
    pub fn removed_keys(&self) -> Result<HashSet<(Source, String)>, DbError> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT source, session_id FROM own_removed_sessions")?;
        let keys = statement
            .query_map([], |row| {
                Ok((Source::from(row.get::<_, String>(0)?), row.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(keys)
    }

    /// Lets the session `id` from `source`, and the subagents removed with
    /// it, be indexed again: the next run reads it from whatever source file
    /// is still there (US-40). Whether it was listed as removed.
    pub fn restore_session(&self, source: &Source, id: &str) -> Result<bool, DbError> {
        let listed = self
            .conn
            .prepare_cached(
                "SELECT 1 FROM own_removed_sessions
                WHERE source = ?1 AND session_id = ?2 AND parent_session_id IS NULL",
            )?
            .query_row(params![source.id(), id], |_| Ok(()))
            .optional()?
            .is_some();
        self.conn
            .prepare_cached(
                "DELETE FROM own_removed_sessions
                WHERE source = ?1 AND (session_id = ?2 OR parent_session_id = ?2)",
            )?
            .execute(params![source.id(), id])?;
        Ok(listed)
    }
}
