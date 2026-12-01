use std::fs;

use tauri::Manager;

use super::*;
use crate::db::{ChipFilters, SearchOrder, SearchQuery, SessionState};
use crate::test_support::{Corpus, app_with, indexed_corpus, run, snapshot};

const CLAUDE: Source = Source::new("claudeCode");
const CODEX: Source = Source::new("codex");
/// `cc-main`, in quartz-app, with two subagents.
const MAIN: &str = "c1a0de00-0000-4000-8000-000000000001";
/// `cx-cli-main`, in quartz-app.
const CODEX_MAIN: &str = "c0de0000-0000-7000-8000-000000000001";
/// `cc-print`, a Headless run.
const PRINT: &str = "c1a0de00-0000-4000-8000-000000000006";

fn tag(raw: &str) -> TagName {
    TagName::parse(raw).unwrap()
}

fn chips(starred: bool, tags: &[&str]) -> ChipFilters {
    ChipFilters {
        starred,
        tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        ..ChipFilters::default()
    }
}

/// The ids the library lists under `filter` and `chips`.
fn listed(index: &Index, filter: SessionFilter, chips: &ChipFilters) -> Vec<String> {
    index
        .session_page(filter, None, 0, 100, chips)
        .unwrap()
        .rows
        .into_iter()
        .map(|row| row.id)
        .collect()
}

#[test]
fn a_session_is_starred_and_unstarred() {
    let (_corpus, _data, mut index) = indexed_corpus();
    index.set_starred(&CLAUDE, MAIN, true).unwrap();
    index.set_starred(&CLAUDE, MAIN, true).unwrap();
    assert!(index.marks(&CLAUDE, MAIN).unwrap().starred);
    let row = index.listed_row(&CLAUDE, MAIN).unwrap().unwrap();
    assert!(row.marks.starred);
    assert!(
        index
            .session_detail(&CLAUDE, MAIN)
            .unwrap()
            .unwrap()
            .marks
            .starred
    );
    assert_eq!(
        listed(&index, SessionFilter::Mine, &chips(true, &[])),
        [MAIN]
    );
    assert_eq!(index.mark_counts(SessionFilter::Mine).unwrap().starred, 1);

    index.set_starred(&CLAUDE, MAIN, false).unwrap();
    assert!(!index.marks(&CLAUDE, MAIN).unwrap().starred);
    assert!(listed(&index, SessionFilter::Mine, &chips(true, &[])).is_empty());
}

#[test]
fn a_session_holds_several_tags_each_once_whatever_its_case() {
    let (_corpus, _data, mut index) = indexed_corpus();
    index.add_tag(&CLAUDE, MAIN, &tag("keep")).unwrap();
    index.add_tag(&CLAUDE, MAIN, &tag("Ranking")).unwrap();
    let marks = index.add_tag(&CLAUDE, MAIN, &tag("KEEP")).unwrap().unwrap();
    assert_eq!(marks.tags, ["keep", "Ranking"]);
    let row = index.listed_row(&CLAUDE, MAIN).unwrap().unwrap();
    assert_eq!(row.marks.tags, ["keep", "Ranking"]);
    let detail = index.session_detail(&CLAUDE, MAIN).unwrap().unwrap();
    assert_eq!(detail.marks.tags, ["keep", "Ranking"]);

    let marks = index.remove_tag(&CLAUDE, MAIN, &tag("ranking")).unwrap();
    assert_eq!(marks.unwrap().tags, ["keep"]);
}

#[test]
fn a_session_that_is_not_indexed_is_not_marked() {
    let (_corpus, _data, mut index) = indexed_corpus();
    assert_eq!(index.set_starred(&CLAUDE, "nope", true).unwrap(), None);
    assert_eq!(index.add_tag(&CLAUDE, "nope", &tag("keep")).unwrap(), None);
    assert_eq!(
        index.remove_tag(&CLAUDE, "nope", &tag("keep")).unwrap(),
        None
    );
    assert_eq!(
        index.marks(&CLAUDE, "nope").unwrap(),
        SessionMarks::default()
    );
    assert!(
        index
            .mark_counts(SessionFilter::Everything)
            .unwrap()
            .tags
            .is_empty()
    );
}

