use crate::db::{delete_cards_with_progress, rename_folder as db_rename_folder, resolve_or_create_folder_id};
use crate::error::{CoreError, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use uuid::Uuid;

const VALID_CARD_TYPES: [&str; 4] = ["flashcard", "mcq", "formula", "concept"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopicRow {
    pub id: String,
    pub name: String,
    pub subject: String,
    pub description: Option<String>,
    pub parent_id: Option<String>,
    pub order_index: Option<i64>,
    pub tags: Option<String>,
    pub created_at: Option<i64>,
    pub folder_name: Option<String>,
    pub folder_id: Option<String>,
    pub is_favorite: Option<i64>,
    pub default_tos_topic_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardRow {
    pub id: String,
    pub topic_id: String,
    #[serde(rename = "type")]
    pub card_type: String,
    pub data: String,
    pub difficulty: Option<String>,
    pub tags: Option<String>,
    pub is_custom: Option<i64>,
    pub order_index: Option<i64>,
    pub created_at: Option<i64>,
    pub tos_topic_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardWithBasicProgress {
    pub id: String,
    pub topic_id: String,
    #[serde(rename = "type")]
    pub card_type: String,
    pub data: String,
    pub difficulty: Option<String>,
    pub tags: Option<String>,
    pub is_custom: Option<i64>,
    pub order_index: Option<i64>,
    pub created_at: Option<i64>,
    pub tos_topic_id: Option<String>,
    pub ease_factor: Option<f64>,
    pub interval: Option<i64>,
    pub repetitions: Option<i64>,
    pub next_review: Option<String>,
    pub last_reviewed: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BasicProgressRow {
    pub repetitions: Option<i64>,
    pub interval: Option<i64>,
    pub ease_factor: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopicWithCount {
    pub id: String,
    pub name: String,
    pub subject: String,
    pub description: Option<String>,
    pub created_at: Option<i64>,
    pub tags: Option<String>,
    pub folder_name: Option<String>,
    pub folder_id: Option<String>,
    pub order_index: Option<i64>,
    pub is_favorite: Option<i64>,
    pub card_count: i64,
    pub types: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FormulaMasteryRow {
    pub topic_id: String,
    pub mastery: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UntaggedCardRow {
    pub id: String,
    pub data: String,
    #[serde(rename = "type")]
    pub card_type: String,
    pub subject: String,
    pub topic_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardInput {
    pub id: String,
    #[serde(rename = "type")]
    pub card_type: String,
    pub data: String,
    pub is_custom: Option<i64>,
    #[serde(rename = "isNew")]
    pub is_new: Option<bool>,
    pub tos_topic_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddDeckPayload {
    pub topic_id: String,
    pub name: String,
    pub subject: String,
    pub description: String,
    pub tags: String,
    pub folder_name: String,
    pub folder_id: Option<String>,
    pub scope: Option<String>,
    pub default_tos_topic_id: Option<String>,
    pub cards: Vec<CardInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDeckPayload {
    pub deck_id: String,
    pub title: String,
    pub subject: String,
    pub description: String,
    pub tags: String,
    pub folder_name: String,
    pub folder_id: Option<String>,
    pub scope: Option<String>,
    pub default_tos_topic_id: Option<String>,
    pub cards: Vec<CardInput>,
    pub deleted_card_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TosTopicUpdate {
    pub id: String,
    pub tos_topic_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderOrderItem {
    pub folder_name: String,
    pub order_index: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderRow {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub order_index: i64,
    pub deck_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatedFolder {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub order_index: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderReorderItem {
    pub id: String,
    pub order_index: i64,
}

fn validate_card_input(card: &CardInput) -> Result<()> {
    if card.id.is_empty() {
        return Err(CoreError::Validation("Card id cannot be empty".into()));
    }
    if !VALID_CARD_TYPES.contains(&card.card_type.as_str()) {
        return Err(CoreError::Validation(format!(
            "Invalid card type: {}",
            card.card_type
        )));
    }
    if card.data.is_empty() {
        return Err(CoreError::Validation("Card data cannot be empty".into()));
    }
    Ok(())
}

pub fn get_topics(conn: &Connection) -> Result<Vec<TopicRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, subject, description, parent_id, order_index, tags, created_at, folder_name, folder_id, is_favorite, default_tos_topic_id FROM topics",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TopicRow {
            id: r.get(0)?,
            name: r.get(1)?,
            subject: r.get(2)?,
            description: r.get(3)?,
            parent_id: r.get(4)?,
            order_index: r.get(5)?,
            tags: r.get(6)?,
            created_at: r.get(7)?,
            folder_name: r.get(8)?,
            folder_id: r.get(9)?,
            is_favorite: r.get(10)?,
            default_tos_topic_id: r.get(11)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn get_cards_by_topic(conn: &Connection, topic_id: &str) -> Result<Vec<CardRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, topic_id, type, data, difficulty, tags, is_custom, order_index, created_at, tos_topic_id FROM cards WHERE topic_id = ?",
    )?;
    let rows = stmt.query_map(params![topic_id], |r| {
        Ok(CardRow {
            id: r.get(0)?,
            topic_id: r.get(1)?,
            card_type: r.get(2)?,
            data: r.get(3)?,
            difficulty: r.get(4)?,
            tags: r.get(5)?,
            is_custom: r.get(6)?,
            order_index: r.get(7)?,
            created_at: r.get(8)?,
            tos_topic_id: r.get(9)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn get_all_cards_by_topic(conn: &Connection, topic_id: &str) -> Result<Vec<CardRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, topic_id, type, data, difficulty, tags, is_custom, order_index, created_at, tos_topic_id
         FROM cards WHERE topic_id = ? ORDER BY order_index ASC, created_at ASC",
    )?;
    let rows = stmt.query_map(params![topic_id], |r| {
        Ok(CardRow {
            id: r.get(0)?,
            topic_id: r.get(1)?,
            card_type: r.get(2)?,
            data: r.get(3)?,
            difficulty: r.get(4)?,
            tags: r.get(5)?,
            is_custom: r.get(6)?,
            order_index: r.get(7)?,
            created_at: r.get(8)?,
            tos_topic_id: r.get(9)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn get_cards_random(conn: &Connection, topic_id: Option<&str>) -> Result<Vec<CardWithBasicProgress>> {
    let mut sql = String::from(
        "SELECT c.id, c.topic_id, c.type, c.data, c.difficulty, c.tags, c.is_custom, c.order_index, c.created_at, c.tos_topic_id,
                p.ease_factor, p.interval, p.repetitions, p.next_review, p.last_reviewed
         FROM cards c
         LEFT JOIN progress p ON c.id = p.card_id
         WHERE 1=1",
    );
    if topic_id.is_some() {
        sql.push_str(" AND c.topic_id = ?");
    }
    sql.push_str(" ORDER BY RANDOM()");

    let mut stmt = conn.prepare(&sql)?;
    let mapper = |r: &rusqlite::Row<'_>| {
        Ok(CardWithBasicProgress {
            id: r.get(0)?,
            topic_id: r.get(1)?,
            card_type: r.get(2)?,
            data: r.get(3)?,
            difficulty: r.get(4)?,
            tags: r.get(5)?,
            is_custom: r.get(6)?,
            order_index: r.get(7)?,
            created_at: r.get(8)?,
            tos_topic_id: r.get(9)?,
            ease_factor: r.get(10)?,
            interval: r.get(11)?,
            repetitions: r.get(12)?,
            next_review: r.get(13)?,
            last_reviewed: r.get(14)?,
        })
    };

    let rows = match topic_id {
        Some(tid) => stmt.query_map(params![tid], mapper)?.collect::<std::result::Result<Vec<_>, _>>()?,
        None => stmt.query_map([], mapper)?.collect::<std::result::Result<Vec<_>, _>>()?,
    };
    Ok(rows)
}

pub fn get_progress(conn: &Connection, card_id: &str) -> Result<Vec<BasicProgressRow>> {
    let mut stmt = conn.prepare("SELECT repetitions, interval, ease_factor FROM progress WHERE card_id = ?")?;
    let rows = stmt.query_map(params![card_id], |r| {
        Ok(BasicProgressRow {
            repetitions: r.get(0)?,
            interval: r.get(1)?,
            ease_factor: r.get(2)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn add_deck_with_cards(conn: &mut Connection, payload: &AddDeckPayload) -> Result<()> {
    if payload.topic_id.is_empty() || payload.name.is_empty() || payload.subject.is_empty() {
        return Err(CoreError::Validation(
            "topicId, name, and subject are required".into(),
        ));
    }
    for card in &payload.cards {
        validate_card_input(card)?;
    }
    let scope = payload.scope.as_deref().unwrap_or("study");
    let tx = conn.transaction()?;
    let final_folder_id = resolve_or_create_folder_id(
        &tx,
        &payload.folder_name,
        payload.folder_id.as_deref(),
        scope,
    )?;
    tx.execute(
        "INSERT INTO topics (id, name, subject, description, tags, folder_name, folder_id, default_tos_topic_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            payload.topic_id,
            payload.name,
            payload.subject,
            payload.description,
            payload.tags,
            payload.folder_name,
            final_folder_id,
            payload.default_tos_topic_id,
        ],
    )?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO cards (id, topic_id, type, data, is_custom, tos_topic_id) VALUES (?, ?, ?, ?, ?, ?)",
        )?;
        for card in &payload.cards {
            stmt.execute(params![
                card.id,
                payload.topic_id,
                card.card_type,
                card.data,
                card.is_custom.unwrap_or(0),
                card.tos_topic_id,
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn delete_topic(conn: &mut Connection, topic_id: &str) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM progress WHERE card_id IN (SELECT id FROM cards WHERE topic_id = ?)",
        params![topic_id],
    )?;
    let _ = tx.execute(
        "DELETE FROM gauntlet_flagged_cards WHERE card_id IN (SELECT id FROM cards WHERE topic_id = ?)",
        params![topic_id],
    );
    let _ = tx.execute(
        "DELETE FROM gauntlet_allowed_cards WHERE card_id IN (SELECT id FROM cards WHERE topic_id = ?)",
        params![topic_id],
    );
    let _ = tx.execute(
        "UPDATE exam_sessions SET topic_id = NULL WHERE topic_id = ?",
        params![topic_id],
    );
    let _ = tx.execute(
        "UPDATE topics SET parent_id = NULL WHERE parent_id = ?",
        params![topic_id],
    );
    tx.execute("DELETE FROM cards WHERE topic_id = ?", params![topic_id])?;
    tx.execute("DELETE FROM topics WHERE id = ?", params![topic_id])?;
    tx.commit()?;
    Ok(())
}

pub fn get_topics_with_card_counts(conn: &Connection) -> Result<Vec<TopicWithCount>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, t.subject, t.description, t.created_at, t.tags, t.folder_name, t.folder_id, t.order_index, t.is_favorite,
                COUNT(c.id) as card_count,
                GROUP_CONCAT(DISTINCT c.type) as types
         FROM topics t LEFT JOIN cards c ON c.topic_id = t.id
         GROUP BY t.id ORDER BY t.name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TopicWithCount {
            id: r.get(0)?,
            name: r.get(1)?,
            subject: r.get(2)?,
            description: r.get(3)?,
            created_at: r.get(4)?,
            tags: r.get(5)?,
            folder_name: r.get(6)?,
            folder_id: r.get(7)?,
            order_index: r.get(8)?,
            is_favorite: r.get(9)?,
            card_count: r.get(10)?,
            types: r.get(11)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn get_formula_topics(conn: &Connection) -> Result<Vec<TopicWithCount>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, t.subject, t.description, t.created_at, t.tags, t.folder_name, t.folder_id, t.order_index, t.is_favorite,
                COUNT(c.id) as card_count,
                GROUP_CONCAT(DISTINCT c.type) as types
         FROM topics t
         INNER JOIN cards c ON c.topic_id = t.id
         GROUP BY t.id
         HAVING COUNT(c.id) > 0
            AND SUM(CASE WHEN c.type = 'formula' THEN 1 ELSE 0 END) = COUNT(c.id)
         ORDER BY t.name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TopicWithCount {
            id: r.get(0)?,
            name: r.get(1)?,
            subject: r.get(2)?,
            description: r.get(3)?,
            created_at: r.get(4)?,
            tags: r.get(5)?,
            folder_name: r.get(6)?,
            folder_id: r.get(7)?,
            order_index: r.get(8)?,
            is_favorite: r.get(9)?,
            card_count: r.get(10)?,
            types: r.get(11)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn get_formula_mastery(conn: &Connection) -> Result<Vec<FormulaMasteryRow>> {
    let mut stmt = conn.prepare(
        "WITH topic_flags AS (
          SELECT topic_id,
                 MAX(CASE WHEN type = 'mcq'       THEN 1 ELSE 0 END) AS has_mcq,
                 MAX(CASE WHEN type = 'flashcard'  THEN 1 ELSE 0 END) AS has_flashcard,
                 COUNT(*)                                              AS total_cards
          FROM   cards
          GROUP  BY topic_id
        ),
        eligible AS (
          SELECT c.topic_id,
                 tf.has_mcq,
                 tf.has_flashcard,
                 c.id        AS card_id,
                 p.correct_count,
                 p.total_count,
                 p.repetitions,
                 p.last_result
          FROM   cards       c
          JOIN   topic_flags tf ON c.topic_id = tf.topic_id
          LEFT   JOIN progress p ON c.id = p.card_id
          WHERE
            (tf.has_mcq = 1 AND c.type = 'mcq')
            OR
            (tf.has_mcq = 0 AND tf.has_flashcard = 1 AND c.type = 'flashcard')
            OR
            (tf.has_mcq = 0 AND tf.has_flashcard = 0 AND c.type NOT IN ('mcq', 'flashcard'))
        )
        SELECT
          topic_id,
          CASE
            WHEN has_mcq = 1 THEN
              CAST(SUM(CASE WHEN last_result = 'correct' THEN 1 ELSE 0 END) AS REAL) / NULLIF(COUNT(*), 0)
            ELSE
              CAST(SUM(CASE WHEN COALESCE(repetitions, 0) >= 2 THEN 1 ELSE 0 END) AS REAL) / NULLIF(COUNT(*), 0)
          END AS mastery
        FROM eligible
        GROUP BY topic_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(FormulaMasteryRow {
            topic_id: r.get(0)?,
            mastery: r.get(1)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn get_bookmark_counts_by_topic(
    conn: &Connection,
    card_ids: &[String],
) -> Result<HashMap<String, i64>> {
    let mut counts: HashMap<String, i64> = HashMap::new();
    if card_ids.is_empty() {
        return Ok(counts);
    }
    for chunk in card_ids.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT topic_id, COUNT(*) as count FROM cards WHERE id IN ({placeholders}) GROUP BY topic_id"
        );
        let mut stmt = conn.prepare(&sql)?;
        let params_iter = rusqlite::params_from_iter(chunk.iter());
        let rows = stmt.query_map(params_iter, |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (tid, cnt) = row?;
            *counts.entry(tid).or_insert(0) += cnt;
        }
    }
    Ok(counts)
}

pub fn update_deck_with_cards(conn: &mut Connection, payload: &UpdateDeckPayload) -> Result<()> {
    if payload.deck_id.is_empty() || payload.title.is_empty() || payload.subject.is_empty() {
        return Err(CoreError::Validation(
            "deckId, title, and subject are required".into(),
        ));
    }
    for card in &payload.cards {
        validate_card_input(card)?;
    }
    let scope = payload.scope.as_deref().unwrap_or("study");
    let tx = conn.transaction()?;
    let final_folder_id = resolve_or_create_folder_id(
        &tx,
        &payload.folder_name,
        payload.folder_id.as_deref(),
        scope,
    )?;
    tx.execute(
        "UPDATE topics SET name = ?, subject = ?, description = ?, tags = ?, folder_name = ?, folder_id = ?, default_tos_topic_id = ? WHERE id = ?",
        params![
            payload.title,
            payload.subject,
            payload.description,
            payload.tags,
            payload.folder_name,
            final_folder_id,
            payload.default_tos_topic_id,
            payload.deck_id,
        ],
    )?;
    {
        let mut insert_card = tx.prepare(
            "INSERT INTO cards (id, topic_id, type, data, difficulty, tags, order_index, tos_topic_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )?;
        let mut update_card = tx.prepare(
            "UPDATE cards SET type = ?, data = ?, order_index = ?, tos_topic_id = ? WHERE id = ? AND topic_id = ?",
        )?;
        for (i, card) in payload.cards.iter().enumerate() {
            if card.is_new.unwrap_or(false) {
                insert_card.execute(params![
                    Uuid::new_v4().to_string(),
                    payload.deck_id,
                    card.card_type,
                    card.data,
                    "medium",
                    "[]",
                    i as i64,
                    card.tos_topic_id,
                ])?;
            } else {
                update_card.execute(params![
                    card.card_type,
                    card.data,
                    i as i64,
                    card.tos_topic_id,
                    card.id,
                    payload.deck_id,
                ])?;
            }
        }
    }
    if !payload.deleted_card_ids.is_empty() {
        let owned_deletes: Vec<String> = {
            let mut st = tx.prepare("SELECT id FROM cards WHERE topic_id = ? AND id = ?")?;
            let mut out = Vec::new();
            for cid in &payload.deleted_card_ids {
                if st.query_row(params![payload.deck_id, cid], |r| r.get::<_, String>(0)).optional()?.is_some() {
                    out.push(cid.clone());
                }
            }
            out
        };
        delete_cards_with_progress(&tx, &owned_deletes)?;
    }
    tx.commit()?;
    Ok(())
}

pub fn batch_update_card_tos_topic(conn: &mut Connection, updates: &[TosTopicUpdate]) -> Result<()> {
    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare("UPDATE cards SET tos_topic_id = ? WHERE id = ?")?;
        for item in updates {
            stmt.execute(params![item.tos_topic_id, item.id])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn get_untagged_cards(conn: &Connection) -> Result<Vec<UntaggedCardRow>> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.data, c.type, t.subject, t.name as topic_name
         FROM cards c
         JOIN topics t ON c.topic_id = t.id
         WHERE c.tos_topic_id IS NULL OR c.tos_topic_id = ''",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(UntaggedCardRow {
            id: r.get(0)?,
            data: r.get(1)?,
            card_type: r.get(2)?,
            subject: r.get(3)?,
            topic_name: r.get(4)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn update_folder_order(conn: &mut Connection, orders: &[FolderOrderItem]) -> Result<()> {
    let tx = conn.transaction()?;
    for item in orders {
        if let Some(fid) = resolve_or_create_folder_id(&tx, &item.folder_name, None, "study")? {
            tx.execute(
                "UPDATE folders SET order_index = ? WHERE id = ?",
                params![item.order_index, fid],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn toggle_favorite(conn: &Connection, topic_id: &str) -> Result<bool> {
    if topic_id.is_empty() {
        return Err(CoreError::Validation("Invalid topicId".into()));
    }
    let current: Option<i64> = conn
        .query_row(
            "SELECT is_favorite FROM topics WHERE id = ?",
            params![topic_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(val) = current else {
        return Err(CoreError::NotFound("Topic not found".into()));
    };
    let next = if val != 0 { 0 } else { 1 };
    conn.execute(
        "UPDATE topics SET is_favorite = ? WHERE id = ?",
        params![next, topic_id],
    )?;
    Ok(next == 1)
}

pub fn set_favorite(conn: &Connection, topic_id: &str, is_favorite: bool) -> Result<bool> {
    if topic_id.is_empty() {
        return Err(CoreError::Validation("Invalid topicId".into()));
    }
    let val = i32::from(is_favorite);
    conn.execute(
        "UPDATE topics SET is_favorite = ? WHERE id = ?",
        params![val, topic_id],
    )?;
    Ok(is_favorite)
}

pub fn delete_tag(conn: &mut Connection, tag_to_delete: &str) -> Result<usize> {
    if tag_to_delete.is_empty() {
        return Err(CoreError::Validation("Invalid tag".into()));
    }
    let target = tag_to_delete.trim().to_lowercase();
    let topic_rows: Vec<(String, Option<String>)> = {
        let mut stmt = conn.prepare("SELECT id, tags FROM topics")?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows
    };
    let card_rows: Vec<(String, String)> = {
        let mut stmt = conn.prepare(
            "SELECT id, tags FROM cards WHERE tags IS NOT NULL AND tags != '' AND tags != '[]'",
        )?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows
    };

    let tx = conn.transaction()?;
    let mut affected_topics = 0usize;

    for (id, raw_tags) in topic_rows {
        let Some(raw) = raw_tags else { continue };
        let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let next: Vec<Value> = arr
            .iter()
            .filter(|v| {
                v.as_str()
                    .map(|s| s.trim().to_lowercase() != target)
                    .unwrap_or(true)
            })
            .cloned()
            .collect();
        if next.len() != arr.len() {
            tx.execute(
                "UPDATE topics SET tags = ? WHERE id = ?",
                params![serde_json::to_string(&next)?, id],
            )?;
            affected_topics += 1;
        }
    }

    for (id, raw) in card_rows {
        let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&raw) else {
            continue;
        };
        let next: Vec<Value> = arr
            .iter()
            .filter(|v| {
                v.as_str()
                    .map(|s| s.trim().to_lowercase() != target)
                    .unwrap_or(true)
            })
            .cloned()
            .collect();
        if next.len() != arr.len() {
            tx.execute(
                "UPDATE cards SET tags = ? WHERE id = ?",
                params![serde_json::to_string(&next)?, id],
            )?;
        }
    }

    tx.commit()?;
    Ok(affected_topics)
}

// ── Folders ──────────────────────────────────────────────────────────────────

pub fn get_folders(conn: &Connection, scope: &str) -> Result<Vec<FolderRow>> {
    let mut stmt = conn.prepare(
        "SELECT f.id, f.name, f.parent_id, COALESCE(f.order_index, 0), COUNT(t.id) AS deck_count
         FROM folders f
         LEFT JOIN topics t ON (t.folder_id = f.id OR (t.folder_id IS NULL AND t.folder_name = f.name))
         WHERE f.scope = ?
         GROUP BY f.id
         ORDER BY f.order_index ASC, f.name ASC",
    )?;
    let rows = stmt.query_map(params![scope], |r| {
        Ok(FolderRow {
            id: r.get(0)?,
            name: r.get(1)?,
            parent_id: r.get(2)?,
            order_index: r.get(3)?,
            deck_count: r.get(4)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn create_folder(
    conn: &Connection,
    name: &str,
    parent_id: Option<&str>,
    scope: &str,
) -> Result<CreatedFolder> {
    if name.is_empty() {
        return Err(CoreError::Validation("Folder name cannot be empty".into()));
    }
    let id = Uuid::new_v4().to_string();
    let max_order: i64 = conn.query_row(
        "SELECT COALESCE(MAX(order_index), -1) FROM folders WHERE parent_id IS ? AND scope = ?",
        params![parent_id, scope],
        |r| r.get(0),
    )?;
    let next_order = max_order + 1;
    conn.execute(
        "INSERT INTO folders (id, name, parent_id, order_index, scope) VALUES (?, ?, ?, ?, ?)",
        params![id, name, parent_id, next_order, scope],
    )?;
    Ok(CreatedFolder {
        id,
        name: name.to_string(),
        parent_id: parent_id.map(str::to_string),
        order_index: next_order,
    })
}

pub fn delete_folder(conn: &mut Connection, folder_id: &str, scope: &str) -> Result<()> {
    if folder_id.is_empty() {
        return Err(CoreError::Validation("folderId required".into()));
    }
    let target_name: Option<String> = conn
        .query_row(
            "SELECT name FROM folders WHERE id = ?",
            params![folder_id],
            |r| r.get(0),
        )
        .optional()?;
    if target_name.as_deref() == Some("Uncategorized") {
        return Err(CoreError::Validation(
            "Cannot delete the Uncategorized folder.".into(),
        ));
    }

    let tx = conn.transaction()?;
    let folder_parent: Option<Option<String>> = tx
        .query_row(
            "SELECT parent_id FROM folders WHERE id = ? AND scope = ?",
            params![folder_id, scope],
            |r| r.get(0),
        )
        .optional()?;
    let Some(parent_id) = folder_parent else {
        tx.commit()?;
        return Ok(());
    };

    if let Some(pid) = parent_id {
        tx.execute(
            "UPDATE folders SET parent_id = ? WHERE parent_id = ?",
            params![pid, folder_id],
        )?;
        let parent_name: Option<String> = tx
            .query_row("SELECT name FROM folders WHERE id = ?", params![pid], |r| {
                r.get(0)
            })
            .optional()?;
        tx.execute(
            "UPDATE topics SET folder_id = ?, folder_name = ? WHERE folder_id = ?",
            params![pid, parent_name.as_deref().unwrap_or("Uncategorized"), folder_id],
        )?;
    } else {
        tx.execute(
            "UPDATE folders SET parent_id = NULL WHERE parent_id = ?",
            params![folder_id],
        )?;
        let uncat_id: String = match tx
            .query_row(
                "SELECT id FROM folders WHERE name = 'Uncategorized' AND scope = ? LIMIT 1",
                params![scope],
                |r| r.get::<_, String>(0),
            )
            .optional()?
        {
            Some(id) => id,
            None => {
                let new_id = format!(
                    "folder_uncat_{}_{}",
                    scope,
                    chrono::Utc::now().timestamp_millis()
                );
                tx.execute(
                    "INSERT INTO folders (id, name, parent_id, order_index, scope) VALUES (?, 'Uncategorized', NULL, 9999, ?)",
                    params![new_id, scope],
                )?;
                new_id
            }
        };
        tx.execute(
            "UPDATE topics SET folder_id = ?, folder_name = 'Uncategorized' WHERE folder_id = ?",
            params![uncat_id, folder_id],
        )?;
    }

    tx.execute("DELETE FROM folders WHERE id = ?", params![folder_id])?;
    tx.commit()?;
    Ok(())
}

pub fn set_folder_parent(
    conn: &Connection,
    folder_id: &str,
    parent_id: Option<&str>,
    scope: &str,
) -> Result<()> {
    let folder_scope: Option<String> = conn
        .query_row(
            "SELECT scope FROM folders WHERE id = ?",
            params![folder_id],
            |r| r.get(0),
        )
        .optional()?;
    if folder_scope.as_deref() != Some(scope) {
        return Err(CoreError::Validation(
            "Target folder does not belong to the correct scope.".into(),
        ));
    }

    if let Some(pid) = parent_id {
        let parent_row: Option<(Option<String>, String)> = conn
            .query_row(
                "SELECT parent_id, scope FROM folders WHERE id = ?",
                params![pid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((grandparent, parent_scope)) = parent_row else {
            return Err(CoreError::Validation(
                "Destination folder does not belong to the correct scope.".into(),
            ));
        };
        if parent_scope != scope {
            return Err(CoreError::Validation(
                "Destination folder does not belong to the correct scope.".into(),
            ));
        }
        if pid == folder_id {
            return Err(CoreError::Validation(
                "Cannot nest a folder inside itself.".into(),
            ));
        }
        // Cycle guard: walk ancestors of `pid` to prevent circular nesting
        let mut cursor = grandparent;
        let mut hops = 0usize;
        while let Some(anc) = cursor {
            if anc == folder_id || hops > 32 {
                return Err(CoreError::Validation(
                    "Cannot nest a folder inside one of its own subfolders.".into(),
                ));
            }
            cursor = conn
                .query_row(
                    "SELECT parent_id FROM folders WHERE id = ?",
                    params![anc],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            hops += 1;
        }
    }

    conn.execute(
        "UPDATE folders SET parent_id = ? WHERE id = ?",
        params![parent_id, folder_id],
    )?;
    Ok(())
}

/// Moves a deck/topic directly into a folder (or `Uncategorized` when `folder_id` is `None`).
pub fn move_topic_to_folder(
    conn: &Connection,
    topic_id: &str,
    folder_id: Option<&str>,
    folder_name: &str,
) -> Result<()> {
    let clean_name = if folder_name.trim().is_empty() {
        "Uncategorized"
    } else {
        folder_name.trim()
    };
    conn.execute(
        "UPDATE topics SET folder_id = ?, folder_name = ? WHERE id = ?",
        params![folder_id, clean_name, topic_id],
    )?;
    Ok(())
}

pub fn reorder_folders(conn: &mut Connection, orders: &[FolderReorderItem]) -> Result<()> {
    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare("UPDATE folders SET order_index = ? WHERE id = ?")?;
        for item in orders {
            stmt.execute(params![item.order_index, item.id])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn rename_folder(conn: &mut Connection, folder_id: &str, new_name: &str) -> Result<()> {
    if folder_id.is_empty() || new_name.trim().is_empty() {
        return Err(CoreError::Validation("Folder name cannot be empty.".into()));
    }
    db_rename_folder(conn, folder_id, new_name)
}

// ── Python TOS Classifier Subprocess (kept as Python per design plan) ────────

async fn run_python_classifier(
    script_path: &Path,
    args: &[String],
    stdin_data: Option<&str>,
) -> Result<Value> {
    if !script_path.exists() {
        return Err(CoreError::NotFound(format!(
            "Classifier script not found at: {}",
            script_path.display()
        )));
    }
    let python_cmd = if cfg!(target_os = "windows") {
        "python"
    } else {
        "python3"
    };

    let mut cmd = Command::new(python_cmd);
    cmd.arg(script_path)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    }

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }

    let mut child = cmd.spawn().map_err(|e| {
        CoreError::Other(format!("Failed to launch {python_cmd}: {e}"))
    })?;

    if let Some(input) = stdin_data {
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input.as_bytes()).await?;
        }
    }

    let output = child.wait_with_output().await?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(CoreError::Other(if stderr.is_empty() {
            format!("Classifier exited with code {:?}", output.status.code())
        } else {
            stderr
        }));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(serde_json::from_str(&stdout)?)
}

pub async fn classify_database_tos(
    script_path: &Path,
    db_path: &Path,
    deck_id: Option<&str>,
    card_type: Option<&str>,
) -> Result<Value> {
    let mut args = vec![
        "--apply".to_string(),
        "--json".to_string(),
        "--db".to_string(),
        db_path.to_string_lossy().to_string(),
    ];
    if let Some(did) = deck_id.filter(|s| !s.is_empty()) {
        args.push("--deck-id".to_string());
        args.push(did.to_string());
    }
    args.push("--card-type".to_string());
    args.push(card_type.unwrap_or("all").to_string());
    run_python_classifier(script_path, &args, None).await
}

pub async fn classify_cards_batch(script_path: &Path, cards: &Value) -> Result<Value> {
    if let Some(arr) = cards.as_array() {
        if arr.is_empty() {
            return Ok(Value::Array(vec![]));
        }
    }
    let stdin_json = serde_json::to_string(cards)?;
    run_python_classifier(script_path, &["--stdin".to_string()], Some(&stdin_json)).await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TosSubtopicDeckStat {
    pub tos_topic_id: String,
    pub card_count: i64,
    pub mastery: f64,
    pub bookmark_count: i64,
}

/// Aggregates MCQ card count, mastery %, and bookmark count per `cards.tos_topic_id`
/// in a single indexed pass for LooksFam `TOS TOPICS` virtual decks.
pub fn get_tos_subtopic_deck_stats(
    conn: &Connection,
    bookmarked_ids: &[String],
) -> Result<HashMap<String, TosSubtopicDeckStat>> {
    let bm_set: std::collections::HashSet<&str> =
        bookmarked_ids.iter().map(String::as_str).collect();
    let mut stmt = conn.prepare(
        "SELECT c.id, c.tos_topic_id, COALESCE(p.correct_count, 0), COALESCE(p.total_count, 0)
         FROM cards c
         LEFT JOIN progress p ON p.card_id = c.id
         WHERE c.type = 'mcq' AND c.tos_topic_id IS NOT NULL AND c.tos_topic_id != ''",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;

    // (total_cards, mastered_cards, bookmarked_cards)
    let mut acc: HashMap<String, (i64, i64, i64)> = HashMap::new();
    for row in rows {
        let (cid, tid, correct, total) = row?;
        let entry = acc.entry(tid).or_insert((0, 0, 0));
        entry.0 += 1;
        if total > 0 && correct > 0 {
            entry.1 += 1;
        }
        if bm_set.contains(cid.as_str()) {
            entry.2 += 1;
        }
    }

    let mut out = HashMap::with_capacity(acc.len());
    for (tid, (cnt, mastered, bm)) in acc {
        let mastery = if cnt > 0 {
            (mastered as f64 / cnt as f64) * 100.0
        } else {
            0.0
        };
        out.insert(
            tid.clone(),
            TosSubtopicDeckStat {
                tos_topic_id: tid,
                card_count: cnt,
                mastery,
                bookmark_count: bm,
            },
        );
    }
    Ok(out)
}

/// Fetches all MCQ cards tagged with a specific PRC `tos_topic_id` (or prefix if `.0`).
pub fn get_cards_by_tos_id(conn: &Connection, tos_topic_id: &str) -> Result<Vec<CardRow>> {
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<CardRow> {
        Ok(CardRow {
            id: r.get(0)?,
            topic_id: r.get(1)?,
            card_type: r.get(2)?,
            data: r.get(3)?,
            difficulty: r.get(4)?,
            tags: r.get(5)?,
            is_custom: r.get(6)?,
            order_index: r.get(7)?,
            created_at: r.get(8)?,
            tos_topic_id: r.get(9)?,
        })
    };

    if let Some(prefix) = tos_topic_id.strip_suffix(".0") {
        let like_pat = format!("{prefix}.%");
        let mut stmt = conn.prepare(
            "SELECT id, topic_id, type, data, difficulty, tags, is_custom, order_index, created_at, tos_topic_id
             FROM cards
             WHERE type = 'mcq' AND (tos_topic_id = ?1 OR tos_topic_id LIKE ?2)
             ORDER BY topic_id ASC, order_index ASC",
        )?;
        let rows = stmt.query_map(params![tos_topic_id, like_pat], map_row)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    } else {
        let mut stmt = conn.prepare(
            "SELECT id, topic_id, type, data, difficulty, tags, is_custom, order_index, created_at, tos_topic_id
             FROM cards
             WHERE type = 'mcq' AND tos_topic_id = ?1
             ORDER BY topic_id ASC, order_index ASC",
        )?;
        let rows = stmt.query_map(params![tos_topic_id], map_row)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }
}
