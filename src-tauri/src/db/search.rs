//! Search across every message (US-14, D-34, D-81, D-100): the full-text
//! index over each part of each message, kept as messages are stored and
//! deleted, and the query over it.
//!
//! A query's words must all match, a quoted phrase matches exactly, and the
//! last word matches as a prefix while it is being typed, once it has two
//! characters. By default only what the person and the agent said is
//! searched. Hits are grouped by the session the library lists — a
//! subagent's under the session that started it — and the groups ranked by
//! their best hit, with a boost for recent sessions, or ordered newest
//! first. A part's rowid says where it is, so a search ranks and groups
//! every match from the index alone (NFR-02).

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::find::{FindPart, searchable};
use super::library::{ChipFilters, SESSION_COLUMNS, SessionFilter, with_chips};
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
    /// Whether nothing was searched because the query is one letter or
    /// digit still being typed: the person is asked for another (PRD §3.4).
    pub too_short: bool,
}

/// The most sessions a search lists.
pub const MAX_GROUPS: usize = 50;
/// The most hits a session shows.
pub const MAX_HITS: usize = 5;
/// The most matching parts a search ranks (NFR-02). A query that matches
/// more across the library, such as a very common word or the first letters
/// of one, ranks those of the most recently active sessions instead, up to
/// about as many of their messages.
const RANKED: u32 = 20_000;
/// How many days it takes the recency boost to fall to a third.
const RECENCY_DAYS: f64 = 30.0;

/// What marks the start of matched words in a snippet.
const MATCH_START: char = '\u{2}';
/// What marks the end of matched words in a snippet.
const MATCH_END: char = '\u{3}';

/// Where a part's rowid in the full-text index keeps each fact about it
/// (`schema/0017_search_places.sql`): which group of kinds it is in, its
/// session's row, its message's order and its kind, from the top bit down.
const GROUP_SHIFT: u32 = 60;
const SESSION_SHIFT: u32 = 28;
const ORDER_SHIFT: u32 = 4;
/// How many session rows, and orders in a session, the rowid has room for.
/// No library comes near either; a part past them is not indexed.
const SESSION_ROWS: i64 = 1 << (GROUP_SHIFT - SESSION_SHIFT);
const ORDERS: u64 = 1 << (SESSION_SHIFT - ORDER_SHIFT);

impl SearchKind {
    /// Every kind, in the order of their codes in a rowid.
    const CODED: [Self; 6] = [
        Self::Person,
        Self::Agent,
        Self::Thinking,
        Self::ToolInput,
        Self::ToolOutput,
        Self::Context,
    ];

    /// Its code in a rowid.
    fn code(self) -> i64 {
        Self::CODED
            .iter()
            .position(|kind| *kind == self)
            .unwrap_or(0) as i64
    }

    /// The group of kinds a search reads together: what was said, thinking
    /// and tools, and context.
    fn group(self) -> i64 {
        match self {
            Self::Person | Self::Agent => 0,
            Self::Thinking | Self::ToolInput | Self::ToolOutput => 1,
            Self::Context => 2,
        }
    }
}

/// The full-text table each group of kinds is kept in, by the group's
/// number: what the person and the agent said, thinking and tools, and
/// context. A query reads only its groups' tables, and the first letters of
/// a word it is still typing are expanded over their text alone: what was
/// said is a small part of all the text, most of it tool output.
const TEXT_TABLES: [&str; 3] = ["message_text", "tool_text", "context_text"];

/// The trigram index of what the person and the agent said (D-100), which
/// finds a piece inside a word: `SessionMeta` in `parseSessionMetaRecord`,
/// 並び順 inside a sentence. It keeps no text of its own but reads that of
/// `message_text`, at the same rowids (`schema/0018_search_trigrams.sql`).
pub(super) const TRIGRAM_TABLE: &str = "message_trigram";
/// How much a part found only as a piece inside a word counts against one
/// found by its words, so the same text found as words ranks first.
const PIECE_WEIGHT: f64 = 0.5;
/// How many words a snippet shows around its match.
const SNIPPET_WORDS: u32 = 14;
/// How many characters a trigram index's snippet shows, as it counts
/// characters rather than words: as many as it can.
const SNIPPET_CHARACTERS: u32 = 64;

