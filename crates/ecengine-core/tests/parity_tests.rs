use ecengine_core::{
    analytics::{
        get_answer_position_by_subject, get_answer_position_counts, get_cards_by_tos_topic,
        get_content_coverage, get_question_length_distribution, get_response_time_distribution,
        get_tos_coverage_matrix, GetCardsByTosTopicInput,
    },
    db::open_in_memory,
    deck_transfer::{analyze_import, build_deck_export, get_deck_catalog, import_decks, ImportStatus, Resolution},
    decks::{
        add_deck_with_cards, create_folder, delete_folder, delete_tag, delete_topic,
        get_bookmark_counts_by_topic, get_folders, get_formula_mastery, get_topics_with_card_counts,
        set_folder_parent, toggle_favorite, update_deck_with_cards, AddDeckPayload, CardInput,
        UpdateDeckPayload,
    },
    gauntlet::{
        flag_question, get_excluded_gauntlet_questions, get_gauntlet_eda_stats, get_pool_sizes,
        get_ratings, get_run_answers, get_runs, get_tos_topic_performance_stats,
        get_weak_tos_topics, reinsert_questions, reward_review_elo, sample_questions, save_run,
        unflag_question, ExcludedQuestionsOptions, GauntletAnswerInput, GauntletRunInput,
        PoolSizesOptions, RatingEntryInput,
    },
    progress::{
        get_exam_sessions, record_card_results_batch, save_exam_session, save_progress,
        RecordCardResultInput, SaveExamSessionInput, SaveProgressInput,
    },
    stats::{
        get_accuracy_trend_all, get_dashboard_stats, get_global_stats, get_subject_breakdown,
        get_subject_progress,
    },
};
use std::collections::HashMap;

fn seed_sample_deck(conn: &mut rusqlite::Connection) {
    add_deck_with_cards(
        conn,
        &AddDeckPayload {
            topic_id: "topic-elecs-1".into(),
            name: "Semiconductors".into(),
            subject: "Electronics Engineering".into(),
            description: "Diodes and BJTs".into(),
            tags: r#"["board","high-yield"]"#.into(),
            folder_name: "Core".into(),
            folder_id: None,
            scope: Some("study".into()),
            default_tos_topic_id: Some("ELECS-1.1".into()),
            cards: vec![
                CardInput {
                    id: "c-mcq-1".into(),
                    card_type: "mcq".into(),
                    data: r#"{"question":"What is a diode?","choices":["Semiconductor","Resistor","Inductor","Capacitor"],"answer":0}"#.into(),
                    is_custom: Some(0),
                    is_new: None,
                    tos_topic_id: Some("ELECS-1.1".into()),
                },
                CardInput {
                    id: "c-mcq-calc".into(),
                    card_type: "mcq".into(),
                    data: r#"{"question":"Calculate the voltage drop","choices":["1.2 V","2.4 V","3.6 V","4.8 V"],"answer":1}"#.into(),
                    is_custom: Some(0),
                    is_new: None,
                    tos_topic_id: Some("ELECS-1.2".into()),
                },
                CardInput {
                    id: "c-fc-1".into(),
                    card_type: "flashcard".into(),
                    data: r#"{"front":"BJT","back":"Bipolar Junction Transistor"}"#.into(),
                    is_custom: Some(1),
                    is_new: None,
                    tos_topic_id: Some("ELECS-1.1".into()),
                },
            ],
        },
    )
    .unwrap();
}

#[test]
fn decks_folders_progress_and_stats_roundtrip() {
    let mut conn = open_in_memory().unwrap();
    seed_sample_deck(&mut conn);

    let topics = get_topics_with_card_counts(&conn).unwrap();
    assert_eq!(topics.len(), 1);
    assert_eq!(topics[0].card_count, 3);

    assert!(toggle_favorite(&conn, "topic-elecs-1").unwrap());
    assert!(!toggle_favorite(&conn, "topic-elecs-1").unwrap());

    let bookmarks = get_bookmark_counts_by_topic(&conn, &["c-mcq-1".into(), "c-fc-1".into()]).unwrap();
    assert_eq!(bookmarks.get("topic-elecs-1"), Some(&2));

    // Multi-level folder nesting + cycle guard
    let f1 = create_folder(&conn, "Parent", None, "study").unwrap();
    let f2 = create_folder(&conn, "Child", None, "study").unwrap();
    set_folder_parent(&conn, &f2.id, Some(&f1.id), "study").unwrap();
    let f3 = create_folder(&conn, "Grandchild", None, "study").unwrap();
    set_folder_parent(&conn, &f3.id, Some(&f2.id), "study").unwrap();
    assert!(set_folder_parent(&conn, &f1.id, Some(&f3.id), "study").is_err());

    let folders = get_folders(&conn, "study").unwrap();
    assert!(folders.iter().any(|f| f.name == "Core"));

    delete_folder(&mut conn, &f2.id, "study").unwrap();

    // Tag deletion
    let affected = delete_tag(&mut conn, "board").unwrap();
    assert_eq!(affected, 1);

    // Batch MCQ progress + SM-2 flashcard progress
    record_card_results_batch(
        &mut conn,
        &[RecordCardResultInput {
            card_id: "c-mcq-1".into(),
            is_correct: true,
            last_reviewed: "2026-12-25".into(),
            mode: "learn".into(),
            response_ms: Some(2500.0),
            answered_at: Some(1_766_620_000_000.0),
        }],
    )
    .unwrap();

    save_progress(
        &mut conn,
        &SaveProgressInput {
            card_id: "c-fc-1".into(),
            ease_factor: 2.6,
            interval: 6,
            repetitions: 2,
            next_review: "2026-12-31".into(),
            last_reviewed: "2026-12-25".into(),
            correct_increment: 1,
            last_result: "good".into(),
            quality: Some(4),
            response_ms: Some(1800.0),
            answered_at: Some(1_766_620_100_000.0),
            mode: "flashcard".into(),
        },
    )
    .unwrap();

    let mastery = get_formula_mastery(&conn).unwrap();
    assert_eq!(mastery.len(), 1);
    assert!((mastery[0].mastery.unwrap() - 0.5).abs() < 1e-6);

    let global = get_global_stats(&conn).unwrap();
    assert_eq!(global.total_decks, 1);
    assert_eq!(global.total_cards, 3);
    assert_eq!(global.mcq_count, 2);
    assert_eq!(global.internalized, 2);

    let breakdown = get_subject_breakdown(&conn).unwrap();
    assert_eq!(breakdown[0].subject, "ELECS");
    let sub_prog = get_subject_progress(&conn).unwrap();
    assert_eq!(sub_prog[0].subject, "ELECS");
    let dash = get_dashboard_stats(&conn).unwrap();
    assert_eq!(dash.total_studied, 1);
    let trend = get_accuracy_trend_all(&conn, None).unwrap();
    assert!(!trend.is_empty());

    // Exam sessions
    let sess_id = save_exam_session(
        &conn,
        &SaveExamSessionInput {
            id: None,
            topic_id: Some("topic-elecs-1".into()),
            mode: "timed".into(),
            started_at: None,
            finished_at: None,
            score: 8,
            total: 10,
            answers: Some("{}".into()),
        },
    )
    .unwrap();
    let sessions = get_exam_sessions(&conn, 10).unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id, sess_id);

    // Update deck + delete one card
    update_deck_with_cards(
        &mut conn,
        &UpdateDeckPayload {
            deck_id: "topic-elecs-1".into(),
            title: "Semiconductors Updated".into(),
            subject: "Electronics Engineering".into(),
            description: "Updated".into(),
            tags: "[]".into(),
            folder_name: "Core".into(),
            folder_id: None,
            scope: Some("study".into()),
            default_tos_topic_id: None,
            cards: vec![CardInput {
                id: "c-mcq-1".into(),
                card_type: "mcq".into(),
                data: r#"{"question":"What is a diode?","choices":["Semiconductor","Resistor","Inductor","Capacitor"],"answer":0}"#.into(),
                is_custom: None,
                is_new: Some(false),
                tos_topic_id: Some("ELECS-1.1".into()),
            }],
            deleted_card_ids: vec!["c-fc-1".into()],
        },
    )
    .unwrap();

    delete_topic(&mut conn, "topic-elecs-1").unwrap();
    assert_eq!(get_topics_with_card_counts(&conn).unwrap().len(), 0);
}

