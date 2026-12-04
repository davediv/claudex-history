//! Privacy controls: sessions and projects the person took out of the app
//! (US-38, US-39, US-40, D-51, D-108). A removed session and its subagents,
//! or every session of an excluded project, leave the index and are listed
//! in an own-data table that keeps them out of every later run, relaunch
//! and rebuild until restored or included again.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::Serialize;

use super::{DbError, Index, now_ms, to_time};
use crate::model::{Source, Timestamp, TitleCandidates};
use crate::projects::Exclusion;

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

/// A project the person excluded, as settings list it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ExcludedProject {
    /// Its root: its repository's main working folder, or the folder.
    pub root: String,
    /// Its name.
    pub name: String,
    /// When it was excluded.
    pub excluded_at: Option<Timestamp>,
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
    /// subagents, however deeply nested: their index entries are deleted, and they are listed as
    /// removed so no run indexes them again (D-51). Returns the ids taken
    /// out, the session's first, so their archive copies can be deleted;
    /// `None` when the session is not indexed.
    pub fn remove_session(
        &mut self,
        source: &Source,
        id: &str,
    ) -> Result<Option<Vec<String>>, DbError> {
        let now = now_ms();
        // Writing from the start, so it waits for a run's write rather than
        // failing when its first read cannot become a write.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let leaving: Vec<Leaving> = tx
            .prepare(
                "WITH RECURSIVE family (session_id) AS (
                    SELECT ?2
                    UNION
                    SELECT child.session_id FROM family
                    CROSS JOIN sessions AS child ON child.source = ?1
                        AND child.parent_session_id = family.session_id
                        AND +child.kind = 'subagent'
                )
                SELECT session_id, parent_session_id, custom_title, generated_title,
                    first_prompt, last_active, file_path
                FROM sessions
                WHERE source = ?1 AND session_id IN (SELECT session_id FROM family)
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
                "WITH RECURSIVE family (session_id) AS (
                    SELECT ?2
                    UNION
                    SELECT removed.session_id FROM own_removed_sessions AS removed
                    JOIN family ON removed.parent_session_id = family.session_id
                    WHERE removed.source = ?1
                )
                DELETE FROM own_removed_sessions
                WHERE source = ?1 AND session_id IN (SELECT session_id FROM family)",
            )?
            .execute(params![source.id(), id])?;
        Ok(listed)
    }

    /// How many sessions the project at `project_id` holds, subagents
    /// included: the copies excluding it deletes.
    pub fn project_session_count(&self, project_id: i64) -> Result<u32, DbError> {
        let count = self
            .conn
            .prepare_cached("SELECT count(*) FROM sessions WHERE project_id = ?1")?
            .query_row([project_id], |row| row.get(0))?;
        Ok(count)
    }

    /// Keeps the project at `project_id` out of the app (US-39, D-51): it
    /// is listed as excluded, and its sessions, with their subagents, leave
    /// the index, as does the project. Returns the sessions that left, by
    /// source and id, so their archive copies can be deleted; `None` when
    /// there is no such project.
    pub fn exclude_project(
        &mut self,
        project_id: i64,
    ) -> Result<Option<Vec<(Source, String)>>, DbError> {
        // Writing from the start, so it waits for a run's write rather than
        // failing when its first read cannot become a write.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let Some((root, name, remote)) = tx
            .prepare_cached("SELECT root_path, name, remote FROM projects WHERE id = ?1")?
            .query_row([project_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })
            .optional()?
        else {
            return Ok(None);
        };
        tx.execute(
            "INSERT INTO own_excluded_projects (root_path, name, remote, excluded_at)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT (root_path) DO UPDATE SET excluded_at = excluded.excluded_at",
            params![root, name, remote, now_ms()],
        )?;
        // The project's sessions, and the subagents they started, and those
        // subagents' own, wherever those were placed. Each step finds a
        // session's subagents by their parent (`search::listed_query`).
        let leaving: Vec<(Source, String)> = tx
            .prepare(
                "WITH RECURSIVE leaving (source, session_id) AS (
                    SELECT source, session_id FROM sessions WHERE project_id = ?1
                    UNION
                    SELECT child.source, child.session_id FROM leaving
                    CROSS JOIN sessions AS child ON child.source = leaving.source
                        AND child.parent_session_id = leaving.session_id
                        AND +child.kind = 'subagent'
                )
                SELECT source, session_id FROM leaving",
            )?
            .query_map([project_id], |row| {
                Ok((Source::from(row.get::<_, String>(0)?), row.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        {
            let mut delete =
                tx.prepare("DELETE FROM sessions WHERE source = ?1 AND session_id = ?2")?;
            for (source, id) in &leaving {
                delete.execute(params![source.id(), id])?;
            }
        }
        tx.execute("DELETE FROM projects WHERE id = ?1", [project_id])?;
        tx.commit()?;
        Ok(Some(leaving))
    }

    /// The projects the person excluded, most recently first.
    pub fn excluded_projects(&self) -> Result<Vec<ExcludedProject>, DbError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT root_path, name, excluded_at FROM own_excluded_projects
            ORDER BY excluded_at DESC, root_path",
        )?;
        let excluded = statement
            .query_map([], |row| {
                Ok(ExcludedProject {
                    root: row.get(0)?,
                    name: row.get(1)?,
                    excluded_at: to_time(row.get(2)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(excluded)
    }

    /// The projects excluded, as runs recognise their sessions: what they
    /// keep out.
    pub fn exclusions(&self) -> Result<Vec<Exclusion>, DbError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT root_path, remote FROM own_excluded_projects ORDER BY root_path",
        )?;
        let exclusions = statement
            .query_map([], |row| {
                Ok(Exclusion {
                    root: PathBuf::from(row.get::<_, String>(0)?),
                    remote: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(exclusions)
    }

    /// Lets the project rooted at `root` be indexed again: the next run
    /// reads its sessions from the source files still there (US-40).
    /// Whether it was excluded.
    pub fn include_project(&self, root: &str) -> Result<bool, DbError> {
        let included = self
            .conn
            .prepare_cached("DELETE FROM own_excluded_projects WHERE root_path = ?1")?
            .execute([root])?;
        Ok(included > 0)
    }
}
