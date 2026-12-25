use crate::commands::{err_msg, ok_data, ok_empty, wrap_data, wrap_unit};
use crate::state::AppState;
use ecengine_core::ai::{ExplainFlashcardPayload, ExplainQuestionPayload, SummarizeDeckPayload};
use ecengine_core::config::{SettingsPatch, ZOOM_STEPS};
use ecengine_core::deck_transfer::{self, DeckPayload, Resolution};
use ecengine_core::export;
use ecengine_core::images;
use ecengine_core::updater;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_opener::OpenerExt;

fn file_path_to_pathbuf(fp: FilePath) -> Option<PathBuf> {
    fp.into_path().ok()
}

// ── Export & Deck Transfer ───────────────────────────────────────────────────

#[tauri::command]
pub async fn decks_export_to_text(
    app: AppHandle,
    state: State<'_, AppState>,
    topic_id: Value,
    topic_name: String,
) -> Result<Value, String> {
    let tid = match topic_id {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let text_res = state
        .db
        .call(move |c| export::export_deck_to_text_content(c, &tid))
        .await;
    let payload = match text_res {
        Ok(s) => s,
        Err(e) => return Ok(err_msg(e)),
    };

    let safe_name: String = topic_name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    let default_name = format!("{safe_name}_TOS_Export.txt");

    let picked = app
        .dialog()
        .file()
        .set_title("Export Deck to Text")
        .set_file_name(&default_name)
        .add_filter("Text Files", &["txt"])
        .blocking_save_file();

    let Some(fp) = picked.and_then(file_path_to_pathbuf) else {
        return Ok(err_msg("Export canceled"));
    };
    match tokio::fs::write(&fp, payload.as_bytes()).await {
        Ok(()) => Ok(ok_empty()),
        Err(e) => Ok(err_msg(e)),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportDecksOpts {
    pub topic_ids: Option<Vec<String>>,
    pub types: Option<Vec<String>>,
}

#[tauri::command]
pub async fn data_export_decks(
    state: State<'_, AppState>,
    opts: Option<ExportDecksOpts>,
) -> Result<Value, String> {
    let o = opts.unwrap_or_default();
    let res = state
        .db
        .call(move |c| {
            let payload =
                deck_transfer::build_deck_export(c, o.topic_ids.as_deref(), o.types.as_deref())?;
            if payload.topics.is_empty() {
                return Err(ecengine_core::CoreError::Validation(
                    "Nothing to export for this selection.".into(),
                ));
            }
            Ok(serde_json::to_string_pretty(&payload)?)
        })
        .await;
    Ok(wrap_data(res))
}

#[tauri::command]
pub async fn data_export_selected_decks(
    state: State<'_, AppState>,
    topic_ids: Vec<String>,
) -> Result<Value, String> {
    if topic_ids.is_empty() {
        return Ok(err_msg("No decks selected"));
    }
    let res = state
        .db
        .call(move |c| {
            let payload = deck_transfer::build_deck_export(c, Some(&topic_ids), None)?;
            Ok(serde_json::to_string_pretty(&payload)?)
        })
        .await;
    Ok(wrap_data(res))
}

#[tauri::command]
pub async fn data_get_deck_catalog(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| deck_transfer::get_deck_catalog(c)).await,
    ))
}

