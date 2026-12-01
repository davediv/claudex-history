//! Token usage added up, and what it would cost at API prices: the stats
//! screen's spend over time and per project, and the totals of one project
//! or one session (US-35, US-36, D-28, D-41, D-60).
//!
//! Usage is the token counts both sources record per reply (D-106), which
//! each reader puts on one message only: a Claude Code reply split across
//! records counts once, and Codex's running totals become what each turn
//! added. What a session records that none of its messages carries (usage a
//! read found with no message of its own to put it on) is dated at the
//! session's last activity, so every figure adds up to the sessions' own
//! totals. Every session counts, Mine, Headless and Subagent alike, whatever
//! the list filter says (D-57); one the person removed does not.
//!
//! Dollar figures are API-equivalent estimates from the bundled price table
//! ([`PriceTable`]); a model it has no price for counts its tokens and no
//! cost, and is flagged unpriced (D-41).
//!
//! Days, weeks and months are the Mac's local ones. Usage is gathered by
//! quarter hour before it is put on a day: every time zone's offset from
//! UTC, and every change of it, falls on a quarter hour, so no quarter hour
//! spans two local days.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{Datelike, Days, Local, Months, NaiveDate, NaiveTime, TimeZone};
use rusqlite::{Params, Row, params};
use serde::{Deserialize, Serialize};

use super::{DbError, Index, from_json};
use crate::model::{PriceEntry, PriceTable, Source, TokenCounts, Usage};

/// A quarter hour, in milliseconds: the stretch usage is gathered by.
const QUARTER_HOUR_MS: i64 = 15 * 60 * 1000;

/// A day, in milliseconds.
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// The most days, weeks or months a period's usage is laid out over, the
/// empty ones among them: past it, only those with usage are (see
/// [`UsageStats::points`]).
const MAX_POINTS: usize = 1_200;

/// The furthest a time zone's clock is from UTC, in milliseconds (UTC+14):
/// a local day starts no further than this from the same day's start in
/// UTC, either way.
const ZONE_REACH_MS: i64 = 14 * 60 * 60 * 1000;

/// How usage over time is split.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum Bucket {
    /// By local day.
    Day,
    /// By week, Monday to Sunday.
    Week,
    /// By calendar month.
    Month,
}

impl Bucket {
    /// The first day of the day, week or month that `day` is in.
    fn start(self, day: NaiveDate) -> NaiveDate {
        match self {
            Self::Day => day,
            Self::Week => {
                let since_monday = day.weekday().num_days_from_monday();
                day.checked_sub_days(Days::new(u64::from(since_monday)))
                    .unwrap_or(day)
            }
            Self::Month => day.with_day(1).unwrap_or(day),
        }
    }

    /// The first day of the day, week or month after the one that starts on
    /// `start`; `None` past the last day a date can be.
    fn next(self, start: NaiveDate) -> Option<NaiveDate> {
        match self {
            Self::Day => start.checked_add_days(Days::new(1)),
            Self::Week => start.checked_add_days(Days::new(7)),
            Self::Month => start.checked_add_months(Months::new(1)),
        }
    }

    /// The first day of each day, week or month from the one starting on
    /// `first` to the one starting on `last`; none when either is missing;
    /// `None` when there are more than [`MAX_POINTS`].
    fn starts(self, first: Option<NaiveDate>, last: Option<NaiveDate>) -> Option<Vec<NaiveDate>> {
        let (Some(first), Some(last)) = (first, last) else {
            return Some(Vec::new());
        };
        let starts: Vec<NaiveDate> = std::iter::successors(Some(first), |start| self.next(*start))
            .take_while(|start| *start <= last)
            .take(MAX_POINTS + 1)
            .collect();
        (starts.len() <= MAX_POINTS).then_some(starts)
    }
}

/// A period of local days, both ends included: what the stats screen's
/// spend and activity views read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct DayRange {
    /// Its first day; `None` for no bound, from the first figure on.
    pub from: Option<NaiveDate>,
    /// Its last day, itself included; `None` for no bound, up to the last
    /// figure.
    pub to: Option<NaiveDate>,
}