/// The rowid of the part of kind `kind` of the message at `order` in the
/// session at `session_row`; `None` past the room the layout has.
fn text_row(session_row: i64, order: u64, kind: SearchKind) -> Option<i64> {
    ((0..SESSION_ROWS).contains(&session_row) && order < ORDERS).then(|| {
        kind.group() << GROUP_SHIFT
            | session_row << SESSION_SHIFT
            | (order as i64) << ORDER_SHIFT
            | kind.code()
    })
}

/// The table the part at `rowid` is kept in.
fn table_of(rowid: i64) -> &'static str {
    TEXT_TABLES[(rowid >> GROUP_SHIFT) as usize % TEXT_TABLES.len()]
}

/// The row of the session the part at `rowid` is in.
fn session_of(rowid: i64) -> i64 {
    (rowid >> SESSION_SHIFT) & (SESSION_ROWS - 1)
}

/// The order of the message the part at `rowid` is in.
fn order_of(rowid: i64) -> u64 {
    (rowid >> ORDER_SHIFT) as u64 & (ORDERS - 1)
}

/// Whose words the part at `rowid` holds.
fn kind_at(rowid: i64) -> SearchKind {
    SearchKind::CODED[(rowid & 15) as usize % SearchKind::CODED.len()]
}

/// Adds the text of each part of `messages`, in the session at
/// `session_row`, to the full-text table of its group, at the rowid that
/// says where it is, in the order of their rowids: a table writes out what
/// it holds whenever a rowid falls below the one before it.
pub(super) fn index_texts(
    conn: &Connection,
    session_row: i64,
    messages: &[Message],
) -> Result<(), DbError> {
    let mut parts = Vec::new();
    for message in messages {
        for (part, texts) in searchable(message) {
            let Some(row) =
                kind_of(message, part).and_then(|kind| text_row(session_row, message.order, kind))
            else {
                continue;
            };
            // One piece is indexed as it is, without a copy.
            let text = match <[_; 1]>::try_from(texts) {
                Ok([text]) => text,
                Err(texts) => std::borrow::Cow::Owned(texts.join("\n")),
            };
            if !text.trim().is_empty() {
                parts.push((row, text, part));
            }
        }
    }
    parts.sort_by_key(|(row, ..)| *row);
    for (row, text, part) in parts {
        let table = table_of(row);
        conn.prepare_cached(&format!(
            "INSERT INTO {table} (rowid, text, part) VALUES (?1, ?2, ?3)"
        ))?
        .execute(params![row, text, to_text(&part)])?;
        // What was said is found by pieces inside its words too.
        if table == TEXT_TABLES[0] {
            conn.prepare_cached(&format!(
                "INSERT INTO {TRIGRAM_TABLE} (rowid, text) VALUES (?1, ?2)"
            ))?
            .execute(params![row, text])?;
        }
    }
    Ok(())
}

/// Deletes the text of every part of the session at `session_row` from the
/// full-text tables, as its messages are about to be read again. A deleted
/// session's goes by the trigger `session_text_goes`, which does the same.
pub(super) fn delete_text(conn: &Connection, session_row: i64) -> Result<(), DbError> {
    // The trigram index reads the text it removes, so it goes first.
    let tables = std::iter::once((0, TRIGRAM_TABLE)).chain((0_i64..).zip(TEXT_TABLES));
    for (group, table) in tables {
        let start = group << GROUP_SHIFT | session_row << SESSION_SHIFT;
        conn.prepare_cached(&format!(
            "DELETE FROM {table} WHERE rowid >= ?1 AND rowid < ?2"
        ))?
        .execute(params![start, start + (1 << SESSION_SHIFT)])?;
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
    rendered(&terms(text))
}

/// One term of a query: words that must match in a row, the last of them as
/// a prefix while it is still being typed.
struct Term<'a> {
    words: &'a str,
    prefix: bool,
}