#[test]
fn the_sidebar_counts_each_tag_in_use_and_one_no_longer_in_use_disappears() {
    let (_corpus, _data, mut index) = indexed_corpus();
    index.add_tag(&CLAUDE, MAIN, &tag("keep")).unwrap();
    index.add_tag(&CODEX, CODEX_MAIN, &tag("Keep")).unwrap();
    index.add_tag(&CODEX, CODEX_MAIN, &tag("ranking")).unwrap();
    index.add_tag(&CLAUDE, PRINT, &tag("scripts")).unwrap();
    index.set_starred(&CLAUDE, PRINT, true).unwrap();
    let mine = index.mark_counts(SessionFilter::Mine).unwrap();
    assert_eq!(
        mine,
        MarkCounts {
            starred: 0,
            // A tag is shown as it was first written.
            tags: vec![
                TagCount {
                    name: "keep".into(),
                    sessions: 2
                },
                TagCount {
                    name: "ranking".into(),
                    sessions: 1
                },
            ],
        }
    );
    // The counts follow the filter, as the projects' do (D-57).
    let everything = index.mark_counts(SessionFilter::Everything).unwrap();
    assert_eq!(everything.starred, 1);
    assert_eq!(everything.tags.len(), 3);

    index
        .remove_tag(&CODEX, CODEX_MAIN, &tag("ranking"))
        .unwrap();
    let names: Vec<_> = index
        .mark_counts(SessionFilter::Mine)
        .unwrap()
        .tags
        .into_iter()
        .map(|tag| tag.name)
        .collect();
    assert_eq!(names.len(), 1);
    assert!(names[0].eq_ignore_ascii_case("keep"));
}