impl DayRange {
    /// Whether `day` is in it.
    pub fn holds(&self, day: NaiveDate) -> bool {
        self.from.is_none_or(|from| day >= from) && self.to.is_none_or(|to| day <= to)
    }

    /// Whether it has no bound at either end.
    pub fn is_unbounded(&self) -> bool {
        self.from.is_none() && self.to.is_none()
    }

    /// The moments, in milliseconds since the Unix epoch, that can fall on
    /// its days in some time zone: from [`ZONE_REACH_MS`] before its first
    /// day starts in UTC, to as long after its last day ends, that end left
    /// out. `None` at an end it has no bound at. A query reads these, and
    /// [`DayRange::holds`] keeps the days exactly.
    pub(super) fn widened(&self) -> (Option<i64>, Option<i64>) {
        let start = |day: NaiveDate| day.and_time(NaiveTime::MIN).and_utc().timestamp_millis();
        (
            self.from.map(|from| start(from) - ZONE_REACH_MS),
            self.to.map(|to| start(to) + DAY_MS + ZONE_REACH_MS),
        )
    }

    /// Whether the moment `ms` is within [`DayRange::widened`].
    fn may_hold(&self, ms: i64) -> bool {
        let (from, until) = self.widened();
        from.is_none_or(|from| ms >= from) && until.is_none_or(|until| ms < until)
    }
}

/// What the stats screen asks for: usage by day, week or month over a
/// period of local days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct UsageQuery {
    /// How usage over time is split.
    pub bucket: Bucket,
    /// The period: from the first usage on, and up to the last, at an end
    /// it has no bound at.
    #[serde(flatten)]
    pub range: DayRange,
}

/// Tokens, and what they would cost at API prices (D-41).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Spend {
    /// The tokens, by type.
    pub tokens: TokenCounts,
    /// The API-equivalent estimate, in US dollars, of the tokens whose model
    /// the bundled price table prices; `None` when there are tokens and it
    /// prices none of them. No tokens cost nothing.
    pub cost: Option<f64>,
    /// Whether some of the tokens are of a model the table has no price for,
    /// or of no named model: they count in `tokens` but not in `cost`, and
    /// show as tokens only (D-41).
    pub unpriced: bool,
}

impl Default for Spend {
    /// No tokens, which cost nothing.
    fn default() -> Self {
        Self {
            tokens: TokenCounts::default(),
            cost: Some(0.0),
            unpriced: false,
        }
    }
}

/// One model's tokens and their estimated cost.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ModelSpend {
    /// The model, as its source names it; `None` for usage the source
    /// recorded no model for.
    pub model: Option<String>,
    /// Its tokens; with no cost when the model has no price.
    pub spend: Spend,
}

/// One source's tokens and their estimated cost.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct SourceSpend {
    /// The source.
    pub source: Source,
    /// Its tokens, every model's together.
    pub spend: Spend,
}

/// Usage added up, in all and split by source and by model.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    /// Every token counted, and their estimated cost.
    pub spend: Spend,
    /// By source, in the order of their ids.
    pub sources: Vec<SourceSpend>,
    /// By model, in the order of their names.
    pub models: Vec<ModelSpend>,
    /// The models with tokens and no price, by name, for the note that their
    /// cost is not shown (D-41).
    pub unpriced_models: Vec<String>,
}

/// One day, week or month of usage.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct UsagePoint {
    /// Its first local day.
    pub start: NaiveDate,
    /// Every token counted in it, and their estimated cost.
    pub spend: Spend,
    /// By source, in the order of their ids.
    pub sources: Vec<SourceSpend>,
    /// By model, in the order of their names.
    pub models: Vec<ModelSpend>,
}

/// One project's usage over a period (US-36).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ProjectSpend {
    /// The project's row; `None` for the sessions in no project.
    pub id: Option<i64>,
    /// The project's name; `None` for the sessions in no project.
    pub name: Option<String>,
    /// How many of its sessions used tokens in the period, of every kind.
    pub sessions: u32,
    /// The tokens they used, and their estimated cost.
    pub spend: Spend,
}

