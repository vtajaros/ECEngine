use crate::error::Result;
use chrono::{Local, TimeZone};
use rusqlite::{params, Connection};

#[derive(Debug, Clone)]
pub struct AttemptInput<'a> {
    pub card_id: &'a str,
    pub mode: &'a str,
    pub correct: bool,
    pub quality: Option<i64>,
    pub response_ms: Option<f64>,
    pub answered_at: Option<f64>,
}

/// Returns a local-timezone YYYY-MM-DD string for the given unix-ms timestamp.
pub fn local_day(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%Y-%m-%d").to_string(),
        None => Local::now().format("%Y-%m-%d").to_string(),
    }
}

pub fn today_local_day() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn now_millis() -> i64 {
    Local::now().timestamp_millis()
}

/// Inserts one row into attempt_log.
/// Uses INSERT ... SELECT joining cards -> topics to denormalize topic_id & subject.
/// Returns true if a row was inserted (card existed), false otherwise.
pub fn log_attempt(conn: &Connection, a: &AttemptInput<'_>) -> Result<bool> {
    let ts: i64 = match a.answered_at {
        Some(v) if v.is_finite() && (0.0..=4_102_444_800_000.0).contains(&v) => v.trunc() as i64,
        _ => now_millis(),
    };
    let day = local_day(ts);

    let response_ms: Option<i64> = a.response_ms.and_then(|raw| {
        if raw.is_finite() && (0.0..=3_600_000.0).contains(&raw) {
            Some(raw.round() as i64)
        } else {
            None
        }
    });

    let changes = conn.execute(
        "INSERT INTO attempt_log
          (ts, day, card_id, topic_id, subject, card_type, mode, correct, quality, response_ms)
        SELECT ?, ?, c.id, c.topic_id, t.subject, c.type, ?, ?, ?, ?
        FROM cards c
        LEFT JOIN topics t ON t.id = c.topic_id
        WHERE c.id = ?",
        params![
            ts,
            day,
            a.mode,
            if a.correct { 1 } else { 0 },
            a.quality,
            response_ms,
            a.card_id,
        ],
    )?;

    Ok(changes == 1)
}
