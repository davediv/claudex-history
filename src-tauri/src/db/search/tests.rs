//! Searching the fixture corpus by the marker phrases it planted
//! (`fixtures/expected.json`, `markers`).

use std::time::{Duration, Instant};

use super::*;
use crate::db::ChipFilters;
use crate::reader::{claude, codex};
use crate::test_support::{Corpus, expected, indexed_corpus};

const MAIN: &str = "c1a0de00-0000-4000-8000-000000000001";

fn marker(key: &str) -> String {
    expected()["markers"][key].as_str().unwrap().to_owned()
}

fn query(text: &str, filter: SessionFilter) -> SearchQuery {
    SearchQuery {
        text: text.into(),
        filter,
        order: SearchOrder::Relevance,
        chips: ChipFilters::default(),
        include_tools: false,
    }
}

fn search(index: &Index, text: &str) -> SearchResults {
    index
        .search(&query(text, SessionFilter::Everything))
        .unwrap()
}

/// The sessions found, as `source:id`.
fn found(results: &SearchResults) -> Vec<String> {
    results
        .groups
        .iter()
        .map(|group| format!("{}:{}", group.session.source.id(), group.session.id))
        .collect()
}

const ALL_KINDS: [SearchKind; 6] = [
    SearchKind::Person,
    SearchKind::Agent,
    SearchKind::Thinking,
    SearchKind::ToolInput,
    SearchKind::ToolOutput,
    SearchKind::Context,
];

#[test]
fn a_search_query_needs_every_word_takes_phrases_whole_and_the_last_word_as_a_prefix() {
    assert_eq!(
        fts_query("cobalt heron").as_deref(),
        Some("\"cobalt\" \"heron\"*")
    );
    assert_eq!(
        fts_query("cobalt heron ").as_deref(),
        Some("\"cobalt\" \"heron\"")
    );
    assert_eq!(
        fts_query("\"cobalt heron\" plan").as_deref(),
        Some("\"cobalt heron\" \"plan\"*")
    );
    assert_eq!(
        fts_query("\"cobalt her").as_deref(),
        Some("\"cobalt her\"*")
    );
    // An empty phrase, and one opened with nothing in it yet, add nothing.
    assert_eq!(fts_query("say \"\"hi\"").as_deref(), Some("\"say\" \"hi\""));
    assert_eq!(fts_query("a+b -- c").as_deref(), Some("\"a+b\" \"c\"*"));
    assert_eq!(fts_query("  -- && ").as_deref(), None);
    assert_eq!(fts_query("").as_deref(), None);
}

#[test]
fn a_search_finds_a_phrase_in_both_sources_with_its_words_highlighted() {
    let (_corpus, _data, index) = indexed_corpus();
    let results = search(&index, &marker("bothSources"));
    let sources: Vec<&str> = results
        .groups
        .iter()
        .map(|group| group.session.source.id())
        .collect();
    assert!(
        sources.contains(&"claudeCode") && sources.contains(&"codex"),
        "{sources:?}"
    );
    for group in &results.groups {
        let hit = &group.hits[0];
        assert!(SearchKind::SAID.contains(&hit.kind));
        let matched: String = hit
            .snippet
            .iter()
            .filter(|piece| piece.matched)
            .map(|piece| piece.text.to_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            matched.contains("cobalt") && matched.contains("heron"),
            "{matched}"
        );
        assert!(hit.snippet.iter().any(|piece| !piece.matched));
    }
}

#[test]
fn a_search_needs_every_word_matches_a_quoted_phrase_exactly_and_the_last_word_as_typed() {
    let (_corpus, _data, index) = indexed_corpus();
    let both = found(&search(&index, "cobalt heron"));
    assert!(!both.is_empty());
    assert_eq!(
        found(&search(&index, "\"cobalt heron migration\"")).len(),
        both.len()
    );
    assert!(
        search(&index, "\"heron cobalt\"").groups.is_empty(),
        "word order holds"
    );
    assert!(
        search(&index, "cobalt zzyzx").groups.is_empty(),
        "every word must match"
    );
    assert_eq!(
        found(&search(&index, "cobalt her")),
        both,
        "a prefix while typing"
    );
    assert!(
        search(&index, "cobalt her ").groups.is_empty(),
        "a finished word is whole"
    );
}

#[test]
fn a_default_search_finds_only_what_was_said_though_all_of_it_is_indexed() {
    let (_corpus, _data, index) = indexed_corpus();
    for key in ["toolOutputOnly", "thinkingOnly", "commandOnly"] {
        let text = marker(key);
        assert!(search(&index, &text).groups.is_empty(), "{key} is not said");
        let all = index
            .search_kinds(&query(&text, SessionFilter::Everything), &ALL_KINDS)
            .unwrap();
        let kind = all.groups[0].hits[0].kind;
        let expected = match key {
            "toolOutputOnly" => SearchKind::ToolOutput,
            "thinkingOnly" => SearchKind::Thinking,
            _ => SearchKind::ToolInput,
        };
        assert_eq!(kind, expected, "{key} is indexed with its kind");
    }
}