#[tauri::command]
pub async fn data_analyze_import(
    state: State<'_, AppState>,
    parsed: Value,
) -> Result<Value, String> {
    let payload: DeckPayload = match serde_json::from_value(parsed) {
        Ok(p) => p,
        Err(e) => return Ok(err_msg(format!("Invalid backup format — {e}"))),
    };
    Ok(wrap_data(
        state.db.call(move |c| deck_transfer::analyze_import(c, &payload)).await,
    ))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportDecksOpts {
    pub topic_ids: Option<Vec<String>>,
    pub resolutions: Option<HashMap<String, Resolution>>,
}

#[tauri::command]
pub async fn data_import_decks(
    state: State<'_, AppState>,
    parsed: Value,
    opts: Option<ImportDecksOpts>,
) -> Result<Value, String> {
    let payload: DeckPayload = match serde_json::from_value(parsed) {
        Ok(p) => p,
        Err(e) => return Ok(err_msg(format!("Invalid backup format — {e}"))),
    };
    let o = opts.unwrap_or_default();
    match state
        .db
        .call(move |c| {
            deck_transfer::import_decks(c, &payload, o.topic_ids.as_deref(), o.resolutions.as_ref())
        })
        .await
    {
        Ok((msg, summary)) => Ok(json!({ "success": true, "data": msg, "summary": summary })),
        Err(e) => Ok(err_msg(e)),
    }
}

#[tauri::command]
pub async fn data_reset_progress(state: State<'_, AppState>) -> Result<Value, String> {
    let active_path = state.db.path().map(|p| p.to_path_buf());
    Ok(wrap_unit(
        state
            .db
            .call(move |c| export::reset_progress(c, active_path.as_deref()))
            .await,
    ))
}

#[tauri::command]
pub async fn data_clear_all_data(state: State<'_, AppState>) -> Result<Value, String> {
    let active_path = state.db.path().map(|p| p.to_path_buf());
    Ok(wrap_unit(
        state
            .db
            .call(move |c| export::clear_all_data(c, active_path.as_deref()))
            .await,
    ))
}

#[tauri::command]
pub async fn data_export_database_and_images(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Export Database & Images — Select Destination Folder")
        .blocking_pick_folder();

    let Some(target_folder) = picked.and_then(file_path_to_pathbuf) else {
        return Ok(json!({ "success": false, "canceled": true }));
    };

    let images_dir = state.config.resolve_images_path();
    let folder_str = target_folder.to_string_lossy().to_string();
    match state
        .db
        .call(move |c| export::export_database_and_images(c, &images_dir, &target_folder))
        .await
    {
        Ok(()) => Ok(json!({ "success": true, "folderPath": folder_str })),
        Err(e) => Ok(err_msg(e)),
    }
}

// ── File dialogs (JSON backup import/export) ─────────────────────────────────

#[tauri::command]
pub async fn file_export(app: AppHandle, data: Value) -> Result<Value, String> {
    let data_str = match data {
        Value::String(s) => s,
        other => serde_json::to_string_pretty(&other).unwrap_or_default(),
    };
    let default_name = format!("ecengine-backup-{}.json", ecengine_core::db::today_local_day());
    let picked = app
        .dialog()
        .file()
        .set_title("Export Decks")
        .set_file_name(&default_name)
        .add_filter("JSON Files", &["json"])
        .blocking_save_file();

    let Some(fp) = picked.and_then(file_path_to_pathbuf) else {
        return Ok(json!({ "success": false, "canceled": true }));
    };
    match tokio::fs::write(&fp, data_str.as_bytes()).await {
        Ok(()) => Ok(ok_empty()),
        Err(e) => Ok(err_msg(e)),
    }
}

#[tauri::command]
pub async fn file_import(app: AppHandle) -> Result<Value, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Import Decks")
        .add_filter("JSON Files", &["json"])
        .blocking_pick_file();

    let Some(fp) = picked.and_then(file_path_to_pathbuf) else {
        return Ok(json!({ "success": false, "canceled": true }));
    };
    match tokio::fs::read_to_string(&fp).await {
        Ok(content) => Ok(ok_data(content)),
        Err(e) => Ok(err_msg(e)),
    }
}

// ── Images ───────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn save_image(state: State<'_, AppState>, src_path: String) -> Result<Value, String> {
    let images_dir = state.config.resolve_images_path();
    let idx = state.images.clone();
    let res = tokio::task::spawn_blocking(move || {
        images::save_image(std::path::Path::new(&src_path), &images_dir, Some(&idx))
    })
    .await
    .map_err(|e| e.to_string())?;

    match res {
        Ok(filename) => Ok(json!({ "success": true, "filename": filename })),
        Err(e) => Ok(err_msg(e)),
    }
}

// ── AI (Groq) ────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn ai_explain(
    state: State<'_, AppState>,
    payload: ExplainQuestionPayload,
) -> Result<Value, String> {
    let resp = state.groq.explain_question(&payload).await;
    Ok(serde_json::to_value(resp).unwrap_or_else(|e| err_msg(e)))
}

#[tauri::command]
pub async fn ai_explain_flashcard(
    state: State<'_, AppState>,
    payload: ExplainFlashcardPayload,
) -> Result<Value, String> {
    let resp = state.groq.explain_flashcard(&payload).await;
    Ok(serde_json::to_value(resp).unwrap_or_else(|e| err_msg(e)))
}

