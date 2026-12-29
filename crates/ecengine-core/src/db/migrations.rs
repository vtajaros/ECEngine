use crate::error::{CoreError, Result};
use rusqlite::Connection;
use std::path::Path;

pub const BASELINE_SCHEMA: &str = include_str!("schema.sql");

pub const ATTEMPT_LOG_DDL: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS attempt_log (
     id INTEGER PRIMARY KEY AUTOINCREMENT,
     ts INTEGER NOT NULL,
     day TEXT NOT NULL,
     card_id TEXT NOT NULL,
     topic_id TEXT,
     subject TEXT,
     card_type TEXT,
     mode TEXT NOT NULL,
     correct INTEGER NOT NULL,
     quality INTEGER,
     response_ms INTEGER
   )",
    "CREATE INDEX IF NOT EXISTS idx_attempt_ts ON attempt_log(ts)",
    "CREATE INDEX IF NOT EXISTS idx_attempt_day ON attempt_log(day)",
    "CREATE INDEX IF NOT EXISTS idx_attempt_subject_ts ON attempt_log(subject, ts)",
    "CREATE INDEX IF NOT EXISTS idx_attempt_card ON attempt_log(card_id)",
];

pub const GAUNTLET_DDL: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS gauntlet_runs (
     id TEXT PRIMARY KEY,
     started_at INTEGER NOT NULL,
     ended_at INTEGER NOT NULL,
     mode TEXT NOT NULL,
     config TEXT NOT NULL,
     rated INTEGER NOT NULL DEFAULT 0,
     score INTEGER NOT NULL,
     answered INTEGER NOT NULL,
     correct INTEGER NOT NULL,
     wrong INTEGER NOT NULL,
     skipped INTEGER NOT NULL,
     best_streak INTEGER NOT NULL,
     duration_ms INTEGER NOT NULL,
     end_reason TEXT NOT NULL,
     ratings_before TEXT,
     ratings_after TEXT,
     subject_breakdown TEXT
   )",
    "CREATE TABLE IF NOT EXISTS gauntlet_answers (
     id INTEGER PRIMARY KEY AUTOINCREMENT,
     run_id TEXT NOT NULL,
     seq INTEGER NOT NULL,
     card_id TEXT NOT NULL,
     subject TEXT NOT NULL,
     chosen INTEGER,
     answer_index INTEGER NOT NULL,
     outcome TEXT NOT NULL,
     time_ms INTEGER NOT NULL,
     par_ms INTEGER NOT NULL,
     points INTEGER NOT NULL,
     streak_after INTEGER NOT NULL,
     choices TEXT,
     answered_at INTEGER NOT NULL
   )",
    "CREATE TABLE IF NOT EXISTS gauntlet_ratings (
     subject TEXT PRIMARY KEY,
     rating REAL NOT NULL,
     answers INTEGER NOT NULL DEFAULT 0,
     peak REAL,
     updated_at INTEGER NOT NULL
   )",
    "CREATE TABLE IF NOT EXISTS gauntlet_flagged_cards (
     card_id TEXT PRIMARY KEY,
     reason TEXT,
     flagged_at INTEGER NOT NULL
   )",
    "CREATE TABLE IF NOT EXISTS gauntlet_allowed_cards (
     card_id TEXT PRIMARY KEY,
     allowed_at INTEGER NOT NULL
   )",
    "CREATE TABLE IF NOT EXISTS gauntlet_daily_review_elo (
     subject TEXT NOT NULL,
     date TEXT NOT NULL,
     gained REAL NOT NULL DEFAULT 0,
     PRIMARY KEY (subject, date)
   )",
    "CREATE INDEX IF NOT EXISTS idx_gauntlet_runs_started ON gauntlet_runs(started_at)",
    "CREATE INDEX IF NOT EXISTS idx_gauntlet_answers_run ON gauntlet_answers(run_id, seq)",
    "CREATE INDEX IF NOT EXISTS idx_gauntlet_answers_card ON gauntlet_answers(card_id)",
    "CREATE INDEX IF NOT EXISTS idx_gauntlet_flagged_card ON gauntlet_flagged_cards(card_id)",
    "CREATE INDEX IF NOT EXISTS idx_gauntlet_allowed_card ON gauntlet_allowed_cards(card_id)",
];

