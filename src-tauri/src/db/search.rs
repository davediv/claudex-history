//! Search across every message (US-14, D-34, D-81, D-100): the full-text
//! index over each part of each message, kept as messages are stored and
//! deleted, and the query over it.
//!
//! A query's words must all match, a quoted phrase matches exactly, and the
//! last word matches as a prefix while it is being typed. By default only
//! what the person and the agent said is searched. Hits are grouped by the
//! session the library lists — a subagent's under its parent — and the
//! groups ranked by their best hit, with a boost for recent sessions, or
//! ordered newest first.

use std::collections::HashMap;

use rusqlite::{CachedStatement, params};
use serde::{Deserialize, Serialize};

use super::find::{FindPart, searchable};
use super::library::{ChipColumns, ChipFilters, SessionFilter, with_chips};
use super::tags::first_written;
use super::{DbError, Index, SessionRow, from_text, now_ms, to_text};
use crate::model::{Author, Message, MessageKind, Source};

/// Whose words a part of a message holds, which decides whether a default
/// search finds it (D-34).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum SearchKind {
    /// What the person said.
    Person,
    /// What the agent said.
    Agent,
    /// The agent's reasoning.
    Thinking,
    /// What the agent gave a tool: a command, an edit, a call's input.
    ToolInput,
    /// What a tool returned.
    ToolOutput,
    /// Injected text, notes and summaries the transcript shows as context.
    Context,
}

impl SearchKind {
    /// The kinds a default search finds: what the person and the agent said.
    pub const SAID: [Self; 2] = [Self::Person, Self::Agent];

    /// The kinds a search finds with tools and thinking switched on (US-16):
    /// commands, tool output and reasoning besides what was said.
    pub const WITH_TOOLS: [Self; 5] = [
        Self::Person,
        Self::Agent,
        Self::Thinking,
        Self::ToolInput,
        Self::ToolOutput,
    ];
}

/// How a search orders the sessions it found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum SearchOrder {
    /// Best match first, recent sessions boosted.
    #[default]
    Relevance,
    /// Most recently active first.
    Newest,
}

/// A search as the interface asks for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    /// What the person typed.
    pub text: String,
    /// Which sessions the library lists (D-57).
    pub filter: SessionFilter,
    /// How the sessions found are ordered.
    pub order: SearchOrder,
    /// The chips that narrow it (US-17).
    #[serde(default)]
    pub chips: ChipFilters,
    /// Whether commands, tool output and thinking are searched too (US-16).
    #[serde(default)]
    pub include_tools: bool,
}

/// A run of a snippet: matched words, or the text around them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SnippetPiece {
    /// The run's text, as the message has it.
    pub text: String,
    /// Whether these are words the query matched.
    pub matched: bool,
}

/// One part of one message a search matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    /// The session the message is in: the listed session's own id, or a
    /// subagent's (D-80).
    pub session_id: String,
    /// Whether the message is in a subagent of the listed session.
    pub in_subagent: bool,
    /// The message's order in its session.
    pub order: u64,
    /// The part of the message the match is in.
    pub part: FindPart,
    /// Whose words matched.
    pub kind: SearchKind,
    /// The matched words with a little text around them.
    pub snippet: Vec<SnippetPiece>,
}

/// The hits in one session the library lists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SearchGroup {
    /// The session, as the library lists it.
    pub session: SessionRow,
    /// Its best hits, best first.
    pub hits: Vec<SearchHit>,
    /// How many hits it has in all.
    pub hit_count: u32,
}

/// What a search found.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SearchResults {
    /// The sessions found, in the order asked for.
    pub groups: Vec<SearchGroup>,
    /// Whether more sessions matched than are listed.
    pub more: bool,
}

/// The most sessions a search lists.
pub const MAX_GROUPS: usize = 50;
/// The most hits a session shows.
pub const MAX_HITS: usize = 5;
/// The most matching parts a search reads, best first.
const MAX_ROWS: u32 = 2_000;
/// How many days it takes the recency boost to fall to a third.
const RECENCY_DAYS: f64 = 30.0;

