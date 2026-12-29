//! Read-only SQLite reader for both Legacy (`anki2`/`anki21`) and Modern (`anki21b`)
//! Anki collection databases.

use crate::error::{CoreError, Result};
use crate::import::anki::format::{
    parse_notetype_is_cloze_protobuf, parse_template_config_protobuf,
};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// Field separator used inside Anki's `notes.flds` column (ASCII Unit Separator `\x1f`).
pub const ANKI_FIELD_SEP: char = '\x1f';

#[derive(Debug, Clone)]
pub struct AnkiTemplate {
    pub ord: u32,
    pub name: String,
    pub qfmt: String,
    pub afmt: String,
}

#[derive(Debug, Clone)]
pub struct AnkiNotetype {
    pub id: i64,
    pub name: String,
    pub is_cloze: bool,
    pub field_names: Vec<String>,
    pub templates: Vec<AnkiTemplate>,
    pub css: String,
}

#[derive(Debug, Clone)]
pub struct AnkiDeckRecord {
    pub id: i64,
    /// Normalized hierarchy path using `::` (modern `\x1f` separators are normalized to `::`).
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct AnkiNoteRecord {
    pub id: i64,
    pub guid: String,
    pub mid: i64,
    pub tags: Vec<String>,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AnkiCardRecord {
    pub id: i64,
    pub nid: i64,
    pub did: i64,
    pub ord: u32,
    pub card_type: i64,
    pub queue: i64,
    pub ivl: i64,
    pub factor: i64,
    pub reps: i64,
}

#[derive(Debug, Clone)]
pub struct AnkiCollectionData {
    pub created_ts: i64,
    pub decks: HashMap<i64, AnkiDeckRecord>,
    pub notetypes: HashMap<i64, AnkiNotetype>,
    pub notes: HashMap<i64, AnkiNoteRecord>,
    pub cards: Vec<AnkiCardRecord>,
}

/// Opens an extracted Anki SQLite database strictly in read-only defensive mode and extracts
/// all decks, notetypes/templates, notes, and cards.
pub fn read_anki_database(db_path: &Path) -> Result<AnkiCollectionData> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| CoreError::Validation(format!("Failed to open Anki SQLite DB read-only: {e}")))?;

    // Harden untrusted SQLite execution against malicious views, huge blobs, and CTE bombs
    let _ = conn.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true);
    let _ = conn.execute_batch("PRAGMA query_only = ON; PRAGMA trusted_schema = OFF;");
    conn.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_ATTACHED, 0);
    conn.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH, 64 * 1024 * 1024);
    conn.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_EXPR_DEPTH, 100);
    let _ = conn.create_collation("unicase", |a, b| {
        a.to_lowercase().cmp(&b.to_lowercase())
    });
    let op_ticks = std::sync::atomic::AtomicUsize::new(0);
    conn.progress_handler(10_000, Some(move || {
        op_ticks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 20_000
    }));

    // Verify core Anki relations are real non-virtual tables (reject recursive CTE VIEW bombs)
    for required in ["col", "notes", "cards"] {
        if !is_safe_real_table(&conn, required)? {
            return Err(CoreError::Validation(format!(
                "Anki database missing required real table '{required}' (views/virtual tables are rejected)."
            )));
        }
    }

    let created_ts: i64 = conn
        .query_row("SELECT crt FROM col LIMIT 1", [], |r| r.get(0))
        .unwrap_or(0);

    let has_modern_notetypes = is_safe_real_table(&conn, "notetypes")?
        && is_safe_real_table(&conn, "fields")?
        && is_safe_real_table(&conn, "templates")?
        && table_has_rows(&conn, "notetypes")?;

    let has_modern_decks = is_safe_real_table(&conn, "decks")? && table_has_rows(&conn, "decks")?;

    let notetypes = if has_modern_notetypes {
        read_modern_notetypes(&conn)?
    } else {
        read_legacy_notetypes(&conn)?
    };

    let decks = if has_modern_decks {
        read_modern_decks(&conn)?
    } else {
        read_legacy_decks(&conn)?
    };

    let notes = read_notes(&conn)?;
    let cards = read_cards(&conn)?;

    Ok(AnkiCollectionData {
        created_ts,
        decks,
        notetypes,
        notes,
        cards,
    })
}

