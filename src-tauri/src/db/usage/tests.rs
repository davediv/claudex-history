use std::collections::{BTreeMap, HashMap};

use chrono::{FixedOffset, Utc};
use serde_json::{Value, json};

use super::*;
use crate::db::{SessionFilter, SessionState};
use crate::model::{Author, Message, MessageKind, Session, SessionKind};
use crate::test_support::{TEST, expected, expected_sessions, indexed_corpus, temp_index};

const OPUS: &str = "claude-opus-4-5-20251101";
const CODEX: &str = "gpt-5.3-codex";
const UNPRICED: &str = "fixture-unpriced-model";

/// A figure's tokens, from `fixtures/expected.json`.
fn tokens_of(value: &Value) -> TokenCounts {
    let count = |key: &str| value[key].as_u64().unwrap();
    let tokens = TokenCounts {
        input: count("input"),
        cache_read: count("cacheRead"),
        cache_write: count("cacheWrite"),
        output: count("output"),
        reasoning: count("reasoning"),
    };
    assert_eq!(tokens.total(), count("total"));
    tokens
}

/// A figure's tokens by model.
fn tokens_by_model(value: &Value) -> BTreeMap<String, TokenCounts> {
    value
        .as_object()
        .unwrap()
        .iter()
        .map(|(model, tokens)| (model.clone(), tokens_of(tokens)))
        .collect()
}

/// A summary's tokens by named model.
fn models_of(models: &[ModelSpend]) -> BTreeMap<String, TokenCounts> {
    models
        .iter()
        .map(|model| (model.model.clone().unwrap(), model.spend.tokens))
        .collect()
}

/// Every day, week or month with usage, from the first to the last.
fn whole(bucket: Bucket) -> UsageQuery {
    UsageQuery {
        bucket,
        from: None,
        to: None,
    }
}