/// The terms of `text`, as typed: those that hold a letter or digit to match.
fn terms(text: &str) -> Vec<Term<'_>> {
    let mut terms = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if let Some(inner) = rest.strip_prefix('"') {
            match inner.find('"') {
                Some(end) => {
                    terms.push(Term {
                        words: &inner[..end],
                        prefix: false,
                    });
                    rest = &inner[end + 1..];
                }
                // A phrase still being typed.
                None => {
                    terms.push(Term {
                        words: inner,
                        prefix: true,
                    });
                    rest = "";
                }
            }
            continue;
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '"')
            .unwrap_or(rest.len());
        let words = &rest[..end];
        rest = &rest[end..];
        // The last word, with no space after it, is still being typed.
        terms.push(Term {
            words,
            prefix: rest.is_empty(),
        });
    }
    terms.retain(|term| term.words.chars().any(char::is_alphanumeric));
    terms
}

/// `terms` as a full-text query, each a quoted phrase; `None` when there
/// are none.
fn rendered(terms: &[Term<'_>]) -> Option<String> {
    let phrases: Vec<String> = terms
        .iter()
        .map(|term| {
            let quoted = format!("\"{}\"", term.words.trim().replace('"', "\"\""));
            if term.prefix { quoted + "*" } else { quoted }
        })
        .collect();
    (!phrases.is_empty()).then(|| phrases.join(" "))
}

/// What a search looks for in `text`: its full-text query, and whether it
/// was left with nothing to search for by a last word of one letter or
/// digit still being typed (PRD §3.4). Such a word is left out until a
/// second character follows it: as a prefix it would match nearly every
/// word in the index, below its prefixes of two and three characters, and
/// make the person wait for it.
fn searched(text: &str) -> (Option<String>, bool) {
    let (terms, shortened) = searched_terms(text);
    let query = rendered(&terms);
    let too_short = shortened && query.is_none();
    (query, too_short)
}

/// The terms a search looks for in `text`, and whether a last word of one
/// letter or digit still being typed was left out ([`searched`]).
fn searched_terms(text: &str) -> (Vec<Term<'_>>, bool) {
    let mut terms = terms(text);
    let mut shortened = false;
    if let Some(last) = terms.last_mut().filter(|term| term.prefix) {
        // The word being typed: the last run of letters and digits, which
        // the index matches as a prefix.
        let mut word = last
            .words
            .char_indices()
            .rev()
            .skip_while(|(_, c)| !c.is_alphanumeric())
            .take_while(|(_, c)| c.is_alphanumeric());
        let start = word.next().map(|(at, _)| at);
        if let (Some(start), None) = (start, word.next()) {
            // The words before it are whole.
            last.words = &last.words[..start];
            last.prefix = false;
            shortened = true;
        }
    }
    terms.retain(|term| term.words.chars().any(char::is_alphanumeric));
    (terms, shortened)
}

/// The trigram index's query for `text`: each term as a piece to find
/// anywhere, inside a word too. Only while the last word is still being
/// typed, as its prefix is: a query finished with a space or a closing
/// quote matches whole words. `None` too when a term has fewer than three
/// characters, which no trigram holds: such a query keeps word-and-prefix
/// matching alone (D-100).
fn trigrams(text: &str) -> Option<String> {
    let (terms, _) = searched_terms(text);
    if !terms.last().is_some_and(|term| term.prefix) {
        return None;
    }
    let pieces: Option<Vec<String>> = terms
        .iter()
        .map(|term| {
            let piece = term.words.trim();
            (piece.chars().count() >= 3).then(|| format!("\"{}\"", piece.replace('"', "\"\"")))
        })
        .collect();
    pieces
        .filter(|pieces| !pieces.is_empty())
        .map(|pieces| pieces.join(" "))
}

/// A trigram index's `snippet`, which it cuts by characters, without the
/// pieces of words it cut at its ends: from the first space after an
/// opening ellipsis, and to the last before a closing one, outside the
/// matches. Text written without spaces is left as cut.
fn whole_words(snippet: &str) -> String {
    let (mut text, mut opening, mut closing) = (snippet, "", "");
    if let Some(rest) = text.strip_prefix('…') {
        let first = rest.find(MATCH_START).unwrap_or(rest.len());
        if let Some(space) = rest[..first].find(char::is_whitespace) {
            (text, opening) = (rest[space..].trim_start(), "…");
        }
    }
    if let Some(rest) = text.strip_suffix('…') {
        let last = rest
            .rfind(MATCH_END)
            .map_or(0, |at| at + MATCH_END.len_utf8());
        if let Some(space) = rest[last..].rfind(char::is_whitespace) {
            (text, closing) = (rest[..last + space].trim_end(), "…");
        }
    }
    format!("{opening}{text}{closing}")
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

/// The tables the parts of `kinds` are kept in, and the kinds' codes as
/// bits: a search reads only the groups it needs.
fn scope(kinds: &[SearchKind]) -> (Vec<&'static str>, i64) {
    let mut groups: Vec<usize> = kinds.iter().map(|kind| kind.group() as usize).collect();
    groups.sort_unstable();
    groups.dedup();
    let codes = kinds.iter().fold(0, |codes, kind| codes | 1 << kind.code());
    (
        groups.into_iter().map(|group| TEXT_TABLES[group]).collect(),
        codes,
    )
}

/// The parts of `table` the full-text query `?1` matches whose kinds' codes
/// are bits of `?2`, as `columns`.
fn matching(table: &str, columns: &str) -> String {
    format!(
        "SELECT {columns} FROM {table}
        WHERE {table} MATCH ?1 AND (?2 >> ({table}.rowid & 15)) & 1"
    )
}

/// How many parts of `table` match, counting no further than `?3`: whether
/// a search can rank every one. Counting reads only the index's lists of
/// rows.
fn count_query(table: &str) -> String {
    format!(
        "SELECT count(*) FROM ({} LIMIT ?3)",
        matching(table, &format!("{table}.rowid"))
    )
}

/// Every matching part of `table` with its rank, lower is better; with a
/// list of session rows `?3`, those in these sessions only, ranked alone.
fn rank_query(table: &str) -> String {
    format!(
        "{} AND (?3 IS NULL OR ({table}.rowid >> {SESSION_SHIFT}) & {} IN
            (SELECT value FROM json_each(?3)))",
        matching(table, &format!("{table}.rowid, bm25({table})")),
        SESSION_ROWS - 1
    )
}

/// The part and snippet of each part of `table` at a rowid `?4` lists, all
/// between `?2` and `?3`. The list is read as a filter, so the query is set
/// up once rather than for each part. The trigram index keeps no part: it
/// is the word index's, at the same rowid.
fn snippets_query(table: &str) -> String {
    let (part, tokens) = if table == TRIGRAM_TABLE {
        (
            format!(
                "(SELECT part FROM {} WHERE rowid = {table}.rowid)",
                TEXT_TABLES[0]
            ),
            SNIPPET_CHARACTERS,
        )
    } else {
        (format!("{table}.part"), SNIPPET_WORDS)
    };
    format!(
        "SELECT {table}.rowid, {part},
            snippet({table}, 0, char(2), char(3), '…', {tokens})
        FROM {table}
        WHERE {table} MATCH ?1 AND {table}.rowid >= ?2 AND {table}.rowid <= ?3
            AND +{table}.rowid IN (SELECT value FROM json_each(?4))"
    )
}

/// Each step of a walk up or down a family of sessions starts from the row
/// it reached, as `CROSS JOIN` keeps it, and finds a session's subagents by
/// their parent, as the `+` before their kind keeps it: left to choose,
/// SQLite scans every subagent for each row instead.
///
/// The session each session row `?1` lists is listed under — its own, or
/// the one that started it, however deeply nested (D-80) — when the filter
/// `?2` lists that session and it holds every chip (`?3` on): the row, its
/// own id, and the listed session's row, source, id and last activity.
fn listed_query() -> String {
    format!(
        "WITH RECURSIVE up (own, at) AS (
            SELECT value, value FROM json_each(?1)
            UNION
            SELECT up.own, parent.id FROM up
            CROSS JOIN sessions AS child ON child.id = up.at AND child.kind = 'subagent'
            CROSS JOIN sessions AS parent ON parent.source = child.source
                AND parent.session_id = child.parent_session_id
        )
        SELECT up.own, own.session_id, sessions.id, sessions.source, sessions.session_id,
            sessions.last_active
        FROM up
        JOIN sessions ON sessions.id = up.at AND sessions.kind <> 'subagent'
        JOIN sessions AS own ON own.id = up.own
        LEFT JOIN projects ON projects.id = sessions.project_id
        WHERE (?2 IS NULL OR sessions.kind = ?2) AND {}",
        ChipFilters::conditions(&SESSION_COLUMNS, 3)
    )
}

