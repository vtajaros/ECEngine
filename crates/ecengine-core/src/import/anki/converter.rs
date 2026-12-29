//! End-to-end Anki `.apkg` parser, preview inspector, and transactional ECEngine importer.

use crate::error::{CoreError, Result};
use crate::images::ImageIndex;
use crate::import::anki::archive::extract_apkg_archive;
use crate::import::anki::database::{read_anki_database, AnkiNotetype, AnkiTemplate};
use crate::import::anki::html::{convert_anki_html, extract_all_media_refs};
use crate::import::anki::ir::{
    AnkiDuplicatePolicy, AnkiImportOptions, AnkiImportPreview, AnkiImportReport, ImportedCard,
    ImportedDeck, ImportedField, ImportedMedia, ImportedNote, ImportedScheduling,
    ParsedAnkiPackage, PreviewDeckInfo, PreviewSampleCard,
};
use crate::import::anki::media::{
    classify_media_kind, lookup_archive_media, store_managed_media, MediaKind,
};
use crate::import::anki::templates::{render_card_template, TemplateContext};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use uuid::Uuid;

/// Parses and validates an `.apkg` archive into ECEngine's intermediate representation
/// without touching ECEngine's database or managed media folders.
pub fn parse_apkg_to_ir(apkg_path: &Path) -> Result<ParsedAnkiPackage> {
    let extracted = extract_apkg_archive(apkg_path)?;
    let col = read_anki_database(extracted.db_tempfile.path())?;

    let mut warnings = extracted.warnings;
    let mut unsupported_set = BTreeSet::new();
    let mut referenced_media = BTreeSet::new();
    let mut missing_media_set = BTreeSet::new();
    let mut tts_directives_count = 0usize;

    let lower_media_index: HashMap<String, String> = extracted
        .media_files
        .keys()
        .map(|k| (k.to_ascii_lowercase(), k.clone()))
        .collect();

    // Collect static `_prefixed` media referenced directly in templates/CSS
    for nt in col.notetypes.values() {
        for tmpl in &nt.templates {
            let (imgs_q, aud_q) = extract_all_media_refs(&tmpl.qfmt);
            let (imgs_a, aud_a) = extract_all_media_refs(&tmpl.afmt);
            for r in imgs_q.into_iter().chain(imgs_a).chain(aud_q).chain(aud_a) {
                referenced_media.insert(r);
            }
        }
    }
    for fname in extracted.media_files.keys() {
        if fname.starts_with('_') {
            referenced_media.insert(fname.clone());
        }
    }

    // Build IR notes
    let mut ir_notes = Vec::with_capacity(col.notes.len());
    for note in col.notes.values() {
        let nt = col.notetypes.get(&note.mid);
        let field_names = nt.map(|m| m.field_names.as_slice()).unwrap_or(&[]);
        let fields: Vec<ImportedField> = note
            .fields
            .iter()
            .enumerate()
            .map(|(i, val)| ImportedField {
                name: field_names
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| format!("Field{}", i + 1)),
                content: val.clone(),
            })
            .collect();
        ir_notes.push(ImportedNote {
            anki_note_id: note.id,
            anki_note_guid: note.guid.clone(),
            note_type: nt
                .map(|m| m.name.clone())
                .unwrap_or_else(|| "Basic".to_string()),
            is_cloze: nt.is_some_and(|m| m.is_cloze),
            fields,
            tags: note.tags.clone(),
        });
    }

    // Group generated cards by full deck name (preserving note -> multi-card relationships!)
    let mut decks_map: BTreeMap<String, Vec<ImportedCard>> = BTreeMap::new();
    let fallback_notetype = AnkiNotetype {
        id: 0,
        name: "Basic".to_string(),
        is_cloze: false,
        field_names: vec!["Front".to_string(), "Back".to_string()],
        templates: vec![AnkiTemplate {
            ord: 0,
            name: "Card 1".to_string(),
            qfmt: "{{Front}}".to_string(),
            afmt: "{{FrontSide}}<hr id=answer>{{Back}}".to_string(),
        }],
        css: String::new(),
    };

    for card in &col.cards {
        let Some(note) = col.notes.get(&card.nid) else {
            warnings.push(format!(
                "Card {} references missing note {}; skipped.",
                card.id, card.nid
            ));
            continue;
        };

        let nt = col.notetypes.get(&note.mid).unwrap_or(&fallback_notetype);
        // For Cloze notetypes, Anki uses template 0 for ALL cloze ordinals (c1 = ord 0, c2 = ord 1, ...)
        let tmpl = if nt.is_cloze {
            nt.templates.first()
        } else {
            nt.templates
                .iter()
                .find(|t| t.ord == card.ord)
                .or_else(|| nt.templates.get(card.ord as usize))
                .or_else(|| nt.templates.first())
        };
        let default_tmpl = AnkiTemplate {
            ord: card.ord,
            name: format!("Card {}", card.ord + 1),
            qfmt: "{{Front}}".to_string(),
            afmt: "{{Back}}".to_string(),
        };
        let tmpl = tmpl.unwrap_or(&default_tmpl);

        let deck_full = col
            .decks
            .get(&card.did)
            .map(|d| d.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Imported Anki Deck".to_string());

        let (folder_segments, leaf_deck_name) = split_deck_hierarchy(&deck_full);

        let ordered_fields: Vec<(String, String)> = note
            .fields
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let name = nt
                    .field_names
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| format!("Field{}", i + 1));
                (name, v.clone())
            })
            .collect();
        let field_map: HashMap<String, String> = ordered_fields.iter().cloned().collect();

        let rendered = render_card_template(&TemplateContext {
            notetype: nt,
            template: tmpl,
            fields: &field_map,
            ordered_fields: &ordered_fields,
            tags: &note.tags,
            deck_name: &deck_full,
            card_ord: card.ord,
        });

        tts_directives_count += rendered.tts_directives.len();
        for feat in rendered.unsupported_features {
            unsupported_set.insert(feat);
        }

        let front_conv = convert_anki_html(&rendered.front_html);
        let back_conv = convert_anki_html(&rendered.back_html);

        for r in front_conv
            .image_refs
            .iter()
            .chain(&back_conv.image_refs)
            .chain(&front_conv.audio_refs)
            .chain(&back_conv.audio_refs)
        {
            referenced_media.insert(r.clone());
            if lookup_archive_media(&extracted.media_files, &lower_media_index, r).is_none() {
                missing_media_set.insert(r.clone());
            }
        }

        // Skip completely empty cards (no text, no images, no audio on either side)
        if front_conv.text.is_empty()
            && back_conv.text.is_empty()
            && front_conv.image_refs.is_empty()
            && back_conv.image_refs.is_empty()
            && front_conv.audio_refs.is_empty()
            && back_conv.audio_refs.is_empty()
        {
            warnings.push(format!(
                "Card {} (note {}) rendered empty on both sides; skipped.",
                card.id, note.id
            ));
            continue;
        }

        let scheduling = if card.reps > 0 || card.ivl > 0 {
            let ease = if card.factor >= 1300 {
                (card.factor as f64 / 1000.0).clamp(1.3, 4.0)
            } else {
                2.5
            };
            Some(ImportedScheduling {
                interval_days: card.ivl.max(1),
                ease_factor: ease,
                repetitions: card.reps.max(0),
            })
        } else {
            None
        };

        let template_label = if nt.is_cloze {
            format!("Cloze {}", card.ord + 1)
        } else {
            tmpl.name.clone()
        };

        let ir_card = ImportedCard {
            anki_card_id: card.id,
            anki_note_id: note.id,
            anki_note_guid: note.guid.clone(),
            card_ordinal: card.ord,
            note_type: nt.name.clone(),
            template_name: template_label,
            is_cloze: nt.is_cloze,
            deck_name: deck_full.clone(),
            folder_segments,
            leaf_deck_name,
            front_text: front_conv.text,
            back_text: back_conv.text,
            raw_front_html: rendered.front_html,
            raw_back_html: rendered.back_html,
            image_refs_front: front_conv.image_refs,
            image_refs_back: back_conv.image_refs,
            audio_refs_front: front_conv.audio_refs,
            audio_refs_back: back_conv.audio_refs,
            tts_directives: rendered.tts_directives,
            tags: note.tags.clone(),
            fields: ordered_fields
                .into_iter()
                .map(|(name, content)| ImportedField { name, content })
                .collect(),
            scheduling,
        };

        decks_map.entry(deck_full).or_default().push(ir_card);
    }

    // Collect media blobs actually present in the archive (plus verify static `_` refs)
    let mut media = Vec::new();
    for (fname, bytes) in extracted.media_files {
        let kind = classify_media_kind(&fname);
        let is_static_template_media = fname.starts_with('_');
        media.push(ImportedMedia {
            original_filename: fname,
            kind,
            is_static_template_media,
            data: bytes,
        });
    }
    for ref_name in &referenced_media {
        if !media
            .iter()
            .any(|m| m.original_filename.eq_ignore_ascii_case(ref_name))
        {
            missing_media_set.insert(ref_name.clone());
        }
    }

    let decks: Vec<ImportedDeck> = decks_map
        .into_iter()
        .map(|(full_name, cards)| {
            let (folder_segments, leaf_name) = split_deck_hierarchy(&full_name);
            ImportedDeck {
                full_name,
                folder_segments,
                leaf_name,
                cards,
            }
        })
        .collect();

    if decks.is_empty() {
        return Err(CoreError::Validation(
            "This Anki package contains no importable cards.".into(),
        ));
    }

    Ok(ParsedAnkiPackage {
        format: extracted.format,
        meta_version: extracted.meta_version,
        decks,
        notes: ir_notes,
        media,
        missing_media: missing_media_set.into_iter().collect(),
        unsupported_features: unsupported_set.into_iter().collect(),
        tts_directives_count,
        warnings,
    })
}

