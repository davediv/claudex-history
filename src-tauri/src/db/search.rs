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
//! every match from the index alone (NFR-02). While the last word is being
//! typed, what was said is searched for pieces inside its words too, by a
//! trigram index: `SessionMeta` inside `parseSessionMetaRecord` (D-100).

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::find::{FindPart, searchable};
use super::library::{ChipFilters, SessionFilter, listed, with_chips};
use super::tags::first_written;
use super::{DbError, Index, SessionRow, from_text, now_ms, subagents_of, to_text};
use crate::model::{Author, Message, MessageKind, Source};

/// Whose words a part of a message holds, which decides whether a default
/// search finds it (D-34).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum SearchKind {
    /// What the person said.
    Person = 0,
    /// What the agent said.
    Agent = 1,
    /// The agent's reasoning.
    Thinking = 2,
    /// What the agent gave a tool: a command, an edit, a call's input.
    ToolInput = 3,
    /// What a tool returned.
    ToolOutput = 4,
    /// Injected text, notes and summaries the transcript shows as context.
    Context = 5,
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
/// The bits of a rowid that hold its part's kind.
const KIND_MASK: i64 = (1 << ORDER_SHIFT) - 1;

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

    /// Its code in a rowid, its discriminant: its place in
    /// [`SearchKind::CODED`].
    fn code(self) -> i64 {
        self as i64
    }

    /// The group of kinds a search reads together.
    fn group(self) -> usize {
        match self {
            Self::Person | Self::Agent => SAID,
            Self::Thinking | Self::ToolInput | Self::ToolOutput => TOOLS,
            Self::Context => CONTEXT,
        }
    }
}

/// The full-text table each group of kinds is kept in, by the group's
/// number: what the person and the agent said, thinking and tools, and
/// context. A query reads only its groups' tables, and the first letters of
/// a word it is still typing are expanded over their text alone: what was
/// said is a small part of all the text, most of it tool output.
const TEXT_TABLES: [&str; 3] = ["message_text", "tool_text", "context_text"];
/// The group of what the person and the agent said, which a default search
/// reads.
const SAID: usize = 0;
/// The group of thinking, tool input and tool output, which a search reads
/// with tools switched on (US-16).
const TOOLS: usize = 1;
/// The group of context.
const CONTEXT: usize = 2;

/// The trigram index of what the person and the agent said (D-100), which
/// finds a piece inside a word: `SessionMeta` in `parseSessionMetaRecord`,
/// 並び順 inside a sentence. It keeps no text of its own but reads that of
/// `message_text`, and its part, at the same rowids
/// (`schema/0019_search_text_places.sql`).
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
        (kind.group() as i64) << GROUP_SHIFT
            | session_row << SESSION_SHIFT
            | (order as i64) << ORDER_SHIFT
            | kind.code()
    })
}

/// The group of kinds the part at `rowid` is in.
fn group_of(rowid: i64) -> usize {
    (rowid >> GROUP_SHIFT) as usize % TEXT_TABLES.len()
}

/// The table the part at `rowid` is kept in.
fn table_of(rowid: i64) -> &'static str {
    TEXT_TABLES[group_of(rowid)]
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
    SearchKind::CODED[(rowid & KIND_MASK) as usize % SearchKind::CODED.len()]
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
    let insert = |table: &str| {
        conn.prepare_cached(&format!(
            "INSERT INTO {table} (rowid, text, part) VALUES (?1, ?2, ?3)"
        ))
    };
    let mut inserts = TEXT_TABLES
        .iter()
        .map(|table| insert(table))
        .collect::<Result<Vec<_>, _>>()?;
    // What was said is found by pieces inside its words too.
    let mut trigram_insert = insert(TRIGRAM_TABLE)?;
    for (row, text, part) in parts {
        let group = group_of(row);
        let part = to_text(&part);
        inserts[group].execute(params![row, text, part])?;
        if group == SAID {
            trigram_insert.execute(params![row, text, part])?;
        }
    }
    Ok(())
}

/// Deletes the text of every part of the session at `session_row` from the
/// full-text tables, as its messages are about to be read again: by the
/// view `session_text`, whose trigger a deleted session's uses too
/// (`schema/0019_search_text_places.sql`).
pub(super) fn delete_text(conn: &Connection, session_row: i64) -> Result<(), DbError> {
    conn.prepare_cached("INSERT INTO session_text (session_row) VALUES (?1)")?
        .execute([session_row])?;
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

/// One term of a query: words that must match in a row, the last of them as
/// a prefix while it is still being typed.
struct Term<'a> {
    words: &'a str,
    prefix: bool,
}