/// The `?2` most recently active sessions the filter `?1` lists that hold
/// every chip (`?3` on), newest first, each with the sessions its matches
/// may be in — its own and its subagents', however deeply nested — and how
/// many messages each of those holds.
fn recent_query() -> String {
    format!(
        "WITH RECURSIVE listed (id, at) AS (
            SELECT sessions.id, row_number() OVER (
                ORDER BY sessions.last_active DESC, sessions.id)
            FROM sessions LEFT JOIN projects ON projects.id = sessions.project_id
            WHERE sessions.kind <> 'subagent' AND (?1 IS NULL OR sessions.kind = ?1) AND {}
            ORDER BY sessions.last_active DESC, sessions.id
            LIMIT ?2
        ),
        family (listed, at, own) AS (
            SELECT id, at, id FROM listed
            UNION
            SELECT family.listed, family.at, child.id FROM family
            CROSS JOIN sessions AS parent ON parent.id = family.own
            CROSS JOIN sessions AS child ON child.source = parent.source
                AND child.parent_session_id = parent.session_id AND +child.kind = 'subagent'
        )
        SELECT family.listed, family.own, sessions.next_order
        FROM family JOIN sessions ON sessions.id = family.own
        ORDER BY family.at",
        ChipFilters::conditions(&SESSION_COLUMNS, 3)
    )
}