/// Inspects an `.apkg` archive and checks for duplicates against ECEngine's SQLite DB
/// to populate the UI Import Preview modal.
pub fn inspect_apkg_preview(apkg_path: &Path, conn: &Connection) -> Result<AnkiImportPreview> {
    let parsed = parse_apkg_to_ir(apkg_path)?;
    let existing = load_existing_anki_map(conn)?;

    let mut preview_decks = Vec::with_capacity(parsed.decks.len());
    let mut total_cards = 0usize;
    let mut total_cloze_cards = 0usize;
    let mut total_duplicates = 0usize;
    let mut sample_cards = Vec::new();

    for deck in &parsed.decks {
        let mut cloze_count = 0usize;
        let mut duplicate_count = 0usize;
        for card in &deck.cards {
            total_cards += 1;
            if card.is_cloze {
                cloze_count += 1;
                total_cloze_cards += 1;
            }
            if existing.contains_key(&(card.anki_note_guid.clone(), card.card_ordinal)) {
                duplicate_count += 1;
                total_duplicates += 1;
            }
            if sample_cards.len() < 4 {
                sample_cards.push(PreviewSampleCard {
                    deck_name: deck.full_name.clone(),
                    template_name: card.template_name.clone(),
                    is_cloze: card.is_cloze,
                    front_preview: truncate_preview(&card.front_text, 140),
                    back_preview: truncate_preview(&card.back_text, 140),
                    image_count: card.image_refs_front.len() + card.image_refs_back.len(),
                    audio_count: card.audio_refs_front.len() + card.audio_refs_back.len(),
                });
            }
        }
        preview_decks.push(PreviewDeckInfo {
            full_name: deck.full_name.clone(),
            folder_path: if deck.folder_segments.is_empty() {
                "Uncategorized".to_string()
            } else {
                deck.folder_segments.join(" / ")
            },
            leaf_name: deck.leaf_name.clone(),
            card_count: deck.cards.len(),
            cloze_count,
            duplicate_count,
        });
    }

    let mut image_count = 0usize;
    let mut audio_count = 0usize;
    let mut other_media_count = 0usize;
    let mut static_template_media = Vec::new();
    for m in &parsed.media {
        match m.kind {
            MediaKind::Image => image_count += 1,
            MediaKind::Audio => audio_count += 1,
            MediaKind::Other => other_media_count += 1,
        }
        if m.is_static_template_media {
            static_template_media.push(m.original_filename.clone());
        }
    }

    let source_filename = apkg_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("deck.apkg")
        .to_string();

    Ok(AnkiImportPreview {
        source_filename,
        format: parsed.format,
        format_label: parsed.format.display_label().to_string(),
        meta_version: parsed.meta_version,
        decks: preview_decks,
        total_notes: parsed.notes.len(),
        total_cards,
        total_cloze_cards,
        total_duplicates,
        image_count,
        audio_count,
        other_media_count,
        static_template_media,
        missing_media: parsed.missing_media,
        unsupported_features: parsed.unsupported_features,
        tts_directives_count: parsed.tts_directives_count,
        warnings: parsed.warnings,
        sample_cards,
    })
}

