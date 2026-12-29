use crate::db::{ensure_gauntlet_tables, now_millis, today_local_day};
use crate::error::Result;
use chrono::{Local, TimeZone};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

pub const SUBJECT_CODES: [&str; 5] = ["MATH", "GEAS", "ELECS", "EST", "ECT"];

pub fn subject_db_name(code: &str) -> Option<&'static str> {
    match code {
        "MATH" => Some("Mathematics"),
        "GEAS" => Some("General Engineering & Applied Sciences"),
        "ELECS" => Some("Electronics Engineering"),
        "EST" => Some("Electronics Systems & Technologies"),
        "ECT" => Some("ECT"),
        _ => None,
    }
}

/// Returns all database `topics.subject` strings that match `code` (supports both the 5
/// built-in ECE/ECT subject codes and user-defined custom subject titles).
pub fn subject_db_match_values(code: &str) -> Vec<String> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let upper = trimmed.to_ascii_uppercase();
    match upper.as_str() {
        "MATH" => vec!["Mathematics".into(), "MATH".into()],
        "GEAS" => vec!["General Engineering & Applied Sciences".into(), "GEAS".into()],
        "ELECS" => vec!["Electronics Engineering".into(), "ELECS".into()],
        "EST" => vec!["Electronics Systems & Technologies".into(), "EST".into()],
        "ECT" => vec!["ECT".into(), "Electronics Technician".into()],
        _ => vec![trimmed.to_string()],
    }
}

fn db_name_to_code(name: &str) -> String {
    match name.trim() {
        "Mathematics" | "MATH" => "MATH".to_string(),
        "General Engineering & Applied Sciences" | "GEAS" => "GEAS".to_string(),
        "Electronics Engineering" | "ELECS" => "ELECS".to_string(),
        "Electronics Systems & Technologies" | "EST" => "EST".to_string(),
        "Electronics Technician" | "ECT" => "ECT".to_string(),
        other if !other.is_empty() => other.to_string(),
        _ => "MATH".to_string(),
    }
}

const NOT_PROBLEM_SOLVING: &str = "(
  NOT (
    (COALESCE(json_extract(c.data, '$.solutionImagePath'), '') != '' AND COALESCE(json_extract(c.data, '$.choices'), '') GLOB '*[0-9]*')
    OR
    (
      (
        COALESCE(json_extract(c.data, '$.choices[0]'), '') GLOB '[0-9]*'
        OR COALESCE(json_extract(c.data, '$.choices[0]'), '') GLOB '[-+.]*'
        OR COALESCE(json_extract(c.data, '$.choices[0]'), '') GLOB '([0-9]*'
        OR COALESCE(json_extract(c.data, '$.choices[0]'), '') GLOB '$*'
      )
      AND (
        COALESCE(json_extract(c.data, '$.choices[1]'), '') GLOB '[0-9]*'
        OR COALESCE(json_extract(c.data, '$.choices[1]'), '') GLOB '[-+.]*'
        OR COALESCE(json_extract(c.data, '$.choices[1]'), '') GLOB '([0-9]*'
        OR COALESCE(json_extract(c.data, '$.choices[1]'), '') GLOB '$*'
      )
    )
    OR
    (
      COALESCE(json_extract(c.data, '$.choices'), '') GLOB '*[0-9]*'
      AND (
        COALESCE(json_extract(c.data, '$.question'), '') LIKE 'Calculate %'
        OR COALESCE(json_extract(c.data, '$.question'), '') LIKE 'Determine %'
        OR COALESCE(json_extract(c.data, '$.question'), '') LIKE 'Compute %'
        OR COALESCE(json_extract(c.data, '$.question'), '') LIKE 'Find the %'
      )
    )
  )
)";

const VALID_MCQ: &str =
    "(json_type(c.data, '$.choices') = 'array' AND json_array_length(c.data, '$.choices') >= 2)";
const NOT_FLAGGED: &str = "(c.id NOT IN (SELECT card_id FROM gauntlet_flagged_cards))";
const ALLOWED_OVERRIDE: &str = "(c.id IN (SELECT card_id FROM gauntlet_allowed_cards))";

fn safe_parse(s: Option<String>) -> Option<Value> {
    s.and_then(|raw| serde_json::from_str(&raw).ok())
}

fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?",
        params![name],
        |r| r.get::<_, i64>(0),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