/// How many of the most recently active sessions a search over them takes
/// at most: more than it lists, as some hold no match.
const RECENT_SESSIONS: u32 = 1_000;

/// The matches a search ranked in one session, its own or a subagent's.
#[derive(Default)]
struct Matched {
    count: u32,
    /// Its best matches, as rank and rowid, best first.
    best: Vec<(f64, i64)>,
}

impl Matched {
    fn add(&mut self, rank: f64, rowid: i64) {
        self.count += 1;
        let at = self
            .best
            .partition_point(|&(other, row)| (other, row) <= (rank, rowid));
        if at < MAX_HITS {
            self.best.insert(at, (rank, rowid));
            self.best.truncate(MAX_HITS);
        }
    }
}

/// The matches gathered for one session the library lists.
struct Group {
    source: Source,
    id: String,
    last_active: Option<i64>,
    hit_count: u32,
    /// Its best matches, as rank, rowid and the row of the session they
    /// are in, best first.
    best: Vec<(f64, i64, i64)>,
}

/// Each matching session's own id, and whether it is a subagent of the
/// session it is listed under, by row.
type OwnIds = HashMap<i64, (String, bool)>;

impl Group {
    /// Its best match's score, higher is better.
    fn score(&self) -> f64 {
        self.best
            .first()
            .map_or(f64::NEG_INFINITY, |&(rank, ..)| -rank)
    }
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
    /// grouped by the session the library lists (NFR-02). Every match is
    /// ranked, and grouped, from the index alone: a part's rowid says its
    /// session, message and kind. When more parts match than a search
    /// ranks, those in the most recently active sessions are ranked, and
    /// more is said to match. Snippets are made for the hits listed only.
    fn search_kinds(
        &self,
        query: &SearchQuery,
        kinds: &[SearchKind],
    ) -> Result<SearchResults, DbError> {
        self.search_ranking(query, kinds, RANKED)
    }