/// Imports an `.apkg` archive transactionally into ECEngine's SQLite database and managed
/// media directories.
pub fn import_apkg_into_db(
    apkg_path: &Path,
    conn: &mut Connection,
    images_dir: &Path,
    audio_dir: &Path,
    image_index: Option<&ImageIndex>,
    options: &AnkiImportOptions,
) -> Result<AnkiImportReport> {
    let parsed = parse_apkg_to_ir(apkg_path)?;
    let subject = {
        let trimmed = options.subject.trim();
        if trimmed.is_empty() {
            "ELECS".to_string()
        } else {
            trimmed.to_string()
        }
    };

    // 1. Persist referenced/archive media into content-addressed managed storage first
    // 1. Determine which cards will actually be written so we don't persist unused media on Skip
    let existing_map = load_existing_anki_map(conn)?;
    let mut needed_media_lower: HashSet<String> = HashSet::new();
    for deck in &parsed.decks {
        for card in &deck.cards {
            let exists = existing_map.contains_key(&(card.anki_note_guid.clone(), card.card_ordinal));
            if exists && options.duplicate_policy == AnkiDuplicatePolicy::Skip {
                continue;
            }
            for r in card
                .image_refs_front
                .iter()
                .chain(card.image_refs_back.iter())
                .chain(card.audio_refs_front.iter())
                .chain(card.audio_refs_back.iter())
            {
                needed_media_lower.insert(r.to_ascii_lowercase());
            }
        }
    }

    let mut orig_to_managed_image: HashMap<String, String> = HashMap::new();
    let mut orig_to_managed_audio: HashMap<String, String> = HashMap::new();
    let mut media_images_saved = 0usize;
    let mut media_audio_saved = 0usize;
    let mut warnings = parsed.warnings;

    for m in &parsed.media {
        if !needed_media_lower.contains(&m.original_filename.to_ascii_lowercase()) {
            continue;
        }
        match store_managed_media(
            &m.original_filename,
            &m.data,
            images_dir,
            audio_dir,
            image_index,
        ) {
            Ok((MediaKind::Image, managed)) => {
                orig_to_managed_image.insert(m.original_filename.to_ascii_lowercase(), managed);
                media_images_saved += 1;
            }
            Ok((MediaKind::Audio, managed)) => {
                orig_to_managed_audio.insert(m.original_filename.to_ascii_lowercase(), managed);
                media_audio_saved += 1;
            }
            Ok((MediaKind::Other, _)) => {}
            Err(e) => warnings.push(format!(
                "Failed saving media '{}': {e}",
                m.original_filename
            )),
        }
    }

    // 2. Transactional database import
    let now_ts = chrono::Utc::now().timestamp();
    let tx = conn.transaction()?;

    let mut decks_created = 0usize;
    let mut decks_reused = 0usize;
    let mut folders_created = 0usize;
    let mut imported_cards = 0usize;
    let mut updated_cards = 0usize;
    let mut skipped_cards = 0usize;
    let mut affected_topic_ids = BTreeSet::new();

    for deck in &parsed.decks {
        // Resolve nested folder hierarchy from `Parent::Child::Leaf`
        let mut full_folder_chain: Vec<String> = Vec::new();
        if let Some(ref root_ov) = options.root_folder_override {
            let trimmed = root_ov.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("Uncategorized") {
                full_folder_chain.push(trimmed.to_string());
            }
        }
        full_folder_chain.extend(deck.folder_segments.iter().cloned());

        let (folder_id, folder_name) = if full_folder_chain.is_empty() {
            (None, "Uncategorized".to_string())
        } else {
            let (fid, fname, created) =
                ensure_folder_hierarchy(&tx, &full_folder_chain, "study")?;
            folders_created += created;
            (Some(fid), fname)
        };

        // Determine if any card in this deck will actually be written (avoid creating empty decks on Skip)
        let will_insert_or_update = deck.cards.iter().any(|c| {
            let exists = existing_map.contains_key(&(c.anki_note_guid.clone(), c.card_ordinal));
            !exists || !matches!(options.duplicate_policy, AnkiDuplicatePolicy::Skip)
        });
        if !will_insert_or_update {
            skipped_cards += deck.cards.len();
            continue;
        }

        // Resolve or create topic for this leaf deck
        let (topic_id, created_topic) = resolve_or_create_anki_topic(
            &tx,
            &deck.leaf_name,
            &deck.full_name,
            &subject,
            folder_id.as_deref(),
            &folder_name,
            options.duplicate_policy == AnkiDuplicatePolicy::Copy,
            now_ts,
        )?;
        if created_topic {
            decks_created += 1;
        } else {
            decks_reused += 1;
        }
        affected_topic_ids.insert(topic_id.clone());

        let mut next_order: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(order_index), -1) + 1 FROM cards WHERE topic_id = ?",
                params![&topic_id],
                |r| r.get(0),
            )
            .unwrap_or(0);

        for card in &deck.cards {
            let key = (card.anki_note_guid.clone(), card.card_ordinal);
            let existing_card_id = existing_map.get(&key).cloned();

            if existing_card_id.is_some()
                && options.duplicate_policy == AnkiDuplicatePolicy::Skip
            {
                skipped_cards += 1;
                continue;
            }

            let images_front: Vec<String> = card
                .image_refs_front
                .iter()
                .filter_map(|r| orig_to_managed_image.get(&r.to_ascii_lowercase()).cloned())
                .collect();
            let images_back: Vec<String> = card
                .image_refs_back
                .iter()
                .filter_map(|r| orig_to_managed_image.get(&r.to_ascii_lowercase()).cloned())
                .collect();
            let audio_front: Vec<String> = card
                .audio_refs_front
                .iter()
                .filter_map(|r| orig_to_managed_audio.get(&r.to_ascii_lowercase()).cloned())
                .collect();
            let audio_back: Vec<String> = card
                .audio_refs_back
                .iter()
                .filter_map(|r| orig_to_managed_audio.get(&r.to_ascii_lowercase()).cloned())
                .collect();

            let data_json = build_flashcard_json(
                card,
                &images_front,
                &images_back,
                &audio_front,
                &audio_back,
            );
            let tags_json = serde_json::to_string(&card.tags).unwrap_or_else(|_| "[]".into());

            match (existing_card_id, options.duplicate_policy) {
                (Some(card_id), AnkiDuplicatePolicy::Update) => {
                    tx.execute(
                        "UPDATE cards SET data = ?, tags = ? WHERE id = ?",
                        params![&data_json, &tags_json, &card_id],
                    )?;
                    tx.execute(
                        "UPDATE anki_import_map SET anki_note_id = ?, anki_model_name = ?, imported_at = ? WHERE card_id = ?",
                        params![card.anki_note_id, &card.note_type, now_ts, &card_id],
                    )?;
                    updated_cards += 1;
                }
                _ => {
                    let card_id = Uuid::new_v4().to_string();
                    tx.execute(
                        "INSERT INTO cards (id, topic_id, type, data, difficulty, tags, is_custom, order_index, created_at)
                         VALUES (?, ?, 'flashcard', ?, 'medium', ?, 1, ?, ?)",
                        params![
                            &card_id,
                            &topic_id,
                            &data_json,
                            &tags_json,
                            next_order,
                            now_ts,
                        ],
                    )?;
                    next_order += 1;

                    tx.execute(
                        "INSERT OR REPLACE INTO anki_import_map
                         (card_id, anki_note_guid, anki_note_id, anki_card_ord, anki_model_name, imported_at)
                         VALUES (?, ?, ?, ?, ?, ?)",
                        params![
                            &card_id,
                            &card.anki_note_guid,
                            card.anki_note_id,
                            i64::from(card.card_ordinal),
                            &card.note_type,
                            now_ts,
                        ],
                    )?;

                    if options.import_scheduling {
                        if let Some(ref sched) = card.scheduling {
                            let safe_ivl = sched.interval_days.clamp(1, 36_500);
                            let safe_ef = if sched.ease_factor.is_finite() {
                                sched.ease_factor.clamp(1.3, 4.0)
                            } else {
                                2.5
                            };
                            let today = chrono::Utc::now().date_naive();
                            let next_rev = chrono::Duration::try_days(safe_ivl)
                                .and_then(|d| today.checked_add_signed(d))
                                .unwrap_or(today)
                                .format("%Y-%m-%d")
                                .to_string();
                            let last_rev = today.format("%Y-%m-%d").to_string();
                            tx.execute(
                                "INSERT OR REPLACE INTO progress
                                 (card_id, ease_factor, interval, repetitions, next_review, last_reviewed)
                                 VALUES (?, ?, ?, ?, ?, ?)",
                                params![
                                    &card_id,
                                    safe_ef,
                                    safe_ivl,
                                    sched.repetitions.max(0),
                                    next_rev,
                                    last_rev,
                                ],
                            )?;
                        }
                    }

                    imported_cards += 1;
                }
            }
        }
    }

    tx.commit()?;

    Ok(AnkiImportReport {
        format_label: parsed.format.display_label().to_string(),
        decks_created,
        decks_reused,
        folders_created,
        total_notes: parsed.notes.len(),
        imported_cards,
        updated_cards,
        skipped_cards,
        media_images_saved,
        media_audio_saved,
        missing_media: parsed.missing_media,
        unsupported_features: parsed.unsupported_features,
        tts_directives_found: parsed.tts_directives_count,
        warnings,
        affected_topic_ids: affected_topic_ids.into_iter().collect(),
    })
}

