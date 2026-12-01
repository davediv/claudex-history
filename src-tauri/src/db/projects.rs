//! Projects as the index holds them: which sessions still need one, and the
//! sidebar's list with each project's count under the library filter
//! (US-08, US-25, D-57).

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use super::library::listed;
use super::{DbError, Index, SessionFilter, UsageSummary, to_time};
use crate::model::{Source, Timestamp};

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

/// Every project with a session a list can hold, most recently active first,
/// with how many of them a filter (`?1`) lists.
const PROJECTS: &str = concat!(
    "SELECT projects.id, projects.name, projects.root_path, projects.remote,
        count(CASE WHEN ",
    listed!(),
    " THEN 1 END),
        max(sessions.last_active)
    FROM projects
    JOIN sessions ON sessions.project_id = projects.id AND sessions.kind <> 'subagent'
    GROUP BY projects.id
    ORDER BY max(sessions.last_active) DESC, projects.name, projects.id"
);

/// How many of a project's listed sessions one source holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SourceCount {
    pub source: Source,
    pub sessions: u32,
}

/// A project as its timeline's header shows it (US-26, D-54): its name and
/// remote, how many sessions the filter lists in it from each source, the
/// branches they started on, and what every one of its sessions cost.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ProjectTimeline {
    /// The project's row.
    pub id: i64,
    /// Its main folder's name, or the recorded path once that is gone.
    pub name: String,
    /// Its main folder.
    pub root: String,
    /// Its git remote, when known.
    pub remote: Option<String>,
    /// How many sessions the filter lists in it (D-57).
    pub sessions: u32,
    /// How many each source holds, in the order of their ids.
    pub sources: Vec<SourceCount>,
    /// The branches they started on, by name, for the branch filter.
    pub branches: Vec<String>,
    /// The tokens every one of its sessions used, of every kind whatever
    /// the filter, and their estimated cost (D-57, D-41).
    pub usage: UsageSummary,
}

/// The sessions a filter (`?1`) lists in the project `?2`, by source.
const PROJECT_SOURCES: &str = concat!(
    "SELECT source, count(*) FROM sessions WHERE ",
    listed!(),
    " AND project_id = ?2 GROUP BY source ORDER BY source"
);

/// The branches the sessions a filter (`?1`) lists in the project `?2`
/// started on.
const PROJECT_BRANCHES: &str = concat!(
    "SELECT DISTINCT branch FROM sessions WHERE ",
    listed!(),
    " AND project_id = ?2 AND branch IS NOT NULL ORDER BY branch"
);