fn build_tos_topic_clause(topic_ids: &[String]) -> (String, Vec<String>) {
    if topic_ids.is_empty() {
        return ("1=1".to_string(), Vec::new());
    }
    let mut clauses = Vec::new();
    let mut extra_params = Vec::new();
    for tid in topic_ids {
        if let Some(prefix) = tid.strip_suffix(".0") {
            clauses.push("(c.tos_topic_id = ? OR c.tos_topic_id LIKE ?)".to_string());
            extra_params.push(tid.clone());
            extra_params.push(format!("{prefix}.%"));
        } else {
            clauses.push("c.tos_topic_id = ?".to_string());
            extra_params.push(tid.clone());
        }
    }
    (format!("({})", clauses.join(" OR ")), extra_params)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PoolSizesOptions {
    pub allow_solutions: Option<bool>,
    pub tos_topic_id: Option<String>,
    pub tos_topic_ids: Option<Vec<String>>,
    #[serde(default)]
    pub extra_subjects: Option<Vec<String>>,
}

pub fn get_pool_sizes(
    conn: &Connection,
    opts: &PoolSizesOptions,
) -> Result<HashMap<String, i64>> {
    let allow_solutions = opts.allow_solutions.unwrap_or(false);
    let topic_ids: Vec<String> = if let Some(ref ids) = opts.tos_topic_ids {
        if !ids.is_empty() {
            ids.clone()
        } else {
            opts.tos_topic_id.iter().cloned().collect()
        }
    } else {
        opts.tos_topic_id.iter().cloned().collect()
    };

    let solution_clause = if allow_solutions {
        "1=1".to_string()
    } else {
        format!("({NOT_PROBLEM_SOLVING} OR {ALLOWED_OVERRIDE})")
    };
    let (topic_clause, topic_params) = build_tos_topic_clause(&topic_ids);
    let mut subjects_to_check: Vec<String> = SUBJECT_CODES.iter().map(|s| (*s).to_string()).collect();
    if let Some(ref extras) = opts.extra_subjects {
        for s in extras {
            let t = s.trim();
            if !t.is_empty() && !subjects_to_check.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                subjects_to_check.push(t.to_string());
            }
        }
    }

    let mut out = HashMap::new();
    for code in subjects_to_check {
        let matches = subject_db_match_values(&code);
        if matches.is_empty() {
            continue;
        }
        let subj_placeholders = vec!["t.subject = ? COLLATE NOCASE"; matches.len()].join(" OR ");
        let sql = format!(
            "SELECT COUNT(*) AS n
             FROM cards c JOIN topics t ON t.id = c.topic_id
             WHERE c.type = 'mcq' AND ({subj_placeholders}) AND {solution_clause} AND {VALID_MCQ} AND {NOT_FLAGGED} AND {topic_clause}"
        );
        let mut p = Vec::with_capacity(matches.len() + topic_params.len());
        p.extend(matches);
        p.extend(topic_params.iter().cloned());
        let n: i64 = conn.query_row(&sql, params_from_iter(p.iter()), |r| r.get(0))?;
        out.insert(code, n);
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeakTopicStat {
    pub tos_topic_id: String,
    pub subject: String,
    pub total_answers: i64,
    pub correct_answers: i64,
    pub wrong_answers: i64,
    pub accuracy: f64,
}

pub fn get_weak_tos_topics(
    conn: &Connection,
    subject: Option<&str>,
    limit: i64,
    mode: Option<&str>,
    sort_by: &str,
    scope: &str,
) -> Result<Vec<WeakTopicStat>> {
    ensure_gauntlet_tables(conn)?;
    let has_attempt_log =
        scope == "all" && matches!(mode, None | Some("all")) && has_table(conn, "attempt_log");

    let mut attempts_sql =
        String::from("SELECT a.card_id, a.outcome, a.run_id FROM gauntlet_answers a");
    if has_attempt_log {
        attempts_sql.push_str(
            " UNION ALL SELECT card_id, CASE WHEN correct = 1 THEN 'correct' ELSE 'wrong' END as outcome, NULL as run_id FROM attempt_log",
        );
    }

    let mut sql = format!(
        "SELECT c.tos_topic_id,
                t.subject,
                COUNT(*) as total_answers,
                SUM(CASE WHEN a.outcome = 'correct' THEN 1 ELSE 0 END) as correct_answers,
                SUM(CASE WHEN a.outcome IN ('wrong', 'timeout') THEN 1 ELSE 0 END) as wrong_answers,
                CAST(SUM(CASE WHEN a.outcome = 'correct' THEN 1 ELSE 0 END) AS REAL) / COUNT(*) as accuracy
         FROM ({attempts_sql}) a
         JOIN cards c ON c.id = a.card_id
         JOIN topics t ON t.id = c.topic_id
         LEFT JOIN gauntlet_runs r ON r.id = a.run_id
         WHERE c.tos_topic_id IS NOT NULL AND c.tos_topic_id != ''"
    );

    let mut qparams: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(sub) = subject {
        let matches = subject_db_match_values(sub);
        if !matches.is_empty() {
            let ph = vec!["t.subject = ? COLLATE NOCASE"; matches.len()].join(" OR ");
            sql.push_str(&format!(" AND ({ph})"));
            for m in matches {
                qparams.push(rusqlite::types::Value::Text(m));
            }
        }
    }
    if let Some(m) = mode.filter(|m| *m != "all" && !m.is_empty()) {
        sql.push_str(" AND r.mode = ?");
        qparams.push(rusqlite::types::Value::Text(m.to_string()));
    }
    sql.push_str(" GROUP BY c.tos_topic_id HAVING total_answers >= 3 AND accuracy < 0.70");
    if sort_by == "misses" {
        sql.push_str(" ORDER BY wrong_answers DESC, accuracy ASC");
    } else {
        sql.push_str(" ORDER BY accuracy ASC, wrong_answers DESC");
    }
    sql.push_str(" LIMIT ?");
    qparams.push(rusqlite::types::Value::Integer(limit));

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(qparams.iter()), |r| {
        let raw_sub: String = r.get(1)?;
        let acc: f64 = r.get(5)?;
        Ok(WeakTopicStat {
            tos_topic_id: r.get(0)?,
            subject: db_name_to_code(&raw_sub).to_string(),
            total_answers: r.get(2)?,
            correct_answers: r.get(3)?,
            wrong_answers: r.get(4)?,
            accuracy: (acc * 100.0).round() / 100.0,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TosTopicPerformanceStat {
    pub tos_topic_id: String,
    pub code: String,
    pub subject: String,
    pub total_cards: i64,
    pub studied_cards: i64,
    pub total_answers: i64,
    pub correct_answers: i64,
    pub wrong_answers: i64,
    pub accuracy: Option<f64>,
    pub study_progress: f64,
}

fn compare_topic_codes(a: &str, b: &str) -> std::cmp::Ordering {
    let a_nums: Vec<i64> = a.split('.').map(|p| p.parse::<i64>().unwrap_or(0)).collect();
    let b_nums: Vec<i64> = b.split('.').map(|p| p.parse::<i64>().unwrap_or(0)).collect();
    let max_len = a_nums.len().max(b_nums.len());
    for i in 0..max_len {
        let av = *a_nums.get(i).unwrap_or(&0);
        let bv = *b_nums.get(i).unwrap_or(&0);
        if av != bv {
            return av.cmp(&bv);
        }
    }
    a.cmp(b)
}

pub fn get_tos_topic_performance_stats(
    conn: &Connection,
    subject: Option<&str>,
    scope: &str,
    sort_by: &str,
) -> Result<Vec<TosTopicPerformanceStat>> {
    ensure_gauntlet_tables(conn)?;
    let has_attempt_log = scope == "all" && has_table(conn, "attempt_log");
    let mut attempts_sql = String::from(
        "SELECT a.card_id, a.outcome, CASE WHEN a.outcome = 'correct' THEN 1 ELSE 0 END as is_correct FROM gauntlet_answers a",
    );
    if has_attempt_log {
        attempts_sql.push_str(
            " UNION ALL SELECT card_id, CASE WHEN correct = 1 THEN 'correct' ELSE 'wrong' END as outcome, correct as is_correct FROM attempt_log",
        );
    }

    let mut sql = format!(
        "WITH card_counts AS (
          SELECT c.tos_topic_id, t.subject, COUNT(DISTINCT c.id) as total_cards
          FROM cards c
          JOIN topics t ON t.id = c.topic_id
          WHERE c.tos_topic_id IS NOT NULL AND c.tos_topic_id != ''
          GROUP BY c.tos_topic_id
        ),
        answer_counts AS (
          SELECT c.tos_topic_id,
                 COUNT(*) as total_answers,
                 SUM(CASE WHEN u.outcome = 'correct' THEN 1 ELSE 0 END) as correct_answers,
                 SUM(CASE WHEN u.outcome IN ('wrong', 'timeout') THEN 1 ELSE 0 END) as wrong_answers,
                 COUNT(DISTINCT u.card_id) as studied_cards
          FROM ({attempts_sql}) u
          JOIN cards c ON c.id = u.card_id
          WHERE c.tos_topic_id IS NOT NULL AND c.tos_topic_id != ''
          GROUP BY c.tos_topic_id
        )
        SELECT cc.tos_topic_id, cc.subject, cc.total_cards,
               COALESCE(ac.studied_cards, 0), COALESCE(ac.total_answers, 0),
               COALESCE(ac.correct_answers, 0), COALESCE(ac.wrong_answers, 0)
        FROM card_counts cc
        LEFT JOIN answer_counts ac ON ac.tos_topic_id = cc.tos_topic_id"
    );

    let mut qparams: Vec<String> = Vec::new();
    if let Some(sub) = subject {
        let matches = subject_db_match_values(sub);
        if !matches.is_empty() {
            let ph = vec!["cc.subject = ? COLLATE NOCASE"; matches.len()].join(" OR ");
            sql.push_str(&format!(" WHERE ({ph})"));
            qparams.extend(matches);
        }
    }

    let mut stmt = conn.prepare(&sql)?;
    let mut stats: Vec<TosTopicPerformanceStat> = stmt
        .query_map(params_from_iter(qparams.iter()), |r| {
            let tos_topic_id: String = r.get(0)?;
            let raw_sub: String = r.get(1)?;
            let total_cards: i64 = r.get(2)?;
            let studied_cards: i64 = r.get(3)?;
            let total_answers: i64 = r.get(4)?;
            let correct_answers: i64 = r.get(5)?;
            let wrong_answers: i64 = r.get(6)?;

            let topic_code = tos_topic_id
                .split_once('-')
                .map(|(_, rest)| rest.to_string())
                .unwrap_or_else(|| tos_topic_id.clone());
            let accuracy = if total_answers > 0 {
                Some(((correct_answers as f64 / total_answers as f64) * 100.0).round() / 100.0)
            } else {
                None
            };
            let study_progress = if total_cards > 0 {
                ((studied_cards as f64 / total_cards as f64) * 1000.0).round() / 10.0
            } else {
                0.0
            };

            Ok(TosTopicPerformanceStat {
                tos_topic_id,
                code: topic_code,
                subject: db_name_to_code(&raw_sub).to_string(),
                total_cards,
                studied_cards,
                total_answers,
                correct_answers,
                wrong_answers,
                accuracy,
                study_progress,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    let sub_rank = |s: &str| match s {
        "MATH" => 0,
        "GEAS" => 1,
        "ELECS" => 2,
        "EST" => 3,
        _ => 4,
    };

    stats.sort_by(|a, b| match sort_by {
        "accuracy_asc" => match (a.accuracy, b.accuracy) {
            (None, None) => compare_topic_codes(&a.code, &b.code),
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(aa), Some(ba)) => aa
                .partial_cmp(&ba)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.wrong_answers.cmp(&a.wrong_answers)),
        },
        "accuracy_desc" => match (a.accuracy, b.accuracy) {
            (None, None) => compare_topic_codes(&a.code, &b.code),
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some(aa), Some(ba)) => ba
                .partial_cmp(&aa)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.total_answers.cmp(&a.total_answers)),
        },
        "misses" => b
            .wrong_answers
            .cmp(&a.wrong_answers)
            .then_with(|| compare_topic_codes(&a.code, &b.code)),
        "attempts" => b
            .total_answers
            .cmp(&a.total_answers)
            .then_with(|| compare_topic_codes(&a.code, &b.code)),
        _ => sub_rank(&a.subject)
            .cmp(&sub_rank(&b.subject))
            .then_with(|| compare_topic_codes(&a.code, &b.code)),
    });

    Ok(stats)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SampledQuestionRow {
    pub id: String,
    pub topic_id: String,
    #[serde(rename = "type")]
    pub card_type: String,
    pub data: String,
    pub difficulty: Option<String>,
    pub tags: Option<String>,
    pub is_custom: Option<i64>,
    pub created_at: Option<i64>,
    pub tos_topic_id: Option<String>,
    pub subject: String,
    pub subject_code: String,
    pub deck_name: String,
    pub card_number: usize,
    pub total_in_deck: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubjectCount {
    pub subject: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetQuestionsInput {
    pub counts: Vec<SubjectCount>,
    #[serde(default)]
    pub exclude_ids: Vec<String>,
    #[serde(default)]
    pub allow_solutions: bool,
    pub tos_topic_id: Option<String>,
    pub tos_topic_ids: Option<Vec<String>>,
    pub scope: Option<String>,
}

/// Fast in-memory Fisher-Yates shuffle seeded by timestamp (avoids expensive SQLite `ORDER BY RANDOM()`).
fn shuffle_slice<T>(slice: &mut [T], seed: u64) {
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    let len = slice.len();
    for i in (1..len).rev() {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let j = (z as usize) % (i + 1);
        slice.swap(i, j);
    }
}

/// Optimized Gauntlet question sampler:
/// - Supports both built-in ECE subjects and user-defined custom subjects.
/// - Single fast SQL candidate pass + lightweight aggregated telemetry map (no `ORDER BY RANDOM()`).
/// - 24-hour recency cooldown (with graceful fallback when the eligible pool is small).
/// - Stratified pedagogical blend: ~35% weak/missed, ~45% unseen, ~20% spaced review.
/// - Computes `card_number` / `total_in_deck` only for the final sampled cards.
#[allow(clippy::too_many_arguments)]
pub fn sample_questions(
    conn: &Connection,
    subject: &str,
    count: i64,
    exclude_ids: &[String],
    allow_solutions: bool,
    tos_topic_id: Option<&str>,
    tos_topic_ids: Option<&[String]>,
    scope: &str,
) -> Result<Vec<SampledQuestionRow>> {
    if count <= 0 {
        return Ok(Vec::new());
    }
    let subj_matches = subject_db_match_values(subject);
    if subj_matches.is_empty() {
        return Ok(Vec::new());
    }
    let target_n = count as usize;

    let filter_topic_ids: Vec<String> = match tos_topic_ids {
        Some(ids) if !ids.is_empty() => ids.to_vec(),
        _ => tos_topic_id.map(|s| vec![s.to_string()]).unwrap_or_default(),
    };
    let solution_clause = if allow_solutions {
        "1=1".to_string()
    } else {
        format!("({NOT_PROBLEM_SOLVING} OR {ALLOWED_OVERRIDE})")
    };
    let weak_topics: HashSet<String> =
        get_weak_tos_topics(conn, Some(subject), 5, None, "accuracy", scope)
            .unwrap_or_default()
            .into_iter()
            .map(|w| w.tos_topic_id)
            .collect();
    let (topic_clause, extra_params) = build_tos_topic_clause(&filter_topic_ids);
    let exclude_set: HashSet<&str> = exclude_ids.iter().map(String::as_str).collect();

    // 1. Single fast pass to fetch eligible candidate cards (NOT EXISTS instead of NOT IN)
    let subj_placeholders = vec!["t.subject = ? COLLATE NOCASE"; subj_matches.len()].join(" OR ");
    let sql = format!(
        "SELECT c.id, c.topic_id, c.type, c.data, c.difficulty, c.tags, c.is_custom, c.created_at,
                c.tos_topic_id, t.subject, t.name AS deck_name, c.order_index
         FROM cards c
         JOIN topics t ON t.id = c.topic_id
         WHERE c.type = 'mcq'
           AND ({subj_placeholders})
           AND {solution_clause}
           AND {VALID_MCQ}
           AND NOT EXISTS (SELECT 1 FROM gauntlet_flagged_cards f WHERE f.card_id = c.id)
           AND {topic_clause}"
    );

    let mut qparams: Vec<rusqlite::types::Value> = Vec::new();
    for sm in &subj_matches {
        qparams.push(rusqlite::types::Value::Text(sm.clone()));
    }
    for ep in extra_params {
        qparams.push(rusqlite::types::Value::Text(ep));
    }

    struct Candidate {
        row: SampledQuestionRow,
        order_index: i64,
    }

    let mut stmt = conn.prepare(&sql)?;
    let candidates: Vec<Candidate> = stmt
        .query_map(params_from_iter(qparams.iter()), |r| {
            let deck_name: Option<String> = r.get(10)?;
            Ok(Candidate {
                row: SampledQuestionRow {
                    id: r.get(0)?,
                    topic_id: r.get(1)?,
                    card_type: r.get(2)?,
                    data: r.get(3)?,
                    difficulty: r.get(4)?,
                    tags: r.get(5)?,
                    is_custom: r.get(6)?,
                    created_at: r.get(7)?,
                    tos_topic_id: r.get(8)?,
                    subject: r.get(9)?,
                    subject_code: subject.to_string(),
                    deck_name: deck_name.unwrap_or_else(|| "Deck".to_string()),
                    card_number: 1,
                    total_in_deck: 1,
                },
                order_index: r.get::<_, Option<i64>>(11)?.unwrap_or(0),
            })
        })?
        .filter_map(|res| res.ok())
        .filter(|c| !exclude_set.contains(c.row.id.as_str()))
        .collect();

    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    // 2. Aggregated per-card telemetry (last_ts, wrong_cnt, correct_cnt) in one lightweight query
    let has_attempt_log = scope == "all" && has_table(conn, "attempt_log");
    let telem_sql = if has_attempt_log {
        "SELECT card_id, MAX(ts), SUM(wrong), SUM(correct) FROM (
            SELECT card_id, answered_at AS ts,
                   CASE WHEN outcome IN ('wrong','timeout') THEN 1 ELSE 0 END AS wrong,
                   CASE WHEN outcome = 'correct' THEN 1 ELSE 0 END AS correct
            FROM gauntlet_answers
            UNION ALL
            SELECT card_id, ts,
                   CASE WHEN correct = 0 THEN 1 ELSE 0 END AS wrong,
                   CASE WHEN correct = 1 THEN 1 ELSE 0 END AS correct
            FROM attempt_log
        ) GROUP BY card_id"
    } else {
        "SELECT card_id, MAX(answered_at),
                SUM(CASE WHEN outcome IN ('wrong','timeout') THEN 1 ELSE 0 END),
                SUM(CASE WHEN outcome = 'correct' THEN 1 ELSE 0 END)
         FROM gauntlet_answers
         GROUP BY card_id"
    };

    let mut telemetry: HashMap<String, (i64, i64, i64)> = HashMap::new();
    if let Ok(mut tstmt) = conn.prepare(telem_sql) {
        if let Ok(rows) = tstmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                r.get::<_, Option<i64>>(3)?.unwrap_or(0),
            ))
        }) {
            for (cid, last_ts, w, c) in rows.flatten() {
                telemetry.insert(cid, (last_ts, w, c));
            }
        }
    }

    // 3. Apply 24-hour recency cooldown & partition into Weak/Missed, Unseen, Review buckets
    let now_ms = now_millis();
    let cooldown_cutoff = now_ms - 86_400_000; // 24 hours

    let mut weak_bucket: Vec<Candidate> = Vec::new();
    let mut unseen_bucket: Vec<Candidate> = Vec::new();
    let mut review_bucket: Vec<(i64, Candidate)> = Vec::new();
    let mut recent_fallback: Vec<(i64, Candidate)> = Vec::new();

    for cand in candidates {
        let in_weak_topic = cand
            .row
            .tos_topic_id
            .as_deref()
            .is_some_and(|tid| weak_topics.contains(tid));

        match telemetry.get(&cand.row.id) {
            None => {
                if in_weak_topic {
                    weak_bucket.push(cand);
                } else {
                    unseen_bucket.push(cand);
                }
            }
            Some(&(last_ts, wrong_cnt, correct_cnt)) => {
                if last_ts >= cooldown_cutoff {
                    recent_fallback.push((last_ts, cand));
                } else if in_weak_topic || wrong_cnt > correct_cnt {
                    weak_bucket.push(cand);
                } else {
                    review_bucket.push((last_ts, cand));
                }
            }
        }
    }

    let seed = (now_ms as u64).wrapping_mul(0x517C_C1B7_2722_0A95);
    shuffle_slice(&mut weak_bucket, seed ^ 1);
    shuffle_slice(&mut unseen_bucket, seed ^ 2);
    // Oldest-reviewed first, with light jitter inside review bucket
    review_bucket.sort_by_key(|(ts, _)| *ts);
    let mut review_cands: Vec<Candidate> = review_bucket.into_iter().map(|(_, c)| c).collect();
    if review_cands.len() > 4 {
        let head = (review_cands.len() / 2).max(target_n);
        let head = head.min(review_cands.len());
        shuffle_slice(&mut review_cands[..head], seed ^ 3);
    }

    // Stratified blend: 35% Weak/Missed, 45% Unseen, 20% Spaced Review
    let want_weak = ((target_n as f64) * 0.35).round() as usize;
    let want_unseen = ((target_n as f64) * 0.45).round() as usize;
    let want_review = target_n.saturating_sub(want_weak + want_unseen);

    let mut chosen: Vec<Candidate> = Vec::with_capacity(target_n);
    let take_from = |src: &mut Vec<Candidate>, dst: &mut Vec<Candidate>, n: usize| {
        let k = n.min(src.len());
        dst.extend(src.drain(..k));
    };

    take_from(&mut weak_bucket, &mut chosen, want_weak);
    take_from(&mut unseen_bucket, &mut chosen, want_unseen);
    take_from(&mut review_cands, &mut chosen, want_review);

    // Backfill any shortfall from remaining non-recent buckets
    if chosen.len() < target_n {
        let rem = target_n - chosen.len();
        take_from(&mut unseen_bucket, &mut chosen, rem);
    }
    if chosen.len() < target_n {
        let rem = target_n - chosen.len();
        take_from(&mut weak_bucket, &mut chosen, rem);
    }
    if chosen.len() < target_n {
        let rem = target_n - chosen.len();
        take_from(&mut review_cands, &mut chosen, rem);
    }
    // Graceful fallback to recent (<24h) cards only if non-recent pool was exhausted (oldest first)
    if chosen.len() < target_n && !recent_fallback.is_empty() {
        recent_fallback.sort_by_key(|(ts, _)| *ts);
        let rem = target_n - chosen.len();
        for (_, c) in recent_fallback.into_iter().take(rem) {
            chosen.push(c);
        }
    }

    // Shuffle final batch so weak/unseen/review cards are interleaved naturally
    shuffle_slice(&mut chosen, seed ^ 4);

    // 4. Lightweight deck position lookup ONLY for the final sampled cards (no full-deck scans)
    let mut pos_stmt = conn.prepare(
        "SELECT
           (SELECT COUNT(*) FROM cards WHERE topic_id = ?1
              AND (COALESCE(order_index, 0) < ?2
                   OR (COALESCE(order_index, 0) = ?2 AND COALESCE(created_at, 0) <= ?3))),
           (SELECT COUNT(*) FROM cards WHERE topic_id = ?1)",
    )?;
    let mut sampled = Vec::with_capacity(chosen.len());
    for mut cand in chosen {
        let created = cand.row.created_at.unwrap_or(0);
        if let Ok((num, total)) = pos_stmt.query_row(
            params![cand.row.topic_id, cand.order_index, created],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        ) {
            cand.row.card_number = (num.max(1)) as usize;
            cand.row.total_in_deck = (total.max(1)) as usize;
        }
        sampled.push(cand.row);
    }

    Ok(sampled)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RatingEntryInput {
    pub rating: f64,
    pub answers: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletAnswerInput {
    pub seq: i64,
    pub card_id: String,
    pub subject: String,
    pub chosen: Option<i64>,
    pub answer_index: i64,
    pub outcome: String,
    pub time_ms: i64,
    pub par_ms: i64,
    pub points: i64,
    pub streak_after: i64,
    pub choices: Vec<String>,
    pub answered_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletRunInput {
    pub id: String,
    pub started_at: i64,
    pub ended_at: i64,
    pub mode: String,
    pub config: Option<Value>,
    pub rated: bool,
    pub score: i64,
    pub answered: i64,
    pub correct: i64,
    pub wrong: i64,
    pub skipped: i64,
    pub best_streak: i64,
    pub duration_ms: i64,
    pub end_reason: String,
    pub ratings_before: Option<HashMap<String, RatingEntryInput>>,
    pub ratings_after: Option<HashMap<String, RatingEntryInput>>,
    pub subject_breakdown: Option<Value>,
    pub answers: Vec<GauntletAnswerInput>,
}

pub fn save_run(conn: &mut Connection, run: &GauntletRunInput) -> Result<()> {
    let has_progress = has_table(conn, "progress");
    let tx = conn.transaction()?;

    tx.execute(
        "INSERT INTO gauntlet_runs
          (id, started_at, ended_at, mode, config, rated, score, answered, correct, wrong, skipped,
           best_streak, duration_ms, end_reason, ratings_before, ratings_after, subject_breakdown)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            run.id,
            run.started_at,
            run.ended_at,
            run.mode,
            serde_json::to_string(&run.config.clone().unwrap_or_else(|| json!({})))?,
            i32::from(run.rated),
            run.score,
            run.answered,
            run.correct,
            run.wrong,
            run.skipped,
            run.best_streak,
            run.duration_ms,
            run.end_reason,
            run.ratings_before.as_ref().map(serde_json::to_string).transpose()?,
            run.ratings_after.as_ref().map(serde_json::to_string).transpose()?,
            run.subject_breakdown.as_ref().map(serde_json::to_string).transpose()?,
        ],
    )?;

    let local_today = today_local_day();
    {
        let mut insert_answer = tx.prepare(
            "INSERT INTO gauntlet_answers
              (run_id, seq, card_id, subject, chosen, answer_index, outcome, time_ms, par_ms, points, streak_after, choices, answered_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )?;
        let mut upsert_correct = if has_progress {
            Some(tx.prepare(
                "INSERT INTO progress
                  (card_id, ease_factor, interval, repetitions,
                   correct_count, total_count, last_result, last_reviewed)
                 VALUES (?, 2.5, 1, 0, 1, 1, 'correct', ?)
                 ON CONFLICT(card_id) DO UPDATE SET
                   total_count   = total_count + 1,
                   correct_count = correct_count + 1,
                   last_result   = 'correct',
                   last_reviewed = excluded.last_reviewed",
            )?)
        } else {
            None
        };
        let mut touch_wrong = if has_progress {
            Some(tx.prepare(
                "INSERT INTO progress
                  (card_id, ease_factor, interval, repetitions,
                   correct_count, total_count, last_result, last_reviewed)
                 VALUES (?, 2.5, 1, 0, 0, 1, 'wrong', ?)
                 ON CONFLICT(card_id) DO UPDATE SET
                   total_count   = total_count + 1,
                   last_result   = CASE WHEN progress.last_result = 'correct' THEN 'correct' ELSE 'wrong' END,
                   last_reviewed = excluded.last_reviewed",
            )?)
        } else {
            None
        };

        for a in &run.answers {
            insert_answer.execute(params![
                run.id,
                a.seq,
                a.card_id,
                a.subject,
                a.chosen,
                a.answer_index,
                a.outcome,
                a.time_ms,
                a.par_ms,
                a.points,
                a.streak_after,
                serde_json::to_string(&a.choices)?,
                a.answered_at,
            ])?;
            if a.outcome == "correct" {
                if let Some(stmt) = upsert_correct.as_mut() {
                    let _ = stmt.execute(params![a.card_id, local_today]);
                }
            } else if a.outcome == "wrong" || a.outcome == "timeout" {
                if let Some(stmt) = touch_wrong.as_mut() {
                    let _ = stmt.execute(params![a.card_id, local_today]);
                }
            }
        }
    }

    if run.rated {
        if let Some(ref ratings) = run.ratings_after {
            let mut upsert_rating = tx.prepare(
                "INSERT INTO gauntlet_ratings (subject, rating, answers, peak, updated_at)
                 VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT(subject) DO UPDATE SET
                   rating = excluded.rating,
                   answers = excluded.answers,
                   peak = MAX(COALESCE(gauntlet_ratings.peak, excluded.rating), excluded.rating),
                   updated_at = excluded.updated_at",
            )?;
            for (subject, entry) in ratings {
                upsert_rating.execute(params![
                    subject,
                    entry.rating,
                    entry.answers,
                    entry.rating,
                    run.ended_at,
                ])?;
            }
        }
    }

    tx.commit()?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GauntletRatingRow {
    pub subject: String,
    pub rating: f64,
    pub answers: i64,
    pub peak: Option<f64>,
}

pub fn get_ratings(conn: &Connection) -> Result<Vec<GauntletRatingRow>> {
    let mut stmt = conn.prepare("SELECT subject, rating, answers, peak FROM gauntlet_ratings")?;
    let rows = stmt.query_map([], |r| {
        Ok(GauntletRatingRow {
            subject: r.get(0)?,
            rating: r.get(1)?,
            answers: r.get(2)?,
            peak: r.get(3)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletRunRow {
    pub id: String,
    pub started_at: i64,
    pub ended_at: i64,
    pub mode: String,
    pub config: Option<Value>,
    pub rated: bool,
    pub score: i64,
    pub answered: i64,
    pub correct: i64,
    pub wrong: i64,
    pub skipped: i64,
    pub best_streak: i64,
    pub duration_ms: i64,
    pub end_reason: String,
    pub ratings_before: Option<Value>,
    pub ratings_after: Option<Value>,
    pub subject_breakdown: Option<Value>,
}

pub fn get_runs(conn: &Connection, limit: i64, offset: i64) -> Result<Vec<GauntletRunRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, started_at, ended_at, mode, config, rated, score, answered, correct, wrong, skipped,
                best_streak, duration_ms, end_reason, ratings_before, ratings_after, subject_breakdown
         FROM gauntlet_runs ORDER BY started_at DESC LIMIT ? OFFSET ?",
    )?;
    let rows = stmt.query_map(params![limit, offset], |r| {
        let rated_int: i64 = r.get(5)?;
        Ok(GauntletRunRow {
            id: r.get(0)?,
            started_at: r.get(1)?,
            ended_at: r.get(2)?,
            mode: r.get(3)?,
            config: safe_parse(r.get(4)?),
            rated: rated_int != 0,
            score: r.get(6)?,
            answered: r.get(7)?,
            correct: r.get(8)?,
            wrong: r.get(9)?,
            skipped: r.get(10)?,
            best_streak: r.get(11)?,
            duration_ms: r.get(12)?,
            end_reason: r.get(13)?,
            ratings_before: safe_parse(r.get(14)?),
            ratings_after: safe_parse(r.get(15)?),
            subject_breakdown: safe_parse(r.get(16)?),
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletAnswerRow {
    pub seq: i64,
    pub card_id: String,
    pub subject: String,
    pub chosen: Option<i64>,
    pub answer_index: i64,
    pub outcome: String,
    pub time_ms: i64,
    pub par_ms: i64,
    pub points: i64,
    pub streak_after: i64,
    pub choices: Vec<String>,
    pub answered_at: i64,
}

pub fn get_run_answers(conn: &Connection, run_id: &str) -> Result<Vec<GauntletAnswerRow>> {
    let mut stmt = conn.prepare(
        "SELECT seq, card_id, subject, chosen, answer_index, outcome, time_ms, par_ms, points, streak_after, choices, answered_at
         FROM gauntlet_answers WHERE run_id = ? ORDER BY seq",
    )?;
    let rows = stmt.query_map(params![run_id], |r| {
        let choices_raw: Option<String> = r.get(10)?;
        let choices: Vec<String> = choices_raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Ok(GauntletAnswerRow {
            seq: r.get(0)?,
            card_id: r.get(1)?,
            subject: r.get(2)?,
            chosen: r.get(3)?,
            answer_index: r.get(4)?,
            outcome: r.get(5)?,
            time_ms: r.get(6)?,
            par_ms: r.get(7)?,
            points: r.get(8)?,
            streak_after: r.get(9)?,
            choices,
            answered_at: r.get(11)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletBestRow {
    pub mode: String,
    pub best_score: i64,
    pub best_streak: i64,
    pub runs: i64,
}

pub fn get_bests(conn: &Connection) -> Result<Vec<GauntletBestRow>> {
    let mut stmt = conn.prepare(
        "SELECT mode, MAX(score) AS bestScore, MAX(best_streak) AS bestStreak, COUNT(*) AS runs
         FROM gauntlet_runs GROUP BY mode",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(GauntletBestRow {
            mode: r.get(0)?,
            best_score: r.get(1)?,
            best_streak: r.get(2)?,
            runs: r.get(3)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletPaceRow {
    pub subject: String,
    pub n: i64,
    pub avg_ms: f64,
}

pub fn get_pace_stats(conn: &Connection) -> Result<Vec<GauntletPaceRow>> {
    let mut stmt = conn.prepare(
        "SELECT subject, COUNT(*) AS n, AVG(time_ms) AS avgMs
         FROM (
           SELECT subject, time_ms FROM gauntlet_answers
           WHERE outcome IN ('correct','wrong') AND time_ms >= 1200
           ORDER BY id DESC LIMIT 800
         )
         GROUP BY subject",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(GauntletPaceRow {
            subject: r.get(0)?,
            n: r.get(1)?,
            avg_ms: r.get(2)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn clear_gauntlet_data(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM gauntlet_answers", [])?;
    conn.execute("DELETE FROM gauntlet_runs", [])?;
    conn.execute("DELETE FROM gauntlet_ratings", [])?;
    let _ = conn.execute("DELETE FROM gauntlet_flagged_cards", []);
    let _ = conn.execute("DELETE FROM gauntlet_allowed_cards", []);
    let _ = conn.execute("DELETE FROM gauntlet_daily_review_elo", []);
    Ok(())
}

pub fn reset_ratings(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM gauntlet_ratings", [])?;
    Ok(())
}

pub fn flag_question(conn: &Connection, card_id: &str, reason: Option<&str>) -> Result<()> {
    ensure_gauntlet_tables(conn)?;
    conn.execute(
        "INSERT INTO gauntlet_flagged_cards (card_id, reason, flagged_at)
         VALUES (?, ?, ?)
         ON CONFLICT(card_id) DO UPDATE SET reason = excluded.reason, flagged_at = excluded.flagged_at",
        params![card_id, reason, now_millis()],
    )?;
    conn.execute(
        "DELETE FROM gauntlet_allowed_cards WHERE card_id = ?",
        params![card_id],
    )?;
    Ok(())
}

pub fn unflag_question(conn: &Connection, card_id: &str) -> Result<()> {
    ensure_gauntlet_tables(conn)?;
    conn.execute(
        "DELETE FROM gauntlet_flagged_cards WHERE card_id = ?",
        params![card_id],
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO gauntlet_allowed_cards (card_id, allowed_at) VALUES (?, ?)",
        params![card_id, now_millis()],
    )?;
    Ok(())
}

pub fn reinsert_questions(conn: &mut Connection, card_ids: &[String]) -> Result<()> {
    ensure_gauntlet_tables(conn)?;
    let now = now_millis();
    let tx = conn.transaction()?;
    {
        let mut del_flag = tx.prepare("DELETE FROM gauntlet_flagged_cards WHERE card_id = ?")?;
        let mut ins_allow = tx.prepare(
            "INSERT OR REPLACE INTO gauntlet_allowed_cards (card_id, allowed_at) VALUES (?, ?)",
        )?;
        for id in card_ids {
            del_flag.execute(params![id])?;
            ins_allow.execute(params![id, now])?;
        }
    }
    tx.commit()?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlaggedQuestionInfo {
    pub reason: Option<String>,
    pub flagged_at: i64,
}

pub fn get_flagged_questions(
    conn: &Connection,
    card_ids: Option<&[String]>,
) -> Result<HashMap<String, FlaggedQuestionInfo>> {
    let mut map = HashMap::new();
    if let Some(ids) = card_ids.filter(|v| !v.is_empty()) {
        let mut stmt = conn.prepare(
            "SELECT card_id, reason, flagged_at FROM gauntlet_flagged_cards WHERE card_id IN (SELECT value FROM json_each(?))",
        )?;
        let rows = stmt.query_map(params![serde_json::to_string(ids)?], |r| {
            Ok((
                r.get::<_, String>(0)?,
                FlaggedQuestionInfo {
                    reason: r.get(1)?,
                    flagged_at: r.get(2)?,
                },
            ))
        })?;
        for row in rows {
            let (id, info) = row?;
            map.insert(id, info);
        }
    } else {
        let mut stmt =
            conn.prepare("SELECT card_id, reason, flagged_at FROM gauntlet_flagged_cards")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                FlaggedQuestionInfo {
                    reason: r.get(1)?,
                    flagged_at: r.get(2)?,
                },
            ))
        })?;
        for row in rows {
            let (id, info) = row?;
            map.insert(id, info);
        }
    }
    Ok(map)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedQuestionsOptions {
    #[serde(rename = "type")]
    pub mode: Option<String>,
    pub subject: Option<String>,
    pub reason: Option<String>,
    pub search: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedGauntletCard {
    pub id: String,
    pub topic_id: String,
    #[serde(rename = "type")]
    pub card_type: String,
    pub subject: String,
    pub deck_name: String,
    pub tos_topic_id: Option<String>,
    pub question: String,
    pub choices: Vec<String>,
    pub answer: i64,
    pub explanation: String,
    pub image_path: Option<String>,
    pub solution_image_path: Option<String>,
    pub difficulty: String,
    pub reason: String,
    pub flagged_at: i64,
    pub exclusion_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedGauntletResult {
    pub cards: Vec<ExcludedGauntletCard>,
    pub total: i64,
    pub total_excluded_count: i64,
    pub flagged_count: i64,
    pub auto_excluded_count: i64,
    pub reasons_breakdown: HashMap<String, i64>,
    pub subjects_breakdown: HashMap<String, i64>,
}

const SUBJECT_CASE_SQL: &str = "CASE
  WHEN t.subject IN ('Mathematics', 'MATH') OR c.tos_topic_id LIKE 'MATH-%' THEN 'MATH'
  WHEN t.subject IN ('General Engineering & Applied Sciences', 'GEAS') OR c.tos_topic_id LIKE 'GEAS-%' THEN 'GEAS'
  WHEN t.subject IN ('Electronics Engineering', 'ELECS') OR c.tos_topic_id LIKE 'ELECS-%' THEN 'ELECS'
  WHEN t.subject IN ('Electronics Systems & Technologies', 'EST') OR c.tos_topic_id LIKE 'EST-%' THEN 'EST'
  WHEN t.subject IN ('Electronics Technician', 'ECT') OR c.tos_topic_id LIKE 'ECT-%' THEN 'ECT'
  WHEN t.subject IS NOT NULL AND TRIM(t.subject) != '' THEN TRIM(t.subject)
  ELSE 'OTHER'
END";

pub fn get_excluded_gauntlet_questions(
    conn: &Connection,
    opts: &ExcludedQuestionsOptions,
) -> Result<ExcludedGauntletResult> {
    ensure_gauntlet_tables(conn)?;
    let mode = opts.mode.as_deref().unwrap_or("all");
    let limit = opts.limit.unwrap_or(50);
    let offset = opts.offset.unwrap_or(0);
    let search = opts.search.as_deref().map(str::trim).unwrap_or("");
    let subject_filter = opts
        .subject
        .as_deref()
        .filter(|s| !s.is_empty() && *s != "ALL");
    let reason_filter = opts
        .reason
        .as_deref()
        .filter(|s| !s.is_empty() && *s != "ALL");

    let flagged_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM cards c JOIN gauntlet_flagged_cards f ON f.card_id = c.id WHERE c.type = 'mcq'",
        [],
        |r| r.get(0),
    )?;
    let auto_excluded_count: i64 = conn.query_row(
        &format!(
            "SELECT COUNT(*) FROM cards c
             WHERE c.type = 'mcq' AND {VALID_MCQ} AND NOT ({NOT_PROBLEM_SOLVING})
               AND c.id NOT IN (SELECT card_id FROM gauntlet_flagged_cards)
               AND c.id NOT IN (SELECT card_id FROM gauntlet_allowed_cards)"
        ),
        [],
        |r| r.get(0),
    )?;
    let total_excluded_count = flagged_count + auto_excluded_count;

    let mut reasons_breakdown = HashMap::new();
    {
        let mut stmt = conn.prepare(&format!(
            "SELECT COALESCE(f.reason, 'Problem Solving (Calculation Heuristic)') as reason, COUNT(*) as cnt
             FROM cards c
             LEFT JOIN gauntlet_flagged_cards f ON f.card_id = c.id
             WHERE c.type = 'mcq'
               AND (f.card_id IS NOT NULL OR (c.id NOT IN (SELECT card_id FROM gauntlet_allowed_cards) AND NOT ({NOT_PROBLEM_SOLVING})))
             GROUP BY 1 ORDER BY cnt DESC"
        ))?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (r, cnt) = row?;
            reasons_breakdown.insert(r, cnt);
        }
    }

    let subject_where = match mode {
        "flagged" => "AND f.card_id IS NOT NULL".to_string(),
        "problem_solving" => format!(
            "AND f.card_id IS NULL AND c.id NOT IN (SELECT card_id FROM gauntlet_allowed_cards) AND NOT ({NOT_PROBLEM_SOLVING})"
        ),
        _ => format!(
            "AND (f.card_id IS NOT NULL OR (c.id NOT IN (SELECT card_id FROM gauntlet_allowed_cards) AND NOT ({NOT_PROBLEM_SOLVING})))"
        ),
    };
    let mut subjects_breakdown: HashMap<String, i64> = SUBJECT_CODES
        .iter()
        .map(|s| ((*s).to_string(), 0))
        .collect();
    {
        let mut stmt = conn.prepare(&format!(
            "SELECT {SUBJECT_CASE_SQL} as subject_code, COUNT(*) as cnt
             FROM cards c JOIN topics t ON t.id = c.topic_id
             LEFT JOIN gauntlet_flagged_cards f ON f.card_id = c.id
             WHERE c.type = 'mcq' {subject_where}
             GROUP BY 1"
        ))?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (code, cnt) = row?;
            if subjects_breakdown.contains_key(&code) {
                subjects_breakdown.insert(code, cnt);
            }
        }
    }

    let mut where_clauses: Vec<String> = vec!["c.type = 'mcq'".into()];
    let mut qparams: Vec<rusqlite::types::Value> = Vec::new();

    match mode {
        "flagged" => {
            where_clauses.push("f.card_id IS NOT NULL".into());
            if let Some(rf) = reason_filter {
                where_clauses.push("f.reason = ?".into());
                qparams.push(rusqlite::types::Value::Text(rf.to_string()));
            }
        }
        "problem_solving" => {
            where_clauses.push("f.card_id IS NULL".into());
            where_clauses.push("c.id NOT IN (SELECT card_id FROM gauntlet_allowed_cards)".into());
            where_clauses.push(format!("NOT ({NOT_PROBLEM_SOLVING})"));
        }
        _ => {
            where_clauses.push(format!(
                "(f.card_id IS NOT NULL OR (c.id NOT IN (SELECT card_id FROM gauntlet_allowed_cards) AND NOT ({NOT_PROBLEM_SOLVING})))"
            ));
            if let Some(rf) = reason_filter {
                if rf == "Problem Solving (Calculation Heuristic)" {
                    where_clauses.push("f.card_id IS NULL".into());
                } else {
                    where_clauses.push("f.reason = ?".into());
                    qparams.push(rusqlite::types::Value::Text(rf.to_string()));
                }
            }
        }
    }

    if let Some(sf) = subject_filter {
        where_clauses.push(format!("({SUBJECT_CASE_SQL}) = ?"));
        qparams.push(rusqlite::types::Value::Text(sf.to_string()));
    }
    if !search.is_empty() {
        where_clauses.push("(c.data LIKE ? OR t.name LIKE ? OR c.tos_topic_id LIKE ?)".into());
        let pat = format!("%{search}%");
        qparams.push(rusqlite::types::Value::Text(pat.clone()));
        qparams.push(rusqlite::types::Value::Text(pat.clone()));
        qparams.push(rusqlite::types::Value::Text(pat));
    }

    let where_sql = where_clauses.join(" AND ");
    let total: i64 = conn.query_row(
        &format!(
            "SELECT COUNT(*) FROM cards c JOIN topics t ON t.id = c.topic_id
             LEFT JOIN gauntlet_flagged_cards f ON f.card_id = c.id
             WHERE {where_sql}"
        ),
        params_from_iter(qparams.iter()),
        |r| r.get(0),
    )?;

    let mut data_params = qparams;
    data_params.push(rusqlite::types::Value::Integer(limit));
    data_params.push(rusqlite::types::Value::Integer(offset));

    let mut stmt = conn.prepare(&format!(
        "SELECT c.id, c.topic_id, c.type, c.data, c.difficulty, c.tos_topic_id,
                t.name, t.subject,
                COALESCE(f.reason, 'Problem Solving (Calculation Heuristic)'),
                COALESCE(f.flagged_at, c.created_at, 0),
                CASE WHEN f.card_id IS NOT NULL THEN 'flagged' ELSE 'problem_solving' END
         FROM cards c
         JOIN topics t ON t.id = c.topic_id
         LEFT JOIN gauntlet_flagged_cards f ON f.card_id = c.id
         WHERE {where_sql}
         ORDER BY (f.card_id IS NOT NULL) DESC, COALESCE(f.flagged_at, c.created_at) DESC
         LIMIT ? OFFSET ?"
    ))?;

    let cards = stmt
        .query_map(params_from_iter(data_params.iter()), |r| {
            let raw_data: String = r.get::<_, Option<String>>(3)?.unwrap_or_default();
            let tos_topic_id: Option<String> = r.get(5)?;
            let raw_subject: String = r.get::<_, Option<String>>(7)?.unwrap_or_default();

            let question;
            let mut choices = Vec::new();
            let mut answer = 0i64;
            let mut explanation = String::new();
            let mut image_path = None;
            let mut solution_image_path = None;

            if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&raw_data) {
                question = obj
                    .get("question")
                    .or_else(|| obj.get("front"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if let Some(Value::Array(arr)) = obj.get("choices") {
                    choices = arr
                        .iter()
                        .map(|c| c.as_str().unwrap_or("").to_string())
                        .collect();
                }
                answer = obj
                    .get("answer")
                    .or_else(|| obj.get("answerIndex"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                explanation = obj
                    .get("explanation")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                image_path = obj
                    .get("imagePath")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                solution_image_path = obj
                    .get("solutionImagePath")
                    .and_then(Value::as_str)
                    .map(str::to_string);
            } else {
                question = raw_data;
            }

            let tos_ref = tos_topic_id.as_deref().unwrap_or("");
            let sub_code = if matches!(raw_subject.as_str(), "Mathematics" | "MATH")
                || tos_ref.starts_with("MATH-")
            {
                "MATH".to_string()
            } else if matches!(
                raw_subject.as_str(),
                "General Engineering & Applied Sciences" | "GEAS"
            ) || tos_ref.starts_with("GEAS-")
            {
                "GEAS".to_string()
            } else if matches!(raw_subject.as_str(), "Electronics Engineering" | "ELECS")
                || tos_ref.starts_with("ELECS-")
            {
                "ELECS".to_string()
            } else if matches!(
                raw_subject.as_str(),
                "Electronics Systems & Technologies" | "EST"
            ) || tos_ref.starts_with("EST-")
            {
                "EST".to_string()
            } else if matches!(raw_subject.as_str(), "Electronics Technician" | "ECT")
                || tos_ref.starts_with("ECT-")
            {
                "ECT".to_string()
            } else {
                db_name_to_code(&raw_subject)
            };

            Ok(ExcludedGauntletCard {
                id: r.get(0)?,
                topic_id: r.get(1)?,
                card_type: r.get(2)?,
                subject: sub_code,
                deck_name: r.get(6)?,
                tos_topic_id,
                question,
                choices,
                answer,
                explanation,
                image_path,
                solution_image_path,
                difficulty: r.get::<_, Option<String>>(4)?.unwrap_or_else(|| "MEDIUM".into()),
                reason: r.get::<_, Option<String>>(8)?.unwrap_or_else(|| "Flagged for Gauntlet".into()),
                flagged_at: r.get(9)?,
                exclusion_type: r.get(10)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    Ok(ExcludedGauntletResult {
        cards,
        total,
        total_excluded_count,
        flagged_count,
        auto_excluded_count,
        reasons_breakdown,
        subjects_breakdown,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewEloResult {
    pub gained: f64,
    pub new_rating: f64,
}

pub fn reward_review_elo(
    conn: &mut Connection,
    subject_code: &str,
    count: i64,
) -> Result<ReviewEloResult> {
    let resolved_code: Option<String> = if SUBJECT_CODES.contains(&subject_code) {
        Some(subject_code.to_string())
    } else {
        let lower = subject_code.to_lowercase();
        SUBJECT_CODES
            .iter()
            .copied()
            .find(|&c| {
                subject_db_name(c)
                    .map(|n| n.to_lowercase() == lower)
                    .unwrap_or(false)
            })
            .map(|s| s.to_string())
            .or_else(|| {
                let t = subject_code.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            })
    };
    let Some(code) = resolved_code else {
        return Ok(ReviewEloResult {
            gained: 0.0,
            new_rating: 500.0,
        });
    };

    let local_today = today_local_day();
    ensure_gauntlet_tables(conn)?;

    let existing: Option<(f64, i64, Option<f64>)> = conn
        .query_row(
            "SELECT rating, answers, peak FROM gauntlet_ratings WHERE subject = ?",
            params![code],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (current_rating, answers, current_peak) = match existing {
        Some((r, a, p)) => (r, a, p.unwrap_or(r)),
        None => (500.0, 0, 500.0),
    };

    let reward_per_unit = if current_rating < 800.0 {
        0.5
    } else if current_rating < 1000.0 {
        0.2
    } else {
        return Ok(ReviewEloResult {
            gained: 0.0,
            new_rating: current_rating,
        });
    };

    let daily_gained: f64 = conn
        .query_row(
            "SELECT gained FROM gauntlet_daily_review_elo WHERE subject = ? AND date = ?",
            params![code, local_today],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0.0);

    if daily_gained >= 25.0 {
        return Ok(ReviewEloResult {
            gained: 0.0,
            new_rating: current_rating,
        });
    }

    let total_reward = reward_per_unit * count.max(1) as f64;
    let allowable = total_reward.min(25.0 - daily_gained);
    if allowable <= 0.0 {
        return Ok(ReviewEloResult {
            gained: 0.0,
            new_rating: current_rating,
        });
    }

    let next_rating = ((current_rating + allowable) * 10.0).round() / 10.0;
    let next_peak = current_peak.max(next_rating);
    let now = now_millis();

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO gauntlet_ratings (subject, rating, answers, peak, updated_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(subject) DO UPDATE SET
           rating = excluded.rating,
           peak = MAX(COALESCE(gauntlet_ratings.peak, excluded.rating), excluded.rating),
           updated_at = excluded.updated_at",
        params![code, next_rating, answers, next_peak, now],
    )?;
    tx.execute(
        "INSERT INTO gauntlet_daily_review_elo (subject, date, gained)
         VALUES (?, ?, ?)
         ON CONFLICT(subject, date) DO UPDATE SET
           gained = gauntlet_daily_review_elo.gained + excluded.gained",
        params![code, local_today, allowable],
    )?;
    tx.commit()?;

    Ok(ReviewEloResult {
        gained: allowable,
        new_rating: next_rating,
    })
}

// ── Gauntlet EDA Stats ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletTosAccuracyItem {
    pub tos_topic_id: String,
    pub subject: String,
    pub total_answers: i64,
    pub correct_answers: i64,
    pub wrong_answers: i64,
    pub timeout_answers: i64,
    pub accuracy: f64,
    pub is_weak: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletSpeedParItem {
    pub subject: String,
    pub total_answers: i64,
    pub avg_time_ms: f64,
    pub avg_par_ms: f64,
    pub speed_ratio: f64,
    pub fast_wrong_count: i64,
    pub wrong_count: i64,
    pub fast_wrong_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GauntletEloTrajectoryPoint {
    pub date: String,
    pub timestamp: i64,
    #[serde(rename = "MATH")]
    pub math: Option<f64>,
    #[serde(rename = "GEAS")]
    pub geas: Option<f64>,
    #[serde(rename = "ELECS")]
    pub elecs: Option<f64>,
    #[serde(rename = "EST")]
    pub est: Option<f64>,
    #[serde(rename = "ECT", default)]
    pub ect: Option<f64>,
    pub overall: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrentRatingSummary {
    pub rating: f64,
    pub peak: f64,
    pub answers: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletCoverageDensityItem {
    pub subject: String,
    pub library_cards: i64,
    pub arena_cards: i64,
    pub penetration_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletTopicCoverageItem {
    pub tos_topic_id: String,
    pub subject: String,
    pub library_cards: i64,
    pub arena_cards: i64,
    pub penetration_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletCoverageDensity {
    pub by_subject: Vec<GauntletCoverageDensityItem>,
    pub by_topic: Vec<GauntletTopicCoverageItem>,
    pub untested_blind_spots: Vec<GauntletTopicCoverageItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreakBucket {
    pub bucket: String,
    pub count: i64,
    pub pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FailureMode {
    pub mode: String,
    pub count: i64,
    pub pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletEnduranceStats {
    pub total_runs: i64,
    pub total_answers: i64,
    pub avg_run_duration_sec: f64,
    pub avg_run_score: f64,
    pub avg_questions_per_run: f64,
    pub best_streak_overall: i64,
    pub streak_buckets: Vec<StreakBucket>,
    pub failure_modes: Vec<FailureMode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GauntletEdaStats {
    pub tos_accuracy: Vec<GauntletTosAccuracyItem>,
    pub speed_par: Vec<GauntletSpeedParItem>,
    pub elo_trajectory: Vec<GauntletEloTrajectoryPoint>,
    pub current_ratings: HashMap<String, CurrentRatingSummary>,
    pub coverage_density: GauntletCoverageDensity,
    pub endurance: GauntletEnduranceStats,
}

pub fn get_gauntlet_eda_stats(conn: &Connection) -> Result<GauntletEdaStats> {
    ensure_gauntlet_tables(conn)?;

    // 1. ToS Accuracy
    let tos_accuracy: Vec<GauntletTosAccuracyItem> = {
        let mut stmt = conn.prepare(
            "SELECT c.tos_topic_id, a.subject, COUNT(*),
                    SUM(CASE WHEN a.outcome = 'correct' THEN 1 ELSE 0 END),
                    SUM(CASE WHEN a.outcome = 'wrong' THEN 1 ELSE 0 END),
                    SUM(CASE WHEN a.outcome = 'timeout' THEN 1 ELSE 0 END),
                    ROUND(CAST(SUM(CASE WHEN a.outcome = 'correct' THEN 1 ELSE 0 END) AS REAL) / COUNT(*), 4)
             FROM gauntlet_answers a
             JOIN cards c ON c.id = a.card_id
             WHERE c.tos_topic_id IS NOT NULL AND c.tos_topic_id != ''
             GROUP BY c.tos_topic_id, a.subject
             ORDER BY COUNT(*) DESC",
        )?;
        let rows = stmt
            .query_map([], |r| {
                let raw_sub: String = r.get(1)?;
                let total_answers: i64 = r.get(2)?;
                let accuracy: f64 = r.get(6)?;
                let sub = if SUBJECT_CODES.contains(&raw_sub.as_str()) {
                    raw_sub
                } else {
                    "MATH".to_string()
                };
                Ok(GauntletTosAccuracyItem {
                    tos_topic_id: r.get(0)?,
                    subject: sub,
                    total_answers,
                    correct_answers: r.get(3)?,
                    wrong_answers: r.get(4)?,
                    timeout_answers: r.get(5)?,
                    accuracy,
                    is_weak: total_answers >= 3 && accuracy < 0.70,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows
    };

    // 2. Speed vs Par
    let speed_map: HashMap<String, (i64, f64, f64, f64, i64, i64)> = {
        let mut stmt = conn.prepare(
            "SELECT a.subject, COUNT(*), ROUND(AVG(a.time_ms), 1), ROUND(AVG(a.par_ms), 1),
                    ROUND(CAST(SUM(a.time_ms) AS REAL) / NULLIF(SUM(a.par_ms), 0), 3),
                    SUM(CASE WHEN a.outcome IN ('wrong', 'timeout') AND a.time_ms < a.par_ms * 0.25 THEN 1 ELSE 0 END),
                    SUM(CASE WHEN a.outcome IN ('wrong', 'timeout') THEN 1 ELSE 0 END)
             FROM gauntlet_answers a GROUP BY a.subject",
        )?;
        let mut map = HashMap::new();
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<f64>>(2)?.unwrap_or(0.0),
                r.get::<_, Option<f64>>(3)?.unwrap_or(0.0),
                r.get::<_, Option<f64>>(4)?.unwrap_or(1.0),
                r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                r.get::<_, Option<i64>>(6)?.unwrap_or(0),
            ))
        })? {
            let (s, tot, avg_t, avg_p, sr, fw, w) = row?;
            map.insert(s, (tot, avg_t, avg_p, sr, fw, w));
        }
        map
    };

    let speed_par: Vec<GauntletSpeedParItem> = SUBJECT_CODES
        .iter()
        .map(|&sub| {
            if let Some(&(tot, avg_t, avg_p, sr, fw, w)) = speed_map.get(sub) {
                GauntletSpeedParItem {
                    subject: sub.to_string(),
                    total_answers: tot,
                    avg_time_ms: avg_t,
                    avg_par_ms: avg_p,
                    speed_ratio: sr,
                    fast_wrong_count: fw,
                    wrong_count: w,
                    fast_wrong_rate: if w > 0 {
                        ((fw as f64 / w as f64) * 1000.0).round() / 1000.0
                    } else {
                        0.0
                    },
                }
            } else {
                GauntletSpeedParItem {
                    subject: sub.to_string(),
                    total_answers: 0,
                    avg_time_ms: 0.0,
                    avg_par_ms: 0.0,
                    speed_ratio: 1.0,
                    fast_wrong_count: 0,
                    wrong_count: 0,
                    fast_wrong_rate: 0.0,
                }
            }
        })
        .collect();

    // 3. Elo Trajectory & Current Ratings
    let mut elo_trajectory = Vec::new();
    {
        let mut stmt = conn.prepare(
            "SELECT started_at, ratings_after FROM gauntlet_runs WHERE ratings_after IS NOT NULL ORDER BY started_at ASC",
        )?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            let (started_at, raw) = row?;
            let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let get_r = |k: &str| -> Option<(f64, bool)> {
                let v = obj.get(k)?;
                let (num, played) = if let Some(f) = v.as_f64() {
                    (f, true)
                } else {
                    let m = v.as_object()?;
                    let rating = m.get("rating")?.as_f64()?;
                    let answers = m.get("answers").and_then(Value::as_i64).unwrap_or(1);
                    (rating, answers > 0)
                };
                if num.is_finite() {
                    Some((((num * 10.0).round() / 10.0), played))
                } else {
                    None
                }
            };
            let math_e = get_r("MATH");
            let geas_e = get_r("GEAS");
            let elecs_e = get_r("ELECS");
            let est_e = get_r("EST");
            let ect_e = get_r("ECT");
            let math = math_e.map(|(r, _)| r);
            let geas = geas_e.map(|(r, _)| r);
            let elecs = elecs_e.map(|(r, _)| r);
            let est = est_e.map(|(r, _)| r);
            let ect = ect_e.map(|(r, _)| r);
            let mut played_vals: Vec<f64> = Vec::new();
            for key in obj.keys() {
                if let Some((r, played)) = get_r(key) {
                    if played {
                        played_vals.push(r);
                    }
                }
            }
            let overall = if !played_vals.is_empty() {
                Some(((played_vals.iter().sum::<f64>() / played_vals.len() as f64) * 10.0).round() / 10.0)
            } else {
                let present: Vec<f64> = [math, geas, elecs, est, ect].into_iter().flatten().collect();
                if !present.is_empty() {
                    Some(((present.iter().sum::<f64>() / present.len() as f64) * 10.0).round() / 10.0)
                } else {
                    None
                }
            };
            let date_str = Local
                .timestamp_millis_opt(started_at)
                .single()
                .map(|dt| dt.format("%b %-d").to_string())
                .unwrap_or_default();
            elo_trajectory.push(GauntletEloTrajectoryPoint {
                date: date_str,
                timestamp: started_at,
                math,
                geas,
                elecs,
                est,
                ect,
                overall,
            });
        }
    }

    let mut current_ratings: HashMap<String, CurrentRatingSummary> = SUBJECT_CODES
        .iter()
        .map(|&s| {
            (
                s.to_string(),
                CurrentRatingSummary {
                    rating: 500.0,
                    peak: 500.0,
                    answers: 0,
                },
            )
        })
        .collect();
    {
        let mut stmt = conn.prepare("SELECT subject, rating, peak, answers FROM gauntlet_ratings")?;
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, Option<f64>>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })? {
            let (sub, rating, peak, answers) = row?;
            if !sub.trim().is_empty() {
                current_ratings.insert(
                    sub,
                    CurrentRatingSummary {
                        rating: (rating * 10.0).round() / 10.0,
                        peak: (peak.unwrap_or(rating) * 10.0).round() / 10.0,
                        answers,
                    },
                );
            }
        }
    }

    // 4. Coverage Density
    let sub_cov_map: HashMap<String, (i64, i64)> = {
        let mut stmt = conn.prepare(&format!(
            "SELECT {SUBJECT_CASE_SQL} as subject, COUNT(DISTINCT c.id) as pool_cards, COUNT(DISTINCT a.card_id) as arena_cards
             FROM cards c
             JOIN topics t ON t.id = c.topic_id
             LEFT JOIN gauntlet_answers a ON a.card_id = c.id
             WHERE c.tos_topic_id IS NOT NULL AND c.tos_topic_id != ''
               AND c.type = 'mcq'
               AND ({NOT_PROBLEM_SOLVING} OR {ALLOWED_OVERRIDE})
               AND {VALID_MCQ} AND {NOT_FLAGGED}
             GROUP BY 1"
        ))?;
        let mut m = HashMap::new();
        for row in stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })? {
            let (s, p, a) = row?;
            m.insert(s, (p, a));
        }
        m
    };

    let by_subject: Vec<GauntletCoverageDensityItem> = SUBJECT_CODES
        .iter()
        .map(|&sub| {
            let (pool, arena) = sub_cov_map.get(sub).copied().unwrap_or((0, 0));
            GauntletCoverageDensityItem {
                subject: sub.to_string(),
                library_cards: pool,
                arena_cards: arena,
                penetration_pct: if pool > 0 {
                    ((arena as f64 / pool as f64) * 1000.0).round() / 10.0
                } else {
                    0.0
                },
            }
        })
        .collect();

    let by_topic: Vec<GauntletTopicCoverageItem> = {
        let mut stmt = conn.prepare(&format!(
            "SELECT c.tos_topic_id, {SUBJECT_CASE_SQL} as subject,
                    COUNT(DISTINCT c.id) as pool_cards, COUNT(DISTINCT a.card_id) as arena_cards
             FROM cards c
             JOIN topics t ON t.id = c.topic_id
             LEFT JOIN gauntlet_answers a ON a.card_id = c.id
             WHERE c.tos_topic_id IS NOT NULL AND c.tos_topic_id != ''
               AND c.type = 'mcq'
               AND ({NOT_PROBLEM_SOLVING} OR {ALLOWED_OVERRIDE})
               AND {VALID_MCQ} AND {NOT_FLAGGED}
             GROUP BY c.tos_topic_id
             HAVING pool_cards > 0
             ORDER BY (COUNT(DISTINCT c.id) - COUNT(DISTINCT a.card_id)) DESC"
        ))?;
        let rows = stmt
            .query_map([], |r| {
                let raw_sub: String = r.get(1)?;
                let pool: i64 = r.get(2)?;
                let arena: i64 = r.get(3)?;
                let sub = if SUBJECT_CODES.contains(&raw_sub.as_str()) {
                    raw_sub
                } else {
                    "MATH".to_string()
                };
                Ok(GauntletTopicCoverageItem {
                    tos_topic_id: r.get(0)?,
                    subject: sub,
                    library_cards: pool,
                    arena_cards: arena,
                    penetration_pct: if pool > 0 {
                        ((arena as f64 / pool as f64) * 1000.0).round() / 10.0
                    } else {
                        0.0
                    },
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows
    };

    let untested_blind_spots: Vec<GauntletTopicCoverageItem> = by_topic
        .iter()
        .filter(|t| t.library_cards > 0)
        .take(8)
        .cloned()
        .collect();

    // 5. Endurance
    let (total_runs, avg_dur, avg_score, avg_ans, best_streak): (i64, f64, f64, f64, i64) =
        conn.query_row(
            "SELECT COUNT(*),
                    COALESCE(ROUND(AVG(duration_ms) / 1000.0, 1), 0),
                    COALESCE(ROUND(AVG(score), 1), 0),
                    COALESCE(ROUND(AVG(answered), 1), 0),
                    COALESCE(MAX(best_streak), 0)
             FROM gauntlet_runs",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )?;

    let streak_map: HashMap<String, i64> = {
        let mut stmt = conn.prepare(
            "SELECT CASE
               WHEN best_streak BETWEEN 0 AND 4 THEN '0-4'
               WHEN best_streak BETWEEN 5 AND 9 THEN '5-9'
               WHEN best_streak BETWEEN 10 AND 14 THEN '10-14'
               WHEN best_streak BETWEEN 15 AND 19 THEN '15-19'
               WHEN best_streak BETWEEN 20 AND 29 THEN '20-29'
               ELSE '30+'
             END as bucket, COUNT(*)
             FROM gauntlet_runs GROUP BY 1",
        )?;
        let mut m = HashMap::new();
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
            let (b, c) = row?;
            m.insert(b, c);
        }
        m
    };

    let streak_buckets: Vec<StreakBucket> = ["0-4", "5-9", "10-14", "15-19", "20-29", "30+"]
        .iter()
        .map(|&b| {
            let count = *streak_map.get(b).unwrap_or(&0);
            StreakBucket {
                bucket: b.to_string(),
                count,
                pct: if total_runs > 0 {
                    ((count as f64 / total_runs as f64) * 1000.0).round() / 10.0
                } else {
                    0.0
                },
            }
        })
        .collect();

    let failure_modes: Vec<FailureMode> = {
        let mut stmt = conn
            .prepare("SELECT end_reason, COUNT(*) FROM gauntlet_runs GROUP BY end_reason")?;
        let rows = stmt
            .query_map([], |r| {
                let mode: String = r.get(0)?;
                let count: i64 = r.get(1)?;
                Ok(FailureMode {
                    mode,
                    count,
                    pct: if total_runs > 0 {
                        ((count as f64 / total_runs as f64) * 1000.0).round() / 10.0
                    } else {
                        0.0
                    },
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        rows
    };

    let total_answers: i64 =
        conn.query_row("SELECT COUNT(*) FROM gauntlet_answers", [], |r| r.get(0))?;

    Ok(GauntletEdaStats {
        tos_accuracy,
        speed_par,
        elo_trajectory,
        current_ratings,
        coverage_density: GauntletCoverageDensity {
            by_subject,
            by_topic,
            untested_blind_spots,
        },
        endurance: GauntletEnduranceStats {
            total_runs,
            total_answers,
            avg_run_duration_sec: avg_dur,
            avg_run_score: avg_score,
            avg_questions_per_run: avg_ans,
            best_streak_overall: best_streak,
            streak_buckets,
            failure_modes,
        },
    })
}
