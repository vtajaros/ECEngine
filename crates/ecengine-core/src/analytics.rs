use crate::db::{code_to_full_subject, normalize_subject};
use crate::error::Result;
use rusqlite::{params_from_iter, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

const STANDARD_SUBJECTS: [&str; 5] = ["MATH", "GEAS", "ELECS", "EST", "ECT"];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ContentCoverageItem {
    pub topics: i64,
    pub cards: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestionLengthItem {
    pub subject: String,
    pub qlen: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnswerPositionCount {
    pub position: Option<i64>,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnswerPositionBySubject {
    pub subject: String,
    pub position: Option<i64>,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponseTimeItem {
    pub subject: String,
    pub response_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SubjectTosCoverage {
    pub total_cards: i64,
    pub classified_cards: i64,
    pub unclassified_cards: i64,
    pub counts_by_tos_id: HashMap<String, i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TosCoverageMatrixData {
    pub total_cards: i64,
    pub total_classified: i64,
    pub total_unclassified: i64,
    pub by_subject: HashMap<String, SubjectTosCoverage>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct GetCardsByTosTopicInput {
    pub tos_topic_id: Option<String>,
    pub subject: Option<String>,
    pub is_unclassified: Option<bool>,
    #[serde(default)]
    pub is_classified: Option<bool>,
    #[serde(default)]
    pub card_type: Option<String>,
    pub search: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CardByTosTopicItem {
    pub id: String,
    pub topic_id: String,
    pub deck_name: String,
    pub subject: String,
    #[serde(rename = "type")]
    pub card_type: String,
    pub difficulty: Option<String>,
    pub tos_topic_id: Option<String>,
    pub order_index: i64,
    pub card_number: i64,
    pub preview: String,
    pub tags: Vec<String>,
    pub has_image: bool,
    pub image_path: Option<String>,
    pub image_path_back: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choices: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub back: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variables: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CardsByTosTopicResult {
    pub cards: Vec<CardByTosTopicItem>,
    pub total: i64,
}

fn parse_valid_answer_pos(val: &rusqlite::types::Value) -> Option<i64> {
    match val {
        rusqlite::types::Value::Integer(i) if (0..=3).contains(i) => Some(*i),
        rusqlite::types::Value::Real(f)
            if f.is_finite() && f.fract() == 0.0 && (0.0..=3.0).contains(f) =>
        {
            Some(*f as i64)
        }
        rusqlite::types::Value::Text(s) if !s.trim().is_empty() => {
            s.trim().parse::<i64>().ok().filter(|i| (0..=3).contains(i))
        }
        _ => None,
    }
}

pub fn get_content_coverage(conn: &Connection) -> Result<HashMap<String, ContentCoverageItem>> {
    let mut coverage: HashMap<String, ContentCoverageItem> = STANDARD_SUBJECTS
        .iter()
        .map(|s| ((*s).to_string(), ContentCoverageItem::default()))
        .collect();

    let mut stmt = conn.prepare(
        "SELECT t.subject, COUNT(DISTINCT t.id) AS topicCount, COUNT(c.id) AS cardCount
         FROM topics t
         LEFT JOIN cards c ON c.topic_id = t.id
         GROUP BY t.subject",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;

    for row in rows {
        let (raw_subject, topic_count, card_count) = row?;
        let code = normalize_subject(raw_subject.as_deref());
        let entry = coverage.entry(code).or_default();
        entry.topics += topic_count;
        entry.cards += card_count;
    }

    Ok(coverage)
}

pub fn get_question_length_distribution(conn: &Connection) -> Result<Vec<QuestionLengthItem>> {
    let mut stmt = conn.prepare(
        "SELECT t.subject, COALESCE(length(json_extract(c.data, '$.question')), 0) AS qlen
         FROM cards c JOIN topics t ON c.topic_id = t.id
         WHERE c.type = 'mcq'",
    )?;
    let rows = stmt.query_map([], |r| {
        let raw_sub: Option<String> = r.get(0)?;
        let qlen: i64 = r.get(1)?;
        Ok(QuestionLengthItem {
            subject: normalize_subject(raw_sub.as_deref()),
            qlen,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn get_answer_position_counts(conn: &Connection) -> Result<Vec<AnswerPositionCount>> {
    let mut stmt = conn.prepare(
        "SELECT json_extract(data, '$.answer') AS pos, COUNT(*) AS n
         FROM cards WHERE type = 'mcq'
         GROUP BY pos",
    )?;
    let mut counts = [0i64; 4];
    let mut invalid_count = 0i64;

    for row in stmt.query_map([], |r| {
        Ok((r.get::<_, rusqlite::types::Value>(0)?, r.get::<_, i64>(1)?))
    })? {
        let (raw_pos, n) = row?;
        if let Some(p) = parse_valid_answer_pos(&raw_pos) {
            counts[p as usize] += n;
        } else {
            invalid_count += n;
        }
    }

    let mut result = vec![
        AnswerPositionCount { position: Some(0), count: counts[0] },
        AnswerPositionCount { position: Some(1), count: counts[1] },
        AnswerPositionCount { position: Some(2), count: counts[2] },
        AnswerPositionCount { position: Some(3), count: counts[3] },
    ];
    if invalid_count > 0 {
        result.push(AnswerPositionCount {
            position: None,
            count: invalid_count,
        });
    }
    Ok(result)
}

pub fn get_response_time_distribution(
    conn: &Connection,
) -> Result<HashMap<String, Vec<ResponseTimeItem>>> {
    let mut result: HashMap<String, Vec<ResponseTimeItem>> = HashMap::new();
    result.insert("learn".into(), Vec::new());
    result.insert("flashcard".into(), Vec::new());

    let mut stmt = conn.prepare(
        "SELECT mode, subject, response_ms
         FROM attempt_log
         WHERE response_ms IS NOT NULL",
    )?;
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })? {
        let (mode, subject, response_ms) = row?;
        result.entry(mode).or_default().push(ResponseTimeItem {
            subject: normalize_subject(subject.as_deref()),
            response_ms,
        });
    }
    Ok(result)
}

pub fn get_answer_position_by_subject(conn: &Connection) -> Result<Vec<AnswerPositionBySubject>> {
    let mut subject_order: Vec<String> = STANDARD_SUBJECTS.iter().map(|s| (*s).to_string()).collect();
    let mut subject_map: HashMap<String, ([i64; 4], i64)> = subject_order
        .iter()
        .map(|s| (s.clone(), ([0; 4], 0)))
        .collect();

    let mut stmt = conn.prepare(
        "SELECT t.subject, json_extract(c.data, '$.answer') AS pos, COUNT(*) AS n
         FROM cards c
         JOIN topics t ON c.topic_id = t.id
         WHERE c.type = 'mcq'
         GROUP BY t.subject, pos",
    )?;
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, rusqlite::types::Value>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })? {
        let (raw_sub, raw_pos, n) = row?;
        let code = normalize_subject(raw_sub.as_deref());
        let entry = subject_map.entry(code.clone()).or_insert_with(|| {
            subject_order.push(code.clone());
            ([0; 4], 0)
        });
        if let Some(p) = parse_valid_answer_pos(&raw_pos) {
            entry.0[p as usize] += n;
        } else {
            entry.1 += n;
        }
    }

    let mut result = Vec::new();
    for subject in subject_order {
        let (counts, invalid) = subject_map[&subject];
        for (pos, &count) in counts.iter().enumerate() {
            result.push(AnswerPositionBySubject {
                subject: subject.clone(),
                position: Some(pos as i64),
                count,
            });
        }
        if invalid > 0 {
            result.push(AnswerPositionBySubject {
                subject,
                position: None,
                count: invalid,
            });
        }
    }
    Ok(result)
}

pub fn get_tos_coverage_matrix(conn: &Connection) -> Result<TosCoverageMatrixData> {
    let mut by_subject: HashMap<String, SubjectTosCoverage> = STANDARD_SUBJECTS
        .iter()
        .map(|s| ((*s).to_string(), SubjectTosCoverage::default()))
        .collect();

    let mut total_cards = 0i64;
    let mut total_classified = 0i64;
    let mut total_unclassified = 0i64;

    let mut stmt = conn.prepare(
        "SELECT t.subject AS rawSubject, c.tos_topic_id AS tosTopicId, COUNT(c.id) AS cardCount
         FROM cards c
         JOIN topics t ON c.topic_id = t.id
         GROUP BY rawSubject, tosTopicId",
    )?;
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })? {
        let (raw_sub, raw_tos, count) = row?;
        let sub = normalize_subject(raw_sub.as_deref());
        let entry = by_subject.entry(sub).or_default();
        total_cards += count;
        entry.total_cards += count;

        let trimmed_tos = raw_tos.and_then(|s| {
            let t = s.trim().to_string();
            if t.is_empty() { None } else { Some(t) }
        });
        if let Some(tos_id) = trimmed_tos {
            total_classified += count;
            entry.classified_cards += count;
            *entry.counts_by_tos_id.entry(tos_id).or_insert(0) += count;
        } else {
            total_unclassified += count;
            entry.unclassified_cards += count;
        }
    }

    Ok(TosCoverageMatrixData {
        total_cards,
        total_classified,
        total_unclassified,
        by_subject,
    })
}

fn json_str_field(obj: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    match obj.get(key) {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

pub fn get_cards_by_tos_topic(
    conn: &Connection,
    payload: &GetCardsByTosTopicInput,
) -> Result<CardsByTosTopicResult> {
    let limit = payload.limit.unwrap_or(50).clamp(1, 500);
    let offset = payload.offset.unwrap_or(0).max(0);

    let mut where_clauses: Vec<String> = vec!["1=1".to_string()];
    let mut query_params: Vec<rusqlite::types::Value> = Vec::new();

    if let Some(sub) = payload.subject.as_deref().filter(|s| !s.is_empty() && *s != "ALL") {
        let mut candidates: Vec<String> = crate::db::subject_aliases(sub);
        if let Some(full) = code_to_full_subject(sub) {
            let amp = full.replace('&', "and");
            if !candidates.iter().any(|c| c.eq_ignore_ascii_case(&amp)) {
                candidates.push(amp);
            }
        }
        let placeholders = vec!["?"; candidates.len()].join(", ");
        where_clauses.push(format!("(t.subject COLLATE NOCASE IN ({placeholders}))"));
        for c in candidates {
            query_params.push(rusqlite::types::Value::Text(c));
        }
    }

    if payload.is_unclassified.unwrap_or(false) {
        where_clauses.push("(c.tos_topic_id IS NULL OR TRIM(c.tos_topic_id) = '')".into());
    } else {
        if payload.is_classified.unwrap_or(false) {
            where_clauses.push("(c.tos_topic_id IS NOT NULL AND TRIM(c.tos_topic_id) != '')".into());
        }
        if let Some(tid) = payload.tos_topic_id.as_deref().filter(|s| !s.is_empty()) {
            where_clauses.push("c.tos_topic_id = ?".into());
            query_params.push(rusqlite::types::Value::Text(tid.to_string()));
        }
    }

    if let Some(ctype) = payload
        .card_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"))
    {
        where_clauses.push("LOWER(c.type) = LOWER(?)".into());
        query_params.push(rusqlite::types::Value::Text(ctype.to_string()));
    }

    if let Some(search) = payload.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        where_clauses.push("(c.data LIKE ? OR t.name LIKE ? OR c.tags LIKE ?)".into());
        let pat = format!("%{search}%");
        query_params.push(rusqlite::types::Value::Text(pat.clone()));
        query_params.push(rusqlite::types::Value::Text(pat.clone()));
        query_params.push(rusqlite::types::Value::Text(pat));
    }

    let where_sql = where_clauses.join(" AND ");
    let count_sql = format!(
        "SELECT COUNT(*) FROM cards c JOIN topics t ON c.topic_id = t.id WHERE {where_sql}"
    );
    let total: i64 = conn.query_row(&count_sql, params_from_iter(query_params.iter()), |r| r.get(0))?;

    let data_sql = format!(
        "SELECT c.id, c.topic_id, c.type, c.data, c.difficulty, c.tags, c.tos_topic_id,
                COALESCE(c.order_index, 0), t.name, t.subject
         FROM cards c
         JOIN topics t ON c.topic_id = t.id
         WHERE {where_sql}
         ORDER BY c.created_at DESC
         LIMIT ? OFFSET ?"
    );
    let mut data_params = query_params;
    data_params.push(rusqlite::types::Value::Integer(limit));
    data_params.push(rusqlite::types::Value::Integer(offset));

    let mut stmt = conn.prepare(&data_sql)?;
    let raw_rows = stmt
        .query_map(params_from_iter(data_params.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<String>>(9)?,
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    let mut cards = Vec::with_capacity(raw_rows.len());
    for (id, topic_id, card_type, raw_data, difficulty, raw_tags, tos_topic_id, order_index, topic_name, raw_subject) in raw_rows {
        let data_str = raw_data.unwrap_or_default();
        let preview;
        let mut image_path = None;
        let mut image_path_back = None;
        let mut has_image = false;
        let mut choices = None;
        let mut answer = None;
        let mut explanation = None;
        let mut back = None;
        let mut latex = None;
        let mut description = None;
        let mut variables = None;

        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&data_str) {
            preview = json_str_field(&obj, "question")
                .or_else(|| json_str_field(&obj, "front"))
                .or_else(|| json_str_field(&obj, "formula"))
                .or_else(|| json_str_field(&obj, "name"))
                .or_else(|| json_str_field(&obj, "term"))
                .or_else(|| json_str_field(&obj, "title"))
                .unwrap_or_default();
            image_path = json_str_field(&obj, "imagePath")
                .or_else(|| json_str_field(&obj, "imagePathFront"))
                .or_else(|| json_str_field(&obj, "imageFront"));
            image_path_back = json_str_field(&obj, "imageBack")
                .or_else(|| json_str_field(&obj, "imagePathBack"));
            has_image = image_path.is_some()
                || image_path_back.is_some()
                || json_str_field(&obj, "imageUrl").is_some()
                || json_str_field(&obj, "image").is_some();

            if let Some(Value::Array(arr)) = obj.get("choices") {
                choices = Some(
                    arr.iter()
                        .map(|c| match c {
                            Value::String(s) => s.clone(),
                            Value::Object(m) => m
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            _ => String::new(),
                        })
                        .collect(),
                );
            }
            if let Some(a) = obj.get("answer") {
                if !a.is_null() {
                    answer = Some(a.clone());
                }
            }
            explanation = json_str_field(&obj, "explanation");
            back = obj
                .get("back")
                .or_else(|| obj.get("body"))
                .and_then(|v| match v {
                    Value::String(s) => Some(s.clone()),
                    Value::Null => None,
                    other => Some(other.to_string()),
                });
            latex = obj.get("latex").and_then(|v| match v {
                Value::String(s) => Some(s.clone()),
                Value::Null => None,
                other => Some(other.to_string()),
            });
            description = obj.get("description").and_then(|v| match v {
                Value::String(s) => Some(s.clone()),
                Value::Null => None,
                other => Some(other.to_string()),
            });
            if let Some(v) = obj.get("variables") {
                if !v.is_null() {
                    variables = Some(v.clone());
                }
            }
        } else {
            preview = data_str.chars().take(100).collect();
        }

        let tags: Vec<String> = match raw_tags {
            Some(ref s) if !s.is_empty() => match serde_json::from_str::<Value>(s) {
                Ok(Value::Array(arr)) => arr
                    .into_iter()
                    .filter_map(|v| match v {
                        Value::String(t) => Some(t),
                        Value::Null => None,
                        other => Some(other.to_string()),
                    })
                    .collect(),
                Ok(other) => vec![other.to_string()],
                Err(_) => vec![s.clone()],
            },
            _ => Vec::new(),
        };

        cards.push(CardByTosTopicItem {
            id,
            topic_id,
            deck_name: topic_name.unwrap_or_else(|| "Untitled Deck".to_string()),
            subject: normalize_subject(raw_subject.as_deref()),
            card_type: card_type.unwrap_or_else(|| "mcq".to_string()),
            difficulty,
            tos_topic_id,
            order_index,
            card_number: order_index + 1,
            preview: preview.trim().to_string(),
            tags,
            has_image,
            image_path,
            image_path_back,
            choices,
            answer,
            explanation,
            back,
            latex,
            description,
            variables,
        });
    }

    Ok(CardsByTosTopicResult { cards, total })
}
