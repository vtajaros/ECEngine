use crate::db::{
    due_or_new_sql, log_attempt, today_local_day, AttemptInput, TODAY_SQL,
};
use crate::error::{CoreError, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

fn default_learn_mode() -> String {
    "learn".to_string()
}

fn default_flashcard_mode() -> String {
    "flashcard".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordCardResultInput {
    pub card_id: String,
    pub is_correct: bool,
    pub last_reviewed: String,
    #[serde(default = "default_learn_mode")]
    pub mode: String,
    pub response_ms: Option<f64>,
    pub answered_at: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveProgressInput {
    pub card_id: String,
    pub ease_factor: f64,
    pub interval: i64,
    pub repetitions: i64,
    pub next_review: String,
    pub last_reviewed: String,
    pub correct_increment: i64,
    pub last_result: String,
    pub quality: Option<i64>,
    pub response_ms: Option<f64>,
    pub answered_at: Option<f64>,
    #[serde(default = "default_flashcard_mode")]
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordActivityInput {
    pub today: String,
    pub correct_inc: i64,
    pub total_inc: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityHistoryRow {
    pub day: String,
    pub count: i64,
    pub time_spent: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveExamSessionInput {
    pub id: Option<String>,
    pub topic_id: Option<String>,
    pub mode: String,
    pub started_at: Option<Value>,
    pub finished_at: Option<Value>,
    pub score: i64,
    pub total: i64,
    pub answers: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExamSessionRow {
    pub id: String,
    pub topic_id: Option<String>,
    pub mode: Option<String>,
    pub started_at: Option<Value>,
    pub finished_at: Option<Value>,
    pub score: i64,
    pub total: i64,
    pub answers: Option<String>,
    pub topic_name: Option<String>,
    pub topic_subject: Option<String>,
    pub topic_description: Option<String>,
}

fn value_to_string_or_now(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
    }
}

fn sqlite_val_to_json(val: rusqlite::types::Value) -> Option<Value> {
    match val {
        rusqlite::types::Value::Null => None,
        rusqlite::types::Value::Integer(i) => Some(Value::from(i)),
        rusqlite::types::Value::Real(f) => Some(Value::from(f)),
        rusqlite::types::Value::Text(s) => Some(Value::String(s)),
        rusqlite::types::Value::Blob(_) => None,
    }
}

pub fn record_card_results_batch(
    conn: &mut Connection,
    results: &[RecordCardResultInput],
) -> Result<()> {
    if results.is_empty() {
        return Ok(());
    }
    if results.len() > 5000 {
        return Err(CoreError::Validation(
            "Batch exceeds maximum of 5000 items".into(),
        ));
    }
    for item in results {
        if item.card_id.is_empty() {
            return Err(CoreError::Validation("cardId cannot be empty".into()));
        }
        if item.mode != "learn" && item.mode != "test" {
            return Err(CoreError::Validation(format!("Invalid mode: {}", item.mode)));
        }
    }

    let tx = conn.transaction()?;
    let mut total_correct: i64 = 0;
    let total_answers = results.len() as i64;

    {
        let mut stmt_progress = tx.prepare(
            "INSERT INTO progress
              (card_id, ease_factor, interval, repetitions,
               correct_count, total_count, last_result, last_reviewed)
             VALUES (?, 2.5, 1, 0, ?, 1, ?, ?)
             ON CONFLICT(card_id) DO UPDATE SET
               total_count   = total_count + 1,
               correct_count = correct_count + ?,
               last_result   = excluded.last_result,
               last_reviewed = excluded.last_reviewed",
        )?;

        for item in results {
            let correct_inc: i64 = i64::from(item.is_correct);
            if item.is_correct {
                total_correct += 1;
            }
            let last_result = if item.is_correct { "correct" } else { "wrong" };
            stmt_progress.execute(params![
                item.card_id,
                correct_inc,
                last_result,
                item.last_reviewed,
                correct_inc,
            ])?;
            log_attempt(
                &tx,
                &AttemptInput {
                    card_id: &item.card_id,
                    mode: &item.mode,
                    correct: item.is_correct,
                    quality: None,
                    response_ms: item.response_ms,
                    answered_at: item.answered_at,
                },
            )?;
        }
    }

    let today = today_local_day();
    tx.execute(
        "INSERT INTO study_activity (day, count, correct_count, total_count)
         VALUES (?, ?, ?, ?)
         ON CONFLICT(day) DO UPDATE SET
           count = count + excluded.count,
           correct_count = correct_count + excluded.correct_count,
           total_count = total_count + excluded.total_count",
        params![today, total_answers, total_correct, total_answers],
    )?;

    tx.commit()?;
    Ok(())
}

pub fn record_card_result(conn: &mut Connection, item: &RecordCardResultInput) -> Result<()> {
    if item.card_id.is_empty() {
        return Err(CoreError::Validation("cardId cannot be empty".into()));
    }
    let correct_inc: i64 = i64::from(item.is_correct);
    let last_result = if item.is_correct { "correct" } else { "wrong" };
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO progress
          (card_id, ease_factor, interval, repetitions,
           correct_count, total_count, last_result, last_reviewed)
         VALUES (?, 2.5, 1, 0, ?, 1, ?, ?)
         ON CONFLICT(card_id) DO UPDATE SET
           total_count   = total_count + 1,
           correct_count = correct_count + ?,
           last_result   = excluded.last_result,
           last_reviewed = excluded.last_reviewed",
        params![
            item.card_id,
            correct_inc,
            last_result,
            item.last_reviewed,
            correct_inc,
        ],
    )?;
    log_attempt(
        &tx,
        &AttemptInput {
            card_id: &item.card_id,
            mode: &item.mode,
            correct: item.is_correct,
            quality: None,
            response_ms: item.response_ms,
            answered_at: item.answered_at,
        },
    )?;
    tx.commit()?;
    Ok(())
}

pub fn save_progress(conn: &mut Connection, data: &SaveProgressInput) -> Result<()> {
    if data.card_id.is_empty() {
        return Err(CoreError::Validation("cardId cannot be empty".into()));
    }
    let is_correct = data.correct_increment > 0;
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO progress
          (card_id, ease_factor, interval, repetitions, next_review, last_reviewed,
           correct_count, total_count, last_result)
         VALUES (?, ?, ?, ?, ?, ?, ?, 1, ?)
         ON CONFLICT(card_id) DO UPDATE SET
           ease_factor   = excluded.ease_factor,
           interval      = excluded.interval,
           repetitions   = excluded.repetitions,
           next_review   = excluded.next_review,
           last_reviewed = excluded.last_reviewed,
           total_count   = total_count + 1,
           correct_count = correct_count + ?,
           last_result   = excluded.last_result",
        params![
            data.card_id,
            data.ease_factor,
            data.interval,
            data.repetitions,
            data.next_review,
            data.last_reviewed,
            data.correct_increment,
            data.last_result,
            data.correct_increment,
        ],
    )?;
    log_attempt(
        &tx,
        &AttemptInput {
            card_id: &data.card_id,
            mode: &data.mode,
            correct: is_correct,
            quality: data.quality,
            response_ms: data.response_ms,
            answered_at: data.answered_at,
        },
    )?;
    tx.commit()?;
    Ok(())
}

pub fn record_activity(conn: &Connection, payload: &RecordActivityInput) -> Result<()> {
    conn.execute(
        "INSERT INTO study_activity (day, count, correct_count, total_count)
         VALUES (?, 1, ?, ?)
         ON CONFLICT(day) DO UPDATE SET
           count = count + 1,
           correct_count = correct_count + ?,
           total_count = total_count + ?",
        params![
            payload.today,
            payload.correct_inc,
            payload.total_inc,
            payload.correct_inc,
            payload.total_inc,
        ],
    )?;
    Ok(())
}

pub fn update_time_spent(conn: &Connection, today: &str, minutes: f64) -> Result<()> {
    if !minutes.is_finite() || minutes < 0.0 {
        return Err(CoreError::Validation(format!(
            "Invalid minutes value for time spent: {minutes}"
        )));
    }
    conn.execute(
        "INSERT INTO study_activity (day, count, time_spent)
         VALUES (?, 0, ?)
         ON CONFLICT(day) DO UPDATE SET time_spent = COALESCE(time_spent, 0) + excluded.time_spent",
        params![today, minutes],
    )?;
    Ok(())
}

pub fn get_activity_history(conn: &Connection) -> Result<Vec<ActivityHistoryRow>> {
    let mut stmt = conn.prepare("SELECT day, COALESCE(count, 0), COALESCE(time_spent, 0) FROM study_activity")?;
    let rows = stmt.query_map([], |r| {
        Ok(ActivityHistoryRow {
            day: r.get(0)?,
            count: r.get(1)?,
            time_spent: r.get(2)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn get_due_card_count(conn: &Connection, topic_id: &str) -> Result<i64> {
    let sql = format!(
        "SELECT COUNT(*) FROM cards c LEFT JOIN progress p ON c.id = p.card_id
         WHERE c.topic_id = ? AND {}",
        due_or_new_sql(TODAY_SQL)
    );
    let count: i64 = conn.query_row(&sql, params![topic_id], |r| r.get(0))?;
    Ok(count)
}

pub fn save_exam_session(conn: &Connection, payload: &SaveExamSessionInput) -> Result<String> {
    let id = payload
        .id
        .clone()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("sess_{}_{}", chrono::Utc::now().timestamp_millis(), &Uuid::new_v4().to_string()[..6]));
    let started_at = value_to_string_or_now(payload.started_at.as_ref());
    let finished_at = value_to_string_or_now(payload.finished_at.as_ref());
    let topic_id = payload.topic_id.as_deref().filter(|s| !s.is_empty());
    let answers = payload.answers.as_deref().unwrap_or("{}");

    conn.execute(
        "INSERT INTO exam_sessions (id, topic_id, mode, started_at, finished_at, score, total, answers)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET
           topic_id = excluded.topic_id,
           mode = excluded.mode,
           started_at = excluded.started_at,
           finished_at = excluded.finished_at,
           score = excluded.score,
           total = excluded.total,
           answers = excluded.answers",
        params![
            id,
            topic_id,
            payload.mode,
            started_at,
            finished_at,
            payload.score,
            payload.total,
            answers,
        ],
    )?;
    Ok(id)
}

pub fn get_exam_sessions(conn: &Connection, limit: i64) -> Result<Vec<ExamSessionRow>> {
    let mut stmt = conn.prepare(
        "SELECT e.id, e.topic_id, e.mode, e.started_at, e.finished_at, COALESCE(e.score, 0), COALESCE(e.total, 0), e.answers,
                t.name as topic_name, t.subject as topic_subject, t.description as topic_description
         FROM exam_sessions e
         LEFT JOIN topics t ON e.topic_id = t.id
         ORDER BY COALESCE(e.finished_at, e.started_at) DESC
         LIMIT ?",
    )?;
    let rows = stmt.query_map(params![limit], |r| {
        Ok(ExamSessionRow {
            id: r.get(0)?,
            topic_id: r.get(1)?,
            mode: r.get(2)?,
            started_at: sqlite_val_to_json(r.get(3)?),
            finished_at: sqlite_val_to_json(r.get(4)?),
            score: r.get(5)?,
            total: r.get(6)?,
            answers: r.get(7)?,
            topic_name: r.get(8)?,
            topic_subject: r.get(9)?,
            topic_description: r.get(10)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn delete_exam_session(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("DELETE FROM exam_sessions WHERE id = ?", params![id])?;
    Ok(())
}

pub fn clear_exam_sessions(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM exam_sessions", [])?;
    Ok(())
}