#[test]
fn a_search_hit_in_a_subagent_is_listed_under_its_parent() {
    let (_corpus, _data, index) = indexed_corpus();
    let all = |key: &str| {
        index
            .search_kinds(&query(&marker(key), SessionFilter::Everything), &ALL_KINDS)
            .unwrap()
    };
    let claude = all("subagentOnly");
    assert_eq!(found(&claude), [format!("claudeCode:{MAIN}")]);
    let hit = &claude.groups[0].hits[0];
    assert!(hit.in_subagent);
    assert_ne!(hit.session_id, MAIN);
    let codex = all("codexSubagentOnly");
    assert_eq!(codex.groups.len(), 1);
    assert_eq!(codex.groups[0].session.source, codex::SOURCE);
    assert!(codex.groups[0].hits[0].in_subagent);
}

#[test]
fn a_search_follows_the_mine_headless_everything_filter() {
    let (_corpus, _data, index) = indexed_corpus();
    let text = marker("headlessOnly");
    let in_filter = |filter| index.search(&query(&text, filter)).unwrap().groups.len();
    assert_eq!(in_filter(SessionFilter::Mine), 0);
    assert_eq!(in_filter(SessionFilter::Headless), 1);
    assert_eq!(in_filter(SessionFilter::Everything), 1);
}

#[test]
fn a_search_finds_archived_abandoned_and_source_deleted_text() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    let all = |index: &Index, key: &str| {
        index
            .search_kinds(&query(&marker(key), SessionFilter::Everything), &ALL_KINDS)
            .unwrap()
            .groups
            .len()
    };
    assert_eq!(all(&index, "abandonedOnly"), 1, "a rewound attempt (D-55)");
    assert_eq!(all(&index, "archivedOnly"), 1, "Codex's archived folder");

    let project = corpus
        .claude()
        .join("projects/-tmp-claudex-fixtures-quartz-app");
    std::fs::remove_file(project.join(format!("{MAIN}.jsonl"))).unwrap();
    std::fs::remove_dir_all(project.join(MAIN)).unwrap();
    crate::test_support::run(&mut index, &corpus.stores());
    let results = search(&index, &marker("bothSources"));
    assert!(
        found(&results).contains(&format!("claudeCode:{MAIN}")),
        "D-22"
    );
}

#[test]
fn a_search_does_not_find_a_removed_session_or_an_excluded_project() {
    let (_corpus, _data, mut index) = indexed_corpus();
    let text = marker("bothSources");
    let before = found(&search(&index, &text));
    index
        .remove_session(&claude::SOURCE, MAIN)
        .unwrap()
        .unwrap();
    let after = found(&search(&index, &text));
    assert!(!after.contains(&format!("claudeCode:{MAIN}")));
    assert_eq!(after.len(), before.len() - 1);

    let quartz = crate::test_support::project_id(&index, "quartz-app");
    index.exclude_project(quartz).unwrap().unwrap();
    let left = search(&index, &text);
    assert!(
        left.groups
            .iter()
            .all(|group| group.session.project_id != Some(quartz))
    );
}

#[test]
fn the_search_index_stays_in_step_with_reads_rebuilds_and_deletions() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    let rows = |index: &Index| -> i64 {
        index
            .conn
            .query_row("SELECT count(*) FROM message_text", [], |row| row.get(0))
            .unwrap()
    };
    let before = rows(&index);
    let results = search(&index, &marker("bothSources"));
    assert!(before > 0);

    index.reread_all().unwrap();
    crate::test_support::run(&mut index, &corpus.stores());
    assert_eq!(rows(&index), before, "read again, not twice");
    assert_eq!(search(&index, &marker("bothSources")), results);

    let row = index.session_row(&claude::SOURCE, MAIN).unwrap().unwrap();
    index.delete_session(row).unwrap();
    assert!(
        rows(&index) < before,
        "a deleted session's text goes with it"
    );
    index.clear_derived().unwrap();
    assert_eq!(rows(&index), 0);
}