fn is_safe_real_table(conn: &Connection, name: &str) -> Result<bool> {
    let sql: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ? LIMIT 1",
            [name],
            |r| r.get(0),
        )
        .optional()?;
    let Some(ddl) = sql else {
        return Ok(false);
    };
    let upper = ddl.trim_start().to_ascii_uppercase();
    Ok(!upper.starts_with("CREATE VIRTUAL TABLE"))
}

fn table_has_rows(conn: &Connection, name: &str) -> Result<bool> {
    let sql = format!("SELECT EXISTS(SELECT 1 FROM {name} LIMIT 1)");
    let exists: i64 = conn.query_row(&sql, [], |r| r.get(0))?;
    Ok(exists != 0)
}

fn read_legacy_notetypes(conn: &Connection) -> Result<HashMap<i64, AnkiNotetype>> {
    let models_json: String = conn
        .query_row("SELECT models FROM col LIMIT 1", [], |r| r.get(0))
        .map_err(|e| {
            CoreError::Validation(format!("Anki DB missing col.models metadata: {e}"))
        })?;
    let parsed: Value = serde_json::from_str(&models_json)
        .map_err(|e| CoreError::Validation(format!("Invalid JSON in col.models: {e}")))?;

    let mut out = HashMap::new();
    let Some(obj) = parsed.as_object() else {
        return Ok(out);
    };

    for (key, val) in obj {
        let id = val
            .get("id")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
            })
            .or_else(|| key.parse::<i64>().ok())
            .unwrap_or(0);
        let name = val
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Basic")
            .to_string();
        let css = val
            .get("css")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let mut field_pairs: Vec<(u32, String)> = val
            .get("flds")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .enumerate()
                    .map(|(idx, f)| {
                        let ord = f
                            .get("ord")
                            .and_then(Value::as_u64)
                            .map(|o| o as u32)
                            .unwrap_or(idx as u32);
                        let fname = f
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        (ord, fname)
                    })
                    .collect()
            })
            .unwrap_or_default();
        field_pairs.sort_by_key(|(ord, _)| *ord);
        let field_names: Vec<String> = field_pairs.into_iter().map(|(_, n)| n).collect();

        let mut templates: Vec<AnkiTemplate> = val
            .get("tmpls")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .enumerate()
                    .map(|(idx, t)| {
                        let ord = t
                            .get("ord")
                            .and_then(Value::as_u64)
                            .map(|o| o as u32)
                            .unwrap_or(idx as u32);
                        let tname = t
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("Card")
                            .to_string();
                        let qfmt = t
                            .get("qfmt")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let afmt = t
                            .get("afmt")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        AnkiTemplate {
                            ord,
                            name: tname,
                            qfmt,
                            afmt,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        templates.sort_by_key(|t| t.ord);

        let type_flag = val.get("type").and_then(Value::as_i64).unwrap_or(0);
        let is_cloze = type_flag == 1
            || templates
                .iter()
                .any(|t| t.qfmt.to_ascii_lowercase().contains("{{cloze:"));

        out.insert(
            id,
            AnkiNotetype {
                id,
                name,
                is_cloze,
                field_names,
                templates,
                css,
            },
        );
    }

    Ok(out)
}

fn read_modern_notetypes(conn: &Connection) -> Result<HashMap<i64, AnkiNotetype>> {
    let mut out = HashMap::new();

    let mut stmt = conn.prepare("SELECT id, name, config FROM notetypes")?;
    let rows = stmt.query_map([], |r| {
        let id: i64 = r.get(0)?;
        let name: String = r.get(1)?;
        let cfg: Vec<u8> = r.get(2).unwrap_or_default();
        Ok((id, name, cfg))
    })?;

    for row in rows {
        let (id, name, cfg) = row?;
        let is_cloze = parse_notetype_is_cloze_protobuf(&cfg);
        out.insert(
            id,
            AnkiNotetype {
                id,
                name,
                is_cloze,
                field_names: Vec::new(),
                templates: Vec::new(),
                css: String::new(),
            },
        );
    }

    // Load ordered field names per notetype
    let mut f_stmt = conn.prepare("SELECT ntid, ord, name FROM fields ORDER BY ntid, ord")?;
    let f_rows = f_stmt.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(2)?))
    })?;
    for row in f_rows {
        let (ntid, fname) = row?;
        if let Some(nt) = out.get_mut(&ntid) {
            nt.field_names.push(fname);
        }
    }

    // Load ordered templates per notetype
    let mut t_stmt =
        conn.prepare("SELECT ntid, ord, name, config FROM templates ORDER BY ntid, ord")?;
    let t_rows = t_stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)? as u32,
            r.get::<_, String>(2)?,
            r.get::<_, Vec<u8>>(3).unwrap_or_default(),
        ))
    })?;
    for row in t_rows {
        let (ntid, ord, name, cfg) = row?;
        let (qfmt, afmt) = parse_template_config_protobuf(&cfg);
        if let Some(nt) = out.get_mut(&ntid) {
            if qfmt.to_ascii_lowercase().contains("{{cloze:") {
                nt.is_cloze = true;
            }
            nt.templates.push(AnkiTemplate {
                ord,
                name,
                qfmt,
                afmt,
            });
        }
    }

    Ok(out)
}