    /// [`Index::search_kinds`], ranking at most about `ranked` parts.
    fn search_ranking(
        &self,
        query: &SearchQuery,
        kinds: &[SearchKind],
        ranked: u32,
    ) -> Result<SearchResults, DbError> {
        let (fts, too_short) = searched(&query.text);
        let Some(fts) = fts else {
            return Ok(SearchResults {
                groups: Vec::new(),
                more: false,
                too_short,
            });
        };
        let (tables, codes) = scope(kinds);
        let filter = query.filter.kind();
        let chipped = query.chips.params()?;
        // Each table read, with its query: what was said is searched for
        // pieces inside its words too, when the query's terms are long
        // enough.
        let mut sources: Vec<(&str, String)> =
            tables.iter().map(|table| (*table, fts.clone())).collect();
        if let Some(pieces) =
            trigrams(&query.text).filter(|_| tables.first() == Some(&TEXT_TABLES[0]))
        {
            sources.insert(1, (TRIGRAM_TABLE, pieces));
        }

        // Counted no further than past what a search ranks, what was said
        // first: past it, the tables after are not counted. A part found as
        // a piece is mostly found as words too, so what was said counts as
        // the larger of the two.
        let (mut count, mut said_past) = (0, false);
        for (table, text) in &sources {
            if count > ranked {
                break;
            }
            let pieces = *table == TRIGRAM_TABLE;
            let limit = if pieces {
                ranked + 1
            } else {
                ranked + 1 - count
            };
            let counted = |text: &str| -> Result<u32, DbError> {
                Ok(self
                    .conn
                    .prepare_cached(&count_query(table))?
                    .query_row(params![text, codes, limit], |row| row.get(0))?)
            };
            // A word still being typed is counted first as typed, which
            // needs no expanding into every word it begins: past the limit
            // as typed, it is past it as a prefix.
            let mut found = text.strip_suffix('*').map_or(Ok(0), counted)?;
            if found < limit {
                found = counted(text)?;
            }
            count = if pieces {
                count.max(found)
            } else {
                count + found
            };
            said_past |= *table == TEXT_TABLES[0] && found > ranked;
        }
        // When the words alone match more of what was said than a search
        // ranks, as a common word does, pieces inside words are not searched:
        // they are mostly the same parts, and the rest is noise, "the" inside
        // "other".
        if said_past {
            sources.retain(|(table, _)| *table != TRIGRAM_TABLE);
        }
        let (recent, all_listed) = if count > ranked {
            let (owns, all) = self.recent_sessions(filter, &chipped, ranked)?;
            (Some(serde_json::to_string(&owns)?), all)
        } else {
            (None, true)
        };
        let mut matched: HashMap<i64, Matched> = HashMap::new();
        // The parts of what was said found by their words, and those found
        // only as pieces inside words.
        let (mut as_words, mut as_pieces) = (HashSet::new(), HashSet::new());
        for (table, text) in &sources {
            let ranks: Vec<(i64, f64)> = self
                .conn
                .prepare_cached(&rank_query(table))?
                .query_map(params![text, codes, recent], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?
                .collect::<rusqlite::Result<_>>()?;
            // Each table ranks against its own text, a tool's output against
            // all tool output: its best match counts as -1, so the tables'
            // ranks compare, and ties go to what was said, whose rowids are
            // lowest. A piece counts less than words.
            let best = ranks
                .iter()
                .map(|&(_, rank)| rank)
                .fold(-f64::MIN_POSITIVE, f64::min);
            let weight = if *table == TRIGRAM_TABLE {
                PIECE_WEIGHT
            } else {
                1.0
            };
            for (rowid, rank) in ranks {
                if *table == TEXT_TABLES[0] {
                    as_words.insert(rowid);
                } else if *table == TRIGRAM_TABLE {
                    // A part found by its words too is listed once, as words.
                    if as_words.contains(&rowid) {
                        continue;
                    }
                    as_pieces.insert(rowid);
                }
                matched
                    .entry(session_of(rowid))
                    .or_default()
                    .add(weight * rank / -best, rowid);
            }
        }

        let (mut groups, own_ids) = self.listed_groups(matched, filter, &chipped)?;
        let now = now_ms();
        let boost = |group: &Group| {
            let age_days = group.last_active.map_or(f64::INFINITY, |time| {
                (now - time).max(0) as f64 / 86_400_000.0
            });
            group.score() * (1.0 + 0.5 * (-age_days / RECENCY_DAYS).exp())
        };
        // Best match first, then the order asked for: ties keep it.
        groups.sort_by(|a, b| {
            b.score()
                .total_cmp(&a.score())
                .then_with(|| b.last_active.cmp(&a.last_active))
                .then_with(|| a.id.cmp(&b.id))
        });
        match query.order {
            SearchOrder::Relevance => groups.sort_by(|a, b| boost(b).total_cmp(&boost(a))),
            SearchOrder::Newest => {
                groups.sort_by_key(|group| std::cmp::Reverse(group.last_active));
            }
        }
        // Sessions past those ranked may match too.
        let more = groups.len() > MAX_GROUPS || !all_listed;
        groups.truncate(MAX_GROUPS);

        let mut snippets = self.snippets(&sources, &groups, &as_pieces)?;
        let mut found = Vec::with_capacity(groups.len());
        for group in groups {
            let Some(session) = self.listed_row(&group.source, &group.id)? else {
                continue;
            };
            let hits = group
                .best
                .iter()
                .filter_map(|&(_, rowid, own)| {
                    let (part, snippet) = snippets.remove(&rowid)?;
                    let (session_id, in_subagent) = own_ids.get(&own)?.clone();
                    Some(SearchHit {
                        session_id,
                        in_subagent,
                        order: order_of(rowid),
                        part,
                        kind: kind_at(rowid),
                        snippet,
                    })
                })
                .collect();
            found.push(SearchGroup {
                session,
                hits,
                hit_count: group.hit_count,
            });
        }
        Ok(SearchResults {
            groups: found,
            more,
            too_short: false,
        })
    }

    /// The session rows a search ranks when more parts match than it can:
    /// those of the most recently active sessions `filter` lists that hold
    /// every chip, with their subagents, until about `ranked` messages are
    /// in them. Also whether that is every session listed.
    fn recent_sessions(
        &self,
        filter: Option<&str>,
        chipped: &[rusqlite::types::Value],
        ranked: u32,
    ) -> Result<(Vec<i64>, bool), DbError> {
        let mut statement = self.conn.prepare_cached(&recent_query())?;
        let mut rows = statement.query(with_chips([&filter, &RECENT_SESSIONS], chipped))?;
        let (mut owns, mut messages, mut listed, mut taken) = (Vec::new(), 0, None, 0);
        while let Some(row) = rows.next()? {
            let session: i64 = row.get(0)?;
            // A session's family is whole: past the budget, the next ends it.
            if listed != Some(session) {
                if messages >= u64::from(ranked) {
                    return Ok((owns, false));
                }
                listed = Some(session);
                taken += 1;
            }
            owns.push(row.get(1)?);
            messages += row.get::<_, u64>(2)?;
        }
        Ok((owns, taken < RECENT_SESSIONS))
    }

    /// The matches of each session in `matched` gathered under the session
    /// the library lists it under, for those the filter lists that hold
    /// every chip; and each session's own id, and whether it is a subagent of
    /// the listed one, by row.
    fn listed_groups(
        &self,
        matched: HashMap<i64, Matched>,
        filter: Option<&str>,
        chipped: &[rusqlite::types::Value],
    ) -> Result<(Vec<Group>, OwnIds), DbError> {
        let owns = serde_json::to_string(&matched.keys().collect::<Vec<_>>())?;
        let mut statement = self.conn.prepare_cached(&listed_query())?;
        let mut rows = statement.query(with_chips([&owns, &filter], chipped))?;
        let mut groups: Vec<Group> = Vec::new();
        let mut at: HashMap<i64, usize> = HashMap::new();
        let mut own_ids = HashMap::new();
        while let Some(row) = rows.next()? {
            let own: i64 = row.get(0)?;
            let listed: i64 = row.get(2)?;
            let Some(found) = matched.get(&own) else {
                continue;
            };
            own_ids.insert(own, (row.get(1)?, own != listed));
            let index = match at.get(&listed) {
                Some(&index) => index,
                None => {
                    groups.push(Group {
                        source: Source::from(row.get::<_, String>(3)?),
                        id: row.get(4)?,
                        last_active: row.get(5)?,
                        hit_count: 0,
                        best: Vec::new(),
                    });
                    at.insert(listed, groups.len() - 1);
                    groups.len() - 1
                }
            };
            let group = &mut groups[index];
            group.hit_count += found.count;
            group
                .best
                .extend(found.best.iter().map(|&(rank, rowid)| (rank, rowid, own)));
        }
        for group in &mut groups {
            group
                .best
                .sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            group.best.truncate(MAX_HITS);
        }
        Ok((groups, own_ids))
    }

    /// The part and snippet of each hit `groups` list, by rowid, from the
    /// table of `sources` that found it: the trigram index's for a part found
    /// only as pieces (`as_pieces`).
    fn snippets(
        &self,
        sources: &[(&str, String)],
        groups: &[Group],
        as_pieces: &HashSet<i64>,
    ) -> Result<HashMap<i64, (FindPart, Vec<SnippetPiece>)>, DbError> {
        let mut by_table: HashMap<&str, Vec<i64>> = HashMap::new();
        for &(_, rowid, _) in groups.iter().flat_map(|group| &group.best) {
            let table = if as_pieces.contains(&rowid) {
                TRIGRAM_TABLE
            } else {
                table_of(rowid)
            };
            by_table.entry(table).or_default().push(rowid);
        }
        let mut snippets = HashMap::new();
        for (table, rows) in by_table {
            let Some((_, fts)) = sources.iter().find(|(source, _)| *source == table) else {
                continue;
            };
            let (Some(&low), Some(&high)) = (rows.iter().min(), rows.iter().max()) else {
                continue;
            };
            let listed = serde_json::to_string(&rows)?;
            let mut statement = self.conn.prepare_cached(&snippets_query(table))?;
            let mut found = statement.query(params![fts, low, high, listed])?;
            while let Some(row) = found.next()? {
                let mut snippet: String = row.get(2)?;
                if table == TRIGRAM_TABLE {
                    snippet = whole_words(&snippet);
                }
                snippets.insert(
                    row.get(0)?,
                    (from_text(row.get::<_, String>(1)?)?, pieces(&snippet)),
                );
            }
        }
        Ok(snippets)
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