struct Migration {
    version: i32,
    sqls: &'static [&'static str],
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sqls: &[
            "ALTER TABLE topics ADD COLUMN tags TEXT DEFAULT '[]'",
            "ALTER TABLE cards ADD COLUMN tags TEXT DEFAULT '[]'",
            "ALTER TABLE topics ADD COLUMN created_at INTEGER DEFAULT (strftime('%s', 'now'))",
            "ALTER TABLE cards ADD COLUMN created_at INTEGER DEFAULT (strftime('%s', 'now'))",
            "ALTER TABLE cards ADD COLUMN is_custom BOOLEAN DEFAULT 0",
            "ALTER TABLE topics ADD COLUMN description TEXT DEFAULT ''",
            "ALTER TABLE topics ADD COLUMN parent_id TEXT",
            "ALTER TABLE topics ADD COLUMN order_index INTEGER DEFAULT 0",
            "ALTER TABLE cards ADD COLUMN difficulty TEXT DEFAULT 'medium'",
            "ALTER TABLE topics ADD COLUMN folder_name TEXT DEFAULT 'Uncategorized'",
        ],
    },
    Migration {
        version: 2,
        sqls: &[
            "ALTER TABLE progress ADD COLUMN correct_count INTEGER DEFAULT 0",
            "ALTER TABLE progress ADD COLUMN total_count INTEGER DEFAULT 0",
            "ALTER TABLE progress ADD COLUMN last_result TEXT",
        ],
    },
    Migration {
        version: 3,
        sqls: &[
            "ALTER TABLE study_activity ADD COLUMN correct_count INTEGER DEFAULT 0",
            "ALTER TABLE study_activity ADD COLUMN total_count INTEGER DEFAULT 0",
        ],
    },
    Migration {
        version: 4,
        sqls: &[
            "CREATE TABLE IF NOT EXISTS folders (
        id           TEXT PRIMARY KEY,
        name         TEXT NOT NULL,
        parent_id    TEXT REFERENCES folders(id),
        order_index  INTEGER DEFAULT 0
      )",
            "INSERT OR IGNORE INTO folders (id, name)
       SELECT LOWER(HEX(RANDOMBLOB(8))), folder_name
       FROM topics
       WHERE folder_name IS NOT NULL AND folder_name != ''
       GROUP BY folder_name",
            "ALTER TABLE topics ADD COLUMN folder_id TEXT REFERENCES folders(id)",
            "UPDATE topics
       SET folder_id = (
         SELECT id FROM folders WHERE folders.name = topics.folder_name LIMIT 1
       )
       WHERE folder_name IS NOT NULL",
            "CREATE INDEX IF NOT EXISTS idx_topics_folder_id ON topics(folder_id)",
        ],
    },
    Migration {
        version: 5,
        sqls: &[
            "ALTER TABLE folders ADD COLUMN scope TEXT NOT NULL DEFAULT 'study'",
            "INSERT INTO folders (id, name, parent_id, order_index, scope) VALUES (LOWER(HEX(RANDOMBLOB(8))), 'Uncategorized', NULL, 0, 'formula')",
        ],
    },
    Migration {
        version: 6,
        sqls: &[
            "UPDATE topics
       SET folder_name = (SELECT name FROM folders WHERE folders.id = topics.folder_id)
       WHERE folder_id IS NOT NULL
         AND folder_id IN (SELECT id FROM folders)
         AND folder_name != (SELECT name FROM folders WHERE folders.id = topics.folder_id)",
        ],
    },
    Migration {
        version: 7,
        sqls: &["ALTER TABLE cards ADD COLUMN order_index INTEGER DEFAULT 0"],
    },
    Migration {
        version: 8,
        sqls: &["CREATE INDEX IF NOT EXISTS idx_topics_subject ON topics(subject)"],
    },
    Migration {
        version: 9,
        sqls: &[
            "ALTER TABLE topics ADD COLUMN is_favorite BOOLEAN DEFAULT 0",
            "CREATE INDEX IF NOT EXISTS idx_topics_is_favorite ON topics(is_favorite)",
        ],
    },
    Migration {
        version: 10,
        sqls: &["CREATE INDEX IF NOT EXISTS idx_cards_topic_type ON cards(topic_id, type)"],
    },
    Migration {
        version: 11,
        sqls: ATTEMPT_LOG_DDL,
    },
    Migration {
        version: 12,
        sqls: GAUNTLET_DDL,
    },
    Migration {
        version: 13,
        sqls: &[
            "CREATE TABLE IF NOT EXISTS gauntlet_flagged_cards (
         card_id TEXT PRIMARY KEY,
         reason TEXT,
         flagged_at INTEGER NOT NULL
       )",
            "CREATE INDEX IF NOT EXISTS idx_gauntlet_flagged_card ON gauntlet_flagged_cards(card_id)",
        ],
    },
    Migration {
        version: 14,
        sqls: &[
            "ALTER TABLE cards ADD COLUMN tos_topic_id TEXT",
            "CREATE INDEX IF NOT EXISTS idx_cards_tos_topic ON cards(tos_topic_id)",
        ],
    },
    Migration {
        version: 15,
        sqls: &[
            "ALTER TABLE topics ADD COLUMN default_tos_topic_id TEXT",
            "CREATE INDEX IF NOT EXISTS idx_topics_default_tos ON topics(default_tos_topic_id)",
        ],
    },
    Migration {
        version: 16,
        sqls: &[
            "UPDATE gauntlet_ratings SET rating = MAX(500, rating - 500), peak = CASE WHEN peak IS NOT NULL THEN MAX(500, peak - 500) ELSE NULL END",
            "CREATE TABLE IF NOT EXISTS gauntlet_daily_review_elo (
         subject TEXT NOT NULL,
         date TEXT NOT NULL,
         gained REAL NOT NULL DEFAULT 0,
         PRIMARY KEY (subject, date)
       )",
        ],
    },
    Migration {
        version: 17,
        sqls: &["UPDATE cards SET tos_topic_id = NULL WHERE tos_topic_id LIKE '%.0'"],
    },
    Migration {
        version: 18,
        sqls: &[
            "CREATE TABLE IF NOT EXISTS gauntlet_allowed_cards (
         card_id TEXT PRIMARY KEY,
         allowed_at INTEGER NOT NULL
       )",
            "CREATE INDEX IF NOT EXISTS idx_gauntlet_allowed_card ON gauntlet_allowed_cards(card_id)",
        ],
    },
    Migration {
        version: 19,
        sqls: &[
            "CREATE TABLE IF NOT EXISTS anki_import_map (
         card_id TEXT PRIMARY KEY REFERENCES cards(id) ON DELETE CASCADE,
         anki_note_guid TEXT NOT NULL,
         anki_note_id INTEGER NOT NULL,
         anki_card_ord INTEGER NOT NULL,
         anki_model_name TEXT,
         imported_at INTEGER NOT NULL
       )",
            "CREATE INDEX IF NOT EXISTS idx_anki_import_guid_ord ON anki_import_map(anki_note_guid, anki_card_ord)",
        ],
    },
];