fn build_flashcard_json(
    card: &ImportedCard,
    images_front: &[String],
    images_back: &[String],
    audio_front: &[String],
    audio_back: &[String],
) -> String {
    let mut obj = serde_json::Map::new();
    obj.insert("front".into(), Value::String(card.front_text.clone()));
    obj.insert("back".into(), Value::String(card.back_text.clone()));

    if let Some(first_f) = images_front.first() {
        obj.insert("imagePathFront".into(), Value::String(first_f.clone()));
    }
    if let Some(first_b) = images_back.first() {
        obj.insert("imageBack".into(), Value::String(first_b.clone()));
    }
    if !images_front.is_empty() {
        obj.insert("imagesFront".into(), json!(images_front));
    }
    if !images_back.is_empty() {
        obj.insert("imagesBack".into(), json!(images_back));
    }
    if !audio_front.is_empty() {
        obj.insert("audioFront".into(), json!(audio_front));
    }
    if !audio_back.is_empty() {
        obj.insert("audioBack".into(), json!(audio_back));
    }
    if !card.tts_directives.is_empty() {
        obj.insert("ttsDirectives".into(), json!(card.tts_directives));
    }

    obj.insert(
        "ankiMeta".into(),
        json!({
            "noteGuid": card.anki_note_guid,
            "noteId": card.anki_note_id,
            "cardOrd": card.card_ordinal,
            "modelName": card.note_type,
            "templateName": card.template_name,
            "isCloze": card.is_cloze,
            "deckName": card.deck_name,
            "fields": card.fields,
            "rawFrontHtml": card.raw_front_html,
            "rawBackHtml": card.raw_back_html,
        }),
    );

    Value::Object(obj).to_string()
}

