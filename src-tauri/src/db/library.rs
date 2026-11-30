//! The library's list: the sessions a filter shows, most recently active
//! first, one page at a time (US-06, US-07).

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::{DbError, Index, SessionState, from_text, to_time};
use crate::model::{SessionKind, Source, Timestamp, TitleCandidates};

/// Which sessions the library lists (D-19). The same filter governs the
/// library, project timelines and default search results (D-57). Subagents
/// are never listed: they open from inside their parent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum SessionFilter {
    /// The sessions the person started: the default.
    #[default]
    Mine,
    /// The sessions a script or another program started.
    Headless,
    /// Both.
    Everything,
}

impl SessionFilter {
    /// The one kind it lists, as stored; `None` when it lists every kind a
    /// list can hold. No filter lists subagents.
    pub(super) fn kind(self) -> Option<&'static str> {
        match self {
            Self::Mine => Some("mine"),
            Self::Headless => Some("headless"),
            Self::Everything => None,
        }
    }
}

/// The sessions a filter lists: its kind (`?1`, or every kind when null),
/// never a subagent.
macro_rules! listed {
    () => {
        "(?1 IS NULL OR sessions.kind = ?1) AND sessions.kind <> 'subagent'"
    };
}
pub(super) use listed;

/// One session as the library lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SessionRow {
    /// The source it was read from. With `id`, its identity (D-75).
    pub source: Source,
    /// The source's id for it.
    pub id: String,
    /// Who started it: never a subagent.
    pub kind: SessionKind,
    /// Its title (D-76); `None` when it has none.
    pub title: Option<String>,
    /// The folder it started in.
    pub folder: Option<String>,
    /// Its project's row, once placed in one (D-32).
    pub project_id: Option<i64>,
    /// Its project's name, once placed in one.
    pub project: Option<String>,
    /// The git branch it started on.
    pub branch: Option<String>,
    /// When its last record was written.
    pub last_active: Option<Timestamp>,
    /// How many subagents it started.
    pub subagents: u32,
    /// Where its original file stands: a session whose source was deleted
    /// is read from the archive, and marked so (D-22).
    pub state: SessionState,
}

/// A run of the library's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SessionPage {
    /// The rows from the offset asked for on, at most as many as asked for.
    pub rows: Vec<SessionRow>,
    /// How many sessions the filter lists in all.
    pub total: u32,
}

/// The rows of the list a filter shows (`?1`), newest first, `?2` of them
/// from `?3` on; sessions active at the same moment keep one order by source
/// and id, so pages never overlap or skip. `$project` narrows them further.
/// The columns and tables [`read_row`] reads a row from.
macro_rules! row_from {
    () => {
        "SELECT sessions.source, sessions.session_id, sessions.kind,
            sessions.custom_title, sessions.generated_title, sessions.first_prompt,
            sessions.folder, sessions.branch, sessions.last_active,
            (SELECT count(*) FROM sessions AS child
                WHERE child.source = sessions.source
                    AND child.parent_session_id = sessions.session_id
                    AND child.kind = 'subagent'),
            projects.id, projects.name, sessions.state
        FROM sessions
        LEFT JOIN projects ON projects.id = sessions.project_id"
    };
}

macro_rules! rows {
    ($project:literal) => {
        concat!(
            row_from!(),
            " WHERE ",
            listed!(),
            $project,
            " ORDER BY sessions.last_active DESC, sessions.source, sessions.session_id
            LIMIT ?2 OFFSET ?3"
        )
    };
}

/// Every project's rows; and one project's (`?4`), read by its index.
pub(super) const ROWS: &str = rows!("");
pub(super) const PROJECT_ROWS: &str = rows!(" AND sessions.project_id = ?4");
/// The row of the session `?2` from the source `?1`.
const ROW_BY_ID: &str = concat!(
    row_from!(),
    " WHERE sessions.source = ?1 AND sessions.session_id = ?2"
);