#[test]
fn analytics_and_deck_transfer_parity() {
    let mut conn = open_in_memory().unwrap();
    seed_sample_deck(&mut conn);

    let cov = get_content_coverage(&conn).unwrap();
    assert_eq!(cov["ELECS"].topics, 1);
    assert_eq!(cov["ELECS"].cards, 3);

    let qlen = get_question_length_distribution(&conn).unwrap();
    assert_eq!(qlen.len(), 2);

    let pos = get_answer_position_counts(&conn).unwrap();
    assert_eq!(pos[0].count, 1);
    assert_eq!(pos[1].count, 1);

    let pos_sub = get_answer_position_by_subject(&conn).unwrap();
    assert!(pos_sub.iter().any(|r| r.subject == "ELECS" && r.position == Some(0) && r.count == 1));

    let matrix = get_tos_coverage_matrix(&conn).unwrap();
    assert_eq!(matrix.total_cards, 3);
    assert_eq!(matrix.total_classified, 3);

    let paged = get_cards_by_tos_topic(
        &conn,
        &GetCardsByTosTopicInput {
            tos_topic_id: Some("ELECS-1.1".into()),
            subject: Some("ELECS".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(paged.total, 2);

    let rt = get_response_time_distribution(&conn).unwrap();
    assert!(rt.contains_key("learn"));
    assert!(rt.contains_key("flashcard"));

    // Export -> Analyze (identical) -> Modify -> Import (copy)
    let catalog = get_deck_catalog(&conn).unwrap();
    assert_eq!(catalog[0].mcq, 2);
    let mut exported = build_deck_export(&conn, None, None).unwrap();
    let analysis = analyze_import(&conn, &exported).unwrap();
    assert_eq!(analysis[0].status, ImportStatus::Identical);

    exported.cards.pop();
    let analysis2 = analyze_import(&conn, &exported).unwrap();
    assert_eq!(analysis2[0].status, ImportStatus::Conflict);

    let mut resolutions = HashMap::new();
    resolutions.insert("topic-elecs-1".to_string(), Resolution::Copy);
    let (_msg, summary) = import_decks(&mut conn, &exported, None, Some(&resolutions)).unwrap();
    assert_eq!(summary.copied, 1);
    assert_eq!(get_topics_with_card_counts(&conn).unwrap().len(), 2);
}

#[test]
fn gauntlet_engine_full_lifecycle() {
    let mut conn = open_in_memory().unwrap();
    seed_sample_deck(&mut conn);

    // Calculation MCQ auto-excluded unless allowSolutions=true
    let pool = get_pool_sizes(&conn, &PoolSizesOptions::default()).unwrap();
    assert_eq!(pool["ELECS"], 1);
    let pool_all = get_pool_sizes(
        &conn,
        &PoolSizesOptions {
            allow_solutions: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(pool_all["ELECS"], 2);

    let excluded = get_excluded_gauntlet_questions(&conn, &ExcludedQuestionsOptions::default()).unwrap();
    assert_eq!(excluded.auto_excluded_count, 1);
    assert_eq!(excluded.cards[0].id, "c-mcq-calc");

    // Reinsert whitelists the calculation card
    reinsert_questions(&mut conn, &["c-mcq-calc".into()]).unwrap();
    let pool_after_reinsert = get_pool_sizes(&conn, &PoolSizesOptions::default()).unwrap();
    assert_eq!(pool_after_reinsert["ELECS"], 2);

    // Flagging excludes it again
    flag_question(&conn, "c-mcq-calc", Some("Too long")).unwrap();
    assert_eq!(get_pool_sizes(&conn, &PoolSizesOptions::default()).unwrap()["ELECS"], 1);
    unflag_question(&conn, "c-mcq-calc").unwrap();
    assert_eq!(get_pool_sizes(&conn, &PoolSizesOptions::default()).unwrap()["ELECS"], 2);

    // Sample & Save a rated run
    let sampled = sample_questions(&conn, "ELECS", 2, &[], false, None, None, "all").unwrap();
    assert_eq!(sampled.len(), 2);

    let mut ratings_after = HashMap::new();
    ratings_after.insert(
        "ELECS".to_string(),
        RatingEntryInput {
            rating: 540.0,
            answers: 3,
        },
    );

    save_run(
        &mut conn,
        &GauntletRunInput {
            id: "run-1".into(),
            started_at: 1_766_620_000_000,
            ended_at: 1_766_620_030_000,
            mode: "survival".into(),
            config: None,
            rated: true,
            score: 120,
            answered: 3,
            correct: 1,
            wrong: 2,
            skipped: 0,
            best_streak: 1,
            duration_ms: 30_000,
            end_reason: "lives".into(),
            ratings_before: None,
            ratings_after: Some(ratings_after),
            subject_breakdown: None,
            answers: vec![
                GauntletAnswerInput {
                    seq: 0,
                    card_id: "c-mcq-1".into(),
                    subject: "ELECS".into(),
                    chosen: Some(0),
                    answer_index: 0,
                    outcome: "correct".into(),
                    time_ms: 3000,
                    par_ms: 10000,
                    points: 100,
                    streak_after: 1,
                    choices: vec!["A".into(), "B".into()],
                    answered_at: 1_766_620_005_000,
                },
                GauntletAnswerInput {
                    seq: 1,
                    card_id: "c-mcq-1".into(),
                    subject: "ELECS".into(),
                    chosen: Some(1),
                    answer_index: 0,
                    outcome: "wrong".into(),
                    time_ms: 2000,
                    par_ms: 10000,
                    points: 0,
                    streak_after: 0,
                    choices: vec!["A".into(), "B".into()],
                    answered_at: 1_766_620_010_000,
                },
                GauntletAnswerInput {
                    seq: 2,
                    card_id: "c-mcq-1".into(),
                    subject: "ELECS".into(),
                    chosen: Some(2),
                    answer_index: 0,
                    outcome: "wrong".into(),
                    time_ms: 2000,
                    par_ms: 10000,
                    points: 0,
                    streak_after: 0,
                    choices: vec!["A".into(), "B".into()],
                    answered_at: 1_766_620_015_000,
                },
            ],
        },
    )
    .unwrap();

    assert_eq!(get_runs(&conn, 10, 0).unwrap().len(), 1);
    assert_eq!(get_run_answers(&conn, "run-1").unwrap().len(), 3);
    assert_eq!(get_ratings(&conn).unwrap()[0].rating, 540.0);

    let weak = get_weak_tos_topics(&conn, Some("ELECS"), 5, None, "accuracy", "gauntlet").unwrap();
    assert_eq!(weak.len(), 1);
    assert_eq!(weak[0].tos_topic_id, "ELECS-1.1");

    let perf = get_tos_topic_performance_stats(&conn, Some("ELECS"), "gauntlet", "code").unwrap();
    assert_eq!(perf.len(), 2);

    let bonus = reward_review_elo(&mut conn, "ELECS", 4).unwrap();
    assert_eq!(bonus.gained, 2.0);
    assert_eq!(bonus.new_rating, 542.0);

    let eda = get_gauntlet_eda_stats(&conn).unwrap();
    assert_eq!(eda.endurance.total_runs, 1);
    assert_eq!(eda.endurance.total_answers, 3);
}

#[test]
fn config_images_and_backup_export_work() {
    use ecengine_core::{
        config::{ConfigStore, SettingsPatch},
        export::{export_database_and_images, export_deck_to_text_content, reset_progress},
        images::{save_image, ImageIndex},
    };
    use image::{Rgb, RgbImage};
    use tempfile::TempDir;

    let tmp = TempDir::new().unwrap();
    let cfg = ConfigStore::new(tmp.path().join("userdata"));

    assert!(cfg.resolve_groq_api_key().is_none() || std::env::var("GROQ_API_KEY").is_ok());
    cfg.set_api_key("gsk_test_123").unwrap();
    assert_eq!(cfg.resolve_groq_api_key().as_deref(), Some("gsk_test_123"));

    cfg.update_settings(&SettingsPatch {
        katex_scale: Some(1.15),
        sidebar_collapsed: Some(true),
        ..Default::default()
    })
    .unwrap();
    let pub_settings = cfg.get_public_settings();
    assert_eq!(pub_settings.katex_scale, Some(1.15));
    assert_eq!(pub_settings.sidebar_collapsed, Some(true));

    // Create a 1600x800 PNG and confirm save_image resizes to <= 1280px WebP
    let src_png = tmp.path().join("Sample Diagram.png");
    let img = RgbImage::from_pixel(1600, 800, Rgb([0, 255, 65]));
    img.save(&src_png).unwrap();

    let images_dir = cfg.resolve_images_path();
    let idx = ImageIndex::new();
    let saved_name = save_image(&src_png, &images_dir, Some(&idx)).unwrap();
    assert!(saved_name.ends_with(".webp"));

    // Case-insensitive lookup (simulating lowercased URL host)
    let resolved = idx
        .resolve_safe_path(&images_dir, &saved_name.to_lowercase())
        .unwrap()
        .expect("case-insensitive lookup failed");
    assert!(resolved.exists());

    // Path traversal blocked
    assert!(idx.resolve_safe_path(&images_dir, "../config.json").is_err());

    // Text export + online SQLite backup + store-mode zip
    let mut conn = open_in_memory().unwrap();
    seed_sample_deck(&mut conn);
    let txt = export_deck_to_text_content(&conn, "topic-elecs-1").unwrap();
    assert!(txt.contains("Q: What is a diode?"));
    assert!(txt.contains("ANS: A"));

    let export_dir = tmp.path().join("backup-out");
    export_database_and_images(&conn, &images_dir, &export_dir).unwrap();
    assert!(export_dir.join("ecengine.sqlite").exists());
    assert!(export_dir.join("ece-images.zip").exists());

    // Verify exported zip contains the webp file
    let zf = std::fs::File::open(export_dir.join("ece-images.zip")).unwrap();
    let mut archive = zip::ZipArchive::new(zf).unwrap();
    assert_eq!(archive.len(), 1);
    assert_eq!(archive.by_index(0).unwrap().name(), saved_name);

    reset_progress(&mut conn, None).unwrap();
}

#[test]
fn real_db_compatibility_and_timings() {
    use ecengine_core::db::{get_flashcard_schedule, open_database};
    use std::path::Path;
    use std::time::Instant;
    use tempfile::TempDir;

    let Ok(real_path) = std::env::var("ECENGINE_REAL_DB") else {
        return;
    };
    let src = Path::new(&real_path);
    assert!(src.exists(), "ECENGINE_REAL_DB does not exist: {real_path}");

    let tmp = TempDir::new().unwrap();
    let copy_path = tmp.path().join("ecengine_copy.sqlite");
    std::fs::copy(src, &copy_path).unwrap();

    let t0 = Instant::now();
    let conn = open_database(&copy_path).unwrap();
    let open_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let t1 = Instant::now();
    let global = get_global_stats(&conn).unwrap();
    let global_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    let topics = get_topics_with_card_counts(&conn).unwrap();
    let topics_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let t3 = Instant::now();
    let mastery = get_formula_mastery(&conn).unwrap();
    let mastery_ms = t3.elapsed().as_secs_f64() * 1000.0;

    let t4 = Instant::now();
    let tos = get_tos_coverage_matrix(&conn).unwrap();
    let tos_ms = t4.elapsed().as_secs_f64() * 1000.0;

    let t5 = Instant::now();
    let pool = get_pool_sizes(&conn, &PoolSizesOptions::default()).unwrap();
    let pool_ms = t5.elapsed().as_secs_f64() * 1000.0;

    let t6 = Instant::now();
    let eda = get_gauntlet_eda_stats(&conn).unwrap();
    let eda_ms = t6.elapsed().as_secs_f64() * 1000.0;

    let t7 = Instant::now();
    let sched = get_flashcard_schedule(&conn, None).unwrap();
    let sched_ms = t7.elapsed().as_secs_f64() * 1000.0;

    let t8 = Instant::now();
    let excluded = get_excluded_gauntlet_questions(&conn, &ExcludedQuestionsOptions::default()).unwrap();
    let excluded_ms = t8.elapsed().as_secs_f64() * 1000.0;

    // Verify ALL 5 Dashboard queries (including REAL time_spent in study_activity!)
    let activity = ecengine_core::progress::get_activity_history(&conn).unwrap();
    let dash = get_dashboard_stats(&conn).unwrap();
    let breakdown = get_subject_breakdown(&conn).unwrap();
    let sub_prog = get_subject_progress(&conn).unwrap();
    assert!(!activity.is_empty(), "expected non-empty study_activity on real DB");
    assert!(dash.total_studied > 0 || global.mcq_answered > 0);
    assert!(!breakdown.is_empty());
    assert!(!sub_prog.is_empty());

    // Also verify read-only Electron LevelDB localStorage importer on real userData dir
    if let Some(user_data_dir) = src.parent() {
        let imported = ecengine_core::electron_storage::read_electron_local_storage(user_data_dir).unwrap();
        println!(
            "[Electron LevelDB Import] keys={} has_checklist={} has_bookmarks={}",
            imported.len(),
            imported.keys().any(|k| k.starts_with("tos_checklist_")),
            imported.contains_key("bookmarkedIds"),
        );
        assert!(!imported.is_empty(), "expected Electron localStorage keys to be imported");
    }

    println!(
        "\n[Real DB Verification] decks={} cards={} mcqs={} flashcards={} gauntlet_runs={} excluded={} activity_days={}",
        global.total_decks, global.total_cards, global.mcq_count, global.flashcard_count, eda.endurance.total_runs, excluded.total_excluded_count, activity.len()
    );
    println!(
        "[Timings ms] open={open_ms:.2} global={global_ms:.2} topics={topics_ms:.2} mastery={mastery_ms:.2} tos={tos_ms:.2} pool={pool_ms:.2} eda={eda_ms:.2} sched={sched_ms:.2} excluded={excluded_ms:.2}"
    );
    // Verify ALL real formula cards compile through Typst + MiTeX without falling back
    let mut stmt = conn
        .prepare("SELECT data FROM cards WHERE type = 'formula'")
        .unwrap();
    let formula_rows: Vec<String> = stmt
        .query_map([], |row| row.get(0))
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();
    let mut typst_ok = 0usize;
    let mut typst_failed = Vec::new();
    let t_math = Instant::now();
    for raw in &formula_rows {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) {
            if let Some(latex) = v.get("latex").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty()) {
                if ecengine_core::math::compile_typst_math_svg(latex, 24.0, "#EEF2F5").is_some() {
                    typst_ok += 1;
                } else {
                    typst_failed.push(latex.to_string());
                }
            }
        }
    }
    let math_ms = t_math.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[Typst+MiTeX Real Formulas] ok={typst_ok} failed={} total_ms={math_ms:.1}",
        typst_failed.len()
    );
    if !typst_failed.is_empty() {
        for f in &typst_failed {
            println!("  FAILED LATEX: {f}");
        }
    }
    assert!(
        typst_failed.is_empty(),
        "Some real formulas failed Typst+MiTeX compilation: {typst_failed:?}"
    );

    assert_eq!(topics.len() as i64, global.total_decks);
    assert!(mastery.len() <= topics.len());
    assert_eq!(tos.total_cards, global.total_cards);
    assert_eq!(pool.len(), 4);
    assert_eq!(sched.days.len(), 7);
}

#[test]
fn deck_transfer_preserves_tos_tags_and_detects_tos_conflict() {
    use ecengine_core::deck_transfer::{
        analyze_import, build_deck_export, import_decks, ImportStatus, Resolution,
    };
    use std::collections::HashMap;

    let mut src = open_in_memory().unwrap();
    seed_sample_deck(&mut src);
    src.execute(
        "UPDATE topics SET default_tos_topic_id = 'ELECS-1.1' WHERE id = 'topic-elecs-1'",
        [],
    )
    .unwrap();
    src.execute(
        "UPDATE cards SET tos_topic_id = 'ELECS-1.2' WHERE topic_id = 'topic-elecs-1'",
        [],
    )
    .unwrap();

    let mut payload = build_deck_export(&src, Some(&["topic-elecs-1".to_string()]), None).unwrap();
    assert_eq!(
        payload.topics[0].default_tos_topic_id.as_deref(),
        Some("ELECS-1.1")
    );
    assert_eq!(payload.cards[0].tos_topic_id.as_deref(), Some("ELECS-1.2"));

    let mut dst = open_in_memory().unwrap();
    let (_, summary) = import_decks(&mut dst, &payload, None, None).unwrap();
    assert_eq!(summary.imported, 1);

    let imported_default_tos: Option<String> = dst
        .query_row(
            "SELECT default_tos_topic_id FROM topics WHERE id = 'topic-elecs-1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let imported_card_tos: Option<String> = dst
        .query_row(
            "SELECT tos_topic_id FROM cards WHERE topic_id = 'topic-elecs-1' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(imported_default_tos.as_deref(), Some("ELECS-1.1"));
    assert_eq!(imported_card_tos.as_deref(), Some("ELECS-1.2"));

    // Identical re-import is skipped
    let analysis_same = analyze_import(&dst, &payload).unwrap();
    assert_eq!(analysis_same[0].status, ImportStatus::Identical);

    // Changing tos_topic_id triggers Conflict so Overwrite syncs ToS tags
    payload.cards[0].tos_topic_id = Some("ELECS-2.1".to_string());
    let analysis_changed = analyze_import(&dst, &payload).unwrap();
    assert_eq!(analysis_changed[0].status, ImportStatus::Conflict);

    let mut res = HashMap::new();
    res.insert("topic-elecs-1".to_string(), Resolution::Overwrite);
    let (_, overwrite_summary) = import_decks(&mut dst, &payload, None, Some(&res)).unwrap();
    assert_eq!(overwrite_summary.overwritten, 1);

    let updated_card_tos: Option<String> = dst
        .query_row(
            "SELECT tos_topic_id FROM cards WHERE id = ?1",
            [&payload.cards[0].id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(updated_card_tos.as_deref(), Some("ELECS-2.1"));
}

#[test]
fn clear_all_data_wipes_attempt_log_and_creates_wal_backup() {
    use ecengine_core::db::open_database;
    use ecengine_core::export::clear_all_data;
    use tempfile::TempDir;

    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("ecengine.sqlite");
    let mut conn = open_database(&db_path).unwrap();
    seed_sample_deck(&mut conn);
    conn.execute(
        "INSERT INTO attempt_log (ts, day, card_id, topic_id, subject, card_type, mode, correct)
         VALUES (1700000000, '2026-12-27', 'c1', 'topic-elecs-1', 'ELECS', 'mcq', 'study', 1)",
        [],
    )
    .unwrap();

    clear_all_data(&mut conn, Some(&db_path)).unwrap();

    let attempt_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM attempt_log", [], |r| r.get(0))
        .unwrap();
    assert_eq!(attempt_count, 0, "clear_all_data must wipe attempt_log");

    // Verify WAL-safe timestamped backup exists and contains the pre-wipe data
    let backups: Vec<_> = std::fs::read_dir(tmp.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("ecengine_backup_") && n.ends_with(".sqlite"))
        })
        .collect();
    assert_eq!(backups.len(), 1, "expected 1 timestamped backup");

    let backup_conn = rusqlite::Connection::open(&backups[0]).unwrap();
    let backed_up_attempts: i64 = backup_conn
        .query_row("SELECT COUNT(*) FROM attempt_log", [], |r| r.get(0))
        .unwrap();
    assert_eq!(backed_up_attempts, 1, "backup should contain pre-wipe WAL data");
}

#[test]
fn config_clears_exam_date_validates_dates_backs_up_corrupt_and_sets_0600() {
    use ecengine_core::config::{ConfigStore, SettingsPatch};
    use tempfile::TempDir;

    let tmp = TempDir::new().unwrap();
    let user_dir = tmp.path().join("userdata");
    let cfg = ConfigStore::new(user_dir.clone());

    // Set valid exam date
    cfg.update_settings(&SettingsPatch {
        exam_date: Some(Some("2027-04-20".to_string())),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(cfg.get_config().exam_date.as_deref(), Some("2027-04-20"));

    // Invalid date is rejected without overwriting valid date
    let err = cfg.update_settings(&SettingsPatch {
        exam_date: Some(Some("2027-99-99".to_string())),
        ..Default::default()
    });
    assert!(err.is_err());
    assert_eq!(cfg.get_config().exam_date.as_deref(), Some("2027-04-20"));

    // Clearing exam_date via Some(None) succeeds
    cfg.update_settings(&SettingsPatch {
        exam_date: Some(None),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(cfg.get_config().exam_date, None);

    // Unix permissions are 0o600
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(cfg.config_path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    // Corrupt config.json is preserved to config.json.corrupt.* on load
    std::fs::write(cfg.config_path(), "{ not valid json").unwrap();
    let recovered = ConfigStore::new(user_dir.clone());
    assert_eq!(recovered.get_config().exam_date, None);
    let corrupt_backups: Vec<_> = std::fs::read_dir(&user_dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("config.json.corrupt."))
        })
        .collect();
    assert_eq!(corrupt_backups.len(), 1);
}

#[test]
fn config_workspace_customization_subject_labels_and_tab_toggles_roundtrip() {
    use ecengine_core::config::ConfigStore;
    let tmp = tempfile::tempdir().unwrap();
    let user_dir = tmp.path().join("workspace-cfg");
    let cfg = ConfigStore::new(user_dir.clone());

    let mut labels = HashMap::new();
    labels.insert("math".into(), "Calculus & Algebra".into());
    labels.insert("ELECS".into(), "Electronics".into());
    labels.insert("GEAS".into(), "   ".into()); // blank -> default
    let updated = cfg.set_subject_labels(labels).unwrap();
    assert_eq!(updated.subject_label("MATH"), "Calculus & Algebra");
    assert_eq!(updated.subject_label("ELECS"), "Electronics");
    assert_eq!(updated.subject_label("GEAS"), "GEAS");
    assert_eq!(updated.subject_label("EST"), "EST");

    // Disable optional tabs; dashboard & settings remain protected
    cfg.set_tab_disabled("gauntlet", true).unwrap();
    cfg.set_tab_disabled("tos", true).unwrap();
    cfg.set_tab_disabled("dashboard", true).unwrap();
    cfg.set_tab_disabled("settings", true).unwrap();

    // Reload from disk and verify persistence
    let reloaded = ConfigStore::new(user_dir.clone()).get_config();
    assert_eq!(reloaded.subject_label("MATH"), "Calculus & Algebra");
    assert!(reloaded.is_tab_disabled("gauntlet"));
    assert!(reloaded.is_tab_disabled("tos"));
    assert!(!reloaded.is_tab_disabled("dashboard"));
    assert!(!reloaded.is_tab_disabled("settings"));
    assert!(!reloaded.is_tab_disabled("looksfam"));

    // Custom subjects + colors + workspace profiles (ECE default + custom saved profile)
    let cfg2 = ConfigStore::new(user_dir);
    assert_eq!(cfg2.get_config().active_profile_name(), "ECE");
    assert_eq!(cfg2.get_config().subject_color_rgb("MATH"), 0xF59E0B);
    let after_add = cfg2.add_custom_subject("DSP").unwrap();
    assert!(after_add.active_subjects().contains(&"DSP".to_string()));
    cfg2.set_subject_color("DSP", "#A855F7").unwrap();
    cfg2.set_subject_color("MATH", "#06B6D4").unwrap();
    assert_eq!(cfg2.get_config().subject_color_rgb("DSP"), 0xA855F7);
    assert_eq!(cfg2.get_config().subject_color_rgb("MATH"), 0x06B6D4);
    // Built-in ECE subjects can also be removed/hidden and saved in a profile
    let after_hide = cfg2.remove_custom_subject("GEAS").unwrap();
    assert!(!after_hide.active_subjects().contains(&"GEAS".to_string()));
    cfg2.save_workspace_profile("Grad School").unwrap();
    assert_eq!(cfg2.get_config().active_profile_name(), "Grad School");

    // Switching back to ECE default restores clean defaults (including GEAS)
    let ece = cfg2.load_workspace_profile("ECE").unwrap();
    assert_eq!(ece.active_profile_name(), "ECE");
    assert!(!ece.active_subjects().contains(&"DSP".to_string()));
    assert!(ece.active_subjects().contains(&"GEAS".to_string()));
    assert_eq!(ece.subject_color_rgb("MATH"), 0xF59E0B);
    assert!(!ece.is_tab_disabled("gauntlet"));

    // Switching back to saved "Grad School" profile restores hidden GEAS, custom subject, colors & disabled tabs
    let grad = cfg2.load_workspace_profile("Grad School").unwrap();
    assert!(grad.active_subjects().contains(&"DSP".to_string()));
    assert!(!grad.active_subjects().contains(&"GEAS".to_string()));
    assert_eq!(grad.subject_color_rgb("DSP"), 0xA855F7);
    assert_eq!(grad.subject_color_rgb("MATH"), 0x06B6D4);
    assert!(grad.is_tab_disabled("gauntlet"));
    assert_eq!(grad.subject_label("MATH"), "Calculus & Algebra");

    // Deleting active profile falls back to ECE
    let after_del = cfg2.delete_workspace_profile("Grad School").unwrap();
    assert_eq!(after_del.active_profile_name(), "ECE");
    assert!(after_del.workspace_profiles.is_empty());
}

#[test]
fn gauntlet_sampler_supports_custom_subjects_and_24h_cooldown() {
    let mut conn = open_in_memory().unwrap();
    let cards: Vec<CardInput> = (1..=4)
        .map(|i| CardInput {
            id: format!("c-ect-{i}"),
            card_type: "mcq".into(),
            data: serde_json::json!({
                "question": format!("Concept question {i}?"),
                "choices": ["Alpha", "Beta", "Gamma", "Delta"],
                "answer": 0
            })
            .to_string(),
            tos_topic_id: None,
            is_custom: Some(1),
            is_new: None,
        })
        .collect();

    add_deck_with_cards(
        &mut conn,
        &AddDeckPayload {
            topic_id: "d-ect".into(),
            name: "ECT Basics".into(),
            subject: "ECT".into(),
            description: "".into(),
            tags: "[]".into(),
            folder_name: "Uncategorized".into(),
            folder_id: None,
            scope: Some("study".into()),
            default_tos_topic_id: None,
            cards,
        },
    )
    .unwrap();

    // Pool sizes include custom subject ECT
    let sizes = get_pool_sizes(
        &conn,
        &PoolSizesOptions {
            allow_solutions: Some(true),
            tos_topic_id: None,
            tos_topic_ids: None,
            extra_subjects: Some(vec!["ECT".into()]),
        },
    )
    .unwrap();
    assert_eq!(sizes.get("ECT"), Some(&4));

    // Mark cards 1 & 2 as answered just now (within 24h cooldown)
    let now_ms = chrono::Utc::now().timestamp_millis();
    conn.execute(
        "INSERT INTO gauntlet_answers (run_id, seq, card_id, subject, chosen, answer_index, outcome, time_ms, par_ms, points, streak_after, choices, answered_at)
         VALUES ('r1', 0, 'c-ect-1', 'ECT', 0, 0, 'correct', 3000, 8000, 100, 1, '[]', ?1),
                ('r1', 1, 'c-ect-2', 'ECT', 0, 0, 'correct', 3000, 8000, 100, 2, '[]', ?1)",
        rusqlite::params![now_ms],
    )
    .unwrap();

    // Sampling 2 cards should prefer unseen cards 3 & 4 over cards 1 & 2 in 24h cooldown
    let sampled = sample_questions(&conn, "ECT", 2, &[], true, None, None, "gauntlet").unwrap();
    assert_eq!(sampled.len(), 2);
    let ids: Vec<&str> = sampled.iter().map(|s| s.id.as_str()).collect();
    assert!(ids.contains(&"c-ect-3"));
    assert!(ids.contains(&"c-ect-4"));

    // Sampling 4 cards gracefully falls back to cooldown cards so the run never starves
    let all_four = sample_questions(&conn, "ECT", 4, &[], true, None, None, "gauntlet").unwrap();
    assert_eq!(all_four.len(), 4);
}

#[test]
fn ect_default_subject_source_tags_and_katex_prefs_roundtrip() {
    use ecengine_core::config::ConfigStore;
    use ecengine_core::db::list_distinct_deck_tags;

    let tmp = tempfile::tempdir().unwrap();
    let cfg = ConfigStore::new(tmp.path().join("cfg"));
    let initial = cfg.get_config();

    // ECT is the 5th default subject with Electric Cyan (#06B6D4)
    assert_eq!(
        initial.active_subjects(),
        vec!["MATH", "GEAS", "ELECS", "EST", "ECT"]
    );
    assert_eq!(initial.subject_color_rgb("ECT"), 0x06B6D4);
    // Fresh install has empty source_tags and uninitialized flag
    assert!(initial.source_tags.is_empty());
    assert!(!initial.source_tags_initialized);

    // Loading a populated DB auto-populates source_tags once
    let mut conn = open_in_memory().unwrap();
    seed_sample_deck(&mut conn);
    conn.execute(
        "UPDATE topics SET tags = '[\"MEDA\",\"EXCEL\"]' WHERE id = 'topic-elecs-1'",
        [],
    )
    .unwrap();
    let db_tags = list_distinct_deck_tags(&conn).unwrap();
    assert!(db_tags.contains(&"MEDA".to_string()));
    assert!(db_tags.contains(&"EXCEL".to_string()));

    let seeded = cfg.seed_source_tags_if_uninitialized(db_tags).unwrap();
    assert!(seeded.source_tags_initialized);
    assert!(seeded.source_tags.contains(&"MEDA".to_string()));
    assert!(seeded.source_tags.contains(&"EXCEL".to_string()));

    // Removing a tag persists and subsequent uninitialized seed is a no-op
    let after_rm = cfg.remove_source_tag("MEDA").unwrap();
    assert!(!after_rm.source_tags.contains(&"MEDA".to_string()));
    let after_reseed = cfg
        .seed_source_tags_if_uninitialized(vec!["MEDA".into()])
        .unwrap();
    assert!(!after_reseed.source_tags.contains(&"MEDA".to_string()));

    // Equation scale clamps to [0.8, 2.5] and persists bold toggle
    let k = cfg.set_katex_settings(3.5, true).unwrap();
    assert!((k.effective_katex_scale() - 2.5).abs() < 0.01);
    assert!(k.effective_katex_bold());

    // Internal workflow tags (`needs-*`) are rejected/filtered from source_tags
    assert!(cfg.add_source_tag("needs-tos-review").is_err());
    assert!(cfg.add_source_tag("needs_image_review").is_err());
    let synced = cfg
        .sync_source_tags_from_db(vec![
            "needs-tos-review".into(),
            "needs-image-review".into(),
            "PERC".into(),
        ])
        .unwrap();
    assert!(synced.source_tags.contains(&"PERC".to_string()));
    assert!(!synced
        .source_tags
        .iter()
        .any(|t| t.to_ascii_lowercase().starts_with("needs")));
}

#[test]
fn v1_release_integrity_overwrite_fk_clear_all_and_elo_trajectory() {
    use ecengine_core::deck_transfer::{build_deck_export, import_decks, Resolution};
    use ecengine_core::decks::{add_deck_with_cards, AddDeckPayload, CardInput};
    use ecengine_core::export::clear_all_data;
    use ecengine_core::gauntlet::{
        flag_question, get_excluded_gauntlet_questions, get_gauntlet_eda_stats,
        get_tos_topic_performance_stats, reward_review_elo, save_run, ExcludedQuestionsOptions,
        GauntletAnswerInput, GauntletRunInput, RatingEntryInput,
    };
    use ecengine_core::progress::{save_exam_session, SaveExamSessionInput};
    use ecengine_core::stats::get_subject_breakdown;
    use std::collections::HashMap;

    let mut conn = open_in_memory().unwrap();
    seed_sample_deck(&mut conn);

    // 1. Overwriting a topic that is referenced by exam_sessions must succeed (ON CONFLICT DO UPDATE, not INSERT OR REPLACE)
    save_exam_session(
        &conn,
        &SaveExamSessionInput {
            id: Some("sess-fk-check".into()),
            topic_id: Some("topic-elecs-1".into()),
            mode: "test".into(),
            started_at: None,
            finished_at: None,
            score: 1,
            total: 1,
            answers: None,
        },
    )
    .unwrap();
    let mut payload = build_deck_export(&conn, Some(&["topic-elecs-1".into()]), None).unwrap();
    payload.cards[0].tos_topic_id = Some("ELECS-2.1".into());
    let mut res = HashMap::new();
    res.insert("topic-elecs-1".to_string(), Resolution::Overwrite);
    let (_, summary) = import_decks(&mut conn, &payload, None, Some(&res)).unwrap();
    assert_eq!(summary.overwritten, 1);

    // 2. ECT subject normalization & excluded question subject accuracy
    add_deck_with_cards(
        &mut conn,
        &AddDeckPayload {
            topic_id: "topic-ect-full".into(),
            name: "ECT Full Name".into(),
            subject: "Electronics Technician".into(),
            description: String::new(),
            tags: "[]".into(),
            folder_name: "Uncategorized".into(),
            folder_id: None,
            scope: Some("study".into()),
            default_tos_topic_id: None,
            cards: vec![CardInput {
                id: "ect-flag-1".into(),
                card_type: "mcq".into(),
                data: r#"{"question":"Unit of current?","choices":["Volt","Ampere","Ohm","Watt"],"answer":1}"#.into(),
                is_custom: Some(1),
                is_new: Some(true),
                tos_topic_id: Some("ECT-1.1".into()),
            }],
        },
    )
    .unwrap();
    let breakdown = get_subject_breakdown(&conn).unwrap();
    assert!(breakdown.iter().any(|b| b.subject == "ECT" && b.count == 1));
    flag_question(&conn, "ect-flag-1", Some("Bad question")).unwrap();
    let excluded = get_excluded_gauntlet_questions(&conn, &ExcludedQuestionsOptions::default()).unwrap();
    let ect_card = excluded.cards.iter().find(|c| c.id == "ect-flag-1").unwrap();
    assert_eq!(ect_card.subject, "ECT");

    // 3. Elo trajectory includes ECT and ignores 0-answer subjects in `overall`
    let mut ratings_after = HashMap::new();
    ratings_after.insert(
        "MATH".to_string(),
        RatingEntryInput {
            rating: 500.0,
            answers: 0,
        },
    );
    ratings_after.insert(
        "ELECS".to_string(),
        RatingEntryInput {
            rating: 1200.0,
            answers: 10,
        },
    );
    ratings_after.insert(
        "ECT".to_string(),
        RatingEntryInput {
            rating: 1000.0,
            answers: 5,
        },
    );
    save_run(
        &mut conn,
        &GauntletRunInput {
            id: "run-elo-check".into(),
            started_at: 1_700_000_000_000,
            ended_at: 1_700_000_030_000,
            mode: "survival".into(),
            config: None,
            rated: true,
            score: 500,
            answered: 1,
            correct: 1,
            wrong: 0,
            skipped: 0,
            best_streak: 1,
            duration_ms: 30_000,
            end_reason: "completed".into(),
            ratings_before: None,
            ratings_after: Some(ratings_after),
            subject_breakdown: None,
            answers: vec![GauntletAnswerInput {
                seq: 0,
                card_id: "c-mcq-1".into(),
                subject: "ELECS".into(),
                chosen: Some(1),
                answer_index: 1,
                outcome: "correct".into(),
                time_ms: 3000,
                par_ms: 6000,
                points: 100,
                streak_after: 1,
                choices: vec!["A".into(), "B".into()],
                answered_at: 1_700_000_010_000,
            }],
        },
    )
    .unwrap();
    let eda = get_gauntlet_eda_stats(&conn).unwrap();
    assert_eq!(eda.elo_trajectory.len(), 1);
    assert_eq!(eda.elo_trajectory[0].ect, Some(1000.0));
    // Only ELECS (1200) and ECT (1000) have answers > 0 -> overall must be 1100, NOT dragged down by MATH (500, 0 answers)
    assert_eq!(eda.elo_trajectory[0].overall, Some(1100.0));

    // 4. Short-code subject matching works in get_tos_topic_performance_stats
    let perf = get_tos_topic_performance_stats(&conn, Some("ECT"), "all", "code").unwrap();
    assert_eq!(perf.len(), 1);
    assert_eq!(perf[0].tos_topic_id, "ECT-1.1");

    // 5. clear_all_data wipes gauntlet_flagged_cards & gauntlet_daily_review_elo too
    reward_review_elo(&mut conn, "MATH", 5).unwrap();
    clear_all_data(&mut conn, None).unwrap();
    let flagged_left: i64 = conn
        .query_row("SELECT COUNT(*) FROM gauntlet_flagged_cards", [], |r| r.get(0))
        .unwrap();
    let daily_left: i64 = conn
        .query_row("SELECT COUNT(*) FROM gauntlet_daily_review_elo", [], |r| r.get(0))
        .unwrap();
    assert_eq!(flagged_left, 0);
    assert_eq!(daily_left, 0);
}

#[test]
fn v102_regression_attempt_log_ect_filter_overwrite_webp_pdf_and_elo() {
    use ecengine_core::analytics::{get_cards_by_tos_topic, GetCardsByTosTopicInput};
    use ecengine_core::config::{ConfigStore, SettingsPatch};
    use ecengine_core::db::{log_attempt, open_in_memory, AttemptInput};
    use ecengine_core::deck_transfer::{
        import_decks, DeckPayload, Resolution, TransferCardRow, TransferTopicRow,
    };
    use ecengine_core::gauntlet_engine::{
        rank_for_elo, score_gauntlet_answer, survival_difficulty_multiplier, GauntletOutcome,
    };
    use ecengine_core::images::save_image;
    use ecengine_core::pdf_export::{export_deck_to_a4_pdf, PdfExportOptions};
    use std::collections::HashMap;

    let mut conn = open_in_memory().unwrap();
    conn.execute(
        "INSERT INTO topics (id, name, subject, folder_name) VALUES
          ('t-elecs', 'Diodes', 'Electronics Engineering', 'Uncategorized'),
          ('t-est', 'Modulation', 'Electronics Systems & Technologies', 'Uncategorized'),
          ('t-ect', 'Technician Basics', 'ECT', 'Uncategorized')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO cards (id, topic_id, type, data) VALUES
          ('c-elecs', 't-elecs', 'flashcard', '{\"front\":\"Diode\",\"back\":\"PN\"}'),
          ('c-est', 't-est', 'flashcard', '{\"front\":\"AM\",\"back\":\"Carrier\"}'),
          ('c-ect', 't-ect', 'flashcard', '{\"front\":\"Soldering\",\"back\":\"Tin-lead\"}')",
        [],
    )
    .unwrap();

    // 1. Fractional response_ms (as passed by flashcards/looksfam) must be rounded, NOT dropped to NULL
    log_attempt(
        &conn,
        &AttemptInput {
            card_id: "c-ect",
            mode: "flashcard",
            correct: true,
            quality: Some(3),
            response_ms: Some(1523.4829),
            answered_at: None,
        },
    )
    .unwrap();
    let recorded_ms: Option<i64> = conn
        .query_row(
            "SELECT response_ms FROM attempt_log WHERE card_id = 'c-ect'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(recorded_ms, Some(1523));

    // 2. Analytics subject="ECT" must NOT match "Electronics Engineering" or "Electronics Systems & Technologies"
    let ect_res = get_cards_by_tos_topic(
        &conn,
        &GetCardsByTosTopicInput {
            subject: Some("ECT".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(ect_res.total, 1);
    assert_eq!(ect_res.cards[0].id, "c-ect");

    // 3. deck_transfer Overwrite must delete stale cards in the target deck
    let overwrite_payload = DeckPayload {
        version: 2,
        topics: vec![TransferTopicRow {
            id: "t-ect-new-id".into(),
            name: "Technician Basics".into(),
            subject: "ECT".into(),
            created_at: None,
            description: None,
            folder_name: Some("Uncategorized".into()),
            tags: None,
            folder_id: None,
            parent_id: None,
            order_index: Some(0),
            is_favorite: None,
            default_tos_topic_id: None,
        }],
        cards: vec![TransferCardRow {
            id: "c-ect-replacement".into(),
            topic_id: "t-ect-new-id".into(),
            card_type: "flashcard".into(),
            data: r#"{"front":"Updated","back":"Card"}"#.into(),
            difficulty: Some("medium".into()),
            tags: Some("[]".into()),
            is_custom: None,
            created_at: None,
            order_index: Some(0),
            tos_topic_id: None,
        }],
    };
    let mut res_map = HashMap::new();
    res_map.insert("t-ect-new-id".to_string(), Resolution::Overwrite);
    let (_, sum) = import_decks(&mut conn, &overwrite_payload, None, Some(&res_map)).unwrap();
    assert_eq!(sum.overwritten, 1);
    let count_after: i64 = conn
        .query_row("SELECT COUNT(*) FROM cards WHERE topic_id = 't-ect'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count_after, 1);

    // 4. SettingsPatch skippedUpdateVersion: null deserializes to Some(None) and clears field
    let tmp = tempfile::tempdir().unwrap();
    let cfg_store = ConfigStore::new(tmp.path().to_path_buf());
    cfg_store
        .update_settings(&SettingsPatch {
            skipped_update_version: Some(Some("1.0.2".into())),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        cfg_store.get_config().skipped_update_version.as_deref(),
        Some("1.0.2")
    );
    let clear_patch: SettingsPatch =
        serde_json::from_str(r#"{"skippedUpdateVersion": null}"#).unwrap();
    assert_eq!(clear_patch.skipped_update_version, Some(None));
    cfg_store.update_settings(&clear_patch).unwrap();
    assert_eq!(cfg_store.get_config().skipped_update_version, None);

    // 5. Grayscale PNG -> WebP save_image + PDF export with `.webp` image
    let gray_png = tmp.path().join("schematic.png");
    let gray_img = image::GrayImage::from_pixel(16, 16, image::Luma([128u8]));
    gray_img.save(&gray_png).unwrap();
    let imgs_dir = tmp.path().join("imgs");
    let saved_webp = save_image(&gray_png, &imgs_dir, None).unwrap();
    assert!(saved_webp.ends_with(".webp"));
    assert!(imgs_dir.join(&saved_webp).is_file());

    let mcq_json = serde_json::json!({
        "question": "Identify the grayscale schematic.",
        "choices": ["A", "B", "C", "D"],
        "answer": 0,
        "imagePath": saved_webp
    })
    .to_string();
    conn.execute(
        "INSERT INTO cards (id, topic_id, type, data) VALUES ('c-webp', 't-ect', 'mcq', ?)",
        [mcq_json],
    )
    .unwrap();
    let pdf = export_deck_to_a4_pdf(
        &conn,
        "t-ect",
        &PdfExportOptions {
            images_dir: Some(imgs_dir),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(pdf.starts_with(b"%PDF"));

    // 6. Untimed Survival Elo floor scaled properly & NaN Elo returns INSULATOR
    assert_eq!(rank_for_elo(f64::NAN).name, "INSULATOR");
    let (_, elo_mult) = survival_difficulty_multiplier(0, 3);
    let win = score_gauntlet_answer(GauntletOutcome::Correct, 5000, 6000, 0, 1, 2200.0, 50, 1.0, elo_mult);
    let loss = score_gauntlet_answer(GauntletOutcome::Wrong, 5000, 6000, 0, 0, 2200.0, 50, 1.0, elo_mult);
    assert!(win.elo_delta + loss.elo_delta < 0.0, "50% guessing at 2200 Elo in untimed mode must not farm Elo");
}