#[test]
fn a_search_orders_sessions_by_relevance_or_newest_first() {
    let (_corpus, _data, index) = indexed_corpus();
    let ordered = |order| {
        index
            .search(&SearchQuery {
                text: "the".into(),
                filter: SessionFilter::Everything,
                order,
                chips: ChipFilters::default(),
                include_tools: false,
            })
            .unwrap()
    };
    let newest = ordered(SearchOrder::Newest);
    assert!(newest.groups.len() > 3);
    let times: Vec<_> = newest
        .groups
        .iter()
        .map(|group| group.session.last_active)
        .collect();
    let mut sorted = times.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(times, sorted);
    let relevant = ordered(SearchOrder::Relevance);
    let mut same: Vec<_> = found(&relevant);
    let mut other: Vec<_> = found(&newest);
    same.sort();
    other.sort();
    assert_eq!(same, other, "the same sessions, in another order");
}

#[test]
fn a_search_of_the_fixture_corpus_answers_within_100_ms() {
    let (_corpus, _data, index) = indexed_corpus();
    let _ = search(&index, "warm");
    for text in [
        "cobalt",
        "cobalt heron",
        "\"cobalt heron migration\"",
        "the",
        "ra",
    ] {
        let started = Instant::now();
        let _ = search(&index, text);
        assert!(
            started.elapsed() < Duration::from_millis(100),
            "{text}: {:?}",
            started.elapsed()
        );
    }
}

/// A search for `text` in Everything, narrowed by `chips`.
fn with_chips(index: &Index, text: &str, chips: ChipFilters) -> SearchResults {
    index
        .search(&SearchQuery {
            chips,
            ..query(text, SessionFilter::Everything)
        })
        .unwrap()
}

#[test]
fn search_chips_narrow_by_source_project_branch_model_and_date_all_at_once() {
    let (_corpus, _data, index) = indexed_corpus();
    let all = with_chips(&index, "the", ChipFilters::default());
    let sources = |results: &SearchResults| -> Vec<String> {
        let mut sources: Vec<String> = results
            .groups
            .iter()
            .map(|group| group.session.source.id().to_owned())
            .collect();
        sources.sort();
        sources.dedup();
        sources
    };
    assert_eq!(sources(&all), ["claudeCode", "codex"]);

    let codex_only = with_chips(
        &index,
        "the",
        ChipFilters {
            sources: vec!["codex".into()],
            ..ChipFilters::default()
        },
    );
    assert_eq!(sources(&codex_only), ["codex"]);

    let quartz = with_chips(
        &index,
        "the",
        ChipFilters {
            projects: vec!["QUARTZ-app".into()],
            ..ChipFilters::default()
        },
    );
    assert!(!quartz.groups.is_empty());
    assert!(
        quartz
            .groups
            .iter()
            .all(|group| group.session.project.as_deref() == Some("quartz-app"))
    );

    let branch = with_chips(
        &index,
        "the",
        ChipFilters {
            branches: vec!["feature/search".into()],
            ..ChipFilters::default()
        },
    );
    assert!(!branch.groups.is_empty());
    assert!(
        branch
            .groups
            .iter()
            .all(|group| group.session.branch.as_deref() == Some("feature/search"))
    );

    let model = with_chips(
        &index,
        "the",
        ChipFilters {
            models: vec!["claude-opus".into()],
            ..ChipFilters::default()
        },
    );
    assert_eq!(
        sources(&model),
        ["claudeCode"],
        "a model by the start of its id"
    );

    // Both chips must hold: Codex sessions in quartz-app only.
    let both = with_chips(
        &index,
        "the",
        ChipFilters {
            sources: vec!["codex".into()],
            projects: vec!["quartz-app".into()],
            ..ChipFilters::default()
        },
    );
    assert!(!both.groups.is_empty());
    assert!(both.groups.len() < quartz.groups.len());
    assert!(
        both.groups
            .iter()
            .all(|group| group.session.source.id() == "codex"
                && group.session.project.as_deref() == Some("quartz-app"))
    );
    let none = with_chips(
        &index,
        "the",
        ChipFilters {
            sources: vec!["codex".into(), "claudeCode".into()],
            ..ChipFilters::default()
        },
    );
    assert!(none.groups.is_empty(), "two sources cannot both hold");

    let moment = |text: &str| Some(text.parse().unwrap());
    let before = with_chips(
        &index,
        "the",
        ChipFilters {
            before: moment("2026-11-15T00:00:00Z"),
            ..ChipFilters::default()
        },
    );
    let after = with_chips(
        &index,
        "the",
        ChipFilters {
            after: moment("2026-11-15T00:00:00Z"),
            ..ChipFilters::default()
        },
    );
    assert!(!before.groups.is_empty() && !after.groups.is_empty());
    assert_eq!(before.groups.len() + after.groups.len(), all.groups.len());
    let cut: crate::model::Timestamp = "2026-11-15T00:00:00Z".parse().unwrap();
    assert!(
        before
            .groups
            .iter()
            .all(|group| group.session.last_active.unwrap() < cut)
    );
    assert!(
        after
            .groups
            .iter()
            .all(|group| group.session.last_active.unwrap() >= cut)
    );
}