fn day(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn input(count: u64) -> TokenCounts {
    TokenCounts {
        input: count,
        ..TokenCounts::default()
    }
}

fn close(got: Option<f64>, want: f64) -> bool {
    got.is_some_and(|got| (got - want).abs() < 1e-9)
}

/// A reply recorded at `time` (RFC 3339) that used `tokens` of `model`.
fn reply(order: u64, time: &str, model: Option<&str>, tokens: TokenCounts) -> Message {
    Message {
        order,
        usage: Some(Usage {
            model: model.map(str::to_owned),
            tokens,
        }),
        ..Message::new(
            Some(time.parse().unwrap()),
            Author::Agent,
            MessageKind::Text {
                text: "Done.".into(),
                images: Vec::new(),
            },
        )
    }
}

/// Indexes the session `id` with `messages`, its usage theirs, in `state`.
fn add_session(index: &mut Index, id: &str, state: SessionState, messages: &[Message]) {
    let mut session = Session::new(TEST, id, SessionKind::Mine);
    session.note_messages(messages);
    let row = index.upsert_session(&session, state).unwrap();
    index.append_messages(row, messages).unwrap();
}

/// The input tokens of each point.
fn inputs(stats: &UsageStats) -> Vec<(NaiveDate, u64)> {
    stats
        .points
        .iter()
        .map(|point| (point.start, point.spend.tokens.input))
        .collect()
}

#[test]
fn fixture_usage_totals_equal_the_expected_figures_by_source_and_by_model() {
    let (_corpus, _data, index) = indexed_corpus();
    let figures = expected();
    let stats = index.usage_stats_in(&whole(Bucket::Month), &Utc).unwrap();
    let summary = &stats.summary;

    assert_eq!(
        summary.spend.tokens,
        tokens_of(&figures["tokenTotals"]["all"])
    );
    let sources: Vec<(&str, TokenCounts)> = summary
        .sources
        .iter()
        .map(|source| (source.source.id(), source.spend.tokens))
        .collect();
    assert_eq!(
        sources,
        [
            (
                "claudeCode",
                tokens_of(&figures["tokenTotals"]["claudeCode"])
            ),
            ("codex", tokens_of(&figures["tokenTotals"]["codex"])),
        ]
    );
    assert_eq!(
        models_of(&summary.models),
        tokens_by_model(&figures["tokensByModel"])
    );
    assert_eq!(json!(summary.unpriced_models), figures["unpricedModels"]);

    // Each model is priced from the table, but the one it has no price for,
    // whose tokens count with no cost.
    let prices = PriceTable::bundled();
    let mut priced = 0.0;
    for model in &summary.models {
        let name = model.model.as_deref().unwrap();
        match prices.find(name) {
            Some(entry) => {
                let cost = entry.cost(&model.spend.tokens);
                assert!(close(model.spend.cost, cost), "{name}: {model:?}");
                assert!(!model.spend.unpriced, "{name}");
                priced += cost;
            }
            None => {
                assert_eq!(name, UNPRICED);
                assert_eq!(model.spend.cost, None, "{name}");
                assert!(model.spend.unpriced, "{name}");
            }
        }
    }
    assert!(close(summary.spend.cost, priced), "{:?}", summary.spend);
    assert!(summary.spend.unpriced);
    assert!(
        !summary.sources[0].spend.unpriced,
        "Claude Code is all priced"
    );
    assert!(
        summary.sources[1].spend.unpriced,
        "Codex has the unpriced model"
    );

    // One figure worked by hand: Claude Opus 4.5 at $5 input, $0.50 cache
    // read, $6.25 cache write and $25 output per million tokens.
    let opus = summary
        .models
        .iter()
        .find(|model| model.model.as_deref() == Some(OPUS))
        .unwrap();
    assert!(close(opus.spend.cost, 0.644_66), "{:?}", opus.spend.cost);

    // The months add up to the whole.
    let mut months = TokenCounts::default();
    for point in &stats.points {
        months += point.spend.tokens;
    }
    assert_eq!(months, summary.spend.tokens);
}

#[test]
fn each_fixture_sessions_usage_equals_its_expected_figures() {
    let (_corpus, _data, index) = indexed_corpus();
    for figure in expected_sessions(None) {
        let key = &figure["key"];
        let source = Source::from(figure["source"].as_str().unwrap().to_owned());
        let summary = index
            .session_usage(&source, figure["id"].as_str().unwrap())
            .unwrap()
            .expect("every fixture session is indexed");
        let tokens = tokens_of(&figure["tokens"]);
        assert_eq!(summary.spend.tokens, tokens, "{key}");
        assert_eq!(
            models_of(&summary.models),
            tokens_by_model(&figure["tokensByModel"]),
            "{key}"
        );
        let sources: Vec<&Source> = summary.sources.iter().map(|spent| &spent.source).collect();
        let want: Vec<&Source> = if tokens.total() > 0 {
            vec![&source]
        } else {
            Vec::new()
        };
        assert_eq!(sources, want, "{key}");
        assert_eq!(summary.spend.unpriced, key == "cx-mcp", "{key}");
    }
    assert_eq!(index.session_usage(&TEST, "not-indexed").unwrap(), None);
}

#[test]
fn fixture_usage_counts_every_kind_of_session_in_its_project_whatever_the_list_filter() {
    let (_corpus, _data, index) = indexed_corpus();
    let mut want: HashMap<Option<i64>, (TokenCounts, u32)> = HashMap::new();
    let mut by_kind: HashMap<String, TokenCounts> = HashMap::new();
    for figure in expected_sessions(None) {
        let source = Source::from(figure["source"].as_str().unwrap().to_owned());
        let stored = index
            .session(&source, figure["id"].as_str().unwrap())
            .unwrap()
            .unwrap();
        let tokens = tokens_of(&figure["tokens"]);
        *by_kind
            .entry(figure["kind"].as_str().unwrap().to_owned())
            .or_default() += tokens;
        if tokens.total() > 0 {
            let (total, sessions) = want.entry(stored.project_id).or_default();
            *total += tokens;
            *sessions += 1;
        }
    }
    // Headless runs and subagents used tokens, so leaving them out would show.
    assert!(by_kind["headless"].total() > 0);
    assert!(by_kind["subagent"].total() > 0);

    let stats = index.usage_stats_in(&whole(Bucket::Week), &Utc).unwrap();
    let got: HashMap<Option<i64>, (TokenCounts, u32)> = stats
        .projects
        .iter()
        .map(|project| (project.id, (project.spend.tokens, project.sessions)))
        .collect();
    assert_eq!(got, want);
    assert!(
        stats
            .projects
            .windows(2)
            .all(|pair| pair[0].spend.tokens.total() >= pair[1].spend.tokens.total()),
        "the most tokens first"
    );
    let list = index.project_list(SessionFilter::Mine).unwrap();
    for project in &stats.projects {
        let listed = list
            .projects
            .iter()
            .find(|listed| Some(listed.id) == project.id);
        assert_eq!(
            project.name.as_deref(),
            listed.map(|listed| listed.name.as_str())
        );
    }

    // The timeline header's figure counts every session of the project.
    for (project, (tokens, _)) in &want {
        if let Some(project) = project {
            assert_eq!(index.project_usage(*project).unwrap().spend.tokens, *tokens);
        }
    }
}

#[test]
fn usage_days_follow_the_local_time_zone() {
    let (_dir, mut index) = temp_index();
    add_session(
        &mut index,
        "late",
        SessionState::SourcePresent,
        &[
            reply(0, "2026-11-29T22:30:00Z", Some(OPUS), input(1)),
            reply(1, "2026-11-30T01:30:00Z", Some(OPUS), input(10)),
        ],
    );
    let days = |east: i32| {
        let zone = FixedOffset::east_opt(east).unwrap();
        inputs(&index.usage_stats_in(&whole(Bucket::Day), &zone).unwrap())
    };
    assert_eq!(days(0), [(day("2026-11-29"), 1), (day("2026-11-30"), 10)]);
    assert_eq!(days(3 * 3600), [(day("2026-11-30"), 11)]);
    assert_eq!(days(-3 * 3600), [(day("2026-11-29"), 11)]);
    assert_eq!(
        index.usage_stats(&whole(Bucket::Day)).unwrap(),
        index.usage_stats_in(&whole(Bucket::Day), &Local).unwrap(),
        "the Mac's own time zone is the default"
    );

    // A day can turn on a quarter hour, as it does at UTC+5:45.
    let (_dir, mut index) = temp_index();
    add_session(
        &mut index,
        "nepal",
        SessionState::SourcePresent,
        &[
            reply(0, "2026-11-29T18:14:00Z", Some(OPUS), input(1)),
            reply(1, "2026-11-29T18:16:00Z", Some(OPUS), input(10)),
        ],
    );
    let zone = FixedOffset::east_opt(5 * 3600 + 45 * 60).unwrap();
    assert_eq!(
        inputs(&index.usage_stats_in(&whole(Bucket::Day), &zone).unwrap()),
        [(day("2026-11-29"), 1), (day("2026-11-30"), 10)]
    );
}

#[test]
fn usage_weeks_start_on_monday_and_months_on_the_first() {
    let (_dir, mut index) = temp_index();
    add_session(
        &mut index,
        "three-days",
        SessionState::SourcePresent,
        &[
            reply(0, "2026-11-29T12:00:00Z", Some(OPUS), input(1)),
            reply(1, "2026-11-30T12:00:00Z", Some(OPUS), input(10)),
            reply(2, "2026-12-01T12:00:00Z", Some(OPUS), input(100)),
        ],
    );
    let points = |bucket| inputs(&index.usage_stats_in(&whole(bucket), &Utc).unwrap());
    assert_eq!(
        points(Bucket::Day),
        [
            (day("2026-11-29"), 1),
            (day("2026-11-30"), 10),
            (day("2026-12-01"), 100)
        ]
    );
    // 2026-11-29 is a Sunday.
    assert_eq!(
        points(Bucket::Week),
        [(day("2026-11-23"), 1), (day("2026-11-30"), 110)]
    );
    assert_eq!(
        points(Bucket::Month),
        [(day("2026-11-01"), 11), (day("2026-12-01"), 100)]
    );
}

#[test]
fn usage_over_a_period_counts_only_its_local_days() {
    let (_dir, mut index) = temp_index();
    add_session(
        &mut index,
        "three-days",
        SessionState::SourcePresent,
        &[
            reply(0, "2026-11-29T12:00:00Z", Some(OPUS), input(1)),
            reply(1, "2026-11-30T12:00:00Z", Some(CODEX), input(10)),
            reply(2, "2026-12-01T12:00:00Z", Some(OPUS), input(100)),
        ],
    );
    let query = UsageQuery {
        bucket: Bucket::Day,
        from: Some(day("2026-11-30")),
        to: Some(day("2026-11-30")),
    };
    let stats = index.usage_stats_in(&query, &Utc).unwrap();
    assert_eq!(inputs(&stats), [(day("2026-11-30"), 10)]);
    assert_eq!(stats.summary.spend.tokens, input(10));
    assert_eq!(
        models_of(&stats.summary.models),
        BTreeMap::from([(CODEX.to_owned(), input(10))])
    );
    assert_eq!(stats.projects.len(), 1);
    assert_eq!(stats.projects[0].spend.tokens, input(10));
    assert_eq!(stats.projects[0].sessions, 1);

    let later = UsageQuery {
        from: Some(day("2026-12-02")),
        to: None,
        ..query
    };
    let stats = index.usage_stats_in(&later, &Utc).unwrap();
    assert!(stats.points.is_empty() && stats.projects.is_empty());
    assert_eq!(stats.summary, UsageSummary::default());
}

#[test]
fn usage_a_session_records_beyond_its_messages_counts_once_at_its_last_activity() {
    let (_dir, mut index) = temp_index();
    let messages = [reply(0, "2026-11-29T10:00:00Z", Some(CODEX), input(100))];
    let mut session = Session::new(TEST, "grown", SessionKind::Headless);
    session.note_messages(&messages);
    // A later read found 40 more tokens, and no message to put them on.
    session.see_time("2026-11-30T09:00:00Z".parse().unwrap());
    session.add_usage(&Usage {
        model: Some(CODEX.into()),
        tokens: input(40),
    });
    let row = index
        .upsert_session(&session, SessionState::SourcePresent)
        .unwrap();
    index.append_messages(row, &messages).unwrap();

    let stats = index.usage_stats_in(&whole(Bucket::Day), &Utc).unwrap();
    assert_eq!(stats.summary.spend.tokens, input(140));
    assert_eq!(
        inputs(&stats),
        [(day("2026-11-29"), 100), (day("2026-11-30"), 40)]
    );
    let summary = index.session_usage(&TEST, "grown").unwrap().unwrap();
    assert_eq!(summary.spend.tokens, input(140));
}

#[test]
fn a_model_without_a_price_yields_tokens_and_no_cost_flagged_unpriced() {
    let (_dir, mut index) = temp_index();
    let at = "2026-11-29T10:00:00Z";
    add_session(
        &mut index,
        "mixed",
        SessionState::SourcePresent,
        &[
            reply(0, at, Some(OPUS), input(1_000_000)),
            reply(1, at, Some(UNPRICED), input(500)),
            reply(2, at, None, input(7)),
        ],
    );
    add_session(
        &mut index,
        "unpriced",
        SessionState::SourcePresent,
        &[reply(0, at, Some(UNPRICED), input(300))],
    );

    let mixed = index.session_usage(&TEST, "mixed").unwrap().unwrap();
    assert_eq!(mixed.spend.tokens, input(1_000_507));
    assert!(close(mixed.spend.cost, 5.0), "{:?}", mixed.spend);
    assert!(mixed.spend.unpriced);
    assert_eq!(mixed.unpriced_models, [UNPRICED]);
    let models: Vec<(Option<&str>, Option<f64>, bool)> = mixed
        .models
        .iter()
        .map(|model| {
            (
                model.model.as_deref(),
                model.spend.cost,
                model.spend.unpriced,
            )
        })
        .collect();
    assert_eq!(
        models,
        [
            (None, None, true),
            (Some(OPUS), Some(5.0), false),
            (Some(UNPRICED), None, true),
        ]
    );

    let unpriced = index.session_usage(&TEST, "unpriced").unwrap().unwrap();
    assert_eq!(unpriced.spend.tokens, input(300));
    assert_eq!(unpriced.spend.cost, None, "tokens only");
    assert!(unpriced.spend.unpriced);
}

#[test]
fn usage_of_a_removed_session_does_not_count() {
    let (_dir, mut index) = temp_index();
    let at = "2026-11-29T10:00:00Z";
    add_session(
        &mut index,
        "kept",
        SessionState::SourceDeleted,
        &[reply(0, at, Some(OPUS), input(10))],
    );
    add_session(
        &mut index,
        "removed",
        SessionState::Removed,
        &[reply(0, at, Some(OPUS), input(1))],
    );
    let stats = index.usage_stats_in(&whole(Bucket::Day), &Utc).unwrap();
    assert_eq!(
        stats.summary.spend.tokens,
        input(10),
        "an archived session counts"
    );
    let removed = index.session_usage(&TEST, "removed").unwrap().unwrap();
    assert_eq!(removed, UsageSummary::default());
}

#[test]
fn usage_is_read_from_the_usage_index_alone() {
    let (_dir, index) = temp_index();
    for scope in [Scope::All, Scope::Session(1), Scope::Project(1)] {
        let sql = scope.messages();
        let mut statement = index
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        let values = vec![1_i64; statement.parameter_count()];
        let plan = statement
            .query_map(params_from_iter(values), |row| row.get::<_, String>(3))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
            .join("\n");
        assert!(
            plan.contains("COVERING INDEX messages_usage"),
            "{scope:?}\n{plan}"
        );
    }
}

#[test]
fn usage_stats_cross_the_bridge_in_camel_case_with_local_days() {
    let (_dir, mut index) = temp_index();
    add_session(
        &mut index,
        "one",
        SessionState::SourcePresent,
        &[reply(
            0,
            "2026-11-29T10:00:00Z",
            Some(CODEX),
            input(1_000_000),
        )],
    );
    let query: UsageQuery =
        serde_json::from_value(json!({ "bucket": "day", "from": "2026-11-01", "to": null }))
            .unwrap();
    assert_eq!(
        query,
        UsageQuery {
            bucket: Bucket::Day,
            from: Some(day("2026-11-01")),
            to: None,
        }
    );
    let stats = index.usage_stats_in(&query, &Utc).unwrap();
    let spend = json!({
        "tokens": { "input": 1_000_000, "cacheRead": 0, "cacheWrite": 0, "output": 0, "reasoning": 0 },
        "cost": 1.75,
        "unpriced": false,
    });
    assert_eq!(
        serde_json::to_value(&stats).unwrap(),
        json!({
            "bucket": "day",
            "summary": {
                "spend": spend,
                "sources": [{ "source": "test", "spend": spend }],
                "models": [{ "model": CODEX, "spend": spend }],
                "unpricedModels": [],
            },
            "points": [{
                "start": "2026-11-29",
                "spend": spend,
                "sources": [{ "source": "test", "spend": spend }],
                "models": [{ "model": CODEX, "spend": spend }],
            }],
            "projects": [{ "id": null, "name": null, "sessions": 1, "spend": spend }],
        })
    );
}

#[test]
fn the_stats_command_serves_the_usage_of_every_session() {
    use tauri::Manager;
    let (_corpus, _data, index) = crate::test_support::indexed_corpus();
    let app = crate::test_support::mock_app();
    app.manage(crate::db::Library::Open(std::sync::Mutex::new(index)));
    let stats = crate::bridge::usage_stats(
        app.state(),
        UsageQuery {
            bucket: Bucket::Month,
            from: None,
            to: None,
        },
    )
    .unwrap();
    // Every session of the corpus, Headless and Subagent ones included.
    assert_eq!(stats.summary.spend.tokens.total(), 678_813);
    assert_eq!(stats.summary.unpriced_models, ["fixture-unpriced-model"]);
}