/// The terms of `text`, as typed.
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
    terms
}

/// `terms` as a full-text query, each a quoted phrase; `None` when there
/// are none.
fn rendered(terms: &[Term<'_>]) -> Option<String> {
    let phrases: Vec<String> = terms
        .iter()
        .map(|term| {
            let phrase = quoted(term.words);
            if term.prefix { phrase + "*" } else { phrase }
        })
        .collect();
    (!phrases.is_empty()).then(|| phrases.join(" "))
}

/// `words` as one full-text phrase, matched exactly.
pub fn quoted(words: &str) -> String {
    format!("\"{}\"", words.trim().replace('"', "\"\""))
}

/// What a search looks for in a query, as typed (D-81, D-100, PRD §3.4).
#[derive(Debug, PartialEq, Eq)]
pub struct Searched {
    /// Its words as a full-text query: each word must match, a quoted
    /// phrase matches exactly, and the last word, or a phrase left open,
    /// matches as a prefix while it is being typed. `None` when it holds
    /// nothing to search for.
    pub words: Option<String>,
    /// Its terms as pieces to find anywhere in what was said, inside a word
    /// too. Only while the last word is being typed, as its prefix is: a
    /// query finished with a space or a closing quote matches whole words.
    /// `None` too when a term has fewer than three characters, which no
    /// trigram holds: such a query keeps word-and-prefix matching alone.
    pub pieces: Option<String>,
    /// Whether it was left with nothing to search for by a last word of one
    /// letter or digit still being typed. Such a word is left out until a
    /// second character follows it: as a prefix it would match nearly every
    /// word in the index, below its prefixes of two and three characters,
    /// and make the person wait for it.
    pub too_short: bool,
}

/// What a search looks for in `text`, as typed.
pub fn searched(text: &str) -> Searched {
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
    // Only terms that hold a letter or digit match anything.
    terms.retain(|term| term.words.chars().any(char::is_alphanumeric));
    let words = rendered(&terms);
    Searched {
        too_short: shortened && words.is_none(),
        pieces: trigrams(&terms),
        words,
    }
}

/// [`Searched::pieces`] for `terms`.
fn trigrams(terms: &[Term<'_>]) -> Option<String> {
    if !terms.last()?.prefix {
        return None;
    }
    terms
        .iter()
        .map(|term| (term.words.trim().chars().count() >= 3).then(|| quoted(term.words)))
        .collect::<Option<Vec<_>>>()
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
fn snippet_runs(snippet: &str) -> Vec<SnippetPiece> {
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

/// How many parts of `table` the full-text query `?1` matches, counting no
/// further than `?2`: whether a search can rank every one. Counting reads
/// only the index's lists of rows.
fn count_query(table: &str) -> String {
    format!("SELECT count(*) FROM (SELECT rowid FROM {table} WHERE {table} MATCH ?1 LIMIT ?2)")
}

/// Every part of `table` the full-text query `?1` matches from the rowid
/// `?2` to before `?3`, with its rank, lower is better; with a list of
/// session rows `?4`, those in these sessions only, ranked alone. The index
/// skips the rows outside the rowids.
fn rank_query(table: &str) -> String {
    format!(
        "SELECT {table}.rowid, bm25({table}) FROM {table}
        WHERE {table} MATCH ?1 AND {table}.rowid >= ?2 AND {table}.rowid < ?3
            AND (?4 IS NULL OR ({table}.rowid >> {SESSION_SHIFT}) & {} IN
                (SELECT value FROM json_each(?4)))",
        SESSION_ROWS - 1
    )
}

/// The part and snippet, of `tokens` tokens, of each part of `table` the
/// full-text query `?1` matches at a rowid `?4` lists, all between `?2` and
/// `?3`. The list is read as a filter, so the query is set up once rather
/// than for each part.
fn snippets_query(table: &str, tokens: u32) -> String {
    format!(
        "SELECT {table}.rowid, {table}.part,
            snippet({table}, 0, char(2), char(3), '…', {tokens})
        FROM {table}
        WHERE {table} MATCH ?1 AND {table}.rowid >= ?2 AND {table}.rowid <= ?3
            AND +{table}.rowid IN (SELECT value FROM json_each(?4))"
    )
}

/// The session each session row `?2` lists is listed under — its own, or
/// the one that started it, however deeply nested (D-80) — when the filter
/// `?1` lists that session and it holds every chip (`?3` on): the row, its
/// own id, and the listed session's row, source, id and last activity. Each
/// step up starts from the row it reached, as a step down does
/// (`subagents_of!`).
fn listed_query() -> String {
    format!(
        "WITH RECURSIVE up (own, at) AS (
            SELECT value, value FROM json_each(?2)
            UNION
            SELECT up.own, parent.id FROM up
            CROSS JOIN sessions AS child ON child.id = up.at AND child.kind = 'subagent'
            CROSS JOIN sessions AS parent ON parent.source = child.source
                AND parent.session_id = child.parent_session_id
        )
        SELECT up.own, own.session_id, sessions.id, sessions.source, sessions.session_id,
            sessions.last_active
        FROM up
        JOIN sessions ON sessions.id = up.at
        JOIN sessions AS own ON own.id = up.own
        LEFT JOIN projects ON projects.id = sessions.project_id
        WHERE {} AND {}",
        listed!(),
        ChipFilters::conditions(3)
    )
}

/// The `?2` most recently active sessions the filter `?1` lists that hold
/// every chip (`?3` on), newest first, each with the sessions its matches
/// may be in — its own and its subagents', however deeply nested: the
/// listed session's place, and each session's row and how many messages it
/// holds.
fn recent_query() -> String {
    format!(
        "WITH RECURSIVE listed (at, id, source, session_id, messages) AS (
            SELECT row_number() OVER (ORDER BY sessions.last_active DESC, sessions.id),
                sessions.id, sessions.source, sessions.session_id, sessions.next_order
            FROM sessions LEFT JOIN projects ON projects.id = sessions.project_id
            WHERE {} AND {}
            ORDER BY sessions.last_active DESC, sessions.id
            LIMIT ?2
        ),
        family (at, id, source, session_id, messages) AS (
            SELECT * FROM listed
            UNION
            SELECT family.at, child.id, child.source, child.session_id, child.next_order
            FROM family {}
        )
        SELECT at, id, messages FROM family ORDER BY at",
        listed!(),
        ChipFilters::conditions(3),
        subagents_of!("family")
    )
}

/// How many of the most recently active sessions a search over them takes
/// at most: more than it lists, as some hold no match.
const RECENT_SESSIONS: u32 = 1_000;

/// The matches a search ranked in one session, its own or a subagent's, or
/// gathered for the session the library lists.
#[derive(Default)]
struct Matched {
    count: u32,
    /// Its best matches, as rank and rowid, best first.
    best: Vec<(f64, i64)>,
}

impl Matched {
    fn add(&mut self, rank: f64, rowid: i64) {
        self.count += 1;
        self.keep(rank, rowid);
    }

    /// Adds the matches of a session listed under this one.
    fn merge(&mut self, other: &Self) {
        self.count += other.count;
        for &(rank, rowid) in &other.best {
            self.keep(rank, rowid);
        }
    }

    /// Keeps the match at `rowid` among the best, when it is one of them.
    fn keep(&mut self, rank: f64, rowid: i64) {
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
    found: Matched,
}

impl Group {
    /// Its best match's score, higher is better.
    fn score(&self) -> f64 {
        self.found
            .best
            .first()
            .map_or(f64::NEG_INFINITY, |&(rank, _)| -rank)
    }
}

/// The sessions a search ranks when more parts match than it can: their
/// rows, as a JSON list, and the lowest and highest of them.
struct Recent {
    rows: String,
    first: i64,
    last: i64,
}

impl Recent {
    fn of(rows: &[i64]) -> Result<Self, DbError> {
        Ok(Self {
            rows: serde_json::to_string(rows)?,
            first: rows.iter().min().copied().unwrap_or(0),
            last: rows.iter().max().copied().unwrap_or(-1),
        })
    }
}

/// The first [`MAX_GROUPS`] of `groups` in `order`: by their best match,
/// boosted the more recently the session was active, as of `now`; or newest
/// first.
fn in_order(groups: Vec<Group>, order: SearchOrder, now: i64) -> Vec<Group> {
    let boost = |group: &Group| {
        let age_days = group.last_active.map_or(f64::INFINITY, |time| {
            (now - time).max(0) as f64 / 86_400_000.0
        });
        group.score() * (1.0 + 0.5 * (-age_days / RECENCY_DAYS).exp())
    };
    // Ties go to the best match, then the newest session.
    let tie = |a: &Group, b: &Group| {
        b.score()
            .total_cmp(&a.score())
            .then_with(|| b.last_active.cmp(&a.last_active))
            .then_with(|| a.id.cmp(&b.id))
            .then_with(|| a.source.id().cmp(b.source.id()))
    };
    let compare = |(a_boost, a): &(f64, Group), (b_boost, b): &(f64, Group)| match order {
        SearchOrder::Relevance => b_boost.total_cmp(a_boost).then_with(|| tie(a, b)),
        SearchOrder::Newest => b.last_active.cmp(&a.last_active).then_with(|| tie(a, b)),
    };
    let mut ordered: Vec<(f64, Group)> = groups
        .into_iter()
        .map(|group| (boost(&group), group))
        .collect();
    if ordered.len() > MAX_GROUPS {
        ordered.select_nth_unstable_by(MAX_GROUPS, compare);
        ordered.truncate(MAX_GROUPS);
    }
    ordered.sort_by(compare);
    ordered.into_iter().map(|(_, group)| group).collect()
}

impl Index {
    /// The messages `query` matches, among what the person and the agent
    /// said — and commands, tool output and thinking when the query
    /// includes tools — grouped by the session the library lists (US-14,
    /// US-16).
    pub fn search(&self, query: &SearchQuery) -> Result<SearchResults, DbError> {
        let groups: &[usize] = if query.include_tools {
            &[SAID, TOOLS]
        } else {
            &[SAID]
        };
        self.search_groups(query, groups, RANKED)
    }

    /// The parts of messages in the groups of kinds `groups`, in order, that
    /// `query` matches, grouped by the session the library lists, ranking at
    /// most about `ranked` of them (NFR-02). Every match is ranked, and
    /// grouped, from the index alone: a part's rowid says its session,
    /// message and kind. When more parts match than a search ranks, those in
    /// the most recently active sessions are ranked, and more is said to
    /// match. Snippets are made for the hits listed only.
    fn search_groups(
        &self,
        query: &SearchQuery,
        groups: &[usize],
        ranked: u32,
    ) -> Result<SearchResults, DbError> {
        let typed = searched(&query.text);
        let Some(words) = typed.words else {
            return Ok(SearchResults {
                groups: Vec::new(),
                more: false,
                too_short: typed.too_short,
            });
        };
        let pieces = typed.pieces.filter(|_| groups.contains(&SAID));
        let filter = query.filter.kind();
        let chipped = query.chips.params()?;

        let (count, pieces) = self.count_groups(groups, &words, pieces, ranked)?;
        let (recent, all_listed) = if count > ranked {
            let (recent, all) = self.recent_sessions(filter, &chipped, ranked)?;
            (Some(recent), all)
        } else {
            (None, true)
        };
        let (matched, piece_only) =
            self.matches(groups, &words, pieces.as_deref(), recent.as_ref())?;
        let (listed, own_ids) = self.listed_groups(matched, filter, &chipped)?;
        // Sessions past those ranked may match too.
        let more = listed.len() > MAX_GROUPS || !all_listed;
        let listed = in_order(listed, query.order, now_ms());
        let mut snippets = self.hit_snippets(&listed, &words, pieces.as_deref(), &piece_only)?;

        let mut found = Vec::with_capacity(listed.len());
        for group in listed {
            let Some(session) = self.listed_row(&group.source, &group.id)? else {
                continue;
            };
            let hits = group
                .found
                .best
                .iter()
                .filter_map(|&(_, rowid)| {
                    let (part, snippet) = snippets.remove(&rowid)?;
                    let session_id = own_ids.get(&session_of(rowid))?.clone();
                    Some(SearchHit {
                        in_subagent: session_id != group.id,
                        session_id,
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
                hit_count: group.found.count,
            });
        }
        Ok(SearchResults {
            groups: found,
            more,
            too_short: false,
        })
    }

    /// How many parts in `groups` the full-text query `words` matches,
    /// counting no further than past `ranked`, what was said first: past
    /// it, the tables after are not counted. Also `pieces`, the query for
    /// pieces inside the words of what was said, unless its words alone
    /// match more of it than a search ranks, as a common word does: they
    /// are mostly the same parts, and the rest is noise, "the" inside
    /// "other". Otherwise what was said counts as the larger of the two.
    fn count_groups(
        &self,
        groups: &[usize],
        words: &str,
        mut pieces: Option<String>,
        ranked: u32,
    ) -> Result<(u32, Option<String>), DbError> {
        let mut count = 0;
        for &group in groups {
            if count > ranked {
                break;
            }
            count += self.count_matches(TEXT_TABLES[group], words, ranked + 1 - count)?;
            if group == SAID {
                pieces = pieces.filter(|_| count <= ranked);
                if let Some(pieces) = &pieces {
                    count = count.max(self.count_matches(TRIGRAM_TABLE, pieces, ranked + 1)?);
                }
            }
        }
        Ok((count, pieces))
    }

    /// Each part in `groups` the full-text query `words` matches, and each
    /// part of what was said `pieces` matches as pieces inside its words,
    /// ranked and gathered by the session it is in; with `recent`, in these
    /// sessions only. Also the parts found only as pieces: a part found by
    /// its words too is listed once, as words, and one found only as a
    /// piece counts less.
    fn matches(
        &self,
        groups: &[usize],
        words: &str,
        pieces: Option<&str>,
        recent: Option<&Recent>,
    ) -> Result<(HashMap<i64, Matched>, HashSet<i64>), DbError> {
        let mut matched: HashMap<i64, Matched> = HashMap::new();
        let mut as_words = HashSet::new();
        for &group in groups {
            for (rowid, score) in self.ranked(TEXT_TABLES[group], group, words, recent)? {
                if group == SAID && pieces.is_some() {
                    as_words.insert(rowid);
                }
                matched
                    .entry(session_of(rowid))
                    .or_default()
                    .add(score, rowid);
            }
        }
        let mut piece_only = HashSet::new();
        if let Some(pieces) = pieces {
            for (rowid, score) in self.ranked(TRIGRAM_TABLE, SAID, pieces, recent)? {
                if !as_words.contains(&rowid) {
                    piece_only.insert(rowid);
                    matched
                        .entry(session_of(rowid))
                        .or_default()
                        .add(PIECE_WEIGHT * score, rowid);
                }
            }
        }
        Ok((matched, piece_only))
    }

    /// The part and snippet of each hit the sessions `listed` show, by
    /// rowid: around the words `words` matched, or, for a hit in
    /// `piece_only`, the piece `pieces` matched, in the trigram index's
    /// snippet, cut by characters, without the pieces of words at its ends.
    fn hit_snippets(
        &self,
        listed: &[Group],
        words: &str,
        pieces: Option<&str>,
        piece_only: &HashSet<i64>,
    ) -> Result<HashMap<i64, (FindPart, Vec<SnippetPiece>)>, DbError> {
        let mut by_table: HashMap<&str, Vec<i64>> = HashMap::new();
        let mut as_pieces = Vec::new();
        for &(_, rowid) in listed.iter().flat_map(|group| &group.found.best) {
            if piece_only.contains(&rowid) {
                as_pieces.push(rowid);
            } else {
                by_table.entry(table_of(rowid)).or_default().push(rowid);
            }
        }
        let mut snippets = HashMap::new();
        for (table, rows) in &by_table {
            for (rowid, part, snippet) in self.snippets(table, words, SNIPPET_WORDS, rows)? {
                snippets.insert(rowid, (part, snippet_runs(&snippet)));
            }
        }
        if let Some(pieces) = pieces {
            let cut = self.snippets(TRIGRAM_TABLE, pieces, SNIPPET_CHARACTERS, &as_pieces)?;
            for (rowid, part, snippet) in cut {
                snippets.insert(rowid, (part, snippet_runs(&whole_words(&snippet))));
            }
        }
        Ok(snippets)
    }

    /// How many parts of `table` the full-text query `fts` matches, counting
    /// no further than `limit`. A word still being typed is counted first as
    /// typed, which needs no expanding into every word it begins: past the
    /// limit as typed, it is past it as a prefix.
    fn count_matches(&self, table: &str, fts: &str, limit: u32) -> Result<u32, DbError> {
        let mut statement = self.conn.prepare_cached(&count_query(table))?;
        let mut count = |fts: &str| statement.query_row(params![fts, limit], |row| row.get(0));
        if let Some(typed) = fts.strip_suffix('*') {
            let found = count(typed)?;
            if found >= limit {
                return Ok(found);
            }
        }
        Ok(count(fts)?)
    }

    /// Each part of `table`, which keeps the parts of `group`, that the
    /// full-text query `fts` matches, with its score: its rank against the
    /// table's best match, which counts as -1, so the tables' ranks compare —
    /// a tool's output ranks against all tool output — and ties go to what
    /// was said, whose rowids are lowest. With `recent`, those in these
    /// sessions only.
    fn ranked(
        &self,
        table: &str,
        group: usize,
        fts: &str,
        recent: Option<&Recent>,
    ) -> Result<Vec<(i64, f64)>, DbError> {
        let base = (group as i64) << GROUP_SHIFT;
        let (first, end) =
            recent.map_or((0, SESSION_ROWS), |recent| (recent.first, recent.last + 1));
        let ranks: Vec<(i64, f64)> = self
            .conn
            .prepare_cached(&rank_query(table))?
            .query_map(
                params![
                    fts,
                    base + (first << SESSION_SHIFT),
                    base + (end << SESSION_SHIFT),
                    recent.map(|recent| recent.rows.as_str())
                ],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?
            .collect::<rusqlite::Result<_>>()?;
        let best = ranks
            .iter()
            .map(|&(_, rank)| rank)
            .fold(-f64::MIN_POSITIVE, f64::min);
        Ok(ranks
            .into_iter()
            .map(|(rowid, rank)| (rowid, rank / -best))
            .collect())
    }

    /// The sessions a search ranks when more parts match than it can: those
    /// of the most recently active sessions `filter` lists that hold every
    /// chip, with their subagents, until about `ranked` messages are in
    /// them. Also whether that is every session listed.
    fn recent_sessions(
        &self,
        filter: Option<&str>,
        chipped: &[rusqlite::types::Value],
        ranked: u32,
    ) -> Result<(Recent, bool), DbError> {
        // One session more than it takes says whether there are more.
        let mut statement = self.conn.prepare_cached(&recent_query())?;
        let mut rows = statement.query(with_chips([&filter, &(RECENT_SESSIONS + 1)], chipped))?;
        let (mut owns, mut messages, mut taken) = (Vec::new(), 0, 0);
        while let Some(row) = rows.next()? {
            let at: i64 = row.get(0)?;
            // A session's family is whole: past the budget, or the sessions
            // a search takes, the next ends it.
            if at != taken {
                if messages >= u64::from(ranked) || at > i64::from(RECENT_SESSIONS) {
                    return Ok((Recent::of(&owns)?, false));
                }
                taken = at;
            }
            owns.push(row.get(1)?);
            messages += row.get::<_, u64>(2)?;
        }
        Ok((Recent::of(&owns)?, true))
    }

    /// The matches of each session in `matched` gathered under the session
    /// the library lists it under, for those the filter lists that hold
    /// every chip; and each session's own id, by row.
    fn listed_groups(
        &self,
        matched: HashMap<i64, Matched>,
        filter: Option<&str>,
        chipped: &[rusqlite::types::Value],
    ) -> Result<(Vec<Group>, HashMap<i64, String>), DbError> {
        let owns = serde_json::to_string(&matched.keys().collect::<Vec<_>>())?;
        let mut statement = self.conn.prepare_cached(&listed_query())?;
        let mut rows = statement.query(with_chips([&filter, &owns], chipped))?;
        let mut groups: HashMap<i64, Group> = HashMap::new();
        let mut own_ids = HashMap::new();
        while let Some(row) = rows.next()? {
            let own: i64 = row.get(0)?;
            let Some(found) = matched.get(&own) else {
                continue;
            };
            own_ids.insert(own, row.get(1)?);
            let group = match groups.entry(row.get(2)?) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(Group {
                    source: Source::from(row.get::<_, String>(3)?),
                    id: row.get(4)?,
                    last_active: row.get(5)?,
                    found: Matched::default(),
                }),
            };
            group.found.merge(found);
        }
        Ok((groups.into_values().collect(), own_ids))
    }

    /// The part and snippet, of `tokens` tokens, of each part at `rows` of
    /// `table` that the full-text query `fts` matches.
    fn snippets(
        &self,
        table: &str,
        fts: &str,
        tokens: u32,
        rows: &[i64],
    ) -> Result<Vec<(i64, FindPart, String)>, DbError> {
        let (Some(&low), Some(&high)) = (rows.iter().min(), rows.iter().max()) else {
            return Ok(Vec::new());
        };
        let rows_json = serde_json::to_string(rows)?;
        let mut statement = self.conn.prepare_cached(&snippets_query(table, tokens))?;
        let mut found = statement.query(params![fts, low, high, rows_json])?;
        let mut snippets = Vec::with_capacity(rows.len());
        while let Some(row) = found.next()? {
            snippets.push((
                row.get(0)?,
                from_text(row.get::<_, String>(1)?)?,
                row.get(2)?,
            ));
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