pub const LATEST_SCHEMA_VERSION: i32 = 19;

pub fn ensure_bootstrap_tables(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS progress (
          card_id TEXT PRIMARY KEY,
          ease_factor REAL DEFAULT 2.5,
          interval INTEGER DEFAULT 1,
          repetitions INTEGER DEFAULT 0,
          next_review TEXT,
          last_reviewed TEXT,
          correct_count INTEGER DEFAULT 0,
          total_count INTEGER DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS exam_sessions (
          id TEXT PRIMARY KEY,
          topic_id TEXT,
          mode TEXT,
          started_at TEXT,
          finished_at TEXT,
          score INTEGER DEFAULT 0,
          total INTEGER DEFAULT 0,
          answers TEXT DEFAULT '{}'
        );
        CREATE TABLE IF NOT EXISTS study_activity (
          day TEXT PRIMARY KEY,
          count INTEGER DEFAULT 0,
          time_spent INTEGER DEFAULT 0,
          correct_count INTEGER DEFAULT 0,
          total_count INTEGER DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS idx_next_review ON progress(next_review);
        CREATE INDEX IF NOT EXISTS idx_last_reviewed ON progress(last_reviewed);
        CREATE INDEX IF NOT EXISTS idx_cards_topic_id ON cards(topic_id);
        CREATE INDEX IF NOT EXISTS idx_cards_topic_type ON cards(topic_id, type);
        CREATE INDEX IF NOT EXISTS idx_topics_subject ON topics(subject);",
    )?;
    Ok(())
}

pub fn ensure_gauntlet_tables(conn: &Connection) -> Result<()> {
    for sql in GAUNTLET_DDL {
        conn.execute_batch(sql)?;
    }
    Ok(())
}

pub fn run_migrations(conn: &Connection) -> Result<()> {
    let current_version: i32 =
        conn.pragma_query_value(None, "user_version", |row| row.get(0))?;

    for migration in MIGRATIONS.iter().filter(|m| m.version > current_version) {
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let step_res: Result<()> = (|| {
            for sql in migration.sqls {
                if let Err(err) = conn.execute_batch(sql) {
                    let msg = err.to_string();
                    if msg.contains("duplicate column name") {
                        continue;
                    }
                    return Err(CoreError::Migration {
                        version: migration.version,
                        sql: (*sql).to_string(),
                        message: msg,
                    });
                }
            }
            conn.pragma_update(None, "user_version", migration.version)?;
            Ok(())
        })();

        match step_res {
            Ok(()) => conn.execute_batch("COMMIT")?,
            Err(err) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(err);
            }
        }
    }
    Ok(())
}

fn configure_connection(conn: &Connection, is_fresh: bool) -> Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "busy_timeout", 5000)?;

    if is_fresh {
        conn.execute_batch(BASELINE_SCHEMA)?;
    }
    ensure_bootstrap_tables(conn)?;
    run_migrations(conn)?;
    Ok(())
}

pub fn open_database(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let is_fresh = !path.exists() || std::fs::metadata(path).map(|m| m.len() == 0).unwrap_or(true);
    let conn = Connection::open(path)?;
    configure_connection(&conn, is_fresh)?;
    Ok(conn)
}

pub fn open_in_memory() -> Result<Connection> {
    let conn = Connection::open_in_memory()?;
    configure_connection(&conn, true)?;
    Ok(conn)
}
