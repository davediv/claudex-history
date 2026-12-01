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
use std::iter;

use chrono::{Datelike, Days, Local, NaiveDate, TimeZone};
use rusqlite::params_from_iter;
use serde::{Deserialize, Serialize};

use super::{DbError, Index, from_json};
use crate::model::{PriceTable, Source, TokenCounts, Usage};

/// A quarter hour, in milliseconds: the stretch usage is gathered by.
const QUARTER_HOUR_MS: i64 = 15 * 60 * 1000;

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
}

/// What the stats screen asks for: usage by day, week or month over a
/// period of local days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct UsageQuery {
    /// How usage over time is split.
    pub bucket: Bucket,
    /// The period's first day; `None` from the first usage on.
    pub from: Option<NaiveDate>,
    /// The period's last day, itself included; `None` up to the last usage.
    pub to: Option<NaiveDate>,
}

impl UsageQuery {
    /// Whether usage on `day` is in the period. Usage with no time at all,
    /// which no day holds, is only in a period without bounds.
    fn holds(&self, day: Option<NaiveDate>) -> bool {
        match day {
            Some(day) => {
                self.from.is_none_or(|from| day >= from) && self.to.is_none_or(|to| day <= to)
            }
            None => self.from.is_none() && self.to.is_none(),
        }
    }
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
    /// Each day, week or month with usage, earliest first; those with none
    /// are left out.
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
        let prices = PriceTable::bundled();
        let gathered = self.gather(Scope::All)?;
        let mut total = Breakdown::default();
        let mut points: BTreeMap<NaiveDate, Breakdown> = BTreeMap::new();
        let mut projects: HashMap<Option<i64>, (Breakdown, HashSet<i64>)> = HashMap::new();
        for entry in &gathered.entries {
            let Some(session) = gathered.sessions.get(&entry.session) else {
                continue;
            };
            let day = entry.time.and_then(|ms| local_day(zone, ms));
            if !query.holds(day) {
                continue;
            }
            total.add(&session.source, &entry.model, entry.tokens);
            if let Some(day) = day {
                points.entry(query.bucket.start(day)).or_default().add(
                    &session.source,
                    &entry.model,
                    entry.tokens,
                );
            }
            let (spent, sessions) = projects.entry(session.project).or_default();
            spent.add(&session.source, &entry.model, entry.tokens);
            sessions.insert(entry.session);
        }
        let names = self.project_names()?;
        let mut projects: Vec<ProjectSpend> = projects
            .into_iter()
            .map(|(id, (spent, sessions))| ProjectSpend {
                id,
                name: id.and_then(|id| names.get(&id).cloned()),
                sessions: u32::try_from(sessions.len()).unwrap_or(u32::MAX),
                spend: spent.spend(prices),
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
            summary: total.summary(prices),
            points: points
                .into_iter()
                .map(|(start, spent)| spent.point(start, prices))
                .collect(),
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

    /// The usage of the sessions `scope` keeps, added up.
    fn summary(&self, scope: Scope) -> Result<UsageSummary, DbError> {
        let gathered = self.gather(scope)?;
        let mut total = Breakdown::default();
        for entry in &gathered.entries {
            if let Some(session) = gathered.sessions.get(&entry.session) {
                total.add(&session.source, &entry.model, entry.tokens);
            }
        }
        Ok(total.summary(PriceTable::bundled()))
    }

    /// The usage of the sessions `scope` keeps: what their messages carry,
    /// by quarter hour, and what each session records beyond that, at its
    /// last activity.
    fn gather(&self, scope: Scope) -> Result<Gathered, DbError> {
        let mut sessions = HashMap::new();
        let mut recorded: Vec<(i64, Vec<Usage>)> = Vec::new();
        let mut statement = self.conn.prepare_cached(scope.sessions())?;
        let mut rows = statement.query(params_from_iter(scope.row()))?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            sessions.insert(
                id,
                Counted {
                    source: row.get(1)?,
                    project: row.get(2)?,
                    last_active: row.get(3)?,
                },
            );
            recorded.push((id, from_json(row.get(4)?)?));
        }

        let mut carried: HashMap<(i64, Option<String>), TokenCounts> = HashMap::new();
        let mut entries = Vec::new();
        let mut statement = self.conn.prepare_cached(scope.messages())?;
        let mut rows = statement.query(params_from_iter(
            iter::once(QUARTER_HOUR_MS).chain(scope.row()),
        ))?;
        while let Some(row) = rows.next()? {
            let session: i64 = row.get(0)?;
            // A removed session's messages do not count.
            let Some(counted) = sessions.get(&session) else {
                continue;
            };
            let model: Option<String> = row.get(1)?;
            let quarter: Option<i64> = row.get(2)?;
            let tokens = TokenCounts {
                input: row.get(3)?,
                cache_read: row.get(4)?,
                cache_write: row.get(5)?,
                output: row.get(6)?,
                reasoning: row.get(7)?,
            };
            if tokens == TokenCounts::default() {
                continue;
            }
            *carried.entry((session, model.clone())).or_default() += tokens;
            entries.push(Entry {
                session,
                model,
                time: quarter
                    .map(|quarter| quarter.saturating_mul(QUARTER_HOUR_MS))
                    .or(counted.last_active),
                tokens,
            });
        }

        for (session, usage) in recorded {
            let last_active = sessions.get(&session).and_then(|s| s.last_active);
            for Usage { model, tokens } in usage {
                let on_messages = carried
                    .get(&(session, model.clone()))
                    .copied()
                    .unwrap_or_default();
                let rest = tokens.saturating_sub(on_messages);
                if rest != TokenCounts::default() {
                    entries.push(Entry {
                        session,
                        model,
                        time: last_active,
                        tokens: rest,
                    });
                }
            }
        }
        Ok(Gathered { sessions, entries })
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

/// The local day `ms` (milliseconds since the Unix epoch) falls on in `zone`.
fn local_day<Tz: TimeZone>(zone: &Tz, ms: i64) -> Option<NaiveDate> {
    zone.timestamp_millis_opt(ms)
        .single()
        .map(|time| time.date_naive())
}

/// Which sessions' usage a query adds up.
#[derive(Debug, Clone, Copy)]
enum Scope {
    /// Every session.
    All,
    /// The session at this row.
    Session(i64),
    /// Every session of the project at this row.
    Project(i64),
}

/// The usage that messages carry, by session, model and quarter hour (`?1`,
/// in milliseconds), of the messages `$scope` keeps (`?2`). The condition
/// on `input_tokens` is the `messages_usage` index's, word for word, so the
/// counts are read from it alone.
macro_rules! carried_usage {
    ($scope:literal) => {
        concat!(
            "SELECT session_id, usage_model, time / ?1, sum(input_tokens),
                sum(cache_read_tokens), sum(cache_write_tokens), sum(output_tokens),
                sum(reasoning_tokens)
            FROM messages
            WHERE input_tokens IS NOT NULL",
            $scope,
            "
            GROUP BY session_id, usage_model, time / ?1"
        )
    };
}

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

impl Scope {
    /// The usage its sessions' messages carry (see `carried_usage`).
    fn messages(self) -> &'static str {
        match self {
            Self::All => carried_usage!(""),
            Self::Session(_) => carried_usage!(" AND session_id = ?2"),
            Self::Project(_) => {
                carried_usage!(" AND session_id IN (SELECT id FROM sessions WHERE project_id = ?2)")
            }
        }
    }

    /// Its sessions (see `counted_sessions`).
    fn sessions(self) -> &'static str {
        match self {
            Self::All => counted_sessions!(""),
            Self::Session(_) => counted_sessions!(" AND id = ?1"),
            Self::Project(_) => counted_sessions!(" AND project_id = ?1"),
        }
    }

    /// The row it keeps the sessions of, if it keeps only some.
    fn row(self) -> Option<i64> {
        match self {
            Self::All => None,
            Self::Session(row) | Self::Project(row) => Some(row),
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

/// Tokens by source and model, to be priced.
#[derive(Debug, Default)]
struct Breakdown(BTreeMap<(String, Option<String>), TokenCounts>);

impl Breakdown {
    /// Adds `tokens` of `model` from `source`.
    fn add(&mut self, source: &str, model: &Option<String>, tokens: TokenCounts) {
        if tokens == TokenCounts::default() {
            return;
        }
        *self
            .0
            .entry((source.to_owned(), model.clone()))
            .or_default() += tokens;
    }

    /// Every token, priced.
    fn spend(&self, prices: &PriceTable) -> Spend {
        spend(
            self.0
                .iter()
                .map(|((_, model), tokens)| (model.as_deref(), *tokens)),
            prices,
        )
    }

    /// Each source's tokens, priced.
    fn sources(&self, prices: &PriceTable) -> Vec<SourceSpend> {
        let mut by_source: BTreeMap<&str, Vec<(Option<&str>, TokenCounts)>> = BTreeMap::new();
        for ((source, model), tokens) in &self.0 {
            by_source
                .entry(source)
                .or_default()
                .push((model.as_deref(), *tokens));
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
    fn models(&self, prices: &PriceTable) -> Vec<ModelSpend> {
        let mut by_model: BTreeMap<Option<&str>, TokenCounts> = BTreeMap::new();
        for ((_, model), tokens) in &self.0 {
            *by_model.entry(model.as_deref()).or_default() += *tokens;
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
    fn unpriced_models(&self, prices: &PriceTable) -> Vec<String> {
        let unpriced: BTreeSet<&str> = self
            .0
            .keys()
            .filter_map(|(_, model)| model.as_deref())
            .filter(|model| prices.find(model).is_none())
            .collect();
        unpriced.into_iter().map(str::to_owned).collect()
    }

    /// In all and split by source and by model.
    fn summary(&self, prices: &PriceTable) -> UsageSummary {
        UsageSummary {
            spend: self.spend(prices),
            sources: self.sources(prices),
            models: self.models(prices),
            unpriced_models: self.unpriced_models(prices),
        }
    }

    /// As the day, week or month starting on `start`.
    fn point(&self, start: NaiveDate, prices: &PriceTable) -> UsagePoint {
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
    prices: &PriceTable,
) -> Spend {
    let mut spent = Spend::default();
    let mut cost = 0.0;
    let mut priced = false;
    for (model, tokens) in parts {
        if tokens == TokenCounts::default() {
            continue;
        }
        spent.tokens += tokens;
        match prices.cost(model, &tokens) {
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

pub use activity::{Activity, ActivityDay, ActivityQuery};
