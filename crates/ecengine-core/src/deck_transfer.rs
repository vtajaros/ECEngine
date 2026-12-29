use crate::db::{
    delete_cards_with_progress, resolve_or_create_folder_id, upsert_imported_topic,
    ImportedTopicRow,
};
use crate::error::{CoreError, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

const VALID_CARD_TYPES: [&str; 4] = ["flashcard", "mcq", "formula", "concept"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferTopicRow {
    pub id: String,
    pub name: String,
    pub subject: String,
    pub created_at: Option<f64>,
    pub description: Option<String>,
    pub folder_name: Option<String>,
    pub tags: Option<String>,
    pub folder_id: Option<String>,
    pub parent_id: Option<String>,
    pub order_index: Option<i64>,
    pub is_favorite: Option<Value>,
    pub default_tos_topic_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferCardRow {
    pub id: String,
    pub topic_id: String,
    #[serde(rename = "type")]
    pub card_type: String,
    pub data: String,
    pub difficulty: Option<String>,
    pub tags: Option<String>,
    pub is_custom: Option<Value>,
    pub created_at: Option<f64>,
    pub order_index: Option<i64>,
    pub tos_topic_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckPayload {
    #[serde(default = "default_version")]
    pub version: i32,
    pub topics: Vec<TransferTopicRow>,
    pub cards: Vec<TransferCardRow>,
}

fn default_version() -> i32 {
    2
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckCatalogRow {
    pub id: String,
    pub name: String,
    pub subject: String,
    pub flashcard: i64,
    pub mcq: i64,
    pub formula: i64,
    pub concept: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ImportStatus {
    New,
    Identical,
    Conflict,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckAnalysis {
    pub id: String,
    pub name: String,
    pub subject: String,
    pub total: usize,
    pub counts: HashMap<String, usize>,
    pub status: ImportStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing_topic_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Resolution {
    Overwrite,
    Copy,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub imported: usize,
    pub overwritten: usize,
    pub copied: usize,
    pub skipped: usize,
}

fn json_truthy(val: Option<&Value>) -> i32 {
    match val {
        Some(Value::Bool(b)) => i32::from(*b),
        Some(Value::Number(n)) => i32::from(n.as_f64().unwrap_or(0.0) != 0.0),
        _ => 0,
    }
}

pub fn validate_import_payload(payload: &DeckPayload) -> Result<()> {
    for card in &payload.cards {
        if !VALID_CARD_TYPES.contains(&card.card_type.as_str()) {
            return Err(CoreError::Validation(format!(
                "Invalid backup format — invalid card type: {}",
                card.card_type
            )));
        }
    }
    Ok(())
}

pub fn get_deck_catalog(conn: &Connection) -> Result<Vec<DeckCatalogRow>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, t.subject,
          COALESCE(SUM(CASE WHEN c.type='flashcard' THEN 1 ELSE 0 END), 0) AS flashcard,
          COALESCE(SUM(CASE WHEN c.type='mcq' THEN 1 ELSE 0 END), 0) AS mcq,
          COALESCE(SUM(CASE WHEN c.type='formula' THEN 1 ELSE 0 END), 0) AS formula,
          COALESCE(SUM(CASE WHEN c.type='concept' THEN 1 ELSE 0 END), 0) AS concept
         FROM topics t LEFT JOIN cards c ON c.topic_id = t.id
         GROUP BY t.id ORDER BY t.name",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(DeckCatalogRow {
            id: r.get(0)?,
            name: r.get(1)?,
            subject: r.get(2)?,
            flashcard: r.get(3)?,
            mcq: r.get(4)?,
            formula: r.get(5)?,
            concept: r.get(6)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn build_deck_export(
    conn: &Connection,
    topic_ids: Option<&[String]>,
    types: Option<&[String]>,
) -> Result<DeckPayload> {
    let mut stmt_t = conn.prepare(
        "SELECT id, name, subject, created_at, description, folder_name, tags, folder_id, parent_id, order_index, is_favorite, default_tos_topic_id FROM topics",
    )?;
    let mut topics: Vec<TransferTopicRow> = stmt_t
        .query_map([], |r| {
            let fav: Option<i64> = r.get(10)?;
            Ok(TransferTopicRow {
                id: r.get(0)?,
                name: r.get(1)?,
                subject: r.get(2)?,
                created_at: r.get(3)?,
                description: r.get(4)?,
                folder_name: r.get(5)?,
                tags: r.get(6)?,
                folder_id: r.get(7)?,
                parent_id: r.get(8)?,
                order_index: r.get(9)?,
                is_favorite: fav.map(Value::from),
                default_tos_topic_id: r.get(11)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    if let Some(ids) = topic_ids {
        let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
        topics.retain(|t| set.contains(t.id.as_str()));
    }

    let topic_set: HashSet<String> = topics.iter().map(|t| t.id.clone()).collect();
    let type_set: Option<HashSet<&str>> =
        types.map(|ts| ts.iter().map(String::as_str).collect());

    let mut stmt_c = conn.prepare(
        "SELECT id, topic_id, type, data, difficulty, tags, is_custom, created_at, order_index, tos_topic_id FROM cards",
    )?;
    let cards: Vec<TransferCardRow> = stmt_c
        .query_map([], |r| {
            let custom: Option<i64> = r.get(6)?;
            Ok(TransferCardRow {
                id: r.get(0)?,
                topic_id: r.get(1)?,
                card_type: r.get(2)?,
                data: r.get(3)?,
                difficulty: r.get(4)?,
                tags: r.get(5)?,
                is_custom: custom.map(Value::from),
                created_at: r.get(7)?,
                order_index: r.get(8)?,
                tos_topic_id: r.get(9)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|c| {
            topic_set.contains(&c.topic_id)
                && type_set
                    .as_ref()
                    .map(|s| s.contains(c.card_type.as_str()))
                    .unwrap_or(true)
        })
        .collect();

    if type_set.is_some() {
        let with_cards: HashSet<&str> = cards.iter().map(|c| c.topic_id.as_str()).collect();
        topics.retain(|t| with_cards.contains(t.id.as_str()));
    }

    Ok(DeckPayload {
        version: 2,
        topics,
        cards,
    })
}

fn card_sig(card_type: &str, data: &str, tos_topic_id: Option<&str>) -> String {
    format!("{card_type}\0{data}\0{}", tos_topic_id.unwrap_or(""))
}

fn find_existing_topic(conn: &Connection, id: &str, name: &str) -> Result<Option<String>> {
    if let Some(found) = conn
        .query_row("SELECT id FROM topics WHERE id = ?", params![id], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
    {
        return Ok(Some(found));
    }
    conn.query_row(
        "SELECT id FROM topics WHERE lower(trim(name)) = lower(trim(?)) LIMIT 1",
        params![name],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .map_err(Into::into)
}

pub fn analyze_import(conn: &Connection, payload: &DeckPayload) -> Result<Vec<DeckAnalysis>> {
    validate_import_payload(payload)?;
    let mut out = Vec::with_capacity(payload.topics.len());

    for t in &payload.topics {
        let cards: Vec<&TransferCardRow> =
            payload.cards.iter().filter(|c| c.topic_id == t.id).collect();
        let mut counts: HashMap<String, usize> = HashMap::new();
        for c in &cards {
            *counts.entry(c.card_type.clone()).or_insert(0) += 1;
        }
        let existing = find_existing_topic(conn, &t.id, &t.name)?;
        let status = if let Some(ref existing_id) = existing {
            let local_default_tos: Option<String> = conn
                .query_row(
                    "SELECT default_tos_topic_id FROM topics WHERE id = ?",
                    params![existing_id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let mut stmt = conn.prepare("SELECT type, data, tos_topic_id FROM cards WHERE topic_id = ?")?;
            let local_sigs: HashSet<String> = stmt
                .query_map(params![existing_id], |r| {
                    let tos: Option<String> = r.get(2)?;
                    Ok(card_sig(&r.get::<_, String>(0)?, &r.get::<_, String>(1)?, tos.as_deref()))
                })?
                .collect::<std::result::Result<HashSet<_>, _>>()?;
            let incoming_sigs: HashSet<String> = cards
                .iter()
                .map(|c| card_sig(&c.card_type, &c.data, c.tos_topic_id.as_deref()))
                .collect();
            if local_default_tos == t.default_tos_topic_id
                && incoming_sigs.len() == local_sigs.len()
                && incoming_sigs.iter().all(|s| local_sigs.contains(s))
            {
                ImportStatus::Identical
            } else {
                ImportStatus::Conflict
            }
        } else {
            ImportStatus::New
        };

        out.push(DeckAnalysis {
            id: t.id.clone(),
            name: t.name.clone(),
            subject: t.subject.clone(),
            total: cards.len(),
            counts,
            status,
            existing_topic_id: existing,
        });
    }
    Ok(out)
}

fn unique_name(conn: &Connection, base: &str) -> Result<String> {
    let mut n = 2usize;
    loop {
        let candidate = format!("{base} ({n})");
        let hit: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM topics WHERE lower(trim(name)) = lower(trim(?))",
                params![candidate],
                |r| r.get(0),
            )
            .optional()?;
        if hit.is_none() {
            return Ok(candidate);
        }
        n += 1;
    }
}

pub fn import_decks(
    conn: &mut Connection,
    payload: &DeckPayload,
    topic_ids: Option<&[String]>,
    resolutions: Option<&HashMap<String, Resolution>>,
) -> Result<(String, ImportSummary)> {
    validate_import_payload(payload)?;
    let tx = conn.transaction()?;
    let analysis_list = analyze_import(&tx, payload)?;
    let analysis_map: HashMap<String, DeckAnalysis> = analysis_list
        .into_iter()
        .map(|a| (a.id.clone(), a))
        .collect();
    let selected: Option<HashSet<&str>> =
        topic_ids.map(|ids| ids.iter().map(String::as_str).collect());

    let mut summary = ImportSummary::default();
    let now_sec = chrono::Utc::now().timestamp() as f64;

    {
        let mut upsert_card = tx.prepare(
            "INSERT INTO cards (id, topic_id, type, data, difficulty, tags, is_custom, created_at, order_index, tos_topic_id)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET topic_id=excluded.topic_id, type=excluded.type, data=excluded.data,
               difficulty=excluded.difficulty, tags=excluded.tags, is_custom=excluded.is_custom,
               order_index=excluded.order_index, tos_topic_id=excluded.tos_topic_id",
        )?;

        let insert_topic = |conn: &Connection, t: &TransferTopicRow, new_id: String, new_name: String| -> Result<()> {
            let folder_exists = match t.folder_id.as_deref() {
                Some(fid) if !fid.is_empty() => conn
                    .query_row(
                        "SELECT id FROM folders WHERE id = ? AND scope = 'study' LIMIT 1",
                        params![fid],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()?,
                _ => None,
            };
            let target_folder_id = match folder_exists {
                Some(fid) => Some(fid),
                None => {
                    let folder_name = t.folder_name.as_deref().unwrap_or("Uncategorized");
                    resolve_or_create_folder_id(conn, folder_name, None, "study")?
                }
            };
            let row = ImportedTopicRow {
                id: new_id,
                name: new_name,
                subject: t.subject.clone(),
                created_at: t.created_at,
                description: t.description.clone(),
                folder_name: t.folder_name.clone(),
                tags: t.tags.clone(),
                order_index: t.order_index,
                is_favorite: t.is_favorite.clone(),
                default_tos_topic_id: t.default_tos_topic_id.clone(),
            };
            upsert_imported_topic(conn, &row, target_folder_id.as_deref())
        };

        let resolve_safe_card_id = |conn: &Connection, candidate_id: &str, target_topic_id: &str| -> Result<String> {
            let owner: Option<String> = conn
                .query_row(
                    "SELECT topic_id FROM cards WHERE id = ? LIMIT 1",
                    params![candidate_id],
                    |r| r.get(0),
                )
                .optional()?;
            match owner {
                Some(existing_topic) if existing_topic != target_topic_id => {
                    Ok(Uuid::new_v4().to_string())
                }
                _ => Ok(candidate_id.to_string()),
            }
        };

        for t in &payload.topics {
            if let Some(ref sel) = selected {
                if !sel.contains(t.id.as_str()) {
                    continue;
                }
            }
            let Some(a) = analysis_map.get(&t.id) else {
                continue;
            };
            let cards: Vec<&TransferCardRow> =
                payload.cards.iter().filter(|c| c.topic_id == t.id).collect();

            if a.status == ImportStatus::Identical {
                summary.skipped += 1;
                continue;
            }

            let res = resolutions
                .and_then(|r| r.get(&t.id))
                .copied()
                .unwrap_or(Resolution::Overwrite);

            if a.status == ImportStatus::Conflict && res == Resolution::Copy {
                let new_id = Uuid::new_v4().to_string();
                let new_name = unique_name(&tx, &t.name)?;
                insert_topic(&tx, t, new_id.clone(), new_name)?;
                for c in cards {
                    upsert_card.execute(params![
                        Uuid::new_v4().to_string(),
                        new_id,
                        c.card_type,
                        c.data,
                        c.difficulty.as_deref().unwrap_or("medium"),
                        c.tags.as_deref().unwrap_or("[]"),
                        json_truthy(c.is_custom.as_ref()),
                        c.created_at.unwrap_or(now_sec),
                        c.order_index,
                        c.tos_topic_id.as_deref(),
                    ])?;
                }
                summary.copied += 1;
                continue;
            }

            if a.status == ImportStatus::Conflict {
                let target_id = a.existing_topic_id.clone().unwrap_or_else(|| t.id.clone());
                insert_topic(&tx, t, target_id.clone(), t.name.clone())?;
                let mut kept_ids: HashSet<String> = HashSet::with_capacity(cards.len());
                for c in cards {
                    let cid = resolve_safe_card_id(&tx, &c.id, &target_id)?;
                    kept_ids.insert(cid.clone());
                    upsert_card.execute(params![
                        cid,
                        target_id,
                        c.card_type,
                        c.data,
                        c.difficulty.as_deref().unwrap_or("medium"),
                        c.tags.as_deref().unwrap_or("[]"),
                        json_truthy(c.is_custom.as_ref()),
                        c.created_at.unwrap_or(now_sec),
                        c.order_index,
                        c.tos_topic_id.as_deref(),
                    ])?;
                }
                // Remove stale cards in the overwritten deck that are no longer in the import.
                let existing_ids: Vec<String> = {
                    let mut st = tx.prepare("SELECT id FROM cards WHERE topic_id = ?")?;
                    let rows = st.query_map(params![target_id], |r| r.get::<_, String>(0))?;
                    rows.filter_map(|r| r.ok()).collect()
                };
                let stale_ids: Vec<String> = existing_ids
                    .into_iter()
                    .filter(|id| !kept_ids.contains(id))
                    .collect();
                if !stale_ids.is_empty() {
                    delete_cards_with_progress(&tx, &stale_ids)?;
                }
                summary.overwritten += 1;
                continue;
            }

            insert_topic(&tx, t, t.id.clone(), t.name.clone())?;
            for c in cards {
                let cid = resolve_safe_card_id(&tx, &c.id, &t.id)?;
                upsert_card.execute(params![
                    cid,
                    t.id,
                    c.card_type,
                    c.data,
                    c.difficulty.as_deref().unwrap_or("medium"),
                    c.tags.as_deref().unwrap_or("[]"),
                    json_truthy(c.is_custom.as_ref()),
                    c.created_at.unwrap_or(now_sec),
                    c.order_index,
                    c.tos_topic_id.as_deref(),
                ])?;
            }
            summary.imported += 1;
        }
    }

    tx.commit()?;

    let mut parts = Vec::new();
    if summary.imported > 0 {
        parts.push(format!("{} new", summary.imported));
    }
    if summary.overwritten > 0 {
        parts.push(format!("{} overwritten", summary.overwritten));
    }
    if summary.copied > 0 {
        parts.push(format!("{} copied", summary.copied));
    }
    if summary.skipped > 0 {
        parts.push(format!("{} already up to date", summary.skipped));
    }
    let msg = if parts.is_empty() {
        "No decks imported".to_string()
    } else {
        format!("Decks imported: {}", parts.join(", "))
    };
    Ok((msg, summary))
}
