use crate::commands::{err_msg, ok_data, wrap_data, wrap_unit};
use crate::state::AppState;
use ecengine_core::db::get_cards_with_progress;
use ecengine_core::decks::{
    self, AddDeckPayload, FolderOrderItem, FolderReorderItem, TosTopicUpdate, UpdateDeckPayload,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::State;

#[tauri::command]
pub async fn decks_get_topics(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(state.db.call(|c| decks::get_topics(c)).await))
}

#[tauri::command]
pub async fn decks_get_cards_by_topic(
    state: State<'_, AppState>,
    topic_id: String,
) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(move |c| decks::get_cards_by_topic(c, &topic_id)).await,
    ))
}

#[tauri::command]
pub async fn decks_add_deck_with_cards(
    state: State<'_, AppState>,
    payload: AddDeckPayload,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state.db.call(move |c| decks::add_deck_with_cards(c, &payload)).await,
    ))
}

#[tauri::command]
pub async fn decks_delete_topic(
    state: State<'_, AppState>,
    topic_id: String,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state.db.call(move |c| decks::delete_topic(c, &topic_id)).await,
    ))
}

#[tauri::command]
pub async fn data_get_cards(
    state: State<'_, AppState>,
    topic_id: Option<String>,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| decks::get_cards_random(c, topic_id.as_deref()))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_progress(
    state: State<'_, AppState>,
    card_id: String,
) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(move |c| decks::get_progress(c, &card_id)).await,
    ))
}

#[tauri::command]
pub async fn data_get_all_cards_by_topic(
    state: State<'_, AppState>,
    topic_id: String,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| decks::get_all_cards_by_topic(c, &topic_id))
            .await,
    ))
}

#[tauri::command]
pub async fn data_get_cards_with_progress(
    state: State<'_, AppState>,
    topic_id: String,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| get_cards_with_progress(c, &topic_id, false))
            .await,
    ))
}

#[tauri::command]
pub async fn decks_get_topics_with_card_counts(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| decks::get_topics_with_card_counts(c)).await,
    ))
}

#[tauri::command]
pub async fn decks_get_formula_topics(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| decks::get_formula_topics(c)).await,
    ))
}

#[tauri::command]
pub async fn decks_get_formula_mastery(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| decks::get_formula_mastery(c)).await,
    ))
}

#[tauri::command]
pub async fn decks_get_bookmark_counts_by_topic(
    state: State<'_, AppState>,
    card_ids: Vec<String>,
) -> Result<Value, String> {
    Ok(wrap_data(
        state
            .db
            .call(move |c| decks::get_bookmark_counts_by_topic(c, &card_ids))
            .await,
    ))
}

#[tauri::command]
pub async fn decks_update_deck_with_cards(
    state: State<'_, AppState>,
    payload: UpdateDeckPayload,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state.db.call(move |c| decks::update_deck_with_cards(c, &payload)).await,
    ))
}

#[tauri::command]
pub async fn decks_batch_update_card_tos_topic(
    state: State<'_, AppState>,
    updates: Vec<TosTopicUpdate>,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state
            .db
            .call(move |c| decks::batch_update_card_tos_topic(c, &updates))
            .await,
    ))
}

#[tauri::command]
pub async fn decks_get_untagged_cards(state: State<'_, AppState>) -> Result<Value, String> {
    Ok(wrap_data(
        state.db.call(|c| decks::get_untagged_cards(c)).await,
    ))
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClassifyDbPayload {
    pub deck_id: Option<String>,
    pub card_type: Option<String>,
}

#[tauri::command]
pub async fn decks_classify_database_tos(
    state: State<'_, AppState>,
    payload: Option<ClassifyDbPayload>,
) -> Result<Value, String> {
    let p = payload.unwrap_or_default();
    let db_path = state
        .db
        .path()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| state.config.resolve_db_path());
    Ok(wrap_data(
        decks::classify_database_tos(
            &state.script_path,
            &db_path,
            p.deck_id.as_deref(),
            p.card_type.as_deref(),
        )
        .await,
    ))
}

