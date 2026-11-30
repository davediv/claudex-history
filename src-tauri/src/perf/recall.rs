//! What word-and-prefix matching finds against a trigram index (D-100): a
//! piece inside an identifier, and a phrase in a language written without
//! spaces.

use rusqlite::Connection;

use crate::db::fts_query;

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
    pub query: &'static str,
    pub looks_for: &'static str,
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

/// Whether each probe found its message: by word-and-prefix matching as the
/// app searches, and by a trigram index.
pub struct Found {
    pub words: bool,
    pub trigram: bool,
}

/// Runs every probe against both indexes of [`DOCUMENTS`].
pub fn compare() -> Vec<Found> {
    let conn = Connection::open_in_memory().expect("an in-memory database");
    conn.execute_batch(
        "CREATE VIRTUAL TABLE words USING fts5(text, tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3');
         CREATE VIRTUAL TABLE trigram USING fts5(text, tokenize = 'trigram');",
    )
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
            words: fts_query(probe.query)
                .is_some_and(|query| finds("words", &query, probe.document)),
            trigram: finds(
                "trigram",
                &format!("\"{}\"", probe.query.replace('"', "\"\"")),
                probe.document,
            ),
        })
        .collect()
}

#[test]
fn word_and_prefix_matching_misses_pieces_inside_words_that_a_trigram_index_finds() {
    let found = compare();
    let words: Vec<&str> = PROBES
        .iter()
        .zip(&found)
        .filter(|(_, found)| found.words)
        .map(|(probe, _)| probe.query)
        .collect();
    let trigram: Vec<&str> = PROBES
        .iter()
        .zip(&found)
        .filter(|(_, found)| found.trigram)
        .map(|(probe, _)| probe.query)
        .collect();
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
