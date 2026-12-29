//! Generates a valid Anki 2.1 SQLite collection database (`collection.anki21` / `collection.anki2`)
//! compatible with Anki Desktop (2.1 through 25.x), AnkiDroid, and AnkiMobile.

use crate::error::Result;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;

pub const BASIC_MODEL_ID: i64 = 1_700_000_000_001;
pub const CLOZE_MODEL_ID: i64 = 1_700_000_000_002;
const ANKI_FIELD_SEP: char = '\x1f';

#[derive(Debug, Clone)]
pub struct ExportDeckEntry {
    pub id: i64,
    pub full_name: String,
}

#[derive(Debug, Clone)]
pub struct ExportNoteEntry {
    pub id: i64,
    pub guid: String,
    pub model_id: i64,
    pub fields: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ExportCardEntry {
    pub id: i64,
    pub note_id: i64,
    pub deck_id: i64,
    pub ord: u32,
    /// Optional SM-2 scheduling `(interval_days, ease_factor, repetitions)`.
    pub scheduling: Option<(i64, f64, i64)>,
}

/// Initializes a complete Anki schema v11 SQLite database at `db_path` and populates
/// `col`, `notes`, and `cards`.
pub fn write_anki_collection_db(
    db_path: &Path,
    decks: &[ExportDeckEntry],
    notes: &[ExportNoteEntry],
    cards: &[ExportCardEntry],
) -> Result<()> {
    let conn = Connection::open(db_path)?;
    create_anki_schema(&conn)?;

    let now_secs = chrono::Utc::now().timestamp();
    let models_json = build_models_json(now_secs);
    let decks_json = build_decks_json(decks, now_secs);
    let dconf_json = build_dconf_json(now_secs);
    let conf_json = build_conf_json(decks.first().map(|d| d.id).unwrap_or(1));

    conn.execute(
        "INSERT INTO col (id, crt, mod, scm, ver, dty, usn, ls, conf, models, decks, dconf, tags)
         VALUES (1, ?, ?, ?, 11, 0, 0, 0, ?, ?, ?, ?, '{}')",
        params![
            now_secs,
            now_secs * 1000,
            now_secs * 1000,
            conf_json,
            models_json,
            decks_json,
            dconf_json,
        ],
    )?;

    let tx = conn.unchecked_transaction()?;

    for note in notes {
        let flds = note.fields.join(&ANKI_FIELD_SEP.to_string());
        let sfld = strip_tags_for_sort(note.fields.first().map(String::as_str).unwrap_or(""));
        let csum = field_checksum(&sfld);
        let tags_str = if note.tags.is_empty() {
            String::new()
        } else {
            format!(" {} ", note.tags.join(" "))
        };

        tx.execute(
            "INSERT INTO notes (id, guid, mid, mod, usn, tags, flds, sfld, csum, flags, data)
             VALUES (?, ?, ?, ?, -1, ?, ?, ?, ?, 0, '')",
            params![
                note.id,
                &note.guid,
                note.model_id,
                now_secs,
                &tags_str,
                &flds,
                &sfld,
                csum,
            ],
        )?;
    }

    for (idx, card) in cards.iter().enumerate() {
        let (card_type, queue, due, ivl, factor, reps) = match card.scheduling {
            Some((interval_days, ease_factor, repetitions)) if repetitions > 0 => {
                let ivl = interval_days.max(1);
                let factor = (ease_factor * 1000.0).round().clamp(1300.0, 4000.0) as i64;
                // Review card due offset in days from collection creation
                (2i64, 2i64, ivl, ivl, factor, repetitions)
            }
            _ => (0i64, 0i64, (idx as i64) + 1, 0i64, 0i64, 0i64),
        };

        tx.execute(
            "INSERT INTO cards (id, nid, did, ord, mod, usn, type, queue, due, ivl, factor, reps, lapses, left, odue, odid, flags, data)
             VALUES (?, ?, ?, ?, ?, -1, ?, ?, ?, ?, ?, ?, 0, 0, 0, 0, 0, '')",
            params![
                card.id,
                card.note_id,
                card.deck_id,
                i64::from(card.ord),
                now_secs,
                card_type,
                queue,
                due,
                ivl,
                factor,
                reps,
            ],
        )?;
    }

    tx.commit()?;
    Ok(())
}

fn create_anki_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE col (
            id integer primary key,
            crt integer not null,
            mod integer not null,
            scm integer not null,
            ver integer not null,
            dty integer not null,
            usn integer not null,
            ls integer not null,
            conf text not null,
            models text not null,
            decks text not null,
            dconf text not null,
            tags text not null
        );
        CREATE TABLE notes (
            id integer primary key,
            guid text not null,
            mid integer not null,
            mod integer not null,
            usn integer not null,
            tags text not null,
            flds text not null,
            sfld integer not null,
            csum integer not null,
            flags integer not null,
            data text not null
        );
        CREATE TABLE cards (
            id integer primary key,
            nid integer not null,
            did integer not null,
            ord integer not null,
            mod integer not null,
            usn integer not null,
            type integer not null,
            queue integer not null,
            due integer not null,
            ivl integer not null,
            factor integer not null,
            reps integer not null,
            lapses integer not null,
            left integer not null,
            odue integer not null,
            odid integer not null,
            flags integer not null,
            data text not null
        );
        CREATE TABLE revlog (
            id integer primary key,
            cid integer not null,
            usn integer not null,
            ease integer not null,
            ivl integer not null,
            lastIvl integer not null,
            factor integer not null,
            time integer not null,
            type integer not null
        );
        CREATE TABLE graves (
            usn integer not null,
            oid integer not null,
            type integer not null
        );
        CREATE INDEX ix_notes_usn on notes (usn);
        CREATE INDEX ix_cards_usn on cards (usn);
        CREATE INDEX ix_revlog_usn on revlog (usn);
        CREATE INDEX ix_cards_nid on cards (nid);
        CREATE INDEX ix_cards_sched on cards (did, queue, due);
        CREATE INDEX ix_revlog_cid on revlog (cid);
        CREATE INDEX ix_notes_csum on notes (csum);",
    )?;
    Ok(())
}