fn read_legacy_decks(conn: &Connection) -> Result<HashMap<i64, AnkiDeckRecord>> {
    let decks_json: String = conn
        .query_row("SELECT decks FROM col LIMIT 1", [], |r| r.get(0))
        .map_err(|e| CoreError::Validation(format!("Anki DB missing col.decks metadata: {e}")))?;
    let parsed: Value = serde_json::from_str(&decks_json)
        .map_err(|e| CoreError::Validation(format!("Invalid JSON in col.decks: {e}")))?;

    let mut out = HashMap::new();
    let Some(obj) = parsed.as_object() else {
        return Ok(out);
    };

    for (key, val) in obj {
        let id = val
            .get("id")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()))
            })
            .or_else(|| key.parse::<i64>().ok())
            .unwrap_or(1);
        let raw_name = val
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Default");
        let name = normalize_deck_name(raw_name);
        out.insert(id, AnkiDeckRecord { id, name });
    }
    Ok(out)
}

fn read_modern_decks(conn: &Connection) -> Result<HashMap<i64, AnkiDeckRecord>> {
    let mut out = HashMap::new();
    let mut stmt = conn.prepare("SELECT id, name FROM decks")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (id, raw_name) = row?;
        out.insert(
            id,
            AnkiDeckRecord {
                id,
                name: normalize_deck_name(&raw_name),
            },
        );
    }
    Ok(out)
}

fn normalize_deck_name(raw: &str) -> String {
    raw.replace(ANKI_FIELD_SEP, "::").trim().to_string()
}

fn read_notes(conn: &Connection) -> Result<HashMap<i64, AnkiNoteRecord>> {
    let mut out = HashMap::new();
    let mut stmt = conn.prepare("SELECT id, guid, mid, tags, flds FROM notes")?;
    let rows = stmt.query_map([], |r| {
        let id: i64 = r.get(0)?;
        let guid: String = r.get(1)?;
        let mid: i64 = r.get(2)?;
        let tags_raw: String = r.get(3)?;
        let flds_raw: String = r.get(4)?;
        Ok((id, guid, mid, tags_raw, flds_raw))
    })?;
    for row in rows {
        let (id, guid, mid, tags_raw, flds_raw) = row?;
        let tags: Vec<String> = tags_raw
            .split_whitespace()
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect();
        let fields: Vec<String> = flds_raw
            .split(ANKI_FIELD_SEP)
            .map(str::to_string)
            .collect();
        out.insert(
            id,
            AnkiNoteRecord {
                id,
                guid,
                mid,
                tags,
                fields,
            },
        );
    }
    Ok(out)
}

fn read_cards(conn: &Connection) -> Result<Vec<AnkiCardRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, nid, did, ord, type, queue, ivl, factor, reps FROM cards ORDER BY did ASC, id ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(AnkiCardRecord {
            id: r.get(0)?,
            nid: r.get(1)?,
            did: r.get(2)?,
            ord: r.get::<_, i64>(3)?.max(0) as u32,
            card_type: r.get(4)?,
            queue: r.get(5)?,
            ivl: r.get(6)?,
            factor: r.get(7)?,
            reps: r.get(8)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}
