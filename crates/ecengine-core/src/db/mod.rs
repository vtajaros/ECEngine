pub mod attempt_log;
pub mod helpers;
pub mod migrations;
pub mod schedule;
pub mod worker;

pub use attempt_log::{local_day, log_attempt, now_millis, today_local_day, AttemptInput};
pub use helpers::{
    code_to_full_subject, delete_cards_with_progress, get_cards_with_progress,
    list_distinct_deck_tags, normalize_subject, rename_folder, resolve_or_create_folder_id,
    subject_aliases, upsert_imported_topic, CardWithProgress, ImportedTopicRow,
};
pub use migrations::{
    ensure_bootstrap_tables, ensure_gauntlet_tables, open_database, open_in_memory, run_migrations,
    ATTEMPT_LOG_DDL, GAUNTLET_DDL, LATEST_SCHEMA_VERSION,
};
pub use schedule::{
    due_or_new_sql, due_sql, get_flashcard_schedule, FlashcardSchedule, ScheduleDay, NEW_SQL,
    SM2_CARD_TYPES, TODAY_SQL,
};
pub use worker::DbWorker;

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn fresh_db_reaches_v18_and_is_idempotent() {
        let conn = open_in_memory().expect("open_in_memory failed");
        let version: i32 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, LATEST_SCHEMA_VERSION);

        // Running migrations again is a no-op
        run_migrations(&conn).expect("idempotent migrations failed");
        let version2: i32 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version2, LATEST_SCHEMA_VERSION);

        // Formula Uncategorized folder created by v5
        let formula_uncat: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM folders WHERE name = 'Uncategorized' AND scope = 'formula'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(formula_uncat, 1);
    }

    #[test]
    fn schedule_and_attempt_log_work() {
        let conn = open_in_memory().unwrap();
        conn.execute(
            "INSERT INTO topics (id, name, subject) VALUES ('t1', 'Circuits', 'ELECS')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cards (id, topic_id, type, data) VALUES ('c1', 't1', 'flashcard', '{\"front\":\"V\",\"back\":\"IR\"}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cards (id, topic_id, type, data) VALUES ('c2', 't1', 'flashcard', '{\"front\":\"P\",\"back\":\"VI\"}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO progress (card_id, next_review) VALUES ('c2', '2026-12-25')",
            [],
        )
        .unwrap();

        let sched = get_flashcard_schedule(&conn, Some("2026-12-25")).unwrap();
        assert_eq!(sched.total, 2);
        assert_eq!(sched.new, 1);
        assert_eq!(sched.due, 1);
        assert_eq!(sched.future, 0);
        assert_eq!(sched.days.len(), 7);
        assert_eq!(sched.days[0].count, 1);

        let inserted = log_attempt(
            &conn,
            &AttemptInput {
                card_id: "c1",
                mode: "flashcard",
                correct: true,
                quality: Some(4),
                response_ms: Some(1500.0),
                answered_at: Some(1_700_000_000_000.0),
            },
        )
        .unwrap();
        assert!(inserted);

        let missing = log_attempt(
            &conn,
            &AttemptInput {
                card_id: "nonexistent",
                mode: "learn",
                correct: false,
                quality: None,
                response_ms: Some(-5.0),
                answered_at: None,
            },
        )
        .unwrap();
        assert!(!missing);
    }

    #[test]
    fn folder_helpers_and_delete_cards_work() {
        let mut conn = open_in_memory().unwrap();
        let fid = resolve_or_create_folder_id(&conn, "Electronics", None, "study")
            .unwrap()
            .unwrap();
        let fid2 = resolve_or_create_folder_id(&conn, "electronics", None, "study")
            .unwrap()
            .unwrap();
        assert_eq!(fid, fid2);

        conn.execute(
            "INSERT INTO topics (id, name, subject, folder_name, folder_id) VALUES ('t1', 'Deck 1', 'ELECS', 'Electronics', ?)",
            params![fid],
        )
        .unwrap();
        rename_folder(&mut conn, &fid, "ECE Core").unwrap();
        let synced_name: String = conn
            .query_row("SELECT folder_name FROM topics WHERE id = 't1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(synced_name, "ECE Core");

        conn.execute(
            "INSERT INTO cards (id, topic_id, type, data) VALUES ('c1', 't1', 'mcq', '{}')",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO progress (card_id) VALUES ('c1')", [])
            .unwrap();
        delete_cards_with_progress(&conn, &["c1".to_string()]).unwrap();
        let rem: i64 = conn
            .query_row("SELECT COUNT(*) FROM cards WHERE id = 'c1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(rem, 0);
    }

    #[tokio::test]
    async fn db_worker_executes_off_thread() {
        let worker = DbWorker::open_in_memory().unwrap();
        let ver = worker
            .call(|conn| {
                let v: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
                Ok(v)
            })
            .await
            .unwrap();
        assert_eq!(ver, LATEST_SCHEMA_VERSION);
    }
}