/// How many sessions a filter (`?1`) lists in every project, and in one
/// (`?2`).
pub(super) const TOTAL: &str = concat!("SELECT count(*) FROM sessions WHERE ", listed!());
pub(super) const PROJECT_TOTAL: &str = concat!(
    "SELECT count(*) FROM sessions WHERE ",
    listed!(),
    " AND sessions.project_id = ?2"
);

impl Index {
    /// Up to `limit` of the sessions `filter` lists, in `project` or in all
    /// of them, from `offset` on, and how many it lists in all.
    pub fn session_page(
        &self,
        filter: SessionFilter,
        project: Option<i64>,
        offset: u32,
        limit: u32,
    ) -> Result<SessionPage, DbError> {
        let kind = filter.kind();
        let rows = match project {
            None => self
                .conn
                .prepare_cached(ROWS)?
                .query_map(params![kind, limit, offset], read_row)?
                .collect::<rusqlite::Result<_>>()?,
            Some(project) => self
                .conn
                .prepare_cached(PROJECT_ROWS)?
                .query_map(params![kind, limit, offset, project], read_row)?
                .collect::<rusqlite::Result<_>>()?,
        };
        Ok(SessionPage {
            rows,
            total: self.listed(filter, project)?,
        })
    }

    /// The session `id` from `source` as the library lists it, whatever its
    /// kind; `None` when it is not indexed.
    pub fn session_row_of(&self, source: &Source, id: &str) -> Result<Option<SessionRow>, DbError> {
        let row = self
            .conn
            .prepare_cached(ROW_BY_ID)?
            .query_row(params![source.id(), id], read_row)
            .optional()?;
        Ok(row)
    }

    /// How many sessions `filter` lists, in `project` or in all of them.
    pub(super) fn listed(
        &self,
        filter: SessionFilter,
        project: Option<i64>,
    ) -> Result<u32, DbError> {
        let kind = filter.kind();
        let total = match project {
            None => self
                .conn
                .prepare_cached(TOTAL)?
                .query_row(params![kind], |row| row.get(0))?,
            Some(project) => self
                .conn
                .prepare_cached(PROJECT_TOTAL)?
                .query_row(params![kind, project], |row| row.get(0))?,
        };
        Ok(total)
    }
}

