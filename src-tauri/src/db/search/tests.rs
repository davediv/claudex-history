//! Searching the fixture corpus by the marker phrases it planted
//! (`fixtures/expected.json`, `markers`).

use std::time::{Duration, Instant};

use super::*;
use crate::db::ChipFilters;
use crate::reader::{claude, codex};
use crate::test_support::{Corpus, MAIN, expected, indexed_corpus};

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

#[test]
fn a_last_word_of_one_character_waits_for_a_second_and_the_words_before_it_are_searched() {
    let typed = |text: &str| searched(text);
    assert_eq!(typed("r"), (None, true));
    assert_eq!(typed("\"r"), (None, true));
    assert_eq!(typed("並"), (None, true));
    assert_eq!(typed("ranking o"), (Some("\"ranking\"".into()), false));
    assert_eq!(typed("\"cobalt h"), (Some("\"cobalt\"".into()), false));
    assert_eq!(typed("a+b"), (Some("\"a+\"".into()), false));
    // A finished word of one letter is a word like any other.
    assert_eq!(typed("r "), (Some("\"r\"".into()), false));
    assert_eq!(typed("ra"), (Some("\"ra\"*".into()), false));
    assert_eq!(typed("並び"), (Some("\"並び\"*".into()), false));
    assert_eq!(typed(" -- "), (None, false));

    let (_corpus, _data, index) = indexed_corpus();
    let one = search(&index, "c");
    assert!(one.too_short && one.groups.is_empty() && !one.more);
    assert!(!search(&index, "co").too_short);
    assert_eq!(
        search(&index, "cobalt h"),
        search(&index, "cobalt "),
        "the words before it are searched meanwhile"
    );
}

#[test]
fn a_search_hit_in_a_subagent_of_a_subagent_is_listed_under_the_session_that_started_them() {
    const CODEX_MAIN: &str = "c0de0000-0000-7000-8000-000000000001";
    const GRANDCHILD: &str = "c0de0000-0000-7000-8000-000000000003";
    let (_corpus, _data, index) = indexed_corpus();
    let results = search(&index, "\"Top three for\"");
    assert_eq!(found(&results), [format!("codex:{CODEX_MAIN}")]);
    let hits = &results.groups[0].hits;
    assert!(
        hits.iter()
            .any(|hit| hit.in_subagent && hit.session_id == GRANDCHILD),
        "{hits:?}"
    );
}

#[test]
fn a_parts_rowid_says_its_session_message_and_kind_and_what_was_said_is_kept_apart() {
    for kind in SearchKind::CODED {
        let row = text_row(42, 7, kind).unwrap();
        assert_eq!(
            (session_of(row), order_of(row), kind_at(row)),
            (42, 7, kind)
        );
        let (tables, codes) = scope(&[kind]);
        assert_eq!(tables, [table_of(row)]);
        assert_eq!(codes >> (row & 15) & 1, 1);
    }
    assert_eq!(scope(&SearchKind::SAID).0, ["message_text"]);
    assert_eq!(
        scope(&SearchKind::WITH_TOOLS).0,
        ["message_text", "tool_text"]
    );
    assert_eq!(text_row(SESSION_ROWS, 0, SearchKind::Person), None);
    assert_eq!(text_row(1, ORDERS, SearchKind::Person), None);
}

#[test]
fn a_search_matching_more_than_it_ranks_ranks_the_newest_sessions_listed_and_says_more_match() {
    let (_corpus, _data, index) = indexed_corpus();
    // With room to rank every match, "the" is found in many sessions.
    let ranking = |text: &str, chips: ChipFilters, ranked: u32| {
        let query = SearchQuery {
            chips,
            ..query(text, SessionFilter::Everything)
        };
        index
            .search_ranking(&query, &SearchKind::SAID, ranked)
            .unwrap()
    };
    let all = ranking("the ", ChipFilters::default(), 1_000_000);
    assert!(all.groups.len() > 10 && !all.more);
    assert_eq!(all, search(&index, "the "));

    // With room for one message, only the newest session listed is ranked —
    // the newest that holds the chips, when there are chips.
    let newest = ranking("the ", ChipFilters::default(), 1);
    assert_eq!(
        found(&newest),
        ["codex:c0de0000-0000-7000-8000-000000000009"]
    );
    assert!(newest.more);
    let claude = ChipFilters {
        sources: vec!["claudeCode".into()],
        ..ChipFilters::default()
    };
    let newest_claude = ranking("the ", claude, 1);
    assert_eq!(
        found(&newest_claude),
        ["claudeCode:c1a0de00-0000-4000-8000-000000000001"]
    );
    assert!(newest_claude.more);
    // Its hits are those it holds when every match is ranked.
    let whole = all
        .groups
        .iter()
        .find(|group| group.session.id == newest_claude.groups[0].session.id)
        .unwrap();
    assert_eq!(newest_claude.groups[0], *whole);

    // When the sessions ranked are every one listed, nothing more matches.
    let since = ChipFilters {
        after: Some("2026-11-25T00:00:00Z".parse().unwrap()),
        ..ChipFilters::default()
    };
    let only = ranking("the ", since, 1);
    assert_eq!(found(&only), found(&newest));
    assert!(!only.more);
}

