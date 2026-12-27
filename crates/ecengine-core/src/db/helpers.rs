use crate::db::schedule::{due_or_new_sql, NEW_SQL, TODAY_SQL};
use crate::error::{CoreError, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub fn normalize_subject(raw: Option<&str>) -> String {
    let Some(s) = raw else {
        return "UNKNOWN".to_string();
    };
    if s.is_empty() {
        return "UNKNOWN".to_string();
    }
    match s {
        "Mathematics" => "MATH".to_string(),
        "General Engineering & Applied Sciences" => "GEAS".to_string(),
        "Electronics Engineering" => "ELECS".to_string(),
        "Electronics Systems & Technologies" => "EST".to_string(),
        "Electronics Technician" | "ECT" => "ECT".to_string(),
        other => other.to_string(),
    }
}

pub fn code_to_full_subject(code: &str) -> Option<&'static str> {
    match code {
        "MATH" => Some("Mathematics"),
        "GEAS" => Some("General Engineering & Applied Sciences"),
        "ELECS" => Some("Electronics Engineering"),
        "EST" => Some("Electronics Systems & Technologies"),
        "ECT" => Some("ECT"),
        _ => None,
    }
}

pub fn subject_aliases(full_or_code: &str) -> Vec<String> {
    match full_or_code {
        "Mathematics" | "MATH" => vec!["Mathematics".into(), "MATH".into()],
        "General Engineering & Applied Sciences" | "GEAS" => vec![
            "General Engineering & Applied Sciences".into(),
            "GEAS".into(),
        ],
        "Electronics Engineering" | "ELECS" => {
            vec!["Electronics Engineering".into(), "ELECS".into()]
        }
        "Electronics Systems & Technologies" | "EST" => {
            vec!["Electronics Systems & Technologies".into(), "EST".into()]
        }
        "Electronics Technician" | "ECT" => vec!["ECT".into(), "Electronics Technician".into()],
        other => vec![other.to_string()],
    }
}

/// Scans `topics.tags` (JSON arrays) and returns sorted distinct non-empty source tags,
/// ignoring internal AI/review workflow flags (`needs-tos-review`, `needs-image-review`, etc.).
pub fn list_distinct_deck_tags(conn: &Connection) -> Result<Vec<String>> {
    let mut seen: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let Ok(mut stmt) = conn.prepare(
        "SELECT tags FROM topics WHERE tags IS NOT NULL AND tags != '' AND tags != '[]'",
    ) else {
        return Ok(Vec::new());
    };
    if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
        for raw in rows.flatten() {
            if let Ok(arr) = serde_json::from_str::<Vec<String>>(&raw) {
                for tag in arr {
                    let t = tag.trim();
                    let lower = t.to_ascii_lowercase();
                    if !t.is_empty()
                        && !lower.starts_with("needs-")
                        && lower != "needs_tos_review"
                        && lower != "needs_image_review"
                    {
                        seen.entry(t.to_ascii_uppercase())
                            .or_insert_with(|| t.to_string());
                    }
                }
            }
        }
    };
    Ok(seen.into_values().collect())
}

/// Deletes cards together with their progress and gauntlet flag/allow rows.
/// Caller owns the transaction.
pub fn delete_cards_with_progress(conn: &Connection, card_ids: &[String]) -> Result<()> {
    if card_ids.is_empty() {
        return Ok(());
    }
    let mut del_progress = conn.prepare("DELETE FROM progress WHERE card_id = ?")?;
    let mut del_card = conn.prepare("DELETE FROM cards WHERE id = ?")?;
    for id in card_ids {
        del_progress.execute(params![id])?;
        let _ = conn.execute("DELETE FROM gauntlet_flagged_cards WHERE card_id = ?", params![id]);
        let _ = conn.execute("DELETE FROM gauntlet_allowed_cards WHERE card_id = ?", params![id]);
        del_card.execute(params![id])?;
    }
    Ok(())
}

/// Resolves an existing folder ID or creates a new folder row if it does not exist.
pub fn resolve_or_create_folder_id(
    conn: &Connection,
    folder_name: &str,
    explicit_id: Option<&str>,
    scope: &str,
) -> Result<Option<String>> {
    if let Some(fid) = explicit_id.filter(|s| !s.is_empty()) {
        let existing: Option<String> = conn
            .query_row(
                "SELECT id FROM folders WHERE id = ? AND scope = ? LIMIT 1",
                params![fid, scope],
                |r| r.get(0),
            )
            .optional()?;
        return match existing {
            Some(id) => Ok(Some(id)),
            None => Err(CoreError::Validation(format!(
                "Invalid folder ID: {fid} does not exist in scope {scope}"
            ))),
        };
    }

    if folder_name.is_empty() {
        return Ok(None);
    }

    if folder_name == "Uncategorized" {
        let existing: Option<String> = conn
            .query_row(
                "SELECT id FROM folders WHERE name = 'Uncategorized' AND scope = ? LIMIT 1",
                params![scope],
                |r| r.get(0),
            )
            .optional()?;
        return Ok(existing);
    }

    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM folders WHERE name = ? COLLATE NOCASE AND scope = ? LIMIT 1",
            params![folder_name, scope],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = existing {
        return Ok(Some(id));
    }

    let new_id = Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO folders (id, name, scope) VALUES (?, ?, ?)",
        params![new_id, folder_name, scope],
    )?;
    Ok(Some(new_id))
}

