//! Stars and tags (US-33, US-34, D-26, D-84): the person's own marks on
//! sessions, in own-data tables keyed by each session's source and id, so a
//! rebuild of the index and the source file's deletion leave them in place
//! (NFR-10). Nothing here reads or writes a vendor's store (NFR-01).

use rusqlite::params;
use serde::Serialize;

use super::library::{SessionFilter, listed};
use super::{DbError, Index, now_ms};
use crate::model::Source;

/// The longest a tag may be, in characters.
pub const TAG_MAX_CHARS: usize = 64;

/// The stars and tags the library's filter lists, for the sidebar: how many
/// sessions are starred, and each tag in use with how many sessions hold it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct MarkCounts {
    /// How many listed sessions are starred.
    pub starred: u32,
    /// Each tag a listed session holds, by name, case aside.
    pub tags: Vec<TagCount>,
}

/// A tag in use, and how many listed sessions hold it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct TagCount {
    pub name: String,
    pub sessions: u32,
}

/// A session's own marks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SessionMarks {
    pub starred: bool,
    /// Its tags, by name, case aside.
    pub tags: Vec<String>,
}

/// `raw` as a tag: trimmed, with each run of spaces made one; or why it
/// cannot be one.
pub fn tag_name(raw: &str) -> Result<String, String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return Err("A tag needs a name.".into());
    }
    if name.chars().count() > TAG_MAX_CHARS {
        return Err(format!(
            "A tag can be at most {TAG_MAX_CHARS} characters long."
        ));
    }
    Ok(name)
}

impl Index {
    /// Stars the session `id` from `source`, or takes its star away.
    pub fn set_starred(&mut self, source: &Source, id: &str, starred: bool) -> Result<(), DbError> {
        if starred {
            self.conn.execute(
                "INSERT OR IGNORE INTO own_stars (source, session_id, starred_at)
                VALUES (?1, ?2, ?3)",
                params![source.id(), id, now_ms()],
            )?;
        } else {
            self.conn.execute(
                "DELETE FROM own_stars WHERE source = ?1 AND session_id = ?2",
                params![source.id(), id],
            )?;
        }
        Ok(())
    }

    /// Gives the session `id` from `source` the tag `name`, unless it holds
    /// it already, case aside, and returns its marks.
    pub fn add_tag(
        &mut self,
        source: &Source,
        id: &str,
        name: &str,
    ) -> Result<SessionMarks, DbError> {
        self.conn.execute(
            "INSERT OR IGNORE INTO own_tags (source, session_id, tag, tagged_at)
            VALUES (?1, ?2, ?3, ?4)",
            params![source.id(), id, name, now_ms()],
        )?;
        self.marks(source, id)
    }

    /// Takes the tag `name`, case aside, off the session `id` from `source`,
    /// and returns its marks.
    pub fn remove_tag(
        &mut self,
        source: &Source,
        id: &str,
        name: &str,
    ) -> Result<SessionMarks, DbError> {
        self.conn.execute(
            "DELETE FROM own_tags WHERE source = ?1 AND session_id = ?2 AND tag = ?3",
            params![source.id(), id, name],
        )?;
        self.marks(source, id)
    }

    /// The session `id` from `source`'s marks, whether or not it is indexed.
    pub fn marks(&self, source: &Source, id: &str) -> Result<SessionMarks, DbError> {
        let starred = self
            .conn
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM own_stars WHERE source = ?1 AND session_id = ?2)",
            )?
            .query_row(params![source.id(), id], |row| row.get(0))?;
        let tags = self
            .conn
            .prepare_cached(
                "SELECT tag FROM own_tags WHERE source = ?1 AND session_id = ?2
                ORDER BY tag COLLATE NOCASE",
            )?
            .query_map(params![source.id(), id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(SessionMarks { starred, tags })
    }

    /// How many of the sessions `filter` lists are starred, and each tag
    /// they hold with how many hold it, by name. A tag no session listed
    /// holds is not among them.
    pub fn mark_counts(&self, filter: SessionFilter) -> Result<MarkCounts, DbError> {
        let kind = filter.kind();
        let starred = self
            .conn
            .prepare_cached(concat!(
                "SELECT count(*) FROM own_stars JOIN sessions
                    ON sessions.source = own_stars.source
                    AND sessions.session_id = own_stars.session_id
                WHERE ",
                listed!()
            ))?
            .query_row(params![kind], |row| row.get(0))?;
        let tags = self
            .conn
            .prepare_cached(concat!(
                // A tag shows as it was first written.
                "SELECT (SELECT first.tag FROM own_tags AS first WHERE first.tag = own_tags.tag
                        ORDER BY first.tagged_at, first.source, first.session_id LIMIT 1),
                    count(*)
                FROM own_tags JOIN sessions
                    ON sessions.source = own_tags.source
                    AND sessions.session_id = own_tags.session_id
                WHERE ",
                listed!(),
                " GROUP BY own_tags.tag ORDER BY own_tags.tag COLLATE NOCASE"
            ))?
            .query_map(params![kind], |row| {
                Ok(TagCount {
                    name: row.get(0)?,
                    sessions: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(MarkCounts { starred, tags })
    }
}

#[cfg(test)]
mod tests;
