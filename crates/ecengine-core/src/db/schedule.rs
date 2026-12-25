use crate::error::Result;
use rusqlite::{named_params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const SM2_CARD_TYPES: &[&str] = &["flashcard"];
pub const TODAY_SQL: &str = "date('now', 'localtime')";
pub const NEW_SQL: &str = "(p.next_review IS NULL OR p.next_review = '')";

pub fn due_sql(today: &str) -> String {
    format!("(p.next_review IS NOT NULL AND p.next_review <> '' AND p.next_review <= {today})")
}

pub fn due_or_new_sql(today: &str) -> String {
    format!("({NEW_SQL} OR {})", due_sql(today))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScheduleDay {
    pub date: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FlashcardSchedule {
    pub today: String,
    pub total: i64,
    pub new: i64,
    pub due: i64,
    pub future: i64,
    pub days: Vec<ScheduleDay>,
    pub later: i64,
}

pub fn get_flashcard_schedule(
    conn: &Connection,
    today_override: Option<&str>,
) -> Result<FlashcardSchedule> {
    let today: String = match today_override {
        Some(t) => t.to_string(),
        None => conn.query_row(&format!("SELECT {TODAY_SQL} AS today"), [], |r| r.get(0))?,
    };

    let card_types_cond = format!(
        "c.type IN ({})",
        SM2_CARD_TYPES
            .iter()
            .map(|t| format!("'{t}'"))
            .collect::<Vec<_>>()
            .join(", ")
    );

    let aggregate_sql = format!(
        "SELECT
          :today AS d0,
          date(:today, '+1 day') AS d1,
          date(:today, '+2 day') AS d2,
          date(:today, '+3 day') AS d3,
          date(:today, '+4 day') AS d4,
          date(:today, '+5 day') AS d5,
          date(:today, '+6 day') AS d6,
          COUNT(c.id) AS total,
          COALESCE(SUM(CASE WHEN {NEW_SQL} THEN 1 ELSE 0 END), 0) AS new_count,
          COALESCE(SUM(CASE WHEN {} THEN 1 ELSE 0 END), 0) AS due_count,
          COALESCE(SUM(CASE WHEN p.next_review > :today THEN 1 ELSE 0 END), 0) AS future_count
        FROM cards c
        LEFT JOIN progress p ON c.id = p.card_id
        WHERE {card_types_cond}",
        due_sql(":today")
    );

    let (d0, d1, d2, d3, d4, d5, d6, total, new_count, due_count, future_count): (
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        i64,
        i64,
        i64,
        i64,
    ) = conn.query_row(&aggregate_sql, named_params! { ":today": &today }, |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
            r.get(6)?,
            r.get(7)?,
            r.get(8)?,
            r.get(9)?,
            r.get(10)?,
        ))
    })?;

    let window_sql = format!(
        "SELECT p.next_review AS next_review, COUNT(*) AS count
         FROM cards c
         JOIN progress p ON c.id = p.card_id
         WHERE {card_types_cond}
           AND p.next_review > :today
         GROUP BY p.next_review"
    );

    let mut stmt = conn.prepare(&window_sql)?;
    let rows = stmt.query_map(named_params! { ":today": &today }, |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;

    let mut future_counts: HashMap<String, i64> = HashMap::new();
    let mut later: i64 = 0;

    for row in rows {
        let (next_review, count) = row?;
        future_counts.insert(next_review.clone(), count);
        if next_review > d6 {
            later += count;
        }
    }

    let window_dates = [d0.clone(), d1, d2, d3, d4, d5, d6];
    let days: Vec<ScheduleDay> = window_dates
        .into_iter()
        .enumerate()
        .map(|(idx, date)| {
            let count = if idx == 0 {
                due_count
            } else {
                *future_counts.get(&date).unwrap_or(&0)
            };
            ScheduleDay { date, count }
        })
        .collect();

    Ok(FlashcardSchedule {
        today: d0,
        total,
        new: new_count,
        due: due_count,
        future: future_count,
        days,
        later,
    })
}