fn build_models_json(now_secs: i64) -> String {
    let css = ".card { font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; font-size: 18px; text-align: left; color: #111; background-color: #fff; line-height: 1.5; } .cloze { font-weight: bold; color: #0b8457; }";
    let basic = json!({
        "id": BASIC_MODEL_ID,
        "name": "ECEngine Basic",
        "type": 0,
        "mod": now_secs,
        "usn": -1,
        "sortf": 0,
        "did": 1,
        "tmpls": [{
            "name": "Card 1",
            "ord": 0,
            "qfmt": "{{Front}}",
            "afmt": "{{FrontSide}}<hr id=answer>{{Back}}{{#Extra}}<br><br><div style=\"opacity:0.85;font-size:0.92em;\">{{Extra}}</div>{{/Extra}}",
            "bqfmt": "",
            "bafmt": "",
            "did": Value::Null,
            "bfont": "",
            "bsize": 0
        }],
        "flds": [
            {"name": "Front", "ord": 0, "sticky": false, "rtl": false, "font": "Arial", "size": 18, "media": []},
            {"name": "Back", "ord": 1, "sticky": false, "rtl": false, "font": "Arial", "size": 18, "media": []},
            {"name": "Extra", "ord": 2, "sticky": false, "rtl": false, "font": "Arial", "size": 16, "media": []}
        ],
        "css": css,
        "latexPre": "\\documentclass[12pt]{article}\n\\special{papersize=3in,5in}\n\\usepackage{amssymb,amsmath}\n\\pagestyle{empty}\n\\setlength{\\parindent}{0in}\n\\begin{document}\n",
        "latexPost": "\\end{document}",
        "latexsvg": false,
        "req": [[0, "any", [0]]]
    });

    let cloze = json!({
        "id": CLOZE_MODEL_ID,
        "name": "ECEngine Cloze",
        "type": 1,
        "mod": now_secs,
        "usn": -1,
        "sortf": 0,
        "did": 1,
        "tmpls": [{
            "name": "Cloze",
            "ord": 0,
            "qfmt": "{{cloze:Text}}",
            "afmt": "{{cloze:Text}}<br><br>{{Extra}}",
            "bqfmt": "",
            "bafmt": "",
            "did": Value::Null,
            "bfont": "",
            "bsize": 0
        }],
        "flds": [
            {"name": "Text", "ord": 0, "sticky": false, "rtl": false, "font": "Arial", "size": 18, "media": []},
            {"name": "Extra", "ord": 1, "sticky": false, "rtl": false, "font": "Arial", "size": 16, "media": []}
        ],
        "css": css,
        "latexPre": "\\documentclass[12pt]{article}\n\\special{papersize=3in,5in}\n\\usepackage{amssymb,amsmath}\n\\pagestyle{empty}\n\\setlength{\\parindent}{0in}\n\\begin{document}\n",
        "latexPost": "\\end{document}",
        "latexsvg": false,
        "req": [[0, "any", [0]]]
    });

    let mut map = serde_json::Map::new();
    map.insert(BASIC_MODEL_ID.to_string(), basic);
    map.insert(CLOZE_MODEL_ID.to_string(), cloze);
    Value::Object(map).to_string()
}

