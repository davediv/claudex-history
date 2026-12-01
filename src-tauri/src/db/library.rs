//! The library's list: the sessions a filter shows, most recently active
//! first, one page at a time (US-06, US-07), narrowed by the chips a search
//! field holds (US-17, D-59).

use rusqlite::types::Value;
use rusqlite::{OptionalExtension, Params, Row, ToSql, params, params_from_iter};
use serde::{Deserialize, Serialize};

use super::tags::spaced;
use super::{DbError, Index, SessionMarks, SessionState, from_json, from_text, to_time};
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

/// The chips that narrow a list or a search (US-17, D-59): every one must
/// hold for a session to be listed. Several of a kind must all hold too.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase", default)]
pub struct ChipFilters {
    /// The session's source.
    pub sources: Vec<String>,
    /// Its project's name, case aside.
    pub projects: Vec<String>,
    /// The branch it started on.
    pub branches: Vec<String>,
    /// A model it used: an id, or the start of one.
    pub models: Vec<String>,
    /// Last active before this moment.
    pub before: Option<Timestamp>,
    /// Last active at or after this moment.
    pub after: Option<Timestamp>,
    /// Starred (`is:starred`, US-33).
    pub starred: bool,
    /// Holding each of these tags, case aside (`tag:`, US-34).
    pub tags: Vec<String>,
}

/// The columns [`ChipFilters`] are held against, as a query names them.
pub(super) struct ChipColumns {
    pub source: &'static str,
    pub session_id: &'static str,
    pub project_name: &'static str,
    pub branch: &'static str,
    pub models: &'static str,
    pub last_active: &'static str,
}

/// The sessions' own columns, with their project joined as `projects`.
pub(super) const SESSION_COLUMNS: ChipColumns = ChipColumns {
    source: "sessions.source",
    session_id: "sessions.session_id",
    project_name: "projects.name",
    branch: "sessions.branch",
    models: "sessions.models",
    last_active: "sessions.last_active",
};

impl ChipFilters {
    /// Whether no chip is set.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The conditions the chips put on `columns`, their values the eight
    /// parameters from `?first` on (see [`ChipFilters::params`]). Each holds
    /// when its chips are none.
    pub(super) fn conditions(columns: &ChipColumns, first: usize) -> String {
        let [
            sources,
            projects,
            branches,
            models,
            before,
            after,
            starred,
            tags,
        ] = std::array::from_fn(|at| first + at);
        let ChipColumns {
            source,
            session_id,
            project_name,
            branch,
            models: used,
            last_active,
        } = columns;
        format!(
            "(?{sources} IS NULL OR NOT EXISTS (SELECT 1 FROM json_each(?{sources})
                WHERE value <> {source}))
            AND (?{projects} IS NULL OR NOT EXISTS (SELECT 1 FROM json_each(?{projects})
                WHERE lower(value) <> lower(coalesce({project_name}, ''))))
            AND (?{branches} IS NULL OR NOT EXISTS (SELECT 1 FROM json_each(?{branches})
                WHERE value <> coalesce({branch}, '')))
            AND (?{models} IS NULL OR NOT EXISTS (SELECT 1 FROM json_each(?{models}) AS chip
                WHERE NOT EXISTS (SELECT 1 FROM json_each({used}) AS used
                    WHERE lower(used.value) LIKE lower(chip.value) || '%')))
            AND (?{before} IS NULL OR {last_active} < ?{before})
            AND (?{after} IS NULL OR {last_active} >= ?{after})
            AND (NOT ?{starred} OR EXISTS (SELECT 1 FROM own_stars
                WHERE own_stars.source = {source} AND own_stars.session_id = {session_id}))
            AND (?{tags} IS NULL OR NOT EXISTS (SELECT 1 FROM json_each(?{tags}) AS chip
                WHERE NOT EXISTS (SELECT 1 FROM own_tags
                    WHERE own_tags.source = {source} AND own_tags.session_id = {session_id}
                        AND own_tags.tag = chip.value)))"
        )
    }

    /// The parameters for [`ChipFilters::conditions`], in its order: each
    /// kind's chips as a JSON list, null when there are none, the two
    /// moments, whether only starred sessions count, then the tags as a
    /// list, each spaced as a tag is named.
    pub(super) fn params(&self) -> Result<Vec<Value>, DbError> {
        let list = |values: &[String]| -> Result<Value, DbError> {
            Ok(if values.is_empty() {
                Value::Null
            } else {
                Value::Text(serde_json::to_string(values)?)
            })
        };
        let moment = |time: Option<Timestamp>| {
            time.map_or(Value::Null, |time| Value::Integer(time.timestamp_millis()))
        };
        let tags: Vec<String> = self.tags.iter().map(|tag| spaced(tag)).collect();
        Ok(vec![
            list(&self.sources)?,
            list(&self.projects)?,
            list(&self.branches)?,
            list(&self.models)?,
            moment(self.before),
            moment(self.after),
            Value::Integer(self.starred.into()),
            list(&tags)?,
        ])
    }
}