/// An index holding one session in which the person and the agent, in
/// turn, said each of the recall documents (`perf::recall`).
#[cfg(target_os = "macos")]
fn said_recall_documents() -> (tempfile::TempDir, Index) {
    use crate::model::{Message, Session, SessionKind};
    use crate::test_support::{TEST, at, temp_index, text};

    let (dir, mut index) = temp_index();
    let mut session = Session::new(TEST, "recall", SessionKind::Mine);
    session.see_folder("/work/app");
    session.see_time(at("09:00:00"));
    let row = index
        .upsert_session(&session, crate::db::SessionState::SourcePresent)
        .unwrap();
    let messages: Vec<Message> = crate::perf::recall::DOCUMENTS
        .iter()
        .enumerate()
        .map(|(order, document)| {
            let author = [Author::Person, Author::Agent][order % 2];
            Message {
                order: order as u64,
                ..text(author, document)
            }
        })
        .collect();
    index.append_messages(row, &messages).unwrap();
    (dir, index)
}

/// The orders of the messages a search for `text` finds, with tools.
#[cfg(target_os = "macos")]
fn orders_found(index: &Index, text: &str) -> Vec<u64> {
    let results = index
        .search_kinds(
            &query(text, SessionFilter::Everything),
            &SearchKind::WITH_TOOLS,
        )
        .unwrap();
    results
        .groups
        .iter()
        .flat_map(|group| group.hits.iter().map(|hit| hit.order))
        .collect()
}