#[tauri::command]
pub async fn ai_summarize_deck(
    state: State<'_, AppState>,
    payload: SummarizeDeckPayload,
) -> Result<Value, String> {
    let resp = state.groq.summarize_deck(&payload).await;
    Ok(serde_json::to_value(resp).unwrap_or_else(|e| err_msg(e)))
}

#[tauri::command]
pub async fn ai_get_usage_limits(state: State<'_, AppState>) -> Result<Value, String> {
    let resp = state.groq.get_usage_limits().await;
    Ok(serde_json::to_value(resp).unwrap_or_else(|e| err_msg(e)))
}

#[tauri::command]
pub async fn ai_refresh_usage_limits(state: State<'_, AppState>) -> Result<Value, String> {
    let resp = state.groq.refresh_usage_limits().await;
    Ok(serde_json::to_value(resp).unwrap_or_else(|e| err_msg(e)))
}

// ── Config & Shell ───────────────────────────────────────────────────────────

#[tauri::command]
pub async fn config_set_api_key(state: State<'_, AppState>, key: String) -> Result<Value, String> {
    Ok(wrap_unit(state.config.set_api_key(&key)))
}

#[tauri::command]
pub async fn config_get_api_key(state: State<'_, AppState>) -> Result<Value, String> {
    let configured = state.config.resolve_groq_api_key().is_some();
    Ok(json!({ "configured": configured }))
}

#[tauri::command]
pub async fn config_get_settings(state: State<'_, AppState>) -> Result<Value, String> {
    let s = state.config.get_public_settings();
    Ok(serde_json::to_value(s).unwrap_or_else(|_| json!({})))
}

#[tauri::command]
pub async fn config_update_settings(
    state: State<'_, AppState>,
    settings: SettingsPatch,
) -> Result<Value, String> {
    Ok(wrap_unit(state.config.update_settings(&settings)))
}

#[tauri::command]
pub async fn config_get_images_path(state: State<'_, AppState>) -> Result<Value, String> {
    let p = state.config.resolve_images_path().to_string_lossy().to_string();
    Ok(json!({ "imagesPath": p }))
}

#[tauri::command]
pub async fn config_select_images_path(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Select Images Storage Directory")
        .blocking_pick_folder();
    let Some(dir) = picked.and_then(file_path_to_pathbuf) else {
        return Ok(json!({ "success": false, "canceled": true }));
    };
    let s = dir.to_string_lossy().to_string();
    state.images.invalidate();
    match state.config.set_images_path(&s) {
        Ok(_) => Ok(json!({ "success": true, "imagesPath": s })),
        Err(e) => Ok(err_msg(e)),
    }
}

#[tauri::command]
pub async fn config_set_images_path(
    state: State<'_, AppState>,
    images_path: String,
) -> Result<Value, String> {
    state.images.invalidate();
    match state.config.set_images_path(&images_path) {
        Ok(p) => Ok(json!({ "success": true, "imagesPath": p })),
        Err(e) => Ok(err_msg(e)),
    }
}

#[tauri::command]
pub async fn config_get_db_path(state: State<'_, AppState>) -> Result<Value, String> {
    let p = state
        .db
        .path()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| state.config.resolve_db_path());
    Ok(json!({ "dbPath": p.to_string_lossy().to_string() }))
}

#[tauri::command]
pub async fn config_select_db_path(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let current = state
        .db
        .path()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| state.config.resolve_db_path());
    let mut builder = app
        .dialog()
        .file()
        .set_title("Choose Database File Location")
        .add_filter("SQLite Database", &["sqlite", "db"]);
    if let Some(parent) = current.parent() {
        builder = builder.set_directory(parent);
    }
    if let Some(name) = current.file_name().and_then(|s| s.to_str()) {
        builder = builder.set_file_name(name);
    }
    let Some(fp) = builder.blocking_save_file().and_then(file_path_to_pathbuf) else {
        return Ok(json!({ "success": false, "canceled": true }));
    };
    let s = fp.to_string_lossy().to_string();
    match state.config.set_db_path(&s) {
        Ok(_) => Ok(json!({ "success": true, "dbPath": s })),
        Err(e) => Ok(err_msg(e)),
    }
}

#[tauri::command]
pub async fn config_set_db_path(
    state: State<'_, AppState>,
    db_path: String,
) -> Result<Value, String> {
    match state.config.set_db_path(&db_path) {
        Ok(p) => Ok(json!({ "success": true, "dbPath": p })),
        Err(e) => Ok(err_msg(e)),
    }
}