/// A query's own parameters, `own`, then those of its chips, `chips` (see
/// [`ChipFilters::params`]).
pub(super) fn with_chips<'a, const N: usize>(
    own: [&'a dyn ToSql; N],
    chips: &'a [Value],
) -> impl Params + 'a {
    params_from_iter(
        own.into_iter()
            .chain(chips.iter().map(|chip| chip as &dyn ToSql)),
    )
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
    /// The person's star and tags on it (US-33, US-34).
    #[serde(flatten)]
    pub marks: SessionMarks,
    /// Why Resume and Open in desktop app are off for it, by the rule they
    /// follow; `None` when they are on.
    pub resume_blocked: Option<String>,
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
            projects.id, projects.name, sessions.state,
            EXISTS (SELECT 1 FROM own_stars WHERE own_stars.source = sessions.source
                AND own_stars.session_id = sessions.session_id),
            (SELECT json_group_array(tag) FROM (SELECT tag FROM own_tags
                WHERE own_tags.source = sessions.source
                    AND own_tags.session_id = sessions.session_id
                ORDER BY tag COLLATE NOCASE))
        FROM sessions
        LEFT JOIN projects ON projects.id = sessions.project_id"
    };
}

/// The rows of the list a filter shows (`?1`), newest first, `?2` of them
/// from `?3` on, in one project (`?4`) when it is not null, narrowed by
/// chips (`?5` on); sessions active at the same moment keep one order by
/// source and id, so pages never overlap or skip.
pub(super) fn rows_query(in_project: bool) -> String {
    format!(
        "{} WHERE {} {} AND {} ORDER BY sessions.last_active DESC, sessions.source,
            sessions.session_id
        LIMIT ?2 OFFSET ?3",
        row_from!(),
        listed!(),
        if in_project {
            "AND sessions.project_id = ?4"
        } else {
            "AND ?4 IS NULL"
        },
        ChipFilters::conditions(&SESSION_COLUMNS, 5),
    )
}

/// How many sessions a filter (`?1`) lists, in one project (`?2`) when it
/// is not null, narrowed by chips (`?3` on) when `chipped`. Without chips
/// the count reads an index alone.
pub(super) fn total_query(in_project: bool, chipped: bool) -> String {
    let project = if in_project {
        "AND sessions.project_id = ?2"
    } else {
        "AND ?2 IS NULL"
    };
    if !chipped {
        return format!(
            "SELECT count(*) FROM sessions WHERE {} {project}",
            listed!()
        );
    }
    format!(
        "SELECT count(*) FROM sessions LEFT JOIN projects ON projects.id = sessions.project_id
        WHERE {} {project} AND {}",
        listed!(),
        ChipFilters::conditions(&SESSION_COLUMNS, 3),
    )
}

/// The row of the session `?2` from the source `?1`.
const ROW_BY_ID: &str = concat!(
    row_from!(),
    " WHERE sessions.source = ?1 AND sessions.session_id = ?2"
);

impl Index {
    /// Up to `limit` of the sessions `filter` lists, in `project` or in all
    /// of them, narrowed by `chips`, from `offset` on, and how many it lists
    /// in all.
    pub fn session_page(
        &self,
        filter: SessionFilter,
        project: Option<i64>,
        offset: u32,
        limit: u32,
        chips: &ChipFilters,
    ) -> Result<SessionPage, DbError> {
        let kind = filter.kind();
        let chipped = chips.params()?;
        let rows = self
            .conn
            .prepare_cached(&rows_query(project.is_some()))?
            .query_map(
                with_chips([&kind, &limit, &offset, &project], &chipped),
                read_row,
            )?
            .collect::<rusqlite::Result<_>>()?;
        Ok(SessionPage {
            rows,
            total: self.listed(filter, project, chips)?,
        })
    }

