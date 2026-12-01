//! When the person worked (US-37, D-60): sessions and prompts per local day,
//! for the stats screen's calendar heatmap, and the hours of the day and
//! days of the week the prompts fall on. A prompt is a message the person
//! typed; context is never one (D-77). Every session counts, whatever the
//! list filter (D-57).

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Timelike};
use serde::{Deserialize, Serialize};

use crate::db::{DbError, Index};

/// The period the activity view reads: local days, both included, `None`
/// for no bound.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ActivityQuery {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

impl ActivityQuery {
    fn holds(&self, day: NaiveDate) -> bool {
        self.from.is_none_or(|from| day >= from) && self.to.is_none_or(|to| day <= to)
    }
}

/// One local day's sessions and prompts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ActivityDay {
    pub day: NaiveDate,
    /// How many sessions started on it, of every kind.
    pub sessions: u32,
    /// How many prompts the person typed on it.
    pub prompts: u32,
}

/// The period's activity, as the stats screen shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    /// Each day with a session or a prompt, earliest first; the rest had none.
    pub days: Vec<ActivityDay>,
    /// Prompts by local hour of the day, from 0 to 23.
    pub hours: Vec<u32>,
    /// Prompts by local day of the week, Monday first.
    pub weekdays: Vec<u32>,
    /// Every session that started in the period.
    pub sessions: u32,
    /// Every prompt typed in it.
    pub prompts: u32,
}

impl Index {
    /// When the person worked over `query`'s period, in the Mac's local time
    /// zone (US-37).
    pub fn activity(&self, query: &ActivityQuery) -> Result<Activity, DbError> {
        self.activity_in(query, &Local)
    }

    /// [`Index::activity`], with days and hours in `zone`.
    pub fn activity_in<Tz: TimeZone>(
        &self,
        query: &ActivityQuery,
        zone: &Tz,
    ) -> Result<Activity, DbError> {
        let local = |ms: i64| zone.timestamp_millis_opt(ms).single();
        let mut days = BTreeMap::<NaiveDate, ActivityDay>::new();
        let mut activity = Activity {
            hours: vec![0; 24],
            weekdays: vec![0; 7],
            ..Activity::default()
        };

        let started = self.times("SELECT started FROM sessions WHERE started IS NOT NULL")?;
        for time in started.into_iter().filter_map(local) {
            let day = time.date_naive();
            if query.holds(day) {
                day_of(&mut days, day).sessions += 1;
                activity.sessions += 1;
            }
        }
        // A prompt its source recorded no time for, as the 2025 Codex schema
        // does, counts when its session started.
        let typed = self.times(
            "SELECT coalesce(messages.time, sessions.started, sessions.last_active)
            FROM messages JOIN sessions ON sessions.id = messages.session_id
            WHERE messages.author = 'person'",
        )?;
        for time in typed.into_iter().filter_map(local) {
            let day = time.date_naive();
            if !query.holds(day) {
                continue;
            }
            day_of(&mut days, day).prompts += 1;
            activity.prompts += 1;
            count(&mut activity, &time);
        }
        activity.days = days.into_values().collect();
        Ok(activity)
    }

    /// The times, in milliseconds, one column of `sql` holds; a row without
    /// one adds none.
    fn times(&self, sql: &str) -> Result<Vec<i64>, DbError> {
        let times = self
            .conn
            .prepare_cached(sql)?
            .query_map([], |row| row.get::<_, Option<i64>>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(times.into_iter().flatten().collect())
    }
}

/// The day `day` in `days`, added with nothing on it when it is not there.
fn day_of(days: &mut BTreeMap<NaiveDate, ActivityDay>, day: NaiveDate) -> &mut ActivityDay {
    days.entry(day).or_insert(ActivityDay {
        day,
        sessions: 0,
        prompts: 0,
    })
}

/// Counts a prompt typed at `time` in its hour and its weekday.
fn count<Tz: TimeZone>(activity: &mut Activity, time: &DateTime<Tz>) {
    activity.hours[time.hour() as usize] += 1;
    activity.weekdays[time.weekday().num_days_from_monday() as usize] += 1;
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, Utc};