#[tauri::command]
pub async fn decks_classify_cards_batch(
    state: State<'_, AppState>,
    cards: Value,
) -> Result<Value, String> {
    Ok(wrap_data(
        decks::classify_cards_batch(&state.script_path, &cards).await,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderOrderPayload {
    pub folder_orders: Vec<FolderOrderItem>,
}

#[tauri::command]
pub async fn decks_update_folder_order(
    state: State<'_, AppState>,
    payload: FolderOrderPayload,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state
            .db
            .call(move |c| decks::update_folder_order(c, &payload.folder_orders))
            .await,
    ))
}

#[tauri::command]
pub async fn decks_toggle_favorite(
    state: State<'_, AppState>,
    topic_id: String,
) -> Result<Value, String> {
    match state.db.call(move |c| decks::toggle_favorite(c, &topic_id)).await {
        Ok(is_fav) => Ok(json!({ "success": true, "isFavorite": is_fav })),
        Err(e) => Ok(err_msg(e)),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetFavoritePayload {
    pub topic_id: String,
    pub is_favorite: bool,
}

#[tauri::command]
pub async fn decks_set_favorite(
    state: State<'_, AppState>,
    payload: SetFavoritePayload,
) -> Result<Value, String> {
    match state
        .db
        .call(move |c| decks::set_favorite(c, &payload.topic_id, payload.is_favorite))
        .await
    {
        Ok(is_fav) => Ok(json!({ "success": true, "isFavorite": is_fav })),
        Err(e) => Ok(err_msg(e)),
    }
}

#[tauri::command]
pub async fn decks_delete_tag(state: State<'_, AppState>, tag: String) -> Result<Value, String> {
    match state.db.call(move |c| decks::delete_tag(c, &tag)).await {
        Ok(affected) => Ok(json!({ "success": true, "affectedTopics": affected })),
        Err(e) => Ok(err_msg(e)),
    }
}

#[derive(Deserialize, Default)]
pub struct ScopePayload {
    pub scope: Option<String>,
}

#[tauri::command]
pub async fn folders_get_all(
    state: State<'_, AppState>,
    payload: Option<ScopePayload>,
) -> Result<Value, String> {
    let scope = payload
        .and_then(|p| p.scope)
        .unwrap_or_else(|| "study".to_string());
    Ok(wrap_data(
        state.db.call(move |c| decks::get_folders(c, &scope)).await,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderCreatePayload {
    pub name: String,
    pub parent_id: Option<String>,
    pub scope: Option<String>,
}

#[tauri::command]
pub async fn folders_create(
    state: State<'_, AppState>,
    payload: FolderCreatePayload,
) -> Result<Value, String> {
    let scope = payload.scope.unwrap_or_else(|| "study".to_string());
    Ok(wrap_data(
        state
            .db
            .call(move |c| {
                decks::create_folder(c, &payload.name, payload.parent_id.as_deref(), &scope)
            })
            .await,
    ))
}

#[tauri::command]
pub async fn folders_delete(
    state: State<'_, AppState>,
    payload: Value,
) -> Result<Value, String> {
    let (folder_id, scope) = if let Some(s) = payload.as_str() {
        (s.to_string(), "study".to_string())
    } else if let Some(obj) = payload.as_object() {
        let fid = obj
            .get("folderId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let sc = obj
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or("study")
            .to_string();
        (fid, sc)
    } else {
        return Ok(err_msg("Invalid folder delete payload"));
    };
    Ok(wrap_unit(
        state
            .db
            .call(move |c| decks::delete_folder(c, &folder_id, &scope))
            .await,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSetParentPayload {
    pub folder_id: String,
    pub parent_id: Option<String>,
    pub scope: Option<String>,
}

#[tauri::command]
pub async fn folders_set_parent(
    state: State<'_, AppState>,
    payload: FolderSetParentPayload,
) -> Result<Value, String> {
    let scope = payload.scope.unwrap_or_else(|| "study".to_string());
    Ok(wrap_unit(
        state
            .db
            .call(move |c| {
                decks::set_folder_parent(c, &payload.folder_id, payload.parent_id.as_deref(), &scope)
            })
            .await,
    ))
}

#[derive(Deserialize)]
pub struct FolderReorderPayload {
    pub orders: Vec<FolderReorderItem>,
}

#[tauri::command]
pub async fn folders_reorder(
    state: State<'_, AppState>,
    payload: FolderReorderPayload,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state
            .db
            .call(move |c| decks::reorder_folders(c, &payload.orders))
            .await,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRenamePayload {
    pub folder_id: String,
    pub new_name: String,
}

#[tauri::command]
pub async fn folders_rename(
    state: State<'_, AppState>,
    payload: FolderRenamePayload,
) -> Result<Value, String> {
    Ok(wrap_unit(
        state
            .db
            .call(move |c| decks::rename_folder(c, &payload.folder_id, &payload.new_name))
            .await,
    ))
}

// Re-export ok_data so compiler doesn't warn if unused
#[allow(dead_code)]
fn _keep_ok_data() -> Value {
    ok_data(true)
}
