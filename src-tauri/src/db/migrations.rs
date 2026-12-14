//! Versioned schema migrations, applied in order and recorded.

use rusqlite::{Connection, Transaction, params};

/// One step of the schema's history.
pub struct Migration {
    /// Its version: the schema's `user_version` once it is applied.
    pub version: u32,
    /// What it does, in a few words.
    pub name: &'static str,
    /// The SQL it runs.
    pub sql: &'static str,
}

/// Every migration, in the order they apply. A new one is only ever added at
/// the end, with the next version.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "base tables",
        sql: include_str!("schema/0001_base.sql"),
    },
    Migration {
        version: 2,
        name: "store session counts",
        sql: include_str!("schema/0002_store_session_count.sql"),
    },
    Migration {
        version: 3,
        name: "subagents by parent",
        sql: include_str!("schema/0003_library_list.sql"),
    },
    Migration {
        version: 4,
        name: "projects",
        sql: include_str!("schema/0004_projects.sql"),
    },
    Migration {
        version: 5,
        name: "subagent task",
        sql: include_str!("schema/0005_subagent_task.sql"),
    },
    Migration {
        version: 6,
        name: "shown messages",
        sql: include_str!("schema/0006_shown_messages.sql"),
    },
    Migration {
        version: 7,
        name: "settings",
        sql: include_str!("schema/0007_settings.sql"),
    },
    Migration {
        version: 8,
        name: "archive copies",
        sql: include_str!("schema/0008_archive.sql"),
    },
    Migration {
        version: 9,
        name: "reader versions",
        sql: include_str!("schema/0009_rebuild.sql"),
    },
    Migration {
        version: 10,
        name: "removed sessions",
        sql: include_str!("schema/0010_removed_sessions.sql"),
    },
    Migration {
        version: 11,
        name: "excluded projects",
        sql: include_str!("schema/0011_excluded_projects.sql"),
    },
    Migration {
        version: 12,
        name: "search",
        sql: include_str!("schema/0012_search.sql"),
    },
    Migration {
        version: 13,
        name: "usage",
        sql: include_str!("schema/0013_usage.sql"),
    },
    Migration {
        version: 14,
        name: "stars and tags",
        sql: include_str!("schema/0014_stars_tags.sql"),
    },
    Migration {
        version: 15,
        name: "prompts",
        sql: include_str!("schema/0015_prompts.sql"),
    },
    Migration {
        version: 16,
        name: "CLI versions",
        sql: include_str!("schema/0016_cli_versions.sql"),
    },
    Migration {
        version: 17,
        name: "search places",
        sql: include_str!("schema/0017_search_places.sql"),
    },
    Migration {
        version: 18,
        name: "search trigrams",
        sql: include_str!("schema/0018_search_trigrams.sql"),
    },
    Migration {
        version: 19,
        name: "search text places",
        sql: include_str!("schema/0019_search_text_places.sql"),
    },
    Migration {
        version: 20,
        name: "typed messages",
        sql: include_str!("schema/0020_typed_messages.sql"),
    },
];

/// The newest schema this build understands.
pub fn latest_version() -> u32 {
    MIGRATIONS.last().map_or(0, |migration| migration.version)
}

/// The schema version recorded in the database; 0 for a new one.
pub fn current_version(conn: &Connection) -> rusqlite::Result<u32> {
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
}

/// Applies every migration newer than the database's version, each in its
/// own transaction, and records it. Returns the versions applied.
pub fn migrate(conn: &mut Connection, now_ms: i64) -> rusqlite::Result<Vec<u32>> {
    let mut applied = Vec::new();
    for migration in MIGRATIONS {
        if migration.version <= current_version(conn)? {
            continue;
        }
        let tx = conn.transaction()?;
        record_table(&tx)?;
        tx.execute_batch(migration.sql)?;
        tx.execute(
            "INSERT INTO migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            params![migration.version, migration.name, now_ms],
        )?;
        tx.pragma_update(None, "user_version", migration.version)?;
        tx.commit()?;
        applied.push(migration.version);
    }
    Ok(applied)
}

/// The migrations recorded as applied: version, name and when.
#[cfg(test)]
pub fn recorded(conn: &Connection) -> rusqlite::Result<Vec<(u32, String, i64)>> {
    if !conn.table_exists(Some("main"), "migrations")? {
        return Ok(Vec::new());
    }
    let mut statement =
        conn.prepare("SELECT version, name, applied_at FROM migrations ORDER BY version")?;
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect()
}

fn record_table(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at INTEGER NOT NULL
        )",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_rise_by_one_from_one() {
        for (index, migration) in MIGRATIONS.iter().enumerate() {
            assert_eq!(migration.version as usize, index + 1);
        }
        assert_eq!(latest_version(), MIGRATIONS.len() as u32);
    }

    #[test]
    fn migrations_apply_in_order_once_and_are_recorded() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(current_version(&conn).unwrap(), 0);
        assert!(recorded(&conn).unwrap().is_empty());

        let all: Vec<u32> = MIGRATIONS.iter().map(|m| m.version).collect();
        assert_eq!(migrate(&mut conn, 1_000).unwrap(), all);
        assert_eq!(current_version(&conn).unwrap(), latest_version());
        let first = recorded(&conn).unwrap();
        assert_eq!(first.len(), MIGRATIONS.len());
        assert_eq!(first[0], (1, "base tables".to_owned(), 1_000));

        assert!(migrate(&mut conn, 2_000).unwrap().is_empty());
        assert_eq!(recorded(&conn).unwrap(), first);
    }

    #[test]
    fn the_trigram_index_is_filled_from_what_the_word_index_holds() {
        let mut conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..17] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 17).unwrap();
        conn.execute(
            "INSERT INTO message_text (rowid, text, part)
            VALUES (16, 'Fixed the crash in parseSessionMetaRecord.', 'text')",
            [],
        )
        .unwrap();

        let later: Vec<u32> = (18..=latest_version()).collect();
        assert_eq!(migrate(&mut conn, 1_000).unwrap(), later);
        let found: Vec<i64> = conn
            .prepare(
                "SELECT rowid FROM message_trigram WHERE message_trigram MATCH '\"SessionMeta\"'",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(found, [16]);
    }
}
