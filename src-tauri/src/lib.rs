mod commands;
mod state;

use commands::{decks, gauntlet, io, progress};
use ecengine_core::config::ZOOM_STEPS;
use ecengine_core::images::mime_type_for_path;
use percent_encoding::percent_decode_str;
use state::AppState;
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

fn extract_ece_app_filename(uri: &str) -> String {
    // Handles both `ece-app://filename.webp` (Linux/macOS) and
    // `http://ece-app.localhost/filename.webp` (Windows WebView2).
    let stripped = uri
        .strip_prefix("ece-app://localhost/")
        .or_else(|| uri.strip_prefix("ece-app://"))
        .or_else(|| uri.strip_prefix("http://ece-app.localhost/"))
        .or_else(|| uri.strip_prefix("https://ece-app.localhost/"))
        .unwrap_or(uri);
    let no_query = stripped.split('?').next().unwrap_or(stripped);
    percent_decode_str(no_query)
        .decode_utf8_lossy()
        .trim_matches('/')
        .to_string()
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .register_uri_scheme_protocol("ece-app", |ctx, request| {
            let app_handle = ctx.app_handle();
            let state = app_handle.state::<AppState>();
            let filename = extract_ece_app_filename(&request.uri().to_string());
            let images_dir = state.config.resolve_images_path();

            let response = match state.images.resolve_safe_path(&images_dir, &filename) {
                Ok(Some(resolved)) => match std::fs::read(&resolved) {
                    Ok(bytes) => tauri::http::Response::builder()
                        .status(200)
                        .header("Content-Type", mime_type_for_path(&resolved))
                        .header("Cache-Control", "public, max-age=86400")
                        .body(bytes),
                    Err(_) => tauri::http::Response::builder()
                        .status(500)
                        .body(b"Internal Error".to_vec()),
                },
                Ok(None) => tauri::http::Response::builder()
                    .status(404)
                    .body(b"Not Found".to_vec()),
                Err(_) => tauri::http::Response::builder()
                    .status(403)
                    .body(b"Forbidden".to_vec()),
            };

            response.unwrap_or_else(|_| {
                tauri::http::Response::builder()
                    .status(500)
                    .body(Vec::new())
                    .unwrap()
            })
        })
        .setup(|app| {
            let state = AppState::initialize(app.handle())?;
            let initial_zoom_idx = *state.zoom_index.lock().unwrap();
            let initial_factor = ZOOM_STEPS[initial_zoom_idx.min(ZOOM_STEPS.len() - 1)];
            app.manage(state);

            if let Some(main_win) = app.get_webview_window("main") {
                let _ = main_win.set_zoom(initial_factor);
                let win_clone = main_win.clone();
                main_win.on_window_event(move |event| {
                    if let WindowEvent::Resized(_) = event {
                        if let Ok(is_max) = win_clone.is_maximized() {
                            let _ = win_clone.emit("window:maximized", is_max);
                        }
                        if let Ok(is_fs) = win_clone.is_fullscreen() {
                            let _ = win_clone.emit("window:fullscreen", is_fs);
                        }
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Decks & Folders
            decks::decks_get_topics,
            decks::decks_get_cards_by_topic,
            decks::decks_add_deck_with_cards,
            decks::decks_delete_topic,
            decks::data_get_cards,
            decks::data_get_progress,
            decks::data_get_all_cards_by_topic,
            decks::data_get_cards_with_progress,
            decks::decks_get_topics_with_card_counts,
            decks::decks_get_formula_topics,
            decks::decks_get_formula_mastery,
            decks::decks_get_bookmark_counts_by_topic,
            decks::decks_update_deck_with_cards,
            decks::decks_batch_update_card_tos_topic,
            decks::decks_get_untagged_cards,
            decks::decks_classify_database_tos,
            decks::decks_classify_cards_batch,
            decks::decks_update_folder_order,
            decks::decks_toggle_favorite,
            decks::decks_set_favorite,
            decks::decks_delete_tag,
            decks::folders_get_all,
            decks::folders_create,
            decks::folders_delete,
            decks::folders_set_parent,
            decks::folders_reorder,
            decks::folders_rename,
            // Progress, Stats & Analytics
            progress::data_record_card_results_batch,
            progress::data_record_card_result,
            progress::data_save_progress,
            progress::data_record_activity,
            progress::data_update_time_spent,
            progress::data_get_activity_history,
            progress::data_get_cards_prioritized,
            progress::data_get_due_cards,
            progress::data_get_due_card_count,
            progress::data_get_flashcard_schedule,
            progress::data_save_exam_session,
            progress::data_get_exam_sessions,
            progress::data_delete_exam_session,
            progress::data_clear_exam_sessions,
            progress::data_get_accuracy_trend_all,
            progress::data_get_accuracy_trend_subject,
            progress::data_get_dashboard_stats,
            progress::data_get_subject_breakdown,
            progress::data_get_subject_progress,
            progress::data_get_global_stats,
            progress::data_get_content_coverage,
            progress::data_get_tos_coverage_matrix,
            progress::data_get_cards_by_tos_topic,
            progress::data_get_question_length_distribution,
            progress::data_get_answer_position_counts,
            progress::data_get_answer_position_by_subject,
            progress::data_get_response_time_distribution,
            // Gauntlet
            gauntlet::gauntlet_get_pool_sizes,
            gauntlet::gauntlet_get_questions,
            gauntlet::gauntlet_get_ratings,
            gauntlet::gauntlet_save_run,
            gauntlet::gauntlet_get_runs,
            gauntlet::gauntlet_get_run_answers,
            gauntlet::gauntlet_get_bests,
            gauntlet::gauntlet_get_weak_tos_topics,
            gauntlet::gauntlet_reward_review_elo,
            gauntlet::gauntlet_get_pace_stats,
            gauntlet::gauntlet_reset_ratings,
            gauntlet::gauntlet_flag_question,
            gauntlet::gauntlet_unflag_question,
            gauntlet::gauntlet_get_flagged_questions,
            gauntlet::gauntlet_get_eda_stats,
            gauntlet::gauntlet_get_excluded_questions,
            gauntlet::gauntlet_reinsert_questions,
            gauntlet::gauntlet_get_topic_accuracy_stats,
            // IO: Export, File, Image, AI, Config, Shell, TTS, Updater, Print, Zoom
            io::decks_export_to_text,
            io::data_export_decks,
            io::data_export_selected_decks,
            io::data_get_deck_catalog,
            io::data_analyze_import,
            io::data_import_decks,
            io::data_reset_progress,
            io::data_clear_all_data,
            io::data_export_database_and_images,
            io::file_export,
            io::file_import,
            io::save_image,
            io::ai_explain,
            io::ai_explain_flashcard,
            io::ai_summarize_deck,
            io::ai_get_usage_limits,
            io::ai_refresh_usage_limits,
            io::config_set_api_key,
            io::config_get_api_key,
            io::config_get_settings,
            io::config_update_settings,
            io::config_get_images_path,
            io::config_select_images_path,
            io::config_set_images_path,
            io::config_get_db_path,
            io::config_select_db_path,
            io::config_set_db_path,
            io::config_import_electron_local_storage,
            io::shell_open_external,
            io::tts_is_available,
            io::tts_synthesize,
            io::tts_speak,
            io::tts_set_volume,
            io::tts_stop,
            io::tts_select_voice_model,
            io::app_get_info,
            io::app_check_for_update,
            io::app_download_update,
            io::app_install_update,
            io::app_open_release_page,
            io::print_open,
            io::print_to_pdf,
            io::zoom_get_factor,
            io::zoom_step,
            io::zoom_reset,
        ])
        .build(tauri::generate_context!())
        .expect("error while building ECEngine Tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<AppState>() {
                state.tts.kill_all();
            }
        }
    });
}