#[test]
fn starred_and_tag_chips_narrow_the_list_and_the_search() {
    let (_corpus, _data, mut index) = indexed_corpus();
    index.add_tag(&CLAUDE, MAIN, &tag("keep")).unwrap();
    index.add_tag(&CODEX, CODEX_MAIN, &tag("keep")).unwrap();
    index.add_tag(&CODEX, CODEX_MAIN, &tag("ranking")).unwrap();
    index.set_starred(&CODEX, CODEX_MAIN, true).unwrap();

    let both = listed(&index, SessionFilter::Mine, &chips(false, &["KEEP"]));
    assert_eq!(both.len(), 2);
    assert!(both.contains(&MAIN.to_owned()) && both.contains(&CODEX_MAIN.to_owned()));
    // Every tag chip must hold, and so must the star.
    assert_eq!(
        listed(
            &index,
            SessionFilter::Mine,
            &chips(false, &["keep", "ranking"])
        ),
        [CODEX_MAIN]
    );
    assert_eq!(
        listed(&index, SessionFilter::Mine, &chips(true, &["keep"])),
        [CODEX_MAIN]
    );
    assert_eq!(
        index
            .session_page(SessionFilter::Mine, None, 0, 100, &chips(false, &["keep"]))
            .unwrap()
            .total,
        2
    );
    // A chip is spaced as a tag is named.
    index.add_tag(&CLAUDE, MAIN, &tag("needs review")).unwrap();
    assert_eq!(
        listed(
            &index,
            SessionFilter::Mine,
            &chips(false, &["  needs   REVIEW "])
        ),
        [MAIN]
    );

    let search = |chips: ChipFilters| {
        index
            .search(&SearchQuery {
                text: "ranking".into(),
                filter: SessionFilter::Mine,
                order: SearchOrder::Relevance,
                chips,
                include_tools: false,
            })
            .unwrap()
            .groups
            .into_iter()
            .map(|group| group.session.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(search(chips(true, &[])), [CODEX_MAIN]);
    let tagged = search(chips(false, &["keep"]));
    assert!(tagged.contains(&MAIN.to_owned()) && tagged.contains(&CODEX_MAIN.to_owned()));
    assert!(search(chips(false, &["nothing"])).is_empty());
}

#[test]
fn stars_and_tags_survive_the_source_file_being_deleted_and_a_rebuild() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    index.set_starred(&CLAUDE, MAIN, true).unwrap();
    index.add_tag(&CLAUDE, MAIN, &tag("keep")).unwrap();

    // The vendor deletes the session; the archive keeps it.
    let project = corpus
        .claude()
        .join("projects/-tmp-claudex-fixtures-quartz-app");
    fs::remove_file(project.join(format!("{MAIN}.jsonl"))).unwrap();
    fs::remove_dir_all(project.join(MAIN)).unwrap();
    run(&mut index, &corpus.stores());
    let row = index.listed_row(&CLAUDE, MAIN).unwrap().unwrap();
    assert_eq!(row.state, SessionState::SourceDeleted);
    assert!(row.marks.starred);
    assert_eq!(row.marks.tags, ["keep"]);

    // Rebuild index reads every session again, the deleted one from its
    // archive copy, as the settings screen's Rebuild does.
    index.reread_all().unwrap();
    run(&mut index, &corpus.stores());
    let row = index.listed_row(&CLAUDE, MAIN).unwrap().unwrap();
    assert!(row.marks.starred, "the star outlives the rebuild");
    assert_eq!(row.marks.tags, ["keep"]);
    assert_eq!(
        listed(&index, SessionFilter::Mine, &chips(true, &["keep"])),
        [MAIN]
    );

    // Emptying every derived table leaves them too: they are own data.
    index.clear_derived().unwrap();
    let marks = index.marks(&CLAUDE, MAIN).unwrap();
    assert!(marks.starred);
    assert_eq!(marks.tags, ["keep"]);
}

#[test]
fn starring_and_tagging_write_nothing_to_a_vendor_store() {
    let corpus = Corpus::new();
    let (_data, mut index) = corpus.indexed();
    let before = (snapshot(&corpus.claude()), snapshot(&corpus.codex()));
    index.set_starred(&CLAUDE, MAIN, true).unwrap();
    index.add_tag(&CLAUDE, MAIN, &tag("keep")).unwrap();
    index.add_tag(&CODEX, CODEX_MAIN, &tag("keep")).unwrap();
    index.remove_tag(&CLAUDE, MAIN, &tag("keep")).unwrap();
    index.set_starred(&CLAUDE, MAIN, false).unwrap();
    assert_eq!(
        (snapshot(&corpus.claude()), snapshot(&corpus.codex())),
        before
    );
}

#[test]
fn a_tag_is_trimmed_and_needs_a_name_of_a_sensible_length() {
    assert_eq!(tag("  needs   review ").as_str(), "needs review");
    assert_eq!(TagName::parse(" \t "), Err("A tag needs a name.".into()));
    assert!(TagName::parse(&"x".repeat(TAG_MAX_CHARS + 1)).is_err());
    assert_eq!(
        tag(&"x".repeat(TAG_MAX_CHARS)).as_str().len(),
        TAG_MAX_CHARS
    );
}

#[test]
fn tags_are_suggested_as_they_are_typed() {
    let (_corpus, _data, mut index) = indexed_corpus();
    index.add_tag(&CLAUDE, MAIN, &tag("keep")).unwrap();
    index.add_tag(&CODEX, CODEX_MAIN, &tag("Keep")).unwrap();
    index
        .add_tag(&CODEX, CODEX_MAIN, &tag("kept_for_later"))
        .unwrap();
    let suggested = index
        .chip_values(crate::db::SuggestKind::Tag, "KE")
        .unwrap();
    // Each once, spelled as the sidebar spells it: as it was first written.
    assert_eq!(suggested, ["keep", "kept_for_later"]);
    let sidebar: Vec<String> = index
        .mark_counts(SessionFilter::Everything)
        .unwrap()
        .tags
        .into_iter()
        .map(|tag| tag.name)
        .collect();
    assert_eq!(suggested, sidebar);
    assert!(
        index
            .chip_values(crate::db::SuggestKind::Tag, "kept_")
            .unwrap()
            == ["kept_for_later"]
    );
    assert!(
        index
            .chip_values(crate::db::SuggestKind::Tag, "z")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_tag_commands_mark_an_indexed_session_and_say_why_otherwise() {
    use std::sync::mpsc;
    use tauri::Listener;

    use crate::indexer::Indexing;

    let (_corpus, _data, index) = indexed_corpus();
    let app = app_with(index);
    app.manage(Indexing::default());
    let (sender, heard) = mpsc::channel();
    app.listen("indexStatus", move |event| {
        let status: serde_json::Value = serde_json::from_str(event.payload()).unwrap();
        sender.send(status["marks"].as_u64().unwrap()).unwrap();
    });
    let handle = || app.handle().clone();
    let starred = crate::bridge::set_starred(
        handle(),
        app.state(),
        app.state(),
        CLAUDE,
        MAIN.into(),
        true,
    )
    .unwrap();
    assert!(starred.starred);
    let tagged = crate::bridge::add_tag(
        handle(),
        app.state(),
        app.state(),
        CLAUDE,
        MAIN.into(),
        " keep  this ".into(),
    )
    .unwrap();
    assert_eq!(tagged.tags, ["keep this"]);
    assert_eq!(
        crate::bridge::add_tag(
            handle(),
            app.state(),
            app.state(),
            CLAUDE,
            MAIN.into(),
            " ".into()
        )
        .unwrap_err()
        .message,
        "A tag needs a name."
    );
    assert_eq!(
        crate::bridge::set_starred(
            handle(),
            app.state(),
            app.state(),
            CLAUDE,
            "nope".into(),
            true
        )
        .unwrap_err()
        .message,
        "This session is not in the library."
    );
    let counts = crate::bridge::mark_counts(app.state(), SessionFilter::Mine).unwrap();
    assert_eq!(counts.starred, 1);
    let untagged = crate::bridge::remove_tag(
        handle(),
        app.state(),
        app.state(),
        CLAUDE,
        MAIN.into(),
        "KEEP THIS".into(),
    )
    .unwrap();
    assert!(untagged.tags.is_empty());
    // Each change, and only a change, has the lists fetch again.
    assert_eq!(heard.try_iter().collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(app.state::<Indexing>().status().marks, 3);
}