fn split_deck_hierarchy(full_name: &str) -> (Vec<String>, String) {
    let parts: Vec<String> = full_name
        .split("::")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return (Vec::new(), "Imported Anki Deck".to_string());
    }
    if parts.len() == 1 {
        return (Vec::new(), parts[0].clone());
    }
    let leaf = parts[parts.len() - 1].clone();
    let parents = parts[..parts.len() - 1].to_vec();
    (parents, leaf)
}

fn ensure_folder_hierarchy(
    tx: &Connection,
    segments: &[String],
    scope: &str,
) -> Result<(String, String, usize)> {
    let mut parent_id: Option<String> = None;
    let mut created = 0usize;
    let mut last_id = String::new();
    let mut last_name = String::new();

    for seg in segments {
        let existing: Option<String> = if let Some(ref pid) = parent_id {
            tx.query_row(
                "SELECT id FROM folders WHERE lower(name) = lower(?) AND parent_id = ? AND scope = ? LIMIT 1",
                params![seg, pid, scope],
                |r| r.get(0),
            )
            .optional()?
        } else {
            tx.query_row(
                "SELECT id FROM folders WHERE lower(name) = lower(?) AND parent_id IS NULL AND scope = ? LIMIT 1",
                params![seg, scope],
                |r| r.get(0),
            )
            .optional()?
        };

        let fid = if let Some(id) = existing {
            id
        } else {
            let new_id = Uuid::new_v4().to_string();
            let max_ord: i64 = tx
                .query_row(
                    "SELECT COALESCE(MAX(order_index), -1) + 1 FROM folders WHERE scope = ?",
                    params![scope],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            tx.execute(
                "INSERT INTO folders (id, name, parent_id, order_index, scope) VALUES (?, ?, ?, ?, ?)",
                params![&new_id, seg, parent_id.as_deref(), max_ord, scope],
            )?;
            created += 1;
            new_id
        };

        last_id = fid.clone();
        last_name = seg.clone();
        parent_id = Some(fid);
    }

    Ok((last_id, last_name, created))
}

#[allow(clippy::too_many_arguments)]
fn resolve_or_create_anki_topic(
    tx: &Connection,
    leaf_name: &str,
    full_anki_name: &str,
    subject: &str,
    folder_id: Option<&str>,
    folder_name: &str,
    force_new_copy: bool,
    now_ts: i64,
) -> Result<(String, bool)> {
    if !force_new_copy {
        let existing: Option<String> = if let Some(fid) = folder_id {
            tx.query_row(
                "SELECT id FROM topics WHERE lower(trim(name)) = lower(trim(?)) AND folder_id = ? LIMIT 1",
                params![leaf_name, fid],
                |r| r.get(0),
            )
            .optional()?
        } else {
            tx.query_row(
                "SELECT id FROM topics WHERE lower(trim(name)) = lower(trim(?)) AND (folder_id IS NULL OR folder_id = '') LIMIT 1",
                params![leaf_name],
                |r| r.get(0),
            )
            .optional()?
        };
        if let Some(tid) = existing {
            return Ok((tid, false));
        }
    }

    let topic_id = Uuid::new_v4().to_string();
    let final_name = if force_new_copy {
        format!("{leaf_name} (Anki Copy)")
    } else {
        leaf_name.to_string()
    };
    let description = format!("Imported from Anki deck: {full_anki_name}");
    let tags_json = serde_json::to_string(&vec!["anki"]).unwrap_or_else(|_| "[\"anki\"]".into());

    tx.execute(
        "INSERT INTO topics (id, name, subject, description, tags, created_at, folder_name, folder_id, is_favorite)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0)",
        params![
            &topic_id,
            &final_name,
            subject,
            &description,
            &tags_json,
            now_ts,
            folder_name,
            folder_id,
        ],
    )?;

    Ok((topic_id, true))
}

fn load_existing_anki_map(conn: &Connection) -> Result<HashMap<(String, u32), String>> {
    let mut map = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT m.anki_note_guid, m.anki_card_ord, m.card_id
         FROM anki_import_map m
         INNER JOIN cards c ON c.id = m.card_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?.max(0) as u32,
            r.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (guid, ord, cid) = row?;
        map.entry((guid, ord)).or_insert(cid);
    }
    Ok(map)
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let single_line = s.replace('\n', " ");
    let trimmed = single_line.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}
