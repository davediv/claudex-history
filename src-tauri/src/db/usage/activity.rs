//! When the person worked (US-37, D-60): sessions and prompts per local day,
//! for the stats screen's calendar heatmap, and the hours of the day and
//! days of the week the prompts fall on. A prompt is a message the person
//! typed; context is never one (D-77). Every session counts, whatever the
//! list filter (D-57).

use std::collections::BTreeMap;

use chrono::{Datelike, Local, NaiveDate, TimeZone, Timelike};
use rusqlite::{Params, params};
use serde::Serialize;

use super::DayRange;
use crate::db::{DbError, Index};

/// One local day's sessions and prompts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ActivityDay {
    /// The local day.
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

/// When the sessions started from `?1` on and before `?2`, either null for
/// no bound.
const STARTED: &str = "SELECT started FROM sessions
    WHERE started IS NOT NULL AND (?1 IS NULL OR started >= ?1) AND (?2 IS NULL OR started < ?2)";

/// When the person typed the prompts recorded from `?1` on and before `?2`,
/// read from the `messages_prompts` index alone.
const TYPED: &str = "SELECT time FROM messages
    WHERE author = 'person' AND time >= ?1 AND time < ?2";

/// When the sessions of the prompts their source recorded no time for, as
/// the 2025 Codex schema does, started: such a prompt counts then.
const TYPED_UNTIMED: &str = "SELECT coalesce(sessions.started, sessions.last_active)
    FROM messages JOIN sessions ON sessions.id = messages.session_id
    WHERE messages.author = 'person' AND messages.time IS NULL";

impl Index {
    /// When the person worked over the period `range`, in the Mac's local
    /// time zone (US-37).
    pub fn activity(&self, range: &DayRange) -> Result<Activity, DbError> {
        self.activity_in(range, &Local)
    }

    /// [`Index::activity`], with days and hours in `zone`.
    pub fn activity_in<Tz: TimeZone>(
        &self,
        range: &DayRange,
        zone: &Tz,
    ) -> Result<Activity, DbError> {
        // What can fall in the period in some time zone is read; its days in
        // `zone` are kept.
        let (from, until) = range.widened();
        let local = |ms: i64| {
            zone.timestamp_millis_opt(ms)
                .single()
                .filter(|time| range.holds(time.date_naive()))
        };
        let mut days = BTreeMap::<NaiveDate, ActivityDay>::new();
        let mut activity = Activity {
            hours: vec![0; 24],
            weekdays: vec![0; 7],
            ..Activity::default()
        };

        self.each_time(STARTED, params![from, until], |ms| {
            if let Some(time) = local(ms) {
                day_of(&mut days, time.date_naive()).sessions += 1;
                activity.sessions += 1;
            }
        })?;
        let mut typed = |ms| {
            if let Some(time) = local(ms) {
                day_of(&mut days, time.date_naive()).prompts += 1;
                activity.prompts += 1;
                activity.hours[time.hour() as usize] += 1;
                activity.weekdays[time.weekday().num_days_from_monday() as usize] += 1;
            }
        };
        // The index is read as a range, so both ends are set: the furthest
        // moments there are at an end the period has no bound at.
        let bounds = [from.unwrap_or(i64::MIN), until.unwrap_or(i64::MAX)];
        self.each_time(TYPED, bounds, &mut typed)?;
        self.each_time(TYPED_UNTIMED, (), &mut typed)?;
        activity.days = days.into_values().collect();
        Ok(activity)
    }

    /// Hands each time, in milliseconds, in the one column `sql` selects with
    /// `params` to `visit`; a row without one hands none.
    fn each_time(
        &self,
        sql: &str,
        params: impl Params,
        mut visit: impl FnMut(i64),
    ) -> Result<(), DbError> {
        let mut statement = self.conn.prepare_cached(sql)?;
        let mut rows = statement.query(params)?;
        while let Some(row) = rows.next()? {
            if let Some(ms) = row.get::<_, Option<i64>>(0)? {
                visit(ms);
            }
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, Utc};

    use super::*;
    use crate::test_support::{app_with, expected_sessions, indexed_corpus};

    fn all() -> DayRange {
        DayRange::default()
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
        use crate::db::SessionState;
        use crate::model::{Author, Session, SessionKind};
        use crate::test_support::{TEST, temp_index, text_at};

        let (_dir, mut index) = temp_index();
        // Injected text, at the hour the person typed too: it adds nothing.
        let messages: Vec<_> = [
            (Author::Person, "09:00:00", "Rank fresh notes first."),
            (
                Author::Context,
                "09:00:00",
                "<system-reminder>Be brief.</system-reminder>",
            ),
            (Author::Context, "15:00:00", "<environment_context/>"),
        ]
        .into_iter()
        .zip(0..)
        .map(|((author, time, text), order)| crate::model::Message {
            order,
            ..text_at(time, author, text)
        })
        .collect();
        let mut session = Session::new(TEST, "with-context", SessionKind::Mine);
        session.note_messages(&messages);
        let row = index
            .upsert_session(&session, SessionState::SourcePresent)
            .unwrap();
        index.append_messages(row, &messages).unwrap();
        let activity = index.activity_in(&all(), &Utc).unwrap();
        assert_eq!(activity.prompts, 1);
        assert_eq!(activity.hours[9], 1);
        assert_eq!(activity.hours[15], 0);
        assert_eq!(activity.days[0].prompts, 1);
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
                &DayRange {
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
                &DayRange {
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
    fn prompts_are_read_from_the_prompts_index() {
        let (_dir, index) = crate::test_support::temp_index();
        for sql in [TYPED, TYPED_UNTIMED] {
            let mut statement = index
                .conn
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .unwrap();
            let values = vec![1_i64; statement.parameter_count()];
            let plan = statement
                .query_map(rusqlite::params_from_iter(values), |row| {
                    row.get::<_, String>(3)
                })
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
                .join("\n");
            assert!(plan.contains("INDEX messages_prompts"), "{sql}\n{plan}");
        }
    }

    #[test]
    fn a_period_is_read_for_every_time_zone_and_kept_to_its_local_days() {
        let (_corpus, _data, index) = indexed_corpus();
        let utc = index.activity_in(&all(), &Utc).unwrap();
        let zone = FixedOffset::west_opt(11 * 3600).unwrap();
        let west = index.activity_in(&all(), &zone).unwrap();
        // Each local day of the zone, read alone, is that day's figures.
        for day in west.days.iter().chain(&utc.days) {
            let one = DayRange {
                from: Some(day.day),
                to: Some(day.day),
            };
            for (zone_days, whole) in [
                (index.activity_in(&one, &zone).unwrap(), &west),
                (index.activity_in(&one, &Utc).unwrap(), &utc),
            ] {
                let want: Vec<_> = whole
                    .days
                    .iter()
                    .filter(|d| d.day == day.day)
                    .cloned()
                    .collect();
                assert_eq!(zone_days.days, want, "{}", day.day);
            }
        }
    }

    #[test]
    fn the_activity_command_serves_the_local_view() {
        use tauri::Manager;
        let (_corpus, _data, index) = indexed_corpus();
        let app = app_with(index);
        let activity = crate::bridge::activity(app.state(), all()).unwrap();
        assert_eq!(activity.sessions as usize, expected_sessions(None).len());
    }
}
