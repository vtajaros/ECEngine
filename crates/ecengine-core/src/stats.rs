use crate::db::{get_flashcard_schedule, subject_aliases, today_local_day};
use crate::error::Result;
use chrono::{Duration, Local, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccuracyTrendRow {
    pub day: String,
    pub correct: i64,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardStats {
    pub total_studied: i64,
    pub due_today: i64,
    pub accuracy: Option<f64>,
    pub dates: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubjectBreakdownRow {
    pub subject: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubjectProgressRow {
    pub subject: String,
    pub accuracy: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalStats {
    pub total_decks: i64,
    pub total_cards: i64,
    pub internalized: i64,
    pub flashcard_count: i64,
    pub mcq_count: i64,
    pub mcq_answered: i64,
}

fn resolve_lookback_days(lookback_or_start: Option<&Value>) -> i64 {
    const MAX_LOOKBACK_DAYS: i64 = 36_500;
    let days = match lookback_or_start {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.round() as i64))
            .unwrap_or(14),
        Some(Value::String(s)) => {
            let prefix: String = s.chars().take(10).collect();
            if let Ok(d) = NaiveDate::parse_from_str(&prefix, "%Y-%m-%d") {
                let today = Local::now().date_naive();
                let diff = (today - d).num_days();
                diff.max(14)
            } else {
                14
            }
        }
        _ => 14,
    };
    days.clamp(1, MAX_LOOKBACK_DAYS)
}

fn subtract_days(anchor_day: &str, days: i64) -> String {
    let clamped = days.clamp(0, 36_500);
    NaiveDate::parse_from_str(anchor_day, "%Y-%m-%d")
        .ok()
        .and_then(|d| Duration::try_days(clamped).and_then(|dur| d.checked_sub_signed(dur)))
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| anchor_day.to_string())
}

pub fn get_accuracy_trend_all(
    conn: &Connection,
    lookback_or_start: Option<&Value>,
) -> Result<Vec<AccuracyTrendRow>> {
    let lookback_days = resolve_lookback_days(lookback_or_start);

    let mut latest_day: Option<String> = conn
        .query_row(
            "SELECT MAX(day) FROM study_activity WHERE total_count > 0",
            [],
            |r| r.get(0),
        )
        .optional()?
        .flatten();

    if latest_day.is_none() {
        latest_day = conn
            .query_row(
                "SELECT MAX(SUBSTR(last_reviewed, 1, 10)) FROM progress WHERE total_count > 0",
                [],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
    }

    let anchor_day = latest_day.unwrap_or_else(today_local_day);
    let start_str = subtract_days(&anchor_day, lookback_days);

    let mut stmt = conn.prepare(
        "SELECT day, COALESCE(correct_count, 0) AS correct, COALESCE(total_count, 0) AS total
         FROM study_activity
         WHERE day >= ? AND day <= ? AND total_count > 0
         ORDER BY day ASC",
    )?;
    let mut rows: Vec<AccuracyTrendRow> = stmt
        .query_map(params![start_str, anchor_day], |r| {
            Ok(AccuracyTrendRow {
                day: r.get(0)?,
                correct: r.get(1)?,
                total: r.get(2)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    if rows.is_empty() {
        let end_iso = format!("{anchor_day}T23:59:59.999Z");
        let mut fb = conn.prepare(
            "SELECT SUBSTR(last_reviewed, 1, 10) AS day,
                    SUM(correct_count) AS correct,
                    SUM(total_count) AS total
             FROM progress
             WHERE last_reviewed >= ? AND last_reviewed <= ? AND total_count > 0
             GROUP BY SUBSTR(last_reviewed, 1, 10)
             ORDER BY day ASC",
        )?;
        let fb_rows: Vec<AccuracyTrendRow> = fb
            .query_map(params![start_str, end_iso], |r| {
                Ok(AccuracyTrendRow {
                    day: r.get(0)?,
                    correct: r.get(1)?,
                    total: r.get(2)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if !fb_rows.is_empty() {
            rows = fb_rows;
        }
    }

    Ok(rows)
}

pub fn get_accuracy_trend_subject(
    conn: &Connection,
    full_subject: &str,
    lookback_or_start: Option<&Value>,
) -> Result<Vec<AccuracyTrendRow>> {
    let lookback_days = resolve_lookback_days(lookback_or_start);
    let aliases = subject_aliases(full_subject);
    let placeholders = vec!["?"; aliases.len()].join(",");

    let latest_sql = format!(
        "SELECT MAX(SUBSTR(p.last_reviewed, 1, 10))
         FROM progress p
         JOIN cards c ON p.card_id = c.id
         JOIN topics t ON c.topic_id = t.id
         WHERE t.subject IN ({placeholders}) AND p.total_count > 0"
    );
    let latest_day: Option<String> = conn
        .query_row(
            &latest_sql,
            rusqlite::params_from_iter(aliases.iter()),
            |r| r.get(0),
        )
        .optional()?
        .flatten();

    let anchor_day = latest_day.unwrap_or_else(today_local_day);
    let start_str = subtract_days(&anchor_day, lookback_days);
    let end_iso = format!("{anchor_day}T23:59:59.999Z");

    let sql = format!(
        "SELECT SUBSTR(p.last_reviewed, 1, 10) AS day,
                SUM(p.correct_count) AS correct,
                SUM(p.total_count) AS total
         FROM progress p
         JOIN cards c ON p.card_id = c.id
         JOIN topics t ON c.topic_id = t.id
         WHERE t.subject IN ({placeholders})
           AND p.last_reviewed >= ?
           AND p.last_reviewed <= ?
           AND p.total_count > 0
         GROUP BY SUBSTR(p.last_reviewed, 1, 10)
         ORDER BY day ASC"
    );
    let mut query_params = aliases;
    query_params.push(start_str);
    query_params.push(end_iso);

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(query_params.iter()), |r| {
            Ok(AccuracyTrendRow {
                day: r.get(0)?,
                correct: r.get(1)?,
                total: r.get(2)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_dashboard_stats(conn: &Connection) -> Result<DashboardStats> {
    let total_studied: i64 = conn.query_row(
        "SELECT COUNT(card_id) FROM progress WHERE repetitions > 0",
        [],
        |r| r.get(0),
    )?;
    let due_today = get_flashcard_schedule(conn, None)?.due;
    let accuracy: Option<f64> = conn.query_row(
        "SELECT CAST(SUM(correct_count) AS REAL) / NULLIF(SUM(total_count), 0) FROM progress",
        [],
        |r| r.get(0),
    )?;
    let mut stmt =
        conn.prepare("SELECT day FROM study_activity WHERE time_spent > 0 ORDER BY day DESC")?;
    let dates = stmt
        .query_map([], |r| r.get(0))?
        .collect::<std::result::Result<Vec<String>, _>>()?;

    Ok(DashboardStats {
        total_studied,
        due_today,
        accuracy,
        dates,
    })
}

pub fn get_subject_breakdown(conn: &Connection) -> Result<Vec<SubjectBreakdownRow>> {
    let mut stmt = conn.prepare(
        "SELECT
          CASE
            WHEN subject IN ('Mathematics', 'MATH') THEN 'MATH'
            WHEN subject IN ('General Engineering & Applied Sciences', 'GEAS') THEN 'GEAS'
            WHEN subject IN ('Electronics Engineering', 'ELECS') THEN 'ELECS'
            WHEN subject IN ('Electronics Systems & Technologies', 'EST') THEN 'EST'
            WHEN subject IN ('Electronics Technician', 'ECT') THEN 'ECT'
            ELSE subject
          END AS subject,
          COUNT(id) as count
         FROM topics
         GROUP BY 1",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SubjectBreakdownRow {
            subject: r.get(0)?,
            count: r.get(1)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn get_subject_progress(conn: &Connection) -> Result<Vec<SubjectProgressRow>> {
    let mut stmt = conn.prepare(
        "WITH normalized AS (
          SELECT
            CASE
              WHEN t.subject IN ('Mathematics', 'MATH') THEN 'MATH'
              WHEN t.subject IN ('General Engineering & Applied Sciences', 'GEAS') THEN 'GEAS'
              WHEN t.subject IN ('Electronics Engineering', 'ELECS') THEN 'ELECS'
              WHEN t.subject IN ('Electronics Systems & Technologies', 'EST') THEN 'EST'
              WHEN t.subject IN ('Electronics Technician', 'ECT') THEN 'ECT'
              ELSE t.subject
            END AS norm_subject,
            p.card_id,
            c.type AS card_type,
            p.last_result,
            p.repetitions
          FROM progress p
          JOIN cards c ON p.card_id = c.id
          JOIN topics t ON c.topic_id = t.id
          WHERE p.total_count > 0 OR p.repetitions > 0
        )
        SELECT
          norm_subject AS subject,
          CAST(
            COUNT(DISTINCT CASE
              WHEN card_type = 'mcq' AND last_result = 'correct' THEN card_id
              WHEN card_type != 'mcq' AND COALESCE(repetitions, 0) >= 2 THEN card_id
            END) AS REAL
          ) / NULLIF(COUNT(DISTINCT card_id), 0) AS accuracy
        FROM normalized
        GROUP BY norm_subject",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SubjectProgressRow {
            subject: r.get(0)?,
            accuracy: r.get(1)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn get_global_stats(conn: &Connection) -> Result<GlobalStats> {
    let total_decks: i64 = conn.query_row("SELECT COUNT(id) FROM topics", [], |r| r.get(0))?;
    let total_cards: i64 = conn.query_row("SELECT COUNT(id) FROM cards", [], |r| r.get(0))?;
    let internalized: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT p.card_id)
         FROM progress p
         JOIN cards c ON p.card_id = c.id
         WHERE (c.type = 'mcq' AND p.last_result = 'correct')
            OR (c.type != 'mcq' AND COALESCE(p.repetitions, 0) >= 2)",
        [],
        |r| r.get(0),
    )?;
    let mut stmt = conn.prepare("SELECT type, COUNT(id) FROM cards GROUP BY type")?;
    let mut type_map: HashMap<String, i64> = HashMap::new();
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (t, c) = row?;
        type_map.insert(t, c);
    }
    let mcq_answered: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT p.card_id)
         FROM progress p
         JOIN cards c ON p.card_id = c.id
         WHERE c.type = 'mcq' AND p.total_count > 0",
        [],
        |r| r.get(0),
    )?;

    Ok(GlobalStats {
        total_decks,
        total_cards,
        internalized,
        flashcard_count: *type_map.get("flashcard").unwrap_or(&0)
            + *type_map.get("formula").unwrap_or(&0)
            + *type_map.get("concept").unwrap_or(&0),
        mcq_count: *type_map.get("mcq").unwrap_or(&0),
        mcq_answered,
    })
}