fn build_decks_json(decks: &[ExportDeckEntry], now_secs: i64) -> String {
    let mut map: HashMap<String, Value> = HashMap::new();
    // Always include Default deck (id 1) as expected by Anki
    map.insert(
        "1".to_string(),
        deck_json_entry(1, "Default", now_secs),
    );
    for d in decks {
        map.insert(
            d.id.to_string(),
            deck_json_entry(d.id, &d.full_name, now_secs),
        );
    }
    serde_json::to_string(&map).unwrap_or_else(|_| "{}".into())
}

fn deck_json_entry(id: i64, name: &str, now_secs: i64) -> Value {
    json!({
        "id": id,
        "name": name,
        "mod": now_secs,
        "usn": -1,
        "lrnToday": [0, 0],
        "revToday": [0, 0],
        "newToday": [0, 0],
        "timeToday": [0, 0],
        "collapsed": false,
        "browserCollapsed": false,
        "desc": "",
        "dyn": 0,
        "conf": 1,
        "extendNew": 0,
        "extendRev": 0
    })
}

fn build_dconf_json(now_secs: i64) -> String {
    json!({
        "1": {
            "id": 1,
            "name": "Default",
            "mod": now_secs,
            "usn": 0,
            "maxTaken": 60,
            "autoplay": true,
            "timer": 0,
            "replayq": true,
            "new": {
                "bury": false,
                "delays": [1, 10],
                "initialFactor": 2500,
                "ints": [1, 4, 7],
                "order": 1,
                "perDay": 20
            },
            "rev": {
                "bury": false,
                "ease4": 1.3,
                "ivlFct": 1.0,
                "maxIvl": 36500,
                "perDay": 200,
                "hardFactor": 1.2
            },
            "lapse": {
                "delays": [10],
                "leechAction": 1,
                "leechFails": 8,
                "minInt": 1,
                "mult": 0.0
            }
        }
    })
    .to_string()
}

fn build_conf_json(cur_deck: i64) -> String {
    json!({
        "activeDecks": [cur_deck],
        "curDeck": cur_deck,
        "newSpread": 0,
        "collapseTime": 1200,
        "timeLim": 0,
        "estTimes": true,
        "dueCounts": true,
        "curModel": BASIC_MODEL_ID,
        "nextPos": 1,
        "sortType": "noteFld",
        "sortBackwards": false,
        "addToCur": true
    })
    .to_string()
}

fn strip_tags_for_sort(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn field_checksum(sfld: &str) -> i64 {
    let mut hasher = Sha256::new();
    hasher.update(sfld.as_bytes());
    let digest = hasher.finalize();
    u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) as i64
}
