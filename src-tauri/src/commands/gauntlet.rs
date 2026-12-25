use crate::commands::{wrap_data, wrap_unit};
use crate::state::AppState;
use ecengine_core::gauntlet::{
    self, ExcludedQuestionsOptions, GauntletRunInput, GetQuestionsInput, PoolSizesOptions,
};
use serde::Deserialize;
use serde_json::Value;
use tauri::State;

#[tauri::command]
pub async fn gauntlet_get_pool_sizes(
    state: State<'_, AppState>,
    payload: Option<PoolSizesOptions>,
) -> Result<Value, String> {
    let opts = payload.unwrap_or_default();
    Ok(wrap_data(
        state.db.call(move |c| gauntlet::get_pool_sizes(c, &opts)).await,
    ))
}

#[tauri::command]
pub async fn gauntlet_get_questions(
    state: State<'_, AppState>,
    payload: GetQuestionsInput,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| {
                let scope = payload.scope.as_deref().unwrap_or("all");
                let mut rows = Vec::new();
                for sc in &payload.counts {
                    let mut batch = gauntlet::sample_questions(
                        c,
                        &sc.subject,
                        sc.count,
                        &payload.exclude_ids,
                        payload.allow_solutions,
                        payload.tos_topic_id.as_deref(),
                        payload.tos_topic_ids.as_deref(),
                        scope,
                    )?;
                    rows.append(&mut batch);
                }
                Ok(rows)
            })
            .await,
    ))
}

#[tauri::command]
pub async fn gauntlet_get_ratings(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| gauntlet::get_ratings(c)).await,
    ))
}

#[tauri::command]
pub async fn gauntlet_save_run(
    state: State<'_, AppState>,
    payload: GauntletRunInput,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state.db.call(move |c| gauntlet::save_run(c, &payload)).await,
    ))
}

#[derive(Deserialize, Default)]
pub struct GetRunsPayload {
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[tauri::command]
pub async fn gauntlet_get_runs(
    state: State<'_, AppState>,
    payload: Option<GetRunsPayload>,
) -> Result<Value, String> {
    let p = payload.unwrap_or_default();
    let limit = p.limit.unwrap_or(50).clamp(1, 200);
    let offset = p.offset.unwrap_or(0).max(0);
    Ok(wrap_data(
        state.db.call(move |c| gauntlet::get_runs(c, limit, offset)).await,
    ))
}

#[tauri::command]
pub async fn gauntlet_get_run_answers(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(move |c| gauntlet::get_run_answers(c, &run_id)).await,
    ))
}

#[tauri::command]
pub async fn gauntlet_get_bests(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| gauntlet::get_bests(c)).await,
    ))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WeakTopicsPayload {
    pub subject: Option<String>,
    pub limit: Option<i64>,
    pub mode: Option<String>,
    pub sort_by: Option<String>,
    pub scope: Option<String>,
}

#[tauri::command]
pub async fn gauntlet_get_weak_tos_topics(
    state: State<'_, AppState>,
    payload: Option<WeakTopicsPayload>,
) -> Result<Value, String> {
    let p = payload.unwrap_or_default();
    let limit = p.limit.unwrap_or(5);
    let sort_by = p.sort_by.unwrap_or_else(|| "accuracy".to_string());
    let scope = p.scope.unwrap_or_else(|| "gauntlet".to_string());
    Ok(wrap_data(
        state
            .db
            .call(move |c| {
                gauntlet::get_weak_tos_topics(
                    c,
                    p.subject.as_deref(),
                    limit,
                    p.mode.as_deref(),
                    &sort_by,
                    &scope,
                )
            })
            .await,
    ))
}

#[tauri::command]
pub async fn gauntlet_reward_review_elo(
    state: State<'_, AppState>,
    subject: String,
    count: Option<i64>,
) -> Result<Value, String> {
    let n = count.unwrap_or(1).max(1);
    Ok(wrap_data(
        state
            .db
            .call(move |c| gauntlet::reward_review_elo(c, &subject, n))
            .await,
    ))
}

#[tauri::command]
pub async fn gauntlet_get_pace_stats(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| gauntlet::get_pace_stats(c)).await,
    ))
}

#[tauri::command]
pub async fn gauntlet_reset_ratings(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_unit(
        state.db.call(|c| gauntlet::reset_ratings(c)).await,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlagPayload {
    pub card_id: String,
    pub reason: Option<String>,
}

#[tauri::command]
pub async fn gauntlet_flag_question(
    state: State<'_, AppState>,
    payload: FlagPayload,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state
            .db
            .call(move |c| gauntlet::flag_question(c, &payload.card_id, payload.reason.as_deref()))
            .await,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnflagPayload {
    pub card_id: String,
}

#[tauri::command]
pub async fn gauntlet_unflag_question(
    state: State<'_, AppState>,
    payload: UnflagPayload,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state
            .db
            .call(move |c| gauntlet::unflag_question(c, &payload.card_id))
            .await,
    ))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GetFlaggedPayload {
    pub card_ids: Option<Vec<String>>,
}

#[tauri::command]
pub async fn gauntlet_get_flagged_questions(
    state: State<'_, AppState>,
    payload: Option<GetFlaggedPayload>,
) -> Result<Value, String> {
    let ids = payload.and_then(|p| p.card_ids);
    Ok(wrap_data(
        state
            .db
            .call(move |c| gauntlet::get_flagged_questions(c, ids.as_deref()))
            .await,
    ))
}

#[tauri::command]
pub async fn gauntlet_get_eda_stats(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| gauntlet::get_gauntlet_eda_stats(c)).await,
    ))
}

#[tauri::command]
pub async fn gauntlet_get_excluded_questions(
    state: State<'_, AppState>,
    payload: Option<ExcludedQuestionsOptions>,
) -> Result<Value, String> {
    let opts = payload.unwrap_or_default();
    Ok(wrap_data(
        state
            .db
            .call(move |c| gauntlet::get_excluded_gauntlet_questions(c, &opts))
            .await,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReinsertPayload {
    pub card_ids: Vec<String>,
}

#[tauri::command]
pub async fn gauntlet_reinsert_questions(
    state: State<'_, AppState>,
    payload: ReinsertPayload,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state
            .db
            .call(move |c| gauntlet::reinsert_questions(c, &payload.card_ids))
            .await,
    ))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TopicAccuracyPayload {
    pub subject: Option<String>,
    pub scope: Option<String>,
    pub sort_by: Option<String>,
}

#[tauri::command]
pub async fn gauntlet_get_topic_accuracy_stats(
    state: State<'_, AppState>,
    payload: Option<TopicAccuracyPayload>,
) -> Result<Value, String> {
    let p = payload.unwrap_or_default();
    let scope = p.scope.unwrap_or_else(|| "gauntlet".to_string());
    let sort_by = p.sort_by.unwrap_or_else(|| "code".to_string());
    Ok(wrap_data(
        state
            .db
            .call(move |c| {
                gauntlet::get_tos_topic_performance_stats(
                    c,
                    p.subject.as_deref(),
                    &scope,
                    &sort_by,
                )
            })
            .await,
    ))
}