/// Usage over a period, as the stats screen shows it (US-35, US-36).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct UsageStats {
    /// How `points` split the period.
    pub bucket: Bucket,
    /// The whole period's usage.
    pub summary: UsageSummary,
    /// The period's days, weeks or months, earliest first: from the one its
    /// first day is in, or the first usage's when it has no start, to the
    /// one its last day is in, or the last usage's when it has no end. Those
    /// with no usage are there, empty. Past 1,200 of them they start at the
    /// first usage's instead, then end at the last usage's; past 1,200 still,
    /// only those with usage are there.
    pub points: Vec<UsagePoint>,
    /// Each project with usage in the period, the most tokens first, and the
    /// sessions in no project as one more.
    pub projects: Vec<ProjectSpend>,
}

impl Index {
    /// Usage over `query`'s period by day, week or month, with the period's
    /// totals and each project's, in the Mac's local time zone. Every
    /// session counts, whatever the list filter (D-57).
    pub fn usage_stats(&self, query: &UsageQuery) -> Result<UsageStats, DbError> {
        self.usage_stats_in(query, &Local)
    }

    /// [`Index::usage_stats`], with days in `zone`.
    pub fn usage_stats_in<Tz: TimeZone>(
        &self,
        query: &UsageQuery,
        zone: &Tz,
    ) -> Result<UsageStats, DbError> {
        let range = &query.range;
        let gathered = self.gather(range)?;
        let prices = prices(gathered.entries.iter().map(|entry| entry.model.as_deref()));
        let mut total = Breakdown::default();
        let mut points: BTreeMap<NaiveDate, Breakdown> = BTreeMap::new();
        let mut projects: HashMap<Option<i64>, (Breakdown, HashSet<i64>)> = HashMap::new();
        for entry in &gathered.entries {
            let Some(session) = gathered.sessions.get(&entry.session) else {
                continue;
            };
            let day = entry.time.and_then(|ms| local_day(zone, ms));
            // Usage with no time at all, which no day holds, is only in a
            // period without bounds.
            if !day.map_or(range.is_unbounded(), |day| range.holds(day)) {
                continue;
            }
            let (source, model) = (session.source.as_str(), entry.model.as_deref());
            total.add(source, model, entry.tokens);
            if let Some(day) = day {
                points
                    .entry(query.bucket.start(day))
                    .or_default()
                    .add(source, model, entry.tokens);
            }
            let (spent, sessions) = projects.entry(session.project).or_default();
            spent.add(source, model, entry.tokens);
            sessions.insert(entry.session);
        }
        let names = self.project_names()?;
        let mut projects: Vec<ProjectSpend> = projects
            .into_iter()
            .map(|(id, (spent, sessions))| ProjectSpend {
                id,
                name: id.and_then(|id| names.get(&id).cloned()),
                sessions: u32::try_from(sessions.len()).unwrap_or(u32::MAX),
                spend: spent.spend(&prices),
            })
            .collect();
        projects.sort_by(|a, b| {
            b.spend
                .tokens
                .total()
                .cmp(&a.spend.tokens.total())
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(UsageStats {
            bucket: query.bucket,
            summary: total.summary(&prices),
            points: dense_points(query, &points, &prices),
            projects,
        })
    }

    /// The tokens the session `id` from `source` used, by source and model,
    /// and their estimated cost; its subagents are sessions of their own.
    /// `None` when the session is not indexed.
    pub fn session_usage(
        &self,
        source: &Source,
        id: &str,
    ) -> Result<Option<UsageSummary>, DbError> {
        let Some(row) = self.session_row(source, id)? else {
            return Ok(None);
        };
        self.summary(Scope::Session(row)).map(Some)
    }

    /// The tokens every session of the project at `project_id` used, of
    /// every kind (D-57), and their estimated cost: the figure its timeline's
    /// header shows.
    pub fn project_usage(&self, project_id: i64) -> Result<UsageSummary, DbError> {
        self.summary(Scope::Project(project_id))
    }

    /// The usage of the sessions `scope` keeps, added up: what their
    /// messages carry, by session and model, and what each session records
    /// beyond that.
    fn summary(&self, scope: Scope) -> Result<UsageSummary, DbError> {
        let sessions = self.counted(scope.sessions(), [scope.row()], |_| true)?;
        let carried = self.carried(scope.carried(), [scope.row()])?;
        let mut rest = Vec::new();
        leftover(&sessions, &carried, &mut rest);
        let parts = carried
            .iter()
            .map(|((session, model), tokens)| (*session, model.as_deref(), *tokens))
            .chain(
                rest.iter()
                    .map(|entry| (entry.session, entry.model.as_deref(), entry.tokens)),
            );
        let mut total = Breakdown::default();
        for (session, model, tokens) in parts {
            if let Some(counted) = sessions.get(&session) {
                total.add(&counted.source, model, tokens);
            }
        }
        let prices = prices(total.0.keys().map(|(_, model)| *model));
        Ok(total.summary(&prices))
    }

    /// The usage of every session that can fall in `range`'s days, give or
    /// take a time zone: what their messages carry, by quarter hour, and
    /// what each session last active then records beyond that, at its last
    /// activity.
    fn gather(&self, range: &DayRange) -> Result<Gathered, DbError> {
        let (from, until) = range.widened();
        let active =
            |ms: Option<i64>| range.is_unbounded() || ms.is_some_and(|ms| range.may_hold(ms));
        let sessions = self.counted(EVERY_SESSION, (), active)?;

        let mut carried: Carried = HashMap::new();
        let mut entries = Vec::new();
        let mut statement = self.conn.prepare_cached(TIMED_USAGE)?;
        let mut rows = statement.query(params![QUARTER_HOUR_MS, from, until])?;
        while let Some(row) = rows.next()? {
            let session: i64 = row.get(0)?;
            // A removed session's messages do not count.
            let Some(counted) = sessions.get(&session) else {
                continue;
            };
            let model: Option<String> = row.get(1)?;
            let quarter: Option<i64> = row.get(2)?;
            let tokens = tokens_from(row, 3)?;
            if tokens == TokenCounts::default() {
                continue;
            }
            if range.is_unbounded() {
                *carried.entry((session, model.clone())).or_default() += tokens;
            }
            entries.push(Entry {
                session,
                model,
                time: quarter
                    .map(|quarter| quarter.saturating_mul(QUARTER_HOUR_MS))
                    .or(counted.last_active),
                tokens,
            });
        }
        // Without bounds every message was read just now. With them, only a
        // session last active in the period has usage beyond its messages'
        // there, so only those sessions' messages are added up again.
        if !range.is_unbounded() {
            carried = self.carried(CARRIED_BY_ACTIVE, params![from, until])?;
        }
        leftover(&sessions, &carried, &mut entries);
        Ok(Gathered { sessions, entries })
    }

    /// The sessions whose usage counts that `sql` keeps with `params` (see
    /// `counted_sessions`), each with the usage it records in all when
    /// `recorded` holds for its last activity; the others' is not needed.
    fn counted(
        &self,
        sql: &str,
        params: impl Params,
        recorded: impl Fn(Option<i64>) -> bool,
    ) -> Result<HashMap<i64, Counted>, DbError> {
        let mut sessions = HashMap::new();
        let mut statement = self.conn.prepare_cached(sql)?;
        let mut rows = statement.query(params)?;
        while let Some(row) = rows.next()? {
            let last_active = row.get(3)?;
            let usage = if recorded(last_active) {
                from_json(row.get(4)?)?
            } else {
                Vec::new()
            };
            sessions.insert(
                row.get(0)?,
                Counted {
                    source: row.get(1)?,
                    project: row.get(2)?,
                    last_active,
                    usage,
                },
            );
        }
        Ok(sessions)
    }

    /// What the messages `sql` keeps with `params` carry, by session and
    /// model (see `carried_by_session`).
    fn carried(&self, sql: &str, params: impl Params) -> Result<Carried, DbError> {
        let mut statement = self.conn.prepare_cached(sql)?;
        let carried = statement
            .query_map(params, |row| {
                Ok(((row.get(0)?, row.get(1)?), tokens_from(row, 2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(carried)
    }

    /// Each project's name, by row.
    fn project_names(&self) -> Result<HashMap<i64, String>, DbError> {
        let mut statement = self.conn.prepare_cached("SELECT id, name FROM projects")?;
        let names = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(names)
    }
}

/// The days, weeks or months of `query`'s period that its points are (see
/// [`UsageStats::points`]), each as `points`, the period's usage by the day
/// its bucket starts on, holds it, or empty.
fn dense_points(
    query: &UsageQuery,
    points: &BTreeMap<NaiveDate, Breakdown<'_>>,
    prices: &Prices<'_>,
) -> Vec<UsagePoint> {
    let bucket = query.bucket;
    let DayRange { from, to } = query.range;
    let (first_used, last_used) = (
        points.keys().next().copied(),
        points.keys().next_back().copied(),
    );
    let first = from.map(|day| bucket.start(day)).or(first_used);
    let last = to.map(|day| bucket.start(day)).or(last_used);
    // `None` orders before any day: the later start is whichever there is,
    // and with no usage the earlier end is none.
    let first_usage = first.max(first_used);
    // Every bucket of the period; past the cap, from the first usage's on;
    // past it still, to the last usage's; past that, only those with usage.
    let starts = bucket
        .starts(first, last)
        .or_else(|| bucket.starts(first_usage, last))
        .or_else(|| bucket.starts(first_usage, last.min(last_used)))
        .unwrap_or_else(|| points.keys().copied().collect());
    starts
        .into_iter()
        .map(|start| match points.get(&start) {
            Some(spent) => spent.point(start, prices),
            None => UsagePoint {
                start,
                spend: Spend::default(),
                sources: Vec::new(),
                models: Vec::new(),
            },
        })
        .collect()
}

/// What each of `sessions` records beyond what its messages carry
/// (`carried`), dated at its last activity, added to `entries`.
fn leftover(sessions: &HashMap<i64, Counted>, carried: &Carried, entries: &mut Vec<Entry>) {
    for (&session, counted) in sessions {
        for Usage { model, tokens } in &counted.usage {
            let on_messages = carried
                .get(&(session, model.clone()))
                .copied()
                .unwrap_or_default();
            let rest = tokens.saturating_sub(on_messages);
            if rest != TokenCounts::default() {
                entries.push(Entry {
                    session,
                    model: model.clone(),
                    time: counted.last_active,
                    tokens: rest,
                });
            }
        }
    }
}

/// The five token counts in `row`'s columns from `at` on: input, cache read,
/// cache write, output and reasoning.
fn tokens_from(row: &Row<'_>, at: usize) -> rusqlite::Result<TokenCounts> {
    Ok(TokenCounts {
        input: row.get(at)?,
        cache_read: row.get(at + 1)?,
        cache_write: row.get(at + 2)?,
        output: row.get(at + 3)?,
        reasoning: row.get(at + 4)?,
    })
}

/// The local day `ms` (milliseconds since the Unix epoch) falls on in `zone`.
fn local_day<Tz: TimeZone>(zone: &Tz, ms: i64) -> Option<NaiveDate> {
    zone.timestamp_millis_opt(ms)
        .single()
        .map(|time| time.date_naive())
}

/// Which sessions' usage a summary adds up.
#[derive(Debug, Clone, Copy)]
enum Scope {
    /// The session at this row.
    Session(i64),
    /// Every session of the project at this row.
    Project(i64),
}

/// The usage that messages carry, by session, model and quarter hour (`?1`,
/// in milliseconds), of the messages recorded from `?2` on and before `?3`,
/// either null for no bound, and of those with no time, dated at their
/// session's last activity. The condition on `input_tokens` is the
/// `messages_usage` index's, word for word, so the counts are read from it
/// alone.
const TIMED_USAGE: &str = "SELECT session_id, usage_model, time / ?1, sum(input_tokens),
        sum(cache_read_tokens), sum(cache_write_tokens), sum(output_tokens),
        sum(reasoning_tokens)
    FROM messages
    WHERE input_tokens IS NOT NULL
        AND (time IS NULL OR ((?2 IS NULL OR time >= ?2) AND (?3 IS NULL OR time < ?3)))
    GROUP BY session_id, usage_model, time / ?1";

/// The usage that messages carry, by session and model, of the messages
/// `$scope` keeps, read from the `messages_usage` index alone as
/// [`TIMED_USAGE`] is.
macro_rules! carried_by_session {
    ($scope:literal) => {
        concat!(
            "SELECT session_id, usage_model, sum(input_tokens), sum(cache_read_tokens),
                sum(cache_write_tokens), sum(output_tokens), sum(reasoning_tokens)
            FROM messages
            WHERE input_tokens IS NOT NULL",
            $scope,
            "
            GROUP BY session_id, usage_model"
        )
    };
}

/// What the messages of the sessions last active from `?1` on and before
/// `?2`, either null for no bound, carry (see `carried_by_session`).
const CARRIED_BY_ACTIVE: &str = carried_by_session!(
    " AND session_id IN (SELECT id FROM sessions
        WHERE (?1 IS NULL OR last_active >= ?1) AND (?2 IS NULL OR last_active < ?2))"
);

/// The sessions whose usage counts that `$scope` keeps (`?1`): their source,
/// project and last activity, and the usage each records in all.
macro_rules! counted_sessions {
    ($scope:literal) => {
        concat!(
            "SELECT id, source, project_id, last_active, usage FROM sessions
            WHERE state <> 'removed'",
            $scope
        )
    };
}

/// Every session whose usage counts (see `counted_sessions`).
const EVERY_SESSION: &str = counted_sessions!("");

impl Scope {
    /// The usage its sessions' messages carry (see `carried_by_session`).
    fn carried(self) -> &'static str {
        match self {
            Self::Session(_) => carried_by_session!(" AND session_id = ?1"),
            Self::Project(_) => carried_by_session!(
                " AND session_id IN (SELECT id FROM sessions WHERE project_id = ?1)"
            ),
        }
    }

    /// Its sessions (see `counted_sessions`).
    fn sessions(self) -> &'static str {
        match self {
            Self::Session(_) => counted_sessions!(" AND id = ?1"),
            Self::Project(_) => counted_sessions!(" AND project_id = ?1"),
        }
    }

    /// The row it keeps the sessions of.
    fn row(self) -> i64 {
        match self {
            Self::Session(row) | Self::Project(row) => row,
        }
    }
}

/// A session whose usage counts, and what its usage is put on.
#[derive(Debug)]
struct Counted {
    /// Its source's id.
    source: String,
    /// Its project's row, if it is in one.
    project: Option<i64>,
    /// When it was last active, in milliseconds since the Unix epoch.
    last_active: Option<i64>,
    /// The usage it records in all, when it is needed: see
    /// [`Index::counted`].
    usage: Vec<Usage>,
}

/// Tokens of one model in one session, at one time.
#[derive(Debug)]
struct Entry {
    /// The session's row.
    session: i64,
    /// The model, as the source names it.
    model: Option<String>,
    /// When, in milliseconds since the Unix epoch; `None` when neither the
    /// messages nor their session has a time.
    time: Option<i64>,
    /// The tokens.
    tokens: TokenCounts,
}

/// The usage of the sessions a query keeps.
#[derive(Debug)]
struct Gathered {
    /// The sessions, by row.
    sessions: HashMap<i64, Counted>,
    /// Their usage.
    entries: Vec<Entry>,
}

/// What messages carry, by session row and model.
type Carried = HashMap<(i64, Option<String>), TokenCounts>;

/// The bundled price of each model one call adds up, as
/// [`PriceTable::find`] finds it, by name: looked up once each rather than
/// for every figure it is in. The call prices only the models it holds.
type Prices<'a> = HashMap<&'a str, Option<&'static PriceEntry>>;

/// The prices of the named `models`.
fn prices<'a>(models: impl IntoIterator<Item = Option<&'a str>>) -> Prices<'a> {
    let table = PriceTable::bundled();
    let mut found = Prices::new();
    for model in models.into_iter().flatten() {
        found.entry(model).or_insert_with(|| table.find(model));
    }
    found
}

/// The price of `model` in `prices`; none for no named model, or one it does
/// not price.
fn price(prices: &Prices<'_>, model: Option<&str>) -> Option<&'static PriceEntry> {
    model.and_then(|model| prices.get(model).copied().flatten())
}

/// Tokens by source and model, to be priced, borrowing both names from what
/// was gathered.
#[derive(Debug, Default)]
struct Breakdown<'a>(BTreeMap<(&'a str, Option<&'a str>), TokenCounts>);

impl<'a> Breakdown<'a> {
    /// Adds `tokens` of `model` from `source`.
    fn add(&mut self, source: &'a str, model: Option<&'a str>, tokens: TokenCounts) {
        if tokens == TokenCounts::default() {
            return;
        }
        *self.0.entry((source, model)).or_default() += tokens;
    }

    /// Every token, priced.
    fn spend(&self, prices: &Prices<'_>) -> Spend {
        spend(
            self.0.iter().map(|((_, model), tokens)| (*model, *tokens)),
            prices,
        )
    }

    /// Each source's tokens, priced.
    fn sources(&self, prices: &Prices<'_>) -> Vec<SourceSpend> {
        let mut by_source: BTreeMap<&str, Vec<(Option<&str>, TokenCounts)>> = BTreeMap::new();
        for ((source, model), tokens) in &self.0 {
            by_source.entry(source).or_default().push((*model, *tokens));
        }
        by_source
            .into_iter()
            .map(|(source, parts)| SourceSpend {
                source: Source::from(source.to_owned()),
                spend: spend(parts, prices),
            })
            .collect()
    }

    /// Each model's tokens, priced.
    fn models(&self, prices: &Prices<'_>) -> Vec<ModelSpend> {
        let mut by_model: BTreeMap<Option<&str>, TokenCounts> = BTreeMap::new();
        for ((_, model), tokens) in &self.0 {
            *by_model.entry(*model).or_default() += *tokens;
        }
        by_model
            .into_iter()
            .map(|(model, tokens)| ModelSpend {
                model: model.map(str::to_owned),
                spend: spend([(model, tokens)], prices),
            })
            .collect()
    }

    /// The named models with tokens and no price.
    fn unpriced_models(&self, prices: &Prices<'_>) -> Vec<String> {
        let unpriced: BTreeSet<&str> = self
            .0
            .keys()
            .filter_map(|(_, model)| *model)
            .filter(|model| price(prices, Some(model)).is_none())
            .collect();
        unpriced.into_iter().map(str::to_owned).collect()
    }

    /// In all and split by source and by model.
    fn summary(&self, prices: &Prices<'_>) -> UsageSummary {
        UsageSummary {
            spend: self.spend(prices),
            sources: self.sources(prices),
            models: self.models(prices),
            unpriced_models: self.unpriced_models(prices),
        }
    }

    /// As the day, week or month starting on `start`.
    fn point(&self, start: NaiveDate, prices: &Prices<'_>) -> UsagePoint {
        UsagePoint {
            start,
            spend: self.spend(prices),
            sources: self.sources(prices),
            models: self.models(prices),
        }
    }
}

/// The tokens of each model in `parts` added up, with the estimated cost of
/// those the table prices.
fn spend<'a>(
    parts: impl IntoIterator<Item = (Option<&'a str>, TokenCounts)>,
    prices: &Prices<'_>,
) -> Spend {
    let mut spent = Spend::default();
    let mut cost = 0.0;
    let mut priced = false;
    for (model, tokens) in parts {
        if tokens == TokenCounts::default() {
            continue;
        }
        spent.tokens += tokens;
        match price(prices, model).map(|entry| entry.cost(&tokens)) {
            Some(dollars) => {
                cost += dollars;
                priced = true;
            }
            None => spent.unpriced = true,
        }
    }
    spent.cost = (priced || !spent.unpriced).then_some(cost);
    spent
}

mod activity;
#[cfg(test)]
mod tests;

pub use activity::{Activity, ActivityDay};
