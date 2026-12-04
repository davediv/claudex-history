//! What word-and-prefix matching finds against a trigram index (D-100): a
//! piece inside an identifier, and a phrase in a language written without
//! spaces.

use rusqlite::Connection;

use crate::db::{quoted, searched};

/// The word index's settings, as `schema/0017_search_places.sql` has them.
pub const WORDS_TOKENIZER: &str = "tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3'";
/// The trigram index's, as `schema/0019_search_text_places.sql` has them.
pub const TRIGRAM_TOKENIZER: &str = "tokenize = 'trigram remove_diacritics 1'";

/// Messages with identifiers and text written without spaces.
pub const DOCUMENTS: &[&str] = &[
    "Fixed the crash in parseSessionMetaRecord when the cwd is missing.",
    "Renamed reader_version to readerVersion across the indexer.",
    "TranscriptPager.loadMore() returns early on the last page.",
    "検索結果の並び順を修正しました。",
    "修复了搜索排序的问题",
    "The ranking module now sorts newest first.",
];

/// A query, what it looks for, and the message it should find.
pub struct Probe {
    /// What is typed.
    pub query: &'static str,
    /// What kind of text it is in that message.
    pub looks_for: &'static str,
    /// The message, by its place in [`DOCUMENTS`].
    pub document: usize,
}

pub const PROBES: &[Probe] = &[
    Probe {
        query: "rank",
        looks_for: "the start of a word",
        document: 5,
    },
    Probe {
        query: "sorts newest",
        looks_for: "two words",
        document: 5,
    },
    Probe {
        query: "parseSession",
        looks_for: "the start of a camelCase identifier",
        document: 0,
    },
    Probe {
        query: "SessionMeta",
        looks_for: "a piece inside a camelCase identifier",
        document: 0,
    },
    Probe {
        query: "MetaRecord",
        looks_for: "the end of a camelCase identifier",
        document: 0,
    },
    Probe {
        query: "version",
        looks_for: "a piece of a snake_case identifier",
        document: 1,
    },
    Probe {
        query: "loadMore",
        looks_for: "a method after a dot",
        document: 2,
    },
    Probe {
        query: "Pager",
        looks_for: "the end of a PascalCase identifier",
        document: 2,
    },
    Probe {
        query: "検索結果",
        looks_for: "the start of a Japanese sentence",
        document: 3,
    },
    Probe {
        query: "並び順",
        looks_for: "a word inside a Japanese sentence",
        document: 3,
    },
    Probe {
        query: "搜索排序",
        looks_for: "a phrase inside a Chinese sentence",
        document: 4,
    },
    Probe {
        query: "修正",
        looks_for: "a two-character word inside a sentence",
        document: 3,
    },
];

/// Whether a probe found its message.
pub struct Found {
    /// By the word index, as typed: its words, the last as a prefix.
    pub words: bool,
    /// By the trigram index, as a piece anywhere in a word.
    pub trigram: bool,
}

/// Runs every probe against both indexes of [`DOCUMENTS`].
pub fn compare() -> Vec<Found> {
    let conn = Connection::open_in_memory().expect("an in-memory database");
    conn.execute_batch(&format!(
        "CREATE VIRTUAL TABLE words USING fts5(text, {WORDS_TOKENIZER});
         CREATE VIRTUAL TABLE trigram USING fts5(text, {TRIGRAM_TOKENIZER});"
    ))
    .expect("both indexes");
    for (at, text) in DOCUMENTS.iter().enumerate() {
        for table in ["words", "trigram"] {
            conn.execute(
                &format!("INSERT INTO {table} (rowid, text) VALUES (?1, ?2)"),
                rusqlite::params![at as i64, text],
            )
            .expect("index a document");
        }
    }
    let finds = |table: &str, query: &str, document: usize| -> bool {
        let mut statement = conn
            .prepare(&format!("SELECT rowid FROM {table} WHERE {table} MATCH ?1"))
            .expect("a match query");
        statement
            .query_map([query], |row| row.get::<_, i64>(0))
            .expect("run the query")
            .filter_map(Result::ok)
            .any(|row| row == document as i64)
    };
    PROBES
        .iter()
        .map(|probe| Found {
            words: searched(probe.query)
                .words
                .is_some_and(|query| finds("words", &query, probe.document)),
            trigram: finds("trigram", &quoted(probe.query), probe.document),
        })
        .collect()
}

#[test]
fn word_and_prefix_matching_misses_pieces_inside_words_that_a_trigram_index_finds() {
    let found = compare();
    let finding = |by: fn(&Found) -> bool| -> Vec<&str> {
        PROBES
            .iter()
            .zip(&found)
            .filter(|(_, found)| by(found))
            .map(|(probe, _)| probe.query)
            .collect()
    };
    let (words, trigram) = (finding(|found| found.words), finding(|found| found.trigram));
    assert_eq!(
        words,
        [
            "rank",
            "sorts newest",
            "parseSession",
            "version",
            "loadMore",
            "検索結果"
        ]
    );
    // A trigram needs three characters: a two-character word is found by
    // neither.
    assert_eq!(
        trigram,
        [
            "rank",
            "sorts newest",
            "parseSession",
            "SessionMeta",
            "MetaRecord",
            "version",
            "loadMore",
            "Pager",
            "検索結果",
            "並び順",
            "搜索排序",
        ]
    );
}