/// Atomically renames a folder and syncs topics.folder_name.
/// Owns its own transaction.
pub fn rename_folder(conn: &mut Connection, folder_id: &str, new_name: &str) -> Result<()> {
    let trimmed = new_name.trim();
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE folders SET name = ? WHERE id = ?",
        params![trimmed, folder_id],
    )?;
    tx.execute(
        "UPDATE topics SET folder_name = ? WHERE folder_id = ?",
        params![trimmed, folder_id],
    )?;
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportedTopicRow {
    pub id: String,
    pub name: String,
    pub subject: String,
    pub created_at: Option<f64>,
    pub description: Option<String>,
    pub folder_name: Option<String>,
    pub tags: Option<String>,
    pub order_index: Option<i64>,
    pub is_favorite: Option<serde_json::Value>,
    #[serde(default)]
    pub default_tos_topic_id: Option<String>,
}

fn json_truthy(val: Option<&serde_json::Value>) -> i32 {
    match val {
        Some(serde_json::Value::Bool(b)) => i32::from(*b),
        Some(serde_json::Value::Number(n)) => i32::from(n.as_f64().unwrap_or(0.0) != 0.0),
        _ => 0,
    }
}

/// Upserts a topic row during a JSON import. Caller owns the transaction.
pub fn upsert_imported_topic(
    conn: &Connection,
    t: &ImportedTopicRow,
    target_folder_id: Option<&str>,
) -> Result<()> {
    let now_sec = chrono::Utc::now().timestamp() as f64;
    conn.execute(
        "INSERT INTO topics (id, name, subject, created_at, description, folder_name, folder_id, tags, order_index, is_favorite, default_tos_topic_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET
           name = excluded.name,
           subject = excluded.subject,
           created_at = excluded.created_at,
           description = excluded.description,
           folder_name = excluded.folder_name,
           folder_id = excluded.folder_id,
           tags = excluded.tags,
           order_index = excluded.order_index,
           is_favorite = excluded.is_favorite,
           default_tos_topic_id = excluded.default_tos_topic_id",
        params![
            t.id,
            t.name,
            t.subject,
            t.created_at.unwrap_or(now_sec),
            t.description.as_deref().unwrap_or(""),
            t.folder_name.as_deref().unwrap_or("Uncategorized"),
            target_folder_id,
            t.tags.as_deref().unwrap_or("[]"),
            t.order_index,
            json_truthy(t.is_favorite.as_ref()),
            t.default_tos_topic_id.as_deref(),
        ],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardWithProgress {
    pub id: String,
    pub topic_id: String,
    #[serde(rename = "type")]
    pub card_type: String,
    pub data: String,
    pub tags: Option<String>,
    pub difficulty: Option<String>,
    pub is_custom: Option<i64>,
    pub order_index: Option<i64>,
    pub created_at: Option<i64>,
    pub tos_topic_id: Option<String>,
    pub ease_factor: f64,
    pub repetitions: i64,
    pub interval: i64,
    pub next_review: Option<String>,
    pub last_reviewed: Option<String>,
    pub correct_count: i64,
    pub total_count: i64,
    pub last_result: Option<String>,
}

pub fn get_cards_with_progress(
    conn: &Connection,
    topic_id: &str,
    due_only: bool,
) -> Result<Vec<CardWithProgress>> {
    let mut sql = String::from(
        "SELECT c.id, c.topic_id, c.type, c.data, c.tags, c.difficulty, c.is_custom, c.order_index, c.created_at, c.tos_topic_id,
           COALESCE(p.ease_factor, 2.5)    AS ease_factor,
           COALESCE(p.repetitions, 0)      AS repetitions,
           COALESCE(p.interval, 1)         AS interval,
           p.next_review                   AS next_review,
           p.last_reviewed                 AS last_reviewed,
           COALESCE(p.correct_count, 0)    AS correct_count,
           COALESCE(p.total_count, 0)      AS total_count,
           p.last_result                   AS last_result
         FROM cards c
         LEFT JOIN progress p ON c.id = p.card_id
         WHERE c.topic_id = ?",
    );

    if due_only {
        sql.push_str(&format!(
            " AND {} ORDER BY CASE WHEN {} THEN 0 ELSE 1 END ASC, p.next_review ASC, c.order_index ASC, c.created_at ASC",
            due_or_new_sql(TODAY_SQL),
            NEW_SQL
        ));
    } else {
        sql.push_str(" ORDER BY c.order_index ASC, c.created_at ASC");
    }

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params![topic_id], |r| {
        Ok(CardWithProgress {
            id: r.get(0)?,
            topic_id: r.get(1)?,
            card_type: r.get(2)?,
            data: r.get(3)?,
            tags: r.get(4)?,
            difficulty: r.get(5)?,
            is_custom: r.get(6)?,
            order_index: r.get(7)?,
            created_at: r.get(8)?,
            tos_topic_id: r.get(9)?,
            ease_factor: r.get(10)?,
            repetitions: r.get(11)?,
            interval: r.get(12)?,
            next_review: r.get(13)?,
            last_reviewed: r.get(14)?,
            correct_count: r.get(15)?,
            total_count: r.get(16)?,
            last_result: r.get(17)?,
        })
    })?;

    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}
