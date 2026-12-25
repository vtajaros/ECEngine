use crate::commands::{ok_data, wrap_data, wrap_unit};
use crate::state::AppState;
use ecengine_core::analytics::{self, GetCardsByTosTopicInput};
use ecengine_core::db::{get_cards_with_progress, get_flashcard_schedule};
use ecengine_core::progress::{
    self, RecordActivityInput, RecordCardResultInput, SaveExamSessionInput, SaveProgressInput,
};
use ecengine_core::stats;
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::State;

// ── Progress ─────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
pub struct RecordBatchPayload {
    pub results: Vec<RecordCardResultInput>,
}

#[tauri::command]
pub async fn data_record_card_results_batch(
    state: State<'_, AppState>,
    payload: RecordBatchPayload,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state
            .db
            .call(move |c| progress::record_card_results_batch(c, &payload.results))
            .await,
    ))
}

#[tauri::command]
pub async fn data_record_card_result(
    state: State<'_, AppState>,
    payload: RecordCardResultInput,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state
            .db
            .call(move |c| progress::record_card_result(c, &payload))
            .await,
    ))
}

#[tauri::command]
pub async fn data_save_progress(
    state: State<'_, AppState>,
    payload: SaveProgressInput,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state.db.call(move |c| progress::save_progress(c, &payload)).await,
    ))
}

#[tauri::command]
pub async fn data_record_activity(
    state: State<'_, AppState>,
    payload: RecordActivityInput,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state.db.call(move |c| progress::record_activity(c, &payload)).await,
    ))
}

#[tauri::command]
pub async fn data_update_time_spent(
    state: State<'_, AppState>,
    today: String,
    minutes: f64,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state
            .db
            .call(move |c| progress::update_time_spent(c, &today, minutes))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_activity_history(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| progress::get_activity_history(c)).await,
    ))
}

#[tauri::command]
pub async fn data_get_cards_prioritized(
    state: State<'_, AppState>,
    topic_id: String,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| get_cards_with_progress(c, &topic_id, true))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_due_cards(
    state: State<'_, AppState>,
    topic_id: String,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| get_cards_with_progress(c, &topic_id, true))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_due_card_count(
    state: State<'_, AppState>,
    topic_id: String,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| progress::get_due_card_count(c, &topic_id))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_flashcard_schedule(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| get_flashcard_schedule(c, None)).await,
    ))
}

#[tauri::command]
pub async fn data_save_exam_session(
    state: State<'_, AppState>,
    payload: SaveExamSessionInput,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| {
                let id = progress::save_exam_session(c, &payload)?;
                Ok(json!({ "id": id }))
            })
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_exam_sessions(
    state: State<'_, AppState>,
    limit: Option<i64>,
) -> Result<Value, String> {
    let lim = limit.unwrap_or(100);
    Ok(wrap_data(
        state.db.call(move |c| progress::get_exam_sessions(c, lim)).await,
    ))
}

#[tauri::command]
pub async fn data_delete_exam_session(
    state: State<'_, AppState>,
    id: String,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state.db.call(move |c| progress::delete_exam_session(c, &id)).await,
    ))
}

#[tauri::command]
pub async fn data_clear_exam_sessions(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_unit(
        state.db.call(|c| progress::clear_exam_sessions(c)).await,
    ))
}

// ── Stats ────────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn data_get_accuracy_trend_all(
    state: State<'_, AppState>,
    lookback_or_start: Option<Value>,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| stats::get_accuracy_trend_all(c, lookback_or_start.as_ref()))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_accuracy_trend_subject(
    state: State<'_, AppState>,
    full_subject: String,
    lookback_or_start: Option<Value>,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| {
                stats::get_accuracy_trend_subject(c, &full_subject, lookback_or_start.as_ref())
            })
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_dashboard_stats(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| stats::get_dashboard_stats(c)).await,
    ))
}

#[tauri::command]
pub async fn data_get_subject_breakdown(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| stats::get_subject_breakdown(c)).await,
    ))
}

#[tauri::command]
pub async fn data_get_subject_progress(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| stats::get_subject_progress(c)).await,
    ))
}

#[tauri::command]
pub async fn data_get_global_stats(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| stats::get_global_stats(c)).await,
    ))
}

// ── Analytics ────────────────────────────────────────────────────────────────

#[tauri::command]
pub async fn data_get_content_coverage(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| analytics::get_content_coverage(c)).await,
    ))
}

#[tauri::command]
pub async fn data_get_tos_coverage_matrix(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| analytics::get_tos_coverage_matrix(c)).await,
    ))
}

#[tauri::command]
pub async fn data_get_cards_by_tos_topic(
    state: State<'_, AppState>,
    payload: Option<GetCardsByTosTopicInput>,
) -> Result<Value, String> {
    let p = payload.unwrap_or_default();
    Ok(wrap_data(
        state
            .db
            .call(move |c| analytics::get_cards_by_tos_topic(c, &p))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_question_length_distribution(
    state: State<'_, AppState>,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(|c| analytics::get_question_length_distribution(c))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_answer_position_counts(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(|c| analytics::get_answer_position_counts(c))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_answer_position_by_subject(
    state: State<'_, AppState>,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(|c| analytics::get_answer_position_by_subject(c))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_response_time_distribution(
    state: State<'_, AppState>,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(|c| analytics::get_response_time_distribution(c))
            .await,
    ))
}

#[allow(dead_code)]
fn _keep_ok() -> Value {
    ok_data(true)
}