/// What marks the start of matched words in a snippet.
const MATCH_START: char = '\u{2}';
/// What marks the end of matched words in a snippet.
const MATCH_END: char = '\u{3}';

/// Adds a part's text to the index; the message's id and the part's place
/// make its rowid.
pub(super) const INSERT_TEXT: &str =
    "INSERT INTO message_text (rowid, text, kind, part) VALUES (?1, ?2, ?3, ?4)";

/// Adds the text of each part of `message`, stored as the message `id`, to
/// the full-text index.
pub(super) fn index_text(
    insert: &mut CachedStatement<'_>,
    id: i64,
    message: &Message,
) -> Result<(), DbError> {
    for (place, (part, texts)) in searchable(message).into_iter().enumerate().take(16) {
        let Some(kind) = kind_of(message, part) else {
            continue;
        };
        // One piece is indexed as it is, without a copy.
        let text = match <[_; 1]>::try_from(texts) {
            Ok([text]) => text,
            Err(texts) => std::borrow::Cow::Owned(texts.join("\n")),
        };
        if text.trim().is_empty() {
            continue;
        }
        insert.execute(params![
            id * 16 + place as i64,
            text,
            to_text(&kind),
            to_text(&part)
        ])?;
    }
    Ok(())
}

/// Whose words the `part` of `message` holds; `None` for a record the
/// reader could not read, which is not searched.
fn kind_of(message: &Message, part: FindPart) -> Option<SearchKind> {
    Some(match part {
        FindPart::Text => match (&message.kind, message.author) {
            (MessageKind::Marker(_), _) | (_, Author::Context) => SearchKind::Context,
            (_, Author::Person) => SearchKind::Person,
            (_, Author::Agent) => SearchKind::Agent,
        },
        FindPart::Thinking => SearchKind::Thinking,
        FindPart::Command | FindPart::Input | FindPart::Diff => SearchKind::ToolInput,
        FindPart::Output => SearchKind::ToolOutput,
        FindPart::Summary => SearchKind::Context,
        FindPart::Raw => return None,
    })
}

/// `text`, as typed, as a full-text query (D-81, D-100): each word must
/// match, a quoted phrase matches exactly, and the last word, or a phrase
/// left open, matches as a prefix while it is being typed. `None` when it
/// holds nothing to search for.
pub fn fts_query(text: &str) -> Option<String> {
    let mut terms: Vec<String> = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if let Some(inner) = rest.strip_prefix('"') {
            match inner.find('"') {
                Some(end) => {
                    terms.extend(phrase(&inner[..end], false));
                    rest = &inner[end + 1..];
                }
                // A phrase still being typed.
                None => {
                    terms.extend(phrase(inner, true));
                    rest = "";
                }
            }
            continue;
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '"')
            .unwrap_or(rest.len());
        let word = &rest[..end];
        rest = &rest[end..];
        // The last word, with no space after it, is still being typed.
        terms.extend(phrase(word, rest.is_empty()));
    }
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// `words` as one quoted phrase, matching its last word as a prefix when
/// `prefix`; `None` when it holds no letter or digit to match.
fn phrase(words: &str, prefix: bool) -> Option<String> {
    if !words.chars().any(char::is_alphanumeric) {
        return None;
    }
    let quoted = format!("\"{}\"", words.trim().replace('"', "\"\""));
    Some(if prefix { quoted + "*" } else { quoted })
}

