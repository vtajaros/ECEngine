//! Converts selected ECEngine decks, cards, media, and optional SM-2 progress
//! into a universal Anki 2.1 `.apkg` archive.

use crate::error::{CoreError, Result};
use crate::export::anki::archive::{write_apkg_archive, ExportMediaAsset};
use crate::export::anki::database::{
    write_anki_collection_db, ExportCardEntry, ExportDeckEntry, ExportNoteEntry, BASIC_MODEL_ID,
    CLOZE_MODEL_ID,
};
use crate::images::ImageIndex;
use crate::import::anki::media::resolve_safe_audio_path;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiExportOptions {
    /// Specific ECEngine topic IDs to export (`None` exports all topics).
    pub topic_ids: Option<Vec<String>>,
    /// Include SM-2 review progress (`interval`, `ease_factor`, `repetitions`). Default: `false`.
    #[serde(default)]
    pub include_scheduling: bool,
    /// Optional card type filter (`flashcard`, `formula`, `mcq`, `concept`). `None` exports all.
    pub card_types: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiExportReport {
    pub decks_exported: usize,
    pub notes_exported: usize,
    pub cards_exported: usize,
    pub media_exported: usize,
    pub missing_media: Vec<String>,
    pub output_path: String,
}

/// Exports selected ECEngine decks into a universal Anki 2.1 `.apkg` file at `dest_path`.
pub fn export_decks_to_apkg(
    conn: &Connection,
    images_dir: &Path,
    audio_dir: &Path,
    image_index: Option<&ImageIndex>,
    dest_path: &Path,
    options: &AnkiExportOptions,
) -> Result<AnkiExportReport> {
    let folder_map = load_folder_hierarchy(conn)?;

    struct TopicExportRow {
        id: String,
        name: String,
        subject: String,
        folder_id: Option<String>,
        folder_name: Option<String>,
    }
    struct CardExportRow {
        id: String,
        card_type: String,
        data: String,
        tags: Option<String>,
        ivl: Option<i64>,
        ease: Option<f64>,
        reps: Option<i64>,
    }

    let mut stmt_t = conn.prepare(
        "SELECT id, name, subject, folder_id, folder_name FROM topics ORDER BY name ASC",
    )?;
    let mut topics: Vec<TopicExportRow> = stmt_t
        .query_map([], |r| {
            Ok(TopicExportRow {
                id: r.get(0)?,
                name: r.get(1)?,
                subject: r.get(2)?,
                folder_id: r.get(3)?,
                folder_name: r.get(4)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    if let Some(ref ids) = options.topic_ids {
        let wanted: HashSet<&str> = ids.iter().map(String::as_str).collect();
        topics.retain(|t| wanted.contains(t.id.as_str()));
    }
    if topics.is_empty() {
        return Err(CoreError::Validation(
            "No decks selected for Anki .apkg export.".into(),
        ));
    }

    let type_filter: Option<HashSet<&str>> = options
        .card_types
        .as_ref()
        .map(|ts| ts.iter().map(String::as_str).collect());

    let mut export_decks = Vec::new();
    let mut export_notes = Vec::new();
    let mut export_cards = Vec::new();
    let mut media_assets: Vec<ExportMediaAsset> = Vec::new();
    let mut seen_media: HashSet<String> = HashSet::new();
    let mut missing_media: Vec<String> = Vec::new();

    let base_id = chrono::Utc::now().timestamp_millis().max(1_700_000_000_000);
    let mut next_id = base_id;

    let mut next_uid = || {
        next_id += 1;
        next_id
    };

    for topic in &topics {
        let deck_id = next_uid();
        let full_anki_name = build_anki_deck_path(
            &topic.name,
            topic.folder_id.as_deref(),
            topic.folder_name.as_deref(),
            &folder_map,
        );

        let mut stmt_c = conn.prepare(
            "SELECT c.id, c.type, c.data, c.tags, p.interval, p.ease_factor, p.repetitions
             FROM cards c
             LEFT JOIN progress p ON p.card_id = c.id
             WHERE c.topic_id = ?
             ORDER BY c.order_index ASC, c.rowid ASC",
        )?;
        let rows: Vec<CardExportRow> = stmt_c
            .query_map(params![&topic.id], |r| {
                Ok(CardExportRow {
                    id: r.get(0)?,
                    card_type: r.get(1)?,
                    data: r.get(2)?,
                    tags: r.get(3)?,
                    ivl: r.get(4)?,
                    ease: r.get(5)?,
                    reps: r.get(6)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut deck_card_count = 0usize;

        for row in rows {
            let CardExportRow {
                id: card_id,
                card_type,
                data: data_str,
                tags: tags_str,
                ivl,
                ease,
                reps,
            } = row;
            if let Some(ref tf) = type_filter {
                if !tf.contains(card_type.as_str()) {
                    continue;
                }
            }
            let Ok(v) = serde_json::from_str::<Value>(&data_str) else {
                continue;
            };
            let Some(obj) = v.as_object() else {
                continue;
            };

            let mut tags = parse_tags(tags_str.as_deref());
            let subj_tag = sanitize_anki_tag(&topic.subject);
            if !subj_tag.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(&subj_tag)) {
                tags.push(subj_tag);
            }

            let mut attach_media = |fname: &str, is_audio: bool| -> Option<String> {
                let clean = fname.trim();
                if clean.is_empty() {
                    return None;
                }
                let resolved = if is_audio {
                    resolve_safe_audio_path(audio_dir, clean).ok().flatten()
                } else if let Some(idx) = image_index {
                    idx.resolve_safe_path(images_dir, clean).ok().flatten()
                } else {
                    resolve_safe_image_path_fallback(images_dir, clean)
                };
                if let Some(path) = resolved {
                    let actual_name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(clean)
                        .to_string();
                    if seen_media.insert(actual_name.clone()) {
                        media_assets.push(ExportMediaAsset {
                            archive_filename: actual_name.clone(),
                            source_path: path,
                        });
                    }
                    Some(actual_name)
                } else {
                    if !missing_media.iter().any(|m| m == clean) {
                        missing_media.push(clean.to_string());
                    }
                    None
                }
            };

            let scheduling = if options.include_scheduling {
                match (ivl, ease, reps) {
                    (Some(i), Some(e), Some(r)) if r > 0 => Some((i, e, r)),
                    _ => None,
                }
            } else {
                None
            };

            // Preserve Cloze notes if `ankiMeta.isCloze` is true and raw Cloze `Text` field exists
            let anki_meta = obj.get("ankiMeta").and_then(Value::as_object);
            let is_cloze_roundtrip = anki_meta
                .and_then(|m| m.get("isCloze"))
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let (model_id, fields, card_ord) = if is_cloze_roundtrip {
                let raw_text = anki_meta
                    .and_then(|m| m.get("fields"))
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                    .and_then(|f| f.get("content"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        ecengine_text_to_anki_html(
                            obj.get("front").and_then(Value::as_str).unwrap_or(""),
                        )
                    });
                let extra = anki_meta
                    .and_then(|m| m.get("fields"))
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.get(1))
                    .and_then(|f| f.get("content"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let ord = anki_meta
                    .and_then(|m| m.get("cardOrd"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as u32;
                (CLOZE_MODEL_ID, vec![raw_text, extra], ord)
            } else {
                let (mut front_html, mut back_html, extra_html) =
                    render_ecengine_card_to_html(&card_type, obj);

                // Append images & audio for Front and Back
                for img in collect_card_images(obj, true) {
                    if let Some(name) = attach_media(&img, false) {
                        front_html.push_str(&format!("<br><img src=\"{name}\">"));
                    }
                }
                for aud in collect_card_audio(obj, true) {
                    if let Some(name) = attach_media(&aud, true) {
                        front_html.push_str(&format!(" [sound:{name}]"));
                    }
                }
                for img in collect_card_images(obj, false) {
                    if let Some(name) = attach_media(&img, false) {
                        back_html.push_str(&format!("<br><img src=\"{name}\">"));
                    }
                }
                for aud in collect_card_audio(obj, false) {
                    if let Some(name) = attach_media(&aud, true) {
                        back_html.push_str(&format!(" [sound:{name}]"));
                    }
                }

                (BASIC_MODEL_ID, vec![front_html, back_html, extra_html], 0)
            };

            let note_id = next_uid();
            let export_card_id = next_uid();
            let guid = format!("ece-{}", card_id.chars().take(16).collect::<String>());

            export_notes.push(ExportNoteEntry {
                id: note_id,
                guid,
                model_id,
                fields,
                tags,
            });
            export_cards.push(ExportCardEntry {
                id: export_card_id,
                note_id,
                deck_id,
                ord: card_ord,
                scheduling,
            });
            deck_card_count += 1;
        }

        if deck_card_count > 0 {
            export_decks.push(ExportDeckEntry {
                id: deck_id,
                full_name: full_anki_name,
            });
        }
    }

    if export_cards.is_empty() {
        return Err(CoreError::Validation(
            "Selected decks contain no exportable cards.".into(),
        ));
    }

    let tmp_db = NamedTempFile::new()?;
    write_anki_collection_db(tmp_db.path(), &export_decks, &export_notes, &export_cards)?;
    write_apkg_archive(dest_path, tmp_db.path(), &media_assets)?;

    Ok(AnkiExportReport {
        decks_exported: export_decks.len(),
        notes_exported: export_notes.len(),
        cards_exported: export_cards.len(),
        media_exported: media_assets.len(),
        missing_media,
        output_path: dest_path.display().to_string(),
    })
}

fn render_ecengine_card_to_html(
    card_type: &str,
    obj: &serde_json::Map<String, Value>,
) -> (String, String, String) {
    match card_type {
        "formula" => {
            let name = obj
                .get("name")
                .or_else(|| obj.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("Formula");
            let latex = obj
                .get("latex")
                .or_else(|| obj.get("formula"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let desc = obj.get("description").and_then(Value::as_str).unwrap_or("");
            let vars = obj.get("variables").and_then(Value::as_str).unwrap_or("");
            let expl = obj.get("explanation").and_then(Value::as_str).unwrap_or("");

            let front = format!("<b>{}</b>", ecengine_text_to_anki_html(name));
            let mut back_parts = Vec::new();
            if !latex.trim().is_empty() {
                back_parts.push(format!("\\[{}\\]", latex.trim()));
            }
            if !desc.trim().is_empty() {
                back_parts.push(ecengine_text_to_anki_html(desc));
            }
            if !vars.trim().is_empty() {
                back_parts.push(format!(
                    "<div><b>Variables:</b><br>{}</div>",
                    ecengine_text_to_anki_html(vars)
                ));
            }
            let extra = ecengine_text_to_anki_html(expl);
            (front, back_parts.join("<br>"), extra)
        }
        "mcq" => {
            let question = obj.get("question").and_then(Value::as_str).unwrap_or("");
            let choices: Vec<String> = obj
                .get("choices")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .map(|c| match c {
                            Value::String(s) => s.clone(),
                            Value::Object(m) => m
                                .get("text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            other => other.to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let ans_idx = obj.get("answer").and_then(Value::as_u64).unwrap_or(0) as usize;
            let expl = obj.get("explanation").and_then(Value::as_str).unwrap_or("");

            let mut front = ecengine_text_to_anki_html(question);
            if !choices.is_empty() {
                front.push_str("<br><br>");
                for (i, ch) in choices.iter().enumerate() {
                    let letter = (b'A' + (i as u8).min(25)) as char;
                    front.push_str(&format!(
                        "<div><b>[{letter}]</b> {}</div>",
                        ecengine_text_to_anki_html(ch)
                    ));
                }
            }
            let ans_letter = (b'A' + (ans_idx as u8).min(25)) as char;
            let ans_text = choices.get(ans_idx).map(String::as_str).unwrap_or("");
            let back = format!(
                "<b>[{ans_letter}]</b> {}",
                ecengine_text_to_anki_html(ans_text)
            );
            let extra = ecengine_text_to_anki_html(expl);
            (front, back, extra)
        }
        _ => {
            let front = obj
                .get("front")
                .or_else(|| obj.get("term"))
                .or_else(|| obj.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let back = obj
                .get("back")
                .or_else(|| obj.get("definition"))
                .or_else(|| obj.get("body"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let expl = obj.get("explanation").and_then(Value::as_str).unwrap_or("");
            (
                ecengine_text_to_anki_html(front),
                ecengine_text_to_anki_html(back),
                ecengine_text_to_anki_html(expl),
            )
        }
    }
}

fn collect_card_images(obj: &serde_json::Map<String, Value>, is_front: bool) -> Vec<String> {
    let mut out = Vec::new();
    let arr_key = if is_front { "imagesFront" } else { "imagesBack" };
    if let Some(arr) = obj.get(arr_key).and_then(Value::as_array) {
        for v in arr {
            if let Some(s) = v.as_str() {
                if !s.trim().is_empty() && !out.iter().any(|x| x == s) {
                    out.push(s.to_string());
                }
            }
        }
    }
    let single_keys: &[&str] = if is_front {
        &["imagePathFront", "imageFront", "imagePath"]
    } else {
        &["imageBack", "imagePathBack", "solutionImagePath", "explanationImagePath"]
    };
    for &k in single_keys {
        if let Some(s) = obj.get(k).and_then(Value::as_str) {
            if !s.trim().is_empty() && !out.iter().any(|x| x == s) {
                out.push(s.to_string());
            }
        }
    }
    out
}

fn collect_card_audio(obj: &serde_json::Map<String, Value>, is_front: bool) -> Vec<String> {
    let key = if is_front { "audioFront" } else { "audioBack" };
    obj.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Converts ECEngine rich-text (`$...$` / `$$...$$`, `**bold**`, `*italic*`, `` `code` ``, `\n`)
/// into safe Anki HTML + native Anki MathJax (`\(...\)` / `\[...\]`).
pub fn ecengine_text_to_anki_html(raw: &str) -> String {
    let escaped = raw
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let math_converted = convert_dollar_math_to_anki_mathjax(&escaped);
    let bold_converted = replace_delimited(&math_converted, "**", "<b>", "</b>");
    let code_converted = replace_delimited(&bold_converted, "`", "<code>", "</code>");
    code_converted.replace('\n', "<br>")
}

fn resolve_safe_image_path_fallback(images_dir: &Path, requested: &str) -> Option<PathBuf> {
    let trimmed = requested.trim().trim_start_matches('/');
    if trimmed.is_empty()
        || trimmed.contains('\0')
        || trimmed.contains("..")
        || trimmed.contains('\\')
    {
        return None;
    }
    let rel = Path::new(trimmed);
    if rel
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return None;
    }
    let candidate = images_dir.join(rel);
    if !candidate.is_file() {
        return None;
    }
    let canon_dir = std::fs::canonicalize(images_dir).ok()?;
    let canon_file = std::fs::canonicalize(&candidate).ok()?;
    if !canon_file.starts_with(&canon_dir) {
        return None;
    }
    Some(canon_file)
}

fn convert_dollar_math_to_anki_mathjax(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // Escaped currency `\$`
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1] == '$' {
            out.push_str("\\$");
            i += 2;
            continue;
        }
        // Display math `$$...$$`
        if chars[i] == '$' && i + 1 < chars.len() && chars[i + 1] == '$' {
            let start = i + 2;
            let mut j = start;
            let mut found = None;
            while j + 1 < chars.len() {
                if chars[j] == '$' && chars[j + 1] == '$' {
                    found = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(end) = found {
                let inner: String = chars[start..end].iter().collect();
                out.push_str("\\[");
                out.push_str(&inner);
                out.push_str("\\]");
                i = end + 2;
                continue;
            }
        }
        // Inline math `$...$` (skip likely currency spans like `$500 and $100`)
        if chars[i] == '$' {
            let start = i + 1;
            let mut j = start;
            let mut found = None;
            while j < chars.len() {
                if chars[j] == '$' {
                    found = Some(j);
                    break;
                }
                if chars[j] == '\n' {
                    break;
                }
                j += 1;
            }
            if let Some(end) = found {
                if end > start {
                    let inner: String = chars[start..end].iter().collect();
                    let starts_digit = inner.chars().next().is_some_and(|c| c.is_ascii_digit());
                    let has_prose_space = inner.contains("  ")
                        || (starts_digit && inner.contains(' ') && !inner.contains('\\') && !inner.contains('='));
                    if !has_prose_space {
                        out.push_str("\\(");
                        out.push_str(&inner);
                        out.push_str("\\)");
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn replace_delimited(s: &str, marker: &str, open_tag: &str, close_tag: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pos = 0;
    let mut open = false;
    while pos < s.len() {
        if let Some(rel) = s[pos..].find(marker) {
            out.push_str(&s[pos..pos + rel]);
            out.push_str(if open { close_tag } else { open_tag });
            open = !open;
            pos += rel + marker.len();
        } else {
            out.push_str(&s[pos..]);
            break;
        }
    }
    if open {
        out.push_str(close_tag);
    }
    out
}

fn load_folder_hierarchy(conn: &Connection) -> Result<HashMap<String, (String, Option<String>)>> {
    let mut map = HashMap::new();
    let mut stmt = conn.prepare("SELECT id, name, parent_id FROM folders")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })?;
    for row in rows {
        let (id, name, parent) = row?;
        map.insert(id, (name, parent));
    }
    Ok(map)
}

fn build_anki_deck_path(
    topic_name: &str,
    folder_id: Option<&str>,
    folder_name: Option<&str>,
    folders: &HashMap<String, (String, Option<String>)>,
) -> String {
    let mut chain = Vec::new();
    if let Some(fid) = folder_id {
        let mut cur = Some(fid.to_string());
        let mut depth = 0;
        while let Some(id) = cur {
            if depth > 10 {
                break;
            }
            depth += 1;
            if let Some((name, parent)) = folders.get(&id) {
                if !name.trim().is_empty() && !name.eq_ignore_ascii_case("Uncategorized") {
                    chain.push(name.trim().to_string());
                }
                cur = parent.clone();
            } else {
                break;
            }
        }
        chain.reverse();
    } else if let Some(fname) = folder_name {
        let trimmed = fname.trim();
        if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("Uncategorized") {
            chain.push(trimmed.to_string());
        }
    }
    chain.push(topic_name.trim().to_string());
    chain.join("::")
}

fn parse_tags(raw: Option<&str>) -> Vec<String> {
    let Some(s) = raw else {
        return Vec::new();
    };
    if let Ok(arr) = serde_json::from_str::<Vec<String>>(s) {
        return arr
            .into_iter()
            .map(|t| sanitize_anki_tag(&t))
            .filter(|t| !t.is_empty())
            .collect();
    }
    s.split_whitespace()
        .map(sanitize_anki_tag)
        .filter(|t| !t.is_empty())
        .collect()
}

fn sanitize_anki_tag(tag: &str) -> String {
    tag.trim()
        .chars()
        .map(|c| if c.is_whitespace() { '_' } else { c })
        .collect()
}