fn read_row(row: &Row<'_>) -> rusqlite::Result<SessionRow> {
    let titles = TitleCandidates {
        custom: row.get(3)?,
        generated: row.get(4)?,
        first_prompt: row.get(5)?,
    };
    Ok(SessionRow {
        source: Source::from(row.get::<_, String>(0)?),
        id: row.get(1)?,
        kind: from_text(row.get(2)?)?,
        title: titles.title(),
        folder: row.get(6)?,
        project_id: row.get(10)?,
        project: row.get(11)?,
        branch: row.get(7)?,
        last_active: to_time(row.get(8)?),
        subagents: row.get(9)?,
        state: from_text(row.get(12)?)?,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::db::SessionState;
    use crate::model::{Session, SubagentLink};
    use crate::test_support::{TEST, at, expected, expected_sessions, indexed_corpus, temp_index};

    fn session(id: &str, kind: SessionKind, last_active: &str) -> Session {
        let mut session = Session::new(TEST, id, kind);
        session.titles.first_prompt = Some(format!("prompt of {id}"));
        session.see_time(at(last_active));
        session
    }

    fn subagent_of(parent: &str, id: &str) -> Session {
        let mut session = session(id, SessionKind::Subagent, "12:00:00");
        session.subagent = Some(SubagentLink {
            parent_id: parent.into(),
            spawned_by: None,
            agent_type: None,
            description: None,
            task: None,
        });
        session
    }

    fn ids(page: &SessionPage) -> Vec<&str> {
        page.rows.iter().map(|row| row.id.as_str()).collect()
    }

    #[test]
    fn the_library_lists_each_filter_newest_first_and_never_a_subagent() {
        let (_dir, index) = temp_index();
        for session in [
            session("old", SessionKind::Mine, "09:00:00"),
            session("new", SessionKind::Mine, "11:00:00"),
            session("script", SessionKind::Headless, "10:00:00"),
            subagent_of("new", "child"),
        ] {
            index
                .upsert_session(&session, SessionState::SourcePresent)
                .unwrap();
        }

        let mine = index
            .session_page(SessionFilter::Mine, None, 0, 10)
            .unwrap();
        assert_eq!(ids(&mine), ["new", "old"]);
        assert_eq!(mine.total, 2);
        let headless = index
            .session_page(SessionFilter::Headless, None, 0, 10)
            .unwrap();
        assert_eq!(ids(&headless), ["script"]);
        let everything = index
            .session_page(SessionFilter::Everything, None, 0, 10)
            .unwrap();
        assert_eq!(ids(&everything), ["new", "script", "old"]);
        assert_eq!(everything.total, 3);

        let new = &mine.rows[0];
        assert_eq!(new.subagents, 1);
        assert_eq!(new.title.as_deref(), Some("prompt of new"));
        assert_eq!(new.last_active, Some(at("11:00:00")));
        assert_eq!(mine.rows[1].subagents, 0);
    }

    #[test]
    fn library_pages_follow_one_another_without_overlap() {
        let (_dir, index) = temp_index();
        // Several sessions active at the same moment, so only the tie-break
        // orders them.
        for n in 0..25 {
            let time = format!("10:00:{:02}", n % 5);
            index
                .upsert_session(
                    &session(&format!("s{n:02}"), SessionKind::Mine, &time),
                    SessionState::SourcePresent,
                )
                .unwrap();
        }
        let mut seen = Vec::new();
        for offset in (0..25).step_by(10) {
            let page = index
                .session_page(SessionFilter::Mine, None, offset, 10)
                .unwrap();
            assert_eq!(page.total, 25);
            seen.extend(page.rows);
        }
        assert_eq!(seen.len(), 25);
        let distinct: HashSet<_> = seen.iter().map(|row| row.id.clone()).collect();
        assert_eq!(distinct.len(), 25);
        assert!(
            seen.windows(2)
                .all(|pair| pair[0].last_active >= pair[1].last_active)
        );
        assert!(
            index
                .session_page(SessionFilter::Mine, None, 30, 10)
                .unwrap()
                .rows
                .is_empty()
        );
    }

    #[test]
    fn the_library_lists_the_fixture_corpus_as_expected() {
        let (_corpus, _data, index) = indexed_corpus();
        let counts = &expected()["sessionCounts"]["all"];
        for (filter, want) in [
            (SessionFilter::Mine, counts["mine"].as_u64().unwrap()),
            (
                SessionFilter::Headless,
                counts["headless"].as_u64().unwrap(),
            ),
            (
                SessionFilter::Everything,
                counts["mine"].as_u64().unwrap() + counts["headless"].as_u64().unwrap(),
            ),
        ] {
            let page = index.session_page(filter, None, 0, 100).unwrap();
            assert_eq!(page.total as u64, want, "{filter:?}");
            assert_eq!(page.rows.len() as u64, want, "{filter:?}");
            assert!(
                page.rows
                    .iter()
                    .all(|row| row.kind != SessionKind::Subagent)
            );
            assert!(
                page.rows
                    .windows(2)
                    .all(|pair| pair[0].last_active >= pair[1].last_active)
            );
        }

        let everything = index
            .session_page(SessionFilter::Everything, None, 0, 100)
            .unwrap();
        for figure in expected_sessions(None) {
            if figure["kind"] == "subagent" {
                continue;
            }
            let row = everything
                .rows
                .iter()
                .find(|row| row.source.id() == figure["source"] && row.id == figure["id"])
                .unwrap_or_else(|| panic!("{} is listed", figure["key"]));
            assert_eq!(
                row.title.as_deref(),
                figure["title"].as_str(),
                "{}",
                figure["key"]
            );
            assert_eq!(row.folder.as_deref(), figure["startFolder"].as_str());
            assert_eq!(row.branch.as_deref(), figure["branch"].as_str());
            let children = expected_sessions(None)
                .into_iter()
                .filter(|child| child["kind"] == "subagent" && child["parent"] == figure["id"])
                .count();
            assert_eq!(row.subagents as usize, children, "{}", figure["key"]);
        }
    }
}