    /// The session `id` from `source` as the library lists it, whatever its
    /// kind; `None` when it is not indexed.
    pub fn listed_row(&self, source: &Source, id: &str) -> Result<Option<SessionRow>, DbError> {
        let row = self
            .conn
            .prepare_cached(ROW_BY_ID)?
            .query_row(params![source.id(), id], read_row)
            .optional()?;
        Ok(row)
    }

    /// How many sessions `filter` lists, in `project` or in all of them,
    /// narrowed by `chips`.
    pub(super) fn listed(
        &self,
        filter: SessionFilter,
        project: Option<i64>,
        chips: &ChipFilters,
    ) -> Result<u32, DbError> {
        let mut statement = self
            .conn
            .prepare_cached(&total_query(project.is_some(), !chips.is_empty()))?;
        let kind = filter.kind();
        let total = if chips.is_empty() {
            statement.query_row(params![kind, project], |row| row.get(0))?
        } else {
            let chipped = chips.params()?;
            statement.query_row(with_chips([&kind, &project], &chipped), |row| row.get(0))?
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
    let source = Source::from(row.get::<_, String>(0)?);
    let id: String = row.get(1)?;
    let kind = from_text(row.get(2)?)?;
    let state = from_text(row.get(12)?)?;
    Ok(SessionRow {
        resume_blocked: crate::resume::blocked(&source, &id, kind, state),
        source,
        id,
        kind,
        title: titles.title(),
        folder: row.get(6)?,
        project_id: row.get(10)?,
        project: row.get(11)?,
        branch: row.get(7)?,
        last_active: to_time(row.get(8)?),
        subagents: row.get(9)?,
        state,
        marks: SessionMarks {
            starred: row.get(13)?,
            tags: from_json(row.get(14)?)?,
        },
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
            .session_page(SessionFilter::Mine, None, 0, 10, &Default::default())
            .unwrap();
        assert_eq!(ids(&mine), ["new", "old"]);
        assert_eq!(mine.total, 2);
        let headless = index
            .session_page(SessionFilter::Headless, None, 0, 10, &Default::default())
            .unwrap();
        assert_eq!(ids(&headless), ["script"]);
        let everything = index
            .session_page(SessionFilter::Everything, None, 0, 10, &Default::default())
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
    fn a_row_and_a_header_carry_the_marks_and_say_why_resume_is_off() {
        let (_dir, mut index) = temp_index();
        let claude = crate::reader::claude::SOURCE;
        for (source, id, state) in [
            (claude.clone(), "present", SessionState::SourcePresent),
            (claude.clone(), "gone", SessionState::SourceDeleted),
            (TEST, "other", SessionState::SourcePresent),
        ] {
            let mut session = Session::new(source, id, SessionKind::Mine);
            session.see_time(at("10:00:00"));
            index.upsert_session(&session, state).unwrap();
        }
        index.set_starred(&claude, "present", true).unwrap();
        let blocked = |source: &Source, id: &str| {
            let row = index.listed_row(source, id).unwrap().unwrap();
            let detail = index.session_detail(source, id).unwrap().unwrap();
            assert_eq!(row.resume_blocked, detail.resume_blocked, "{id}");
            assert_eq!(row.marks, detail.marks, "{id}");
            row.resume_blocked
        };
        assert_eq!(blocked(&claude, "present"), None);
        assert_eq!(
            blocked(&claude, "gone").as_deref(),
            Some(
                "Its source file is gone, so Claude Code cannot resume it: only the archive copy \
                 is left."
            )
        );
        assert_eq!(
            blocked(&TEST, "other").as_deref(),
            Some("Sessions from test cannot be resumed.")
        );
        // The marks cross the bridge as fields of the row itself.
        let row = index.listed_row(&claude, "present").unwrap().unwrap();
        let json = serde_json::to_value(&row).unwrap();
        assert_eq!(json["starred"], true);
        assert_eq!(json["tags"], serde_json::json!([]));
        assert_eq!(json["resumeBlocked"], serde_json::Value::Null);
        assert!(json.get("marks").is_none());
        assert_eq!(serde_json::from_value::<SessionRow>(json).unwrap(), row);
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
                .session_page(SessionFilter::Mine, None, offset, 10, &Default::default())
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
                .session_page(SessionFilter::Mine, None, 30, 10, &Default::default())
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
            let page = index
                .session_page(filter, None, 0, 100, &Default::default())
                .unwrap();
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
            .session_page(SessionFilter::Everything, None, 0, 100, &Default::default())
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