    use super::*;
    use crate::test_support::{expected_sessions, indexed_corpus, mock_app};

    fn all() -> ActivityQuery {
        ActivityQuery::default()
    }

    #[test]
    fn every_session_and_every_typed_prompt_of_the_corpus_counts() {
        let (_corpus, _data, index) = indexed_corpus();
        let activity = index.activity_in(&all(), &Utc).unwrap();
        let sessions = expected_sessions(None);
        assert_eq!(activity.sessions as usize, sessions.len());
        let prompts: u64 = sessions
            .iter()
            .map(|session| session["messages"]["person"].as_u64().unwrap())
            .sum();
        assert_eq!(u64::from(activity.prompts), prompts);
        // Each prompt is in one hour, one weekday and one day.
        assert_eq!(activity.hours.iter().sum::<u32>(), activity.prompts);
        assert_eq!(activity.weekdays.iter().sum::<u32>(), activity.prompts);
        assert_eq!(
            activity.days.iter().map(|day| day.prompts).sum::<u32>(),
            activity.prompts
        );
        assert_eq!(
            activity.days.iter().map(|day| day.sessions).sum::<u32>(),
            activity.sessions
        );
        assert!(activity.days.windows(2).all(|two| two[0].day < two[1].day));
    }

    #[test]
    fn context_is_never_a_prompt() {
        let (_corpus, _data, index) = indexed_corpus();
        let activity = index.activity_in(&all(), &Utc).unwrap();
        let context: u64 = expected_sessions(None)
            .iter()
            .map(|session| session["messages"]["context"].as_u64().unwrap())
            .sum();
        assert!(context > 0);
        let typed: u64 = expected_sessions(None)
            .iter()
            .map(|session| session["messages"]["person"].as_u64().unwrap())
            .sum();
        assert_eq!(u64::from(activity.prompts), typed, "context left out");
    }

    #[test]
    fn days_and_hours_follow_the_time_zone() {
        let (_corpus, _data, index) = indexed_corpus();
        let utc = index.activity_in(&all(), &Utc).unwrap();
        let east = index
            .activity_in(&all(), &FixedOffset::east_opt(10 * 3600).unwrap())
            .unwrap();
        assert_eq!(utc.prompts, east.prompts);
        // Ten hours on, each prompt's hour moves ten places round the clock.
        let shifted: Vec<u32> = (0..24).map(|hour| utc.hours[(hour + 14) % 24]).collect();
        assert_eq!(east.hours, shifted);
    }

    #[test]
    fn a_period_keeps_only_its_days() {
        let (_corpus, _data, index) = indexed_corpus();
        let whole = index.activity_in(&all(), &Utc).unwrap();
        let day = whole.days.last().unwrap().clone();
        let one = index
            .activity_in(
                &ActivityQuery {
                    from: Some(day.day),
                    to: Some(day.day),
                },
                &Utc,
            )
            .unwrap();
        assert_eq!(one.days, std::slice::from_ref(&day));
        assert_eq!(one.prompts, day.prompts);
        let none = index
            .activity_in(
                &ActivityQuery {
                    from: NaiveDate::from_ymd_opt(2020, 1, 1),
                    to: NaiveDate::from_ymd_opt(2020, 1, 31),
                },
                &Utc,
            )
            .unwrap();
        assert_eq!((none.sessions, none.prompts), (0, 0));
        assert!(none.days.is_empty());
        assert_eq!(none.hours, vec![0; 24]);
    }

    #[test]
    fn the_activity_command_serves_the_local_view() {
        use tauri::Manager;
        let (_corpus, _data, index) = indexed_corpus();
        let app = mock_app();
        app.manage(crate::db::Library::Open(std::sync::Mutex::new(index)));
        let activity = crate::bridge::activity(app.state(), all()).unwrap();
        assert_eq!(activity.sessions as usize, expected_sessions(None).len());
    }
}