#[test]
fn a_star_or_a_tag_chip_holds_only_for_the_session_marked_not_its_namesake_from_the_other_source() {
    use crate::db::{SessionState, TagName};
    use crate::model::{Session, SessionKind};
    use crate::test_support::{temp_index, text_at};

    let (_dir, mut index) = temp_index();
    const ID: &str = "same-id-in-both";
    for source in [claude::SOURCE, codex::SOURCE] {
        let messages = [text_at(
            "10:00:00",
            Author::Person,
            "Where did the quokka go?",
        )];
        let mut session = Session::new(source, ID, SessionKind::Mine);
        session.note_messages(&messages);
        let row = index
            .upsert_session(&session, SessionState::SourcePresent)
            .unwrap();
        index.append_messages(row, &messages).unwrap();
    }
    index.set_starred(&claude::SOURCE, ID, true).unwrap();
    let keep = TagName::parse("keep").unwrap();
    index.add_tag(&codex::SOURCE, ID, &keep).unwrap();
    let chipped = |chips: ChipFilters| found(&with_chips(&index, "quokka", chips));
    assert_eq!(chipped(ChipFilters::default()).len(), 2);
    let starred = ChipFilters {
        starred: true,
        ..ChipFilters::default()
    };
    assert_eq!(chipped(starred), [format!("claudeCode:{ID}")]);
    let tagged = ChipFilters {
        tags: vec!["keep".into()],
        ..ChipFilters::default()
    };
    assert_eq!(chipped(tagged), [format!("codex:{ID}")]);
}

#[test]
fn search_chips_filter_the_session_list_when_there_is_no_query() {
    let (_corpus, _data, index) = indexed_corpus();
    let chips = ChipFilters {
        sources: vec!["codex".into()],
        projects: vec!["quartz-app".into()],
        ..ChipFilters::default()
    };
    let page = index
        .session_page(SessionFilter::Everything, None, 0, 100, &chips)
        .unwrap();
    assert!(page.total > 0);
    assert_eq!(page.rows.len() as u32, page.total);
    assert!(
        page.rows
            .iter()
            .all(|row| row.source.id() == "codex" && row.project.as_deref() == Some("quartz-app"))
    );
    let all = index
        .session_page(
            SessionFilter::Everything,
            None,
            0,
            100,
            &ChipFilters::default(),
        )
        .unwrap();
    assert!(page.total < all.total);
}

#[test]
fn search_chip_values_are_suggested_from_the_index() {
    let (_corpus, _data, index) = indexed_corpus();
    assert_eq!(
        index.chip_values(SuggestKind::Project, "qua").unwrap(),
        ["quartz-app"]
    );
    assert_eq!(
        index.chip_values(SuggestKind::Branch, "feat").unwrap(),
        ["feature/search"]
    );
    let models = index.chip_values(SuggestKind::Model, "claude").unwrap();
    assert!(!models.is_empty() && models.iter().all(|model| model.starts_with("claude")));
    // LIKE's wildcards match only themselves.
    assert!(
        index
            .chip_values(SuggestKind::Project, "%")
            .unwrap()
            .is_empty()
    );
    assert!(
        index
            .chip_values(SuggestKind::Project, "quartz_")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        index.chip_values(SuggestKind::Project, "quartz-").unwrap(),
        ["quartz-app"]
    );
}

#[test]
fn a_search_finds_tool_output_commands_and_thinking_only_with_tools_switched_on() {
    let (_corpus, _data, index) = indexed_corpus();
    for (key, kind) in [
        ("toolOutputOnly", SearchKind::ToolOutput),
        ("commandOnly", SearchKind::ToolInput),
        ("thinkingOnly", SearchKind::Thinking),
    ] {
        let off = query(&marker(key), SessionFilter::Everything);
        assert!(index.search(&off).unwrap().groups.is_empty(), "{key} off");
        let on = SearchQuery {
            include_tools: true,
            ..off
        };
        let found = index.search(&on).unwrap();
        assert_eq!(found.groups.len(), 1, "{key} on");
        assert_eq!(found.groups[0].hits[0].kind, kind, "{key} labelled");
    }
    // The switch leaves the filter in force: the marker is in a session
    // Mine lists, and Headless runs lists none of it.
    let headless = SearchQuery {
        include_tools: true,
        ..query(&marker("toolOutputOnly"), SessionFilter::Headless)
    };
    assert!(index.search(&headless).unwrap().groups.is_empty());
    let mine = SearchQuery {
        include_tools: true,
        ..query(&marker("toolOutputOnly"), SessionFilter::Mine)
    };
    assert_eq!(index.search(&mine).unwrap().groups.len(), 1);
}