#[tauri::command]
pub async fn config_import_electron_local_storage(
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let dir = state.config.user_data_dir().to_path_buf();
    let res = tokio::task::spawn_blocking(move || {
        ecengine_core::electron_storage::read_electron_local_storage(&dir)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(wrap_data(res))
}

#[tauri::command]
pub async fn shell_open_external(app: AppHandle, url: String) -> Result<(), String> {
    if let Ok(parsed) = tauri::Url::parse(&url) {
        if let Some(host) = parsed.host_str() {
            if host == "console.groq.com" || host == "groq.com" {
                let _ = app.opener().open_url(&url, None::<&str>);
            }
        }
    }
    Ok(())
}

// ── TTS ──────────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn tts_is_available(
    state: State<'_, AppState>,
    model_path: Option<String>,
) -> Result<Value, String> {
    let avail = state.tts.is_available(model_path.as_deref());
    Ok(serde_json::to_value(avail).unwrap_or_else(|_| json!({ "piperInstalled": false, "modelConfigured": false })))
}

#[tauri::command]
pub async fn tts_synthesize(
    state: State<'_, AppState>,
    text: String,
    model_path: Option<String>,
) -> Result<Value, String> {
    match state.tts.synthesize(&text, model_path.as_deref()).await {
        Ok(bytes) => Ok(json!({ "success": true, "audioData": bytes })),
        Err(e) => Ok(err_msg(e)),
    }
}

#[tauri::command]
pub async fn tts_speak(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    model_path: Option<String>,
    volume: Option<f32>,
) -> Result<(), String> {
    let app_clone = app.clone();
    state
        .tts
        .speak(&text, model_path.as_deref(), volume, move || {
            let _ = app_clone.emit("tts:ended", ());
        })
        .await;
    Ok(())
}

#[tauri::command]
pub async fn tts_set_volume(
    app: AppHandle,
    state: State<'_, AppState>,
    volume: f32,
) -> Result<(), String> {
    let app_clone = app.clone();
    state.tts.set_volume(
        volume,
        Some(Box::new(move || {
            let _ = app_clone.emit("tts:ended", ());
        })),
    );
    Ok(())
}

#[tauri::command]
pub async fn tts_stop(state: State<'_, AppState>) -> Result<(), String> {
    state.tts.kill_all();
    Ok(())
}

#[tauri::command]
pub async fn tts_select_voice_model(app: AppHandle) -> Result<Value, String> {
    let picked = app
        .dialog()
        .file()
        .set_title("Select Piper Voice Model")
        .add_filter("Piper Voice Model", &["onnx"])
        .blocking_pick_file();
    let Some(fp) = picked.and_then(file_path_to_pathbuf) else {
        return Ok(json!({ "success": false, "canceled": true }));
    };
    Ok(json!({ "success": true, "filePath": fp.to_string_lossy().to_string() }))
}

// ── App Info & Updater ───────────────────────────────────────────────────────

#[tauri::command]
pub async fn app_get_info(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let version = app.package_info().version.to_string();
    Ok(json!({
        "version": version,
        "releaseDate": "2026-12-14",
        "copyright": "© vtajaros",
        "supportsAutoUpdate": updater::supports_auto_update(state.is_packaged),
    }))
}

#[tauri::command]
pub async fn app_check_for_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    let version = app.package_info().version.to_string();
    let res = updater::check_for_update(&version, state.is_packaged).await;
    Ok(serde_json::to_value(res).unwrap_or_else(|e| err_msg(e)))
}

#[tauri::command]
pub async fn app_download_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Value, String> {
    if !updater::supports_auto_update(state.is_packaged) {
        return Ok(err_msg("In-app auto-update is not supported on this platform."));
    }
    let _ = app.emit("app:updateStatus", json!({ "state": "checking" }));
    // Tauri updater plugin requires configured endpoints & pubkey in tauri.conf.json when packaged.
    // Until release signing keys are configured, report cleanly so the UI falls back to release page.
    let msg = "Configure Tauri updater signing pubkey/endpoint in tauri.conf.json for signed in-app updates.";
    let _ = app.emit("app:updateStatus", json!({ "state": "error", "message": msg }));
    Ok(err_msg(msg))
}

#[tauri::command]
pub async fn app_install_update(state: State<'_, AppState>) -> Result<Value, String> {
    if !updater::supports_auto_update(state.is_packaged) {
        return Ok(json!({ "success": false }));
    }
    Ok(json!({ "success": false, "error": "No downloaded update pending." }))
}

