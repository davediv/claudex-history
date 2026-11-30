//! Projects as the index holds them: which sessions still need one, and the
//! sidebar's list with each project's count under the library filter
//! (US-08, US-25, D-57).

use rusqlite::params;
use serde::Serialize;

use super::{DbError, Index, SessionFilter, to_time};
use crate::model::Timestamp;

/// A session not yet in a project, with what places it there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnplacedSession {
    /// Its row.
    pub row_id: i64,
    /// The folder it started in (D-107).
    pub folder: String,
    /// The remote its source recorded, if any.
    pub remote: Option<String>,
}

/// One project in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    /// Its row, which narrows the library to it.
    pub id: i64,
    /// Its name: the repository's or folder's, or the recorded path when the
    /// folder is gone (D-32).
    pub name: String,
    /// Its root: the repository's main working folder, the folder itself, or
    /// the recorded path.
    pub root: String,
    /// Its repository's remote, if it has one.
    pub remote: Option<String>,
    /// How many of its sessions the filter lists.
    pub sessions: u32,
    /// When any of its sessions was last active.
    pub last_active: Option<Timestamp>,
}

/// The sidebar's projects, most recently active first, and how many
/// sessions the filter lists in all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ProjectList {
    /// How many sessions the filter lists, in every project and none.
    pub all: u32,
    /// Every project with a session the library can list, under any filter,
    /// in an order that does not change with the filter.
    pub projects: Vec<ProjectSummary>,
}

const PROJECTS: &str = "SELECT projects.id, projects.name, projects.root_path, projects.remote,
        count(CASE WHEN sessions.kind IN (?1, ?2) THEN 1 END),
        max(sessions.last_active)
    FROM projects
    JOIN sessions ON sessions.project_id = projects.id
        AND sessions.kind IN ('mine', 'headless')
    GROUP BY projects.id
    ORDER BY max(sessions.last_active) DESC, projects.name, projects.id";

impl Index {
    /// The sessions with a starting folder that are in no project yet.
    pub fn unplaced_sessions(&self) -> Result<Vec<UnplacedSession>, DbError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT id, folder, remote FROM sessions
            WHERE project_id IS NULL AND folder IS NOT NULL",
        )?;
        let sessions = statement
            .query_map([], |row| {
                Ok(UnplacedSession {
                    row_id: row.get(0)?,
                    folder: row.get(1)?,
                    remote: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(sessions)
    }

    /// Each project with a remote, by row.
    pub fn project_remotes(&self) -> Result<Vec<(i64, String)>, DbError> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT id, remote FROM projects WHERE remote IS NOT NULL")?;
        let remotes = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(remotes)
    }

    /// The sidebar's projects, with their counts under `filter`.
    pub fn project_list(&self, filter: SessionFilter) -> Result<ProjectList, DbError> {
        let [first, second] = filter.kinds();
        let projects = self
            .conn
            .prepare_cached(PROJECTS)?
            .query_map(params![first, second], |row| {
                Ok(ProjectSummary {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    root: row.get(2)?,
                    remote: row.get(3)?,
                    sessions: row.get(4)?,
                    last_active: to_time(row.get(5)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ProjectList {
            all: self.listed(filter, None)?,
            projects,
        })
    }
}