#[cfg(target_os = "macos")]
#[test]
fn a_search_finds_every_piece_a_trigram_index_finds_but_not_a_two_character_word() {
    use crate::perf::recall::{PROBES, compare};

    let (_data, index) = said_recall_documents();
    for (probe, found) in PROBES.iter().zip(compare()) {
        let finds = orders_found(&index, probe.query).contains(&(probe.document as u64));
        assert_eq!(
            finds, found.trigram,
            "{} ({})",
            probe.query, probe.looks_for
        );
    }
    // Neither index holds a word of two characters inside a sentence.
    assert!(orders_found(&index, "修正").is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn a_part_found_by_its_words_and_as_a_piece_is_listed_once_with_its_words_marked() {
    let (_data, index) = said_recall_documents();
    let results = index
        .search(&query("rank", SessionFilter::Everything))
        .unwrap();
    assert_eq!(results.groups.len(), 1);
    let group = &results.groups[0];
    assert_eq!(group.hit_count, 1);
    assert_eq!(group.hits.len(), 1);
    let marked: Vec<&str> = group.hits[0]
        .snippet
        .iter()
        .filter(|piece| piece.matched)
        .map(|piece| piece.text.as_str())
        .collect();
    assert_eq!(marked, ["ranking"], "the word index's snippet");

    // Found only as a piece: the piece is marked, in whole words around it.
    let piece = index
        .search(&query("SessionMeta", SessionFilter::Everything))
        .unwrap();
    let snippet = &piece.groups[0].hits[0].snippet;
    assert_eq!(
        snippet
            .iter()
            .map(|piece| (piece.text.as_str(), piece.matched))
            .collect::<Vec<_>>(),
        [
            ("Fixed the crash in parse", false),
            ("SessionMeta", true),
            ("Record when the cwd is missing.", false)
        ]
    );
}

#[test]
fn pieces_are_searched_from_three_characters_while_the_last_word_is_typed() {
    assert_eq!(trigrams("SessionMeta").as_deref(), Some("\"SessionMeta\""));
    assert_eq!(
        trigrams("sorts newest").as_deref(),
        Some("\"sorts\" \"newest\"")
    );
    assert_eq!(trigrams("並び順").as_deref(), Some("\"並び順\""));
    // Fewer than three characters, in any term: words and prefixes only.
    assert_eq!(trigrams("ra"), None);
    assert_eq!(trigrams("修正"), None);
    assert_eq!(trigrams("go version"), None);
    // A finished query matches whole words.
    assert_eq!(trigrams("SessionMeta "), None);
    assert_eq!(trigrams("\"cobalt heron\""), None);
    // A last letter still being typed waits, as it does for words.
    assert_eq!(trigrams("cobalt h"), None);

    // Cut inside the matched word itself, the start of it is kept.
    assert_eq!(
        whole_words("…se\u{2}SessionMeta\u{3}Record when the cw…"),
        "…se\u{2}SessionMeta\u{3}Record when the…"
    );
    assert_eq!(
        whole_words("…w the \u{2}sorts\u{3} \u{2}newest\u{3} fi…"),
        "…the \u{2}sorts\u{3} \u{2}newest\u{3}…"
    );
    assert_eq!(
        whole_words("…の\u{2}並び順\u{3}を修…"),
        "…の\u{2}並び順\u{3}を修…"
    );
}

#[test]
fn tool_output_and_thinking_keep_word_matching() {
    let (_corpus, _data, index) = indexed_corpus();
    let with_tools = |text: &str| {
        index
            .search_kinds(
                &query(text, SessionFilter::Everything),
                &SearchKind::WITH_TOOLS,
            )
            .unwrap()
    };
    // A command's output says `cat: missing-file.txt: No such file or
    // directory`: its words are found, not a piece inside one.
    assert!(!with_tools("missing").groups.is_empty());
    assert!(with_tools("issing").groups.is_empty());
}

#[test]
fn the_trigram_index_stays_in_step_with_reads_rebuilds_and_deletions() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    let count = |index: &Index, sql: &str| -> i64 {
        index.conn.query_row(sql, [], |row| row.get(0)).unwrap()
    };
    let pieces = |index: &Index| {
        count(
            index,
            "SELECT count(*) FROM message_trigram WHERE message_trigram MATCH '\"the\"'",
        )
    };
    // The index is whole, and finds just the parts whose text holds the
    // piece: none of a part gone, none twice.
    let in_step = |index: &Index| {
        index
            .conn
            .execute(
                "INSERT INTO message_trigram (message_trigram) VALUES ('integrity-check')",
                [],
            )
            .unwrap();
        let holding = count(
            index,
            "SELECT count(*) FROM message_text WHERE text LIKE '%the%'",
        );
        assert_eq!(pieces(index), holding);
    };
    in_step(&index);
    let before = pieces(&index);
    assert!(before > 0);

    index.reread_all().unwrap();
    crate::test_support::run(&mut index, &corpus.stores());
    in_step(&index);
    assert_eq!(pieces(&index), before, "read again, not twice");

    let row = index.session_row(&claude::SOURCE, MAIN).unwrap().unwrap();
    index.delete_session(row).unwrap();
    in_step(&index);
    assert!(
        pieces(&index) < before,
        "a deleted session's text goes with it"
    );

    index.clear_derived().unwrap();
    in_step(&index);
    assert_eq!(pieces(&index), 0);

    // A rebuild reads the library again, and fills it.
    crate::test_support::run(&mut index, &corpus.stores());
    in_step(&index);
    assert_eq!(pieces(&index), before, "filled again by a rebuild");
}

#[test]
fn a_sessions_pieces_go_before_the_text_they_are_read_from() {
    let (_data, index) = crate::test_support::temp_index();
    let said = Message {
        order: 3,
        ..crate::test_support::text(Author::Person, "Fixed the crash in parseSessionMetaRecord.")
    };
    index_texts(&index.conn, 7, &[said]).unwrap();
    let pieces = || -> i64 {
        index
            .conn
            .query_row(
                "SELECT count(*) FROM message_trigram WHERE message_trigram MATCH '\"SessionMeta\"'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(pieces(), 1);
    delete_text(&index.conn, 7).unwrap();
    assert_eq!(pieces(), 0);
}