#[tauri::command]
pub async fn app_open_release_page(app: AppHandle, url: String) -> Result<Value, String> {
    if !updater::is_allowed_release_url(&url) {
        return Ok(json!({ "success": false }));
    }
    let _ = app.opener().open_url(&url, None::<&str>);
    Ok(json!({ "success": true }))
}

// ── Print Preview Window & 1-Click PDF Export ────────────────────────────────

#[tauri::command]
pub async fn print_open(
    app: AppHandle,
    topic_id: String,
    title: String,
) -> Result<Value, String> {
    if let Some(existing) = app.get_webview_window("print") {
        let _ = existing.set_focus();
        return Ok(ok_empty());
    }

    let encoded_topic = utf8_percent_encode(&topic_id, NON_ALPHANUMERIC).to_string();
    let encoded_title = utf8_percent_encode(&title, NON_ALPHANUMERIC).to_string();
    let hash_url = format!("index.html#/print?topicId={encoded_topic}&title={encoded_title}");

    let mut builder = WebviewWindowBuilder::new(&app, "print", WebviewUrl::App(hash_url.clone().into()))
        .title(format!("Test Paper View — {title}"))
        .inner_size(900.0, 800.0)
        .decorations(false)
        .visible(true);

    // Attach to main window so Linux tiling WMs (Hyprland/Sway/KWin) treat it as a
    // floating transient child window instead of tiling it fullscreen.
    if let Some(main_win) = app.get_webview_window("main") {
        if let Ok(b) = builder.parent(&main_win) {
            builder = b;
        } else {
            builder = WebviewWindowBuilder::new(&app, "print", WebviewUrl::App(hash_url.into()))
                .title(format!("Test Paper View — {title}"))
                .inner_size(900.0, 800.0)
                .decorations(false)
                .visible(true);
        }
    }

    match builder.build() {
        Ok(_) => Ok(ok_empty()),
        Err(e) => Ok(err_msg(e)),
    }
}

fn find_headless_chromium_browser() -> Option<PathBuf> {
    let candidates: &[&str] = if cfg!(target_os = "windows") {
        &[
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
        ]
    } else if cfg!(target_os = "macos") {
        &[
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ]
    } else {
        &[
            "chromium",
            "chromium-browser",
            "google-chrome",
            "google-chrome-stable",
            "brave",
            "brave-browser",
            "microsoft-edge",
        ]
    };

    for cand in candidates {
        let p = PathBuf::from(cand);
        if p.is_absolute() {
            if p.is_file() {
                return Some(p);
            }
        } else if let Ok(out) = std::process::Command::new("which").arg(cand).output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return Some(PathBuf::from(s));
                }
            }
        }
    }
    None
}

fn rewrite_ece_app_image_urls(
    html: &str,
    images_dir: &std::path::Path,
    index: &ecengine_core::images::ImageIndex,
) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    let prefixes = [
        "ece-app://localhost/",
        "ece-app://",
        "http://ece-app.localhost/",
        "https://ece-app.localhost/",
    ];

    while !rest.is_empty() {
        let next_match = prefixes
            .iter()
            .filter_map(|p| rest.find(p).map(|idx| (idx, *p)))
            .min_by_key(|(idx, _)| *idx);

        let Some((idx, prefix)) = next_match else {
            out.push_str(rest);
            break;
        };

        out.push_str(&rest[..idx]);
        let after_prefix = &rest[idx + prefix.len()..];
        let end = after_prefix
            .find(|c: char| matches!(c, '"' | '\'' | ')' | '<' | '>' | ' ' | '\n' | '\r' | '\t'))
            .unwrap_or(after_prefix.len());
        let raw_name = &after_prefix[..end];
        let decoded = percent_encoding::percent_decode_str(raw_name).decode_utf8_lossy();

        if let Ok(Some(resolved)) = index.resolve_safe_path(images_dir, &decoded) {
            if let Ok(file_url) = tauri::Url::from_file_path(&resolved) {
                out.push_str(file_url.as_str());
            } else {
                out.push_str(prefix);
                out.push_str(raw_name);
            }
        } else {
            out.push_str(prefix);
            out.push_str(raw_name);
        }

        rest = &after_prefix[end..];
    }
    out
}