/// A snippet as the index marked it, in runs.
fn pieces(snippet: &str) -> Vec<SnippetPiece> {
    let mut pieces = Vec::new();
    let mut matched = false;
    let mut current = String::new();
    for c in snippet.chars() {
        if c == MATCH_START || c == MATCH_END {
            if !current.is_empty() {
                pieces.push(SnippetPiece {
                    text: std::mem::take(&mut current),
                    matched,
                });
            }
            matched = c == MATCH_START;
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        pieces.push(SnippetPiece {
            text: current,
            matched,
        });
    }
    pieces
}

/// The listed session's columns in [`matches_query`], which chips hold
/// against: a subagent's parent is from its own source. Each has a name of
/// its own, so a chip's subquery over a table with a column of the same name,
/// such as `own_stars.source`, still reads the listed session's.
const LISTED_COLUMNS: ChipColumns = ChipColumns {
    source: "listed_source",
    session_id: "listed_id",
    project_name: "listed_project",
    branch: "listed_branch",
    models: "listed_models",
    last_active: "listed_last_active",
};

/// The matching parts, best first — or with `newest`, those of the most
/// recently active sessions first — of the sessions a filter (`?2`) lists,
/// with the session the library lists them under: a subagent's parent. Only
/// parts of the kinds `?3` names count, at most `?4` of them, and the
/// listed session must hold every chip (`?5` on).
fn matches_query(newest: bool) -> String {
    format!(
        "SELECT text_kind, text_part, snip, rank, ord, source, session_id, kind,
            listed_id, listed_last_active
        FROM (
            SELECT message_text.kind AS text_kind, message_text.part AS text_part,
                snippet(message_text, 0, char(2), char(3), '…', 14) AS snip,
                bm25(message_text) AS rank, messages.ord AS ord,
                sessions.source AS source, sessions.session_id AS session_id,
                sessions.kind AS kind, sessions.source AS listed_source,
                coalesce(parent.session_id, sessions.session_id) AS listed_id,
                coalesce(parent.kind, sessions.kind) AS listed_kind,
                coalesce(parent.last_active, sessions.last_active) AS listed_last_active,
                CASE WHEN parent.id IS NULL THEN sessions.branch ELSE parent.branch END
                    AS listed_branch,
                CASE WHEN parent.id IS NULL THEN sessions.models ELSE parent.models END
                    AS listed_models,
                projects.name AS listed_project
            FROM message_text
            JOIN messages ON messages.id = message_text.rowid / 16
            JOIN sessions ON sessions.id = messages.session_id
            LEFT JOIN sessions AS parent ON sessions.kind = 'subagent'
                AND parent.source = sessions.source
                AND parent.session_id = sessions.parent_session_id
            LEFT JOIN projects
                ON projects.id = coalesce(parent.project_id, sessions.project_id)
            WHERE message_text MATCH ?1
                AND message_text.kind IN (SELECT value FROM json_each(?3))
        )
        WHERE listed_kind <> 'subagent' AND (?2 IS NULL OR listed_kind = ?2)
            AND {}
        ORDER BY {}
        LIMIT ?4",
        ChipFilters::conditions(&LISTED_COLUMNS, 5),
        if newest {
            "listed_last_active DESC, rank"
        } else {
            "rank"
        }
    )
}

/// A group being gathered.
struct Gathering {
    source: Source,
    id: String,
    last_active: Option<i64>,
    best: f64,
    hits: Vec<SearchHit>,
    hit_count: u32,
}

impl Index {
    /// The messages `query` matches, among what the person and the agent
    /// said — and commands, tool output and thinking when the query
    /// includes tools — grouped by the session the library lists (US-14,
    /// US-16).
    pub fn search(&self, query: &SearchQuery) -> Result<SearchResults, DbError> {
        let kinds: &[SearchKind] = if query.include_tools {
            &SearchKind::WITH_TOOLS
        } else {
            &SearchKind::SAID
        };
        self.search_kinds(query, kinds)
    }

    /// The parts of messages of the `kinds` given that `query` matches,
    /// grouped by the session the library lists.
    fn search_kinds(
        &self,
        query: &SearchQuery,
        kinds: &[SearchKind],
    ) -> Result<SearchResults, DbError> {
        let Some(fts) = fts_query(&query.text) else {
            return Ok(SearchResults {
                groups: Vec::new(),
                more: false,
            });
        };
        let kinds = serde_json::to_string(kinds)?;
        let kind = query.filter.kind();
        let chipped = query.chips.params()?;
        let mut statement = self
            .conn
            .prepare_cached(&matches_query(query.order == SearchOrder::Newest))?;
        let mut rows = statement.query(with_chips([&fts, &kind, &kinds, &MAX_ROWS], &chipped))?;
        let mut groups: Vec<Gathering> = Vec::new();
        let mut at: HashMap<(String, String), usize> = HashMap::new();
        let mut read = 0;
        while let Some(row) = rows.next()? {
            read += 1;
            let source: String = row.get(5)?;
            let listed: String = row.get(8)?;
            let rank: f64 = row.get(3)?;
            let index = *at
                .entry((source.clone(), listed.clone()))
                .or_insert_with(|| {
                    groups.push(Gathering {
                        source: Source::from(source.clone()),
                        id: listed.clone(),
                        last_active: row.get(9).ok().flatten(),
                        best: -rank,
                        hits: Vec::new(),
                        hit_count: 0,
                    });
                    groups.len() - 1
                });
            let group = &mut groups[index];
            group.hit_count += 1;
            if group.hits.len() < MAX_HITS {
                let session_id: String = row.get(6)?;
                group.hits.push(SearchHit {
                    in_subagent: session_id != listed,
                    session_id,
                    order: row.get(4)?,
                    part: from_text(row.get(1)?)?,
                    kind: from_text(row.get(0)?)?,
                    snippet: pieces(&row.get::<_, String>(2)?),
                });
            }
        }
        drop(rows);

        let now = now_ms();
        let boost = |group: &Gathering| {
            let age_days = group.last_active.map_or(f64::INFINITY, |time| {
                (now - time).max(0) as f64 / 86_400_000.0
            });
            group.best * (1.0 + 0.5 * (-age_days / RECENCY_DAYS).exp())
        };
        match query.order {
            SearchOrder::Relevance => {
                groups.sort_by(|a, b| boost(b).total_cmp(&boost(a)));
            }
            SearchOrder::Newest => {
                groups.sort_by_key(|group| std::cmp::Reverse(group.last_active));
            }
        }
        // Past the parts read there may be other sessions too.
        let more = groups.len() > MAX_GROUPS || read == MAX_ROWS;
        let mut found = Vec::with_capacity(groups.len().min(MAX_GROUPS));
        for group in groups.into_iter().take(MAX_GROUPS) {
            if let Some(session) = self.listed_row(&group.source, &group.id)? {
                found.push(SearchGroup {
                    session,
                    hits: group.hits,
                    hit_count: group.hit_count,
                });
            }
        }
        Ok(SearchResults {
            groups: found,
            more,
        })
    }
}

/// A chip whose values are suggested from the index while it is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum SuggestKind {
    Project,
    Branch,
    Model,
    Tag,
}