impl Index {
    /// The project at `project_id` as its timeline's header shows it, its
    /// counts following `filter`; `None` when there is no such project.
    pub fn project_timeline(
        &self,
        filter: SessionFilter,
        project_id: i64,
    ) -> Result<Option<ProjectTimeline>, DbError> {
        let Some((name, root, remote)) = self
            .conn
            .prepare_cached("SELECT name, root_path, remote FROM projects WHERE id = ?1")?
            .query_row([project_id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()?
        else {
            return Ok(None);
        };
        let kind = filter.kind();
        let sources: Vec<SourceCount> = self
            .conn
            .prepare_cached(PROJECT_SOURCES)?
            .query_map(params![kind, project_id], |row| {
                Ok(SourceCount {
                    source: Source::from(row.get::<_, String>(0)?),
                    sessions: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let branches = self
            .conn
            .prepare_cached(PROJECT_BRANCHES)?
            .query_map(params![kind, project_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Some(ProjectTimeline {
            id: project_id,
            name,
            root,
            remote,
            sessions: sources.iter().map(|source| source.sessions).sum(),
            sources,
            branches,
            usage: self.project_usage(project_id)?,
        }))
    }

    /// The sessions with a starting folder that are in no project yet.
    pub fn unplaced_sessions(&self) -> Result<Vec<UnplacedSession>, DbError> {
        let mut statement = self.conn.prepare_cached(
            "SELECT id, folder, remote FROM sessions
            WHERE project_id IS NULL AND folder IS NOT NULL",
        )?;
        let sessions = statement
            .query_map([], read_unplaced)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(sessions)
    }

    /// The session at `row` when it is in no project yet and has a starting
    /// folder.
    pub fn unplaced_session(&self, row: i64) -> Result<Option<UnplacedSession>, DbError> {
        let session = self
            .conn
            .prepare_cached(
                "SELECT id, folder, remote FROM sessions
                WHERE id = ?1 AND project_id IS NULL AND folder IS NOT NULL",
            )?
            .query_row([row], read_unplaced)
            .optional()?;
        Ok(session)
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
        let projects = self
            .conn
            .prepare_cached(PROJECTS)?
            .query_map(params![filter.kind()], |row| {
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
            all: self.listed(filter, None, &super::library::ChipFilters::default())?,
            projects,
        })
    }
}

fn read_unplaced(row: &rusqlite::Row<'_>) -> rusqlite::Result<UnplacedSession> {
    Ok(UnplacedSession {
        row_id: row.get(0)?,
        folder: row.get(1)?,
        remote: row.get(2)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{expected_sessions, indexed_corpus};

    /// The fixture project's id, by name.
    fn project_id(index: &Index, name: &str) -> i64 {
        index
            .project_list(SessionFilter::Everything)
            .unwrap()
            .projects
            .into_iter()
            .find(|project| project.name == name)
            .unwrap()
            .id
    }

    #[test]
    fn a_project_timeline_counts_its_sessions_by_source_under_the_filter() {
        let (_corpus, _data, index) = indexed_corpus();
        let id = project_id(&index, "quartz-app");
        let mine = index
            .project_timeline(SessionFilter::Mine, id)
            .unwrap()
            .unwrap();
        assert_eq!(mine.name, "quartz-app");
        assert_eq!(
            mine.remote.as_deref(),
            Some("https://example.com/fixtures/quartz-app.git")
        );
        // cc-main, cc-context and cc-rewind; cx-cli-main, cx-vscode and
        // cx-compact.
        assert_eq!(mine.sessions, 6);
        let by_source: Vec<_> = mine
            .sources
            .iter()
            .map(|count| (count.source.id().to_owned(), count.sessions))
            .collect();
        assert_eq!(by_source, [("claudeCode".into(), 3), ("codex".into(), 3)]);
        assert_eq!(mine.branches, ["feature/search", "main"]);

        // Everything adds the guardian and exec runs, never a subagent.
        let everything = index
            .project_timeline(SessionFilter::Everything, id)
            .unwrap()
            .unwrap();
        assert_eq!(everything.sessions, 8);
        assert_eq!(
            index.project_timeline(SessionFilter::Mine, -1).unwrap(),
            None
        );
    }

    #[test]
    fn a_project_timeline_costs_every_session_whatever_the_filter() {
        let (_corpus, _data, index) = indexed_corpus();
        let id = project_id(&index, "quartz-app");
        // Every session of the project, Headless and Subagent ones included.
        let expected: u64 = expected_sessions(None)
            .iter()
            .filter(|session| session["project"] == "quartz-app")
            .map(|session| session["tokens"]["total"].as_u64().unwrap())
            .sum();
        for filter in [SessionFilter::Mine, SessionFilter::Headless] {
            let timeline = index.project_timeline(filter, id).unwrap().unwrap();
            assert_eq!(timeline.usage.spend.tokens.total(), expected);
            // Each model's fixture tokens at its bundled price; the mock
            // backend's test holds it to the same figure.
            let cost = timeline.usage.spend.cost.unwrap();
            assert!((cost - 0.380_256).abs() < 1e-9, "{cost}");
        }
    }

    #[test]
    fn a_project_whose_folder_is_gone_is_named_by_its_recorded_path() {
        let (_corpus, _data, index) = indexed_corpus();
        let gone = "/tmp/claudex-fixtures/gone-project";
        let id = project_id(&index, gone);
        let timeline = index
            .project_timeline(SessionFilter::Mine, id)
            .unwrap()
            .unwrap();
        assert_eq!(timeline.name, gone);
        assert_eq!(timeline.remote, None);
        assert_eq!(timeline.sessions, 2);
    }
}