#[tauri::command]
pub async fn print_to_pdf(
    app: AppHandle,
    state: State<'_, AppState>,
    suggested_name: String,
    html: String,
) -> Result<Value, String> {
    let Some(browser) = find_headless_chromium_browser() else {
        return Ok(json!({ "success": false, "fallbackToPrint": true }));
    };

    let safe_name: String = suggested_name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    let default_file = format!(
        "{}.pdf",
        if safe_name.trim().is_empty() {
            "TestPaper"
        } else {
            safe_name.trim()
        }
    );

    let mut dialog_builder = app
        .dialog()
        .file()
        .set_title("Save Test Paper as PDF")
        .set_file_name(&default_file)
        .add_filter("PDF Files", &["pdf"]);
    if let Ok(docs) = app.path().document_dir() {
        dialog_builder = dialog_builder.set_directory(docs);
    }

    let Some(dest_path) = dialog_builder
        .blocking_save_file()
        .and_then(file_path_to_pathbuf)
    else {
        return Ok(json!({ "success": false, "canceled": true }));
    };

    let images_dir = state.config.resolve_images_path();
    let rewritten_html = rewrite_ece_app_image_urls(&html, &images_dir, &state.images);

    let tmp_dir = std::env::temp_dir();
    let tmp_html = tmp_dir.join(format!(
        "ecengine_print_{}.html",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    if let Err(e) = tokio::fs::write(&tmp_html, rewritten_html.as_bytes()).await {
        return Ok(err_msg(e));
    }

    let file_url = match tauri::Url::from_file_path(&tmp_html) {
        Ok(u) => u.to_string(),
        Err(_) => format!("file://{}", tmp_html.to_string_lossy()),
    };
    let dest_arg = format!("--print-to-pdf={}", dest_path.to_string_lossy());

    let mut cmd = tokio::process::Command::new(&browser);
    cmd.args([
        "--headless",
        "--disable-gpu",
        "--no-pdf-header-footer",
        "--print-to-pdf-no-header",
        &dest_arg,
        &file_url,
    ])
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x08000000);
    }

    let run_res = tokio::time::timeout(std::time::Duration::from_secs(30), cmd.output()).await;
    let _ = tokio::fs::remove_file(&tmp_html).await;

    match run_res {
        Ok(Ok(output)) if output.status.success() && dest_path.exists() => Ok(ok_empty()),
        Ok(Ok(output)) => {
            let err_txt = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Ok(err_msg(if err_txt.is_empty() {
                format!("PDF renderer exited with status {:?}", output.status.code())
            } else {
                err_txt
            }))
        }
        Ok(Err(e)) => Ok(err_msg(e)),
        Err(_) => Ok(err_msg("PDF export timed out after 30s")),
    }
}

// ── Zoom Management ──────────────────────────────────────────────────────────

#[tauri::command]
pub async fn zoom_get_factor(state: State<'_, AppState>) -> Result<i64, String> {
    let idx = *state.zoom_index.lock().unwrap();
    let factor = ZOOM_STEPS[idx.min(ZOOM_STEPS.len() - 1)];
    Ok((factor * 100.0).round() as i64)
}

#[tauri::command]
pub async fn zoom_step(
    app: AppHandle,
    state: State<'_, AppState>,
    direction: i32,
) -> Result<i64, String> {
    let next_idx = {
        let mut idx = state.zoom_index.lock().unwrap();
        let cur = *idx as i32;
        let clamped = (cur + direction).clamp(0, (ZOOM_STEPS.len() - 1) as i32) as usize;
        *idx = clamped;
        clamped
    };
    let factor = ZOOM_STEPS[next_idx];
    let pct = (factor * 100.0).round() as i64;
    let _ = state.config.set_zoom_index(next_idx);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_zoom(factor);
        let _ = win.emit("zoom:changed", pct);
    }
    Ok(pct)
}

#[tauri::command]
pub async fn zoom_reset(app: AppHandle, state: State<'_, AppState>) -> Result<i64, String> {
    let default_idx = ecengine_core::config::DEFAULT_ZOOM_INDEX;
    {
        let mut idx = state.zoom_index.lock().unwrap();
        *idx = default_idx;
    }
    let factor = ZOOM_STEPS[default_idx];
    let pct = (factor * 100.0).round() as i64;
    let _ = state.config.set_zoom_index(default_idx);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_zoom(factor);
        let _ = win.emit("zoom:changed", pct);
    }
    Ok(pct)
}