impl Index {
    /// Up to eight values the index holds for the chip `kind` that start
    /// with `prefix`, case aside, to suggest while an operator is typed
    /// (US-17).
    pub fn chip_values(&self, kind: SuggestKind, prefix: &str) -> Result<Vec<String>, DbError> {
        let sql = match kind {
            SuggestKind::Project => {
                "SELECT DISTINCT name FROM projects WHERE name LIKE ?1 || '%' ESCAPE '\\'
                ORDER BY name LIMIT 8"
            }
            SuggestKind::Branch => {
                "SELECT DISTINCT branch FROM sessions
                WHERE branch IS NOT NULL AND branch LIKE ?1 || '%' ESCAPE '\\'
                ORDER BY branch LIMIT 8"
            }
            SuggestKind::Model => {
                "SELECT DISTINCT used.value FROM sessions, json_each(sessions.models) AS used
                WHERE used.value LIKE ?1 || '%' ESCAPE '\\' ORDER BY used.value LIMIT 8"
            }
            // The person's own tags, each once whatever its case and as the
            // sidebar spells it (US-34).
            SuggestKind::Tag => concat!(
                "SELECT ",
                first_written!(),
                " FROM own_tags WHERE tag LIKE ?1 || '%' ESCAPE '\\'
                GROUP BY own_tags.tag ORDER BY own_tags.tag COLLATE NOCASE LIMIT 8"
            ),
        };
        // LIKE's wildcards are escaped, so `fix_` matches only an underscore.
        let literal = prefix
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let mut statement = self.conn.prepare_cached(sql)?;
        let values = statement
            .query_map([literal], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(values)
    }
}

#[cfg(test)]
mod tests;
