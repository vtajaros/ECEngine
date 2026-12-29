use ecengine_core::db::open_in_memory;
use ecengine_core::export::anki::{export_decks_to_apkg, AnkiExportOptions};
use ecengine_core::images::ImageIndex;
use ecengine_core::import::anki::{
    import_apkg_into_db, inspect_apkg_preview, resolve_safe_audio_path, AnkiDuplicatePolicy,
    AnkiImportOptions, AnkiPackageFormat,
};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const ANKI_SEP: char = '\x1f';

fn write_zip_file(path: &Path, entries: &[(&str, &[u8])]) {
    let f = std::fs::File::create(path).unwrap();
    let mut zip = ZipWriter::new(f);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        zip.start_file(*name, opts).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

fn create_legacy_anki_db(db_path: &Path) {
    let conn = Connection::open(db_path).unwrap();
    conn.execute_batch(
        "CREATE TABLE col (
            id integer primary key, crt integer, mod integer, scm integer, ver integer,
            dty integer, usn integer, ls integer, conf text, models text, decks text,
            dconf text, tags text
        );
        CREATE TABLE notes (
            id integer primary key, guid text, mid integer, mod integer, usn integer,
            tags text, flds text, sfld integer, csum integer, flags integer, data text
        );
        CREATE TABLE cards (
            id integer primary key, nid integer, did integer, ord integer, mod integer,
            usn integer, type integer, queue integer, due integer, ivl integer,
            factor integer, reps integer, lapses integer, left integer, odue integer,
            odid integer, flags integer, data text
        );",
    )
    .unwrap();

    // Models:
    // 100 = Basic (and reversed card) -> 2 templates (Card 1: Front->Back, Card 2: Back->Front)
    //       includes conditional {{#Hint}}, static _logo.png, TTS directive, and malicious <script>
    // 200 = Cloze -> type 1, {{cloze:Text}}
    let models = json!({
        "100": {
            "id": 100,
            "name": "Basic (and reversed)",
            "type": 0,
            "css": ".card { color: black; }",
            "flds": [
                {"name": "Front", "ord": 0},
                {"name": "Back", "ord": 1},
                {"name": "Hint", "ord": 2}
            ],
            "tmpls": [
                {
                    "name": "Forward",
                    "ord": 0,
                    "qfmt": "<img src=\"_logo.png\">{{Front}}{{#Hint}}<br><i>Hint: {{Hint}}</i>{{/Hint}}{{tts en_US:Front}}<script>alert('xss')</script>",
                    "afmt": "{{FrontSide}}<hr id=answer>{{Back}}"
                },
                {
                    "name": "Reverse",
                    "ord": 1,
                    "qfmt": "{{Back}}",
                    "afmt": "{{FrontSide}}<hr id=answer>{{Front}}"
                }
            ]
        },
        "200": {
            "id": 200,
            "name": "Cloze",
            "type": 1,
            "css": "",
            "flds": [
                {"name": "Text", "ord": 0},
                {"name": "Extra", "ord": 1}
            ],
            "tmpls": [
                {
                    "name": "Cloze",
                    "ord": 0,
                    "qfmt": "{{cloze:Text}}",
                    "afmt": "{{cloze:Text}}<br>{{Extra}}"
                }
            ]
        }
    });

    let decks = json!({
        "1": {"id": 1, "name": "Default"},
        "10": {"id": 10, "name": "ECE::Electronics::OpAmps"},
        "20": {"id": 20, "name": "ECE::Math"}
    });

    conn.execute(
        "INSERT INTO col VALUES (1, 1700000000, 1700000000, 1700000000, 11, 0, 0, 0, '{}', ?, ?, '{}', '{}')",
        params![models.to_string(), decks.to_string()],
    )
    .unwrap();

    // Note 1: Basic + Reversed with HTML, image, audio, missing image, and LaTeX
    let flds1 = format!(
        "<b>What is Ohm's Law?</b> <img src=\"circuit.png\"> [sound:ohm.mp3]{ANKI_SEP}\\(V = I R\\)<ul><li>Voltage</li><li>Current</li></ul><img src=\"missing_pic.png\">{ANKI_SEP}Think VIR"
    );
    conn.execute(
        "INSERT INTO notes VALUES (1001, 'guid-ohm', 100, 1700000000, 0, ' circuits fundamentals ', ?, '', 0, 0, '')",
        params![flds1],
    )
    .unwrap();
    // Two cards from Note 1 (ord 0 Forward, ord 1 Reverse)
    conn.execute(
        "INSERT INTO cards VALUES (5001, 1001, 10, 0, 1700000000, 0, 2, 2, 10, 14, 2600, 5, 0, 0, 0, 0, 0, '')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO cards VALUES (5002, 1001, 10, 1, 1700000000, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, '')",
        [],
    )
    .unwrap();

    // Note 2: Cloze deletion with nested LaTeX braces & 2 clozes (c1 and c2)
    let flds2 = format!(
        "Resonant frequency is {{{{c1::\\(f_0 = \\frac{{1}}{{2\\pi\\sqrt{{LC}}}}\\)::formula}}}} in {{{{c2::Hz}}}}{ANKI_SEP}LC Tank Circuit"
    );
    conn.execute(
        "INSERT INTO notes VALUES (1002, 'guid-cloze', 200, 1700000000, 0, ' resonance ', ?, '', 0, 0, '')",
        params![flds2],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO cards VALUES (5003, 1002, 20, 0, 1700000000, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, '')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO cards VALUES (5004, 1002, 20, 1, 1700000000, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, '')",
        [],
    )
    .unwrap();
}

fn encode_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn encode_modern_media_protobuf(names: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for name in names {
        let mut entry = Vec::new();
        entry.push((1 << 3) | 2);
        encode_varint(&mut entry, name.len() as u64);
        entry.extend_from_slice(name.as_bytes());
        out.push((1 << 3) | 2);
        encode_varint(&mut out, entry.len() as u64);
        out.extend_from_slice(&entry);
    }
    out
}

fn encode_template_cfg(qfmt: &str, afmt: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.push((1 << 3) | 2);
    encode_varint(&mut out, qfmt.len() as u64);
    out.extend_from_slice(qfmt.as_bytes());
    out.push((2 << 3) | 2);
    encode_varint(&mut out, afmt.len() as u64);
    out.extend_from_slice(afmt.as_bytes());
    out
}

fn create_modern_anki21b_db(db_path: &Path) {
    let conn = Connection::open(db_path).unwrap();
    conn.execute_batch(
        "CREATE TABLE col (id integer primary key, crt integer, ver integer, models text, decks text);
         CREATE TABLE notetypes (id integer primary key, name text, config blob);
         CREATE TABLE fields (ntid integer, ord integer, name text);
         CREATE TABLE templates (ntid integer, ord integer, name text, config blob);
         CREATE TABLE decks (id integer primary key, name text);
         CREATE TABLE notes (id integer primary key, guid text, mid integer, mod integer, usn integer, tags text, flds text);
         CREATE TABLE cards (id integer primary key, nid integer, did integer, ord integer, type integer, queue integer, ivl integer, factor integer, reps integer);",
    )
    .unwrap();

    conn.execute("INSERT INTO col VALUES (1, 1710000000, 18, '{}', '{}')", [])
        .unwrap();
    conn.execute("INSERT INTO notetypes VALUES (300, 'Modern Basic', X'')", [])
        .unwrap();
    conn.execute("INSERT INTO fields VALUES (300, 0, 'Front')", [])
        .unwrap();
    conn.execute("INSERT INTO fields VALUES (300, 1, 'Back')", [])
        .unwrap();
    let tmpl_cfg = encode_template_cfg("{{Front}}", "{{FrontSide}}<hr id=answer>{{Back}}");
    conn.execute(
        "INSERT INTO templates VALUES (300, 0, 'Card 1', ?)",
        params![tmpl_cfg],
    )
    .unwrap();
    // Modern Anki separates deck hierarchies with `\x1f`
    conn.execute(
        "INSERT INTO decks VALUES (30, ?)",
        params![format!("ModernRoot{ANKI_SEP}ModernLeaf")],
    )
    .unwrap();
    let flds = format!("Compute \\[\\int_0^1 x^2\\,dx\\] <img src=\"wave.png\">{ANKI_SEP}\\(\\frac{{1}}{{3}}\\)");
    conn.execute(
        "INSERT INTO notes VALUES (2001, 'guid-modern-1', 300, 1710000000, 0, ' calculus modern ', ?)",
        params![flds],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO cards VALUES (6001, 2001, 30, 0, 0, 0, 0, 0, 0)",
        [],
    )
    .unwrap();
}

#[test]
fn legacy_apkg_full_import_preview_cloze_media_security_and_reimport_policies() {
    let tmp = TempDir::new().unwrap();
    let anki_db_path = tmp.path().join("collection.anki21");
    create_legacy_anki_db(&anki_db_path);
    let db_bytes = std::fs::read(&anki_db_path).unwrap();

    // Minimal valid 1x1 PNG bytes & synthetic MP3 bytes
    let png_bytes: &[u8] = b"\x89PNG\r\n\x1a\nFAKEPNGDATA";
    let logo_bytes: &[u8] = b"\x89PNG\r\n\x1a\nSTATICLOGO";
    let mp3_bytes: &[u8] = b"ID3\x03\x00\x00\x00\x00\x00\x00FAKEMP3";

    let mut media_map = BTreeMap::new();
    media_map.insert("0", "circuit.png");
    media_map.insert("1", "ohm.mp3");
    media_map.insert("2", "_logo.png");
    let media_json = serde_json::to_vec(&media_map).unwrap();

    let apkg_path = tmp.path().join("ece_legacy.apkg");
    // Include a dummy legacy collection.anki2 to verify priority selects collection.anki21
    write_zip_file(
        &apkg_path,
        &[
            ("collection.anki2", b"stub"),
            ("collection.anki21", &db_bytes),
            ("media", &media_json),
            ("0", png_bytes),
            ("1", mp3_bytes),
            ("2", logo_bytes),
        ],
    );

    let mut conn = open_in_memory().unwrap();
    let images_dir = tmp.path().join("ece-images");
    let audio_dir = tmp.path().join("ece-audio");
    let image_index = ImageIndex::new();

    // 1. Preview inspection
    let preview = inspect_apkg_preview(&apkg_path, &conn).unwrap();
    assert_eq!(preview.format, AnkiPackageFormat::LegacyAnki21);
    assert_eq!(preview.total_notes, 2);
    assert_eq!(preview.total_cards, 4); // 2 from Basic+Reversed + 2 from Cloze c1/c2
    assert_eq!(preview.total_cloze_cards, 2);
    assert_eq!(preview.total_duplicates, 0);
    assert_eq!(preview.image_count, 2);
    assert_eq!(preview.audio_count, 1);
    assert_eq!(preview.tts_directives_count, 1);
    assert!(preview.static_template_media.contains(&"_logo.png".to_string()));
    assert!(preview.missing_media.contains(&"missing_pic.png".to_string()));
    assert!(
        preview
            .unsupported_features
            .iter()
            .any(|f| f.contains("<script>")),
        "Expected script-stripped warning"
    );

    // 2. Transactional import (with scheduling enabled)
    let opts = AnkiImportOptions {
        subject: "ELECS".into(),
        duplicate_policy: AnkiDuplicatePolicy::Skip,
        import_scheduling: true,
        root_folder_override: None,
    };
    let report = import_apkg_into_db(
        &apkg_path,
        &mut conn,
        &images_dir,
        &audio_dir,
        Some(&image_index),
        &opts,
    )
    .unwrap();

    assert_eq!(report.decks_created, 2);
    assert_eq!(report.folders_created, 2); // "ECE" -> "Electronics"
    assert_eq!(report.imported_cards, 4);
    assert_eq!(report.skipped_cards, 0);
    assert_eq!(report.media_images_saved, 2);
    assert_eq!(report.media_audio_saved, 1);
    assert_eq!(report.missing_media, vec!["missing_pic.png".to_string()]);

    // Verify nested folder hierarchy (`ECE` -> `Electronics` -> topic `OpAmps`)
    let opamps_folder: String = conn
        .query_row(
            "SELECT folder_name FROM topics WHERE name = 'OpAmps'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(opamps_folder, "Electronics");

    // Verify Forward card has sanitized HTML, MathJax -> `$`, managed image + audio, no `<script>`
    let fwd_data: String = conn
        .query_row(
            "SELECT c.data FROM cards c
             JOIN anki_import_map m ON m.card_id = c.id
             WHERE m.anki_note_guid = 'guid-ohm' AND m.anki_card_ord = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let v: Value = serde_json::from_str(&fwd_data).unwrap();
    let front = v["front"].as_str().unwrap();
    let back = v["back"].as_str().unwrap();
    assert!(front.contains("**What is Ohm's Law?**"));
    assert!(front.contains("Hint: Think VIR"));
    assert!(!front.contains("alert("));
    assert!(!front.contains("{{tts"));
    assert!(back.contains("$V = I R$"));
    assert!(back.contains("• Voltage"));

    // Managed image & audio files actually exist on disk
    let imgs_f = v["imagesFront"].as_array().unwrap();
    assert_eq!(imgs_f.len(), 2); // _logo.png + circuit.png
    for img_name in imgs_f {
        let resolved = image_index
            .resolve_safe_path(&images_dir, img_name.as_str().unwrap())
            .unwrap();
        assert!(resolved.is_some());
    }
    let aud_f = v["audioFront"].as_array().unwrap();
    assert_eq!(aud_f.len(), 1);
    assert!(resolve_safe_audio_path(&audio_dir, aud_f[0].as_str().unwrap())
        .unwrap()
        .is_some());

    // Verify Reverse card (ord = 1) was created separately (Back -> Front)
    let rev_data: String = conn
        .query_row(
            "SELECT c.data FROM cards c
             JOIN anki_import_map m ON m.card_id = c.id
             WHERE m.anki_note_guid = 'guid-ohm' AND m.anki_card_ord = 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let rv: Value = serde_json::from_str(&rev_data).unwrap();
    assert!(rv["front"].as_str().unwrap().contains("$V = I R$"));
    assert!(rv["back"].as_str().unwrap().contains("Ohm's Law"));

    // Verify Cloze card 1 masks c1 with [formula] and reveals c2 ("Hz")
    let cloze1_data: String = conn
        .query_row(
            "SELECT c.data FROM cards c
             JOIN anki_import_map m ON m.card_id = c.id
             WHERE m.anki_note_guid = 'guid-cloze' AND m.anki_card_ord = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let c1: Value = serde_json::from_str(&cloze1_data).unwrap();
    assert!(c1["front"].as_str().unwrap().contains("[formula]"));
    assert!(c1["front"].as_str().unwrap().contains("Hz"));
    assert!(c1["back"].as_str().unwrap().contains(r"\frac{1}{2\pi\sqrt{LC}}"));

    // Verify imported scheduling on Forward card
    let (ivl, reps): (i64, i64) = conn
        .query_row(
            "SELECT p.interval, p.repetitions FROM progress p
             JOIN anki_import_map m ON m.card_id = p.card_id
             WHERE m.anki_note_guid = 'guid-ohm' AND m.anki_card_ord = 0",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(ivl, 14);
    assert_eq!(reps, 5);

    // 3. Re-import with Skip -> skips all 4 duplicates
    let preview2 = inspect_apkg_preview(&apkg_path, &conn).unwrap();
    assert_eq!(preview2.total_duplicates, 4);
    let rep_skip = import_apkg_into_db(
        &apkg_path,
        &mut conn,
        &images_dir,
        &audio_dir,
        Some(&image_index),
        &opts,
    )
    .unwrap();
    assert_eq!(rep_skip.skipped_cards, 4);
    assert_eq!(rep_skip.imported_cards, 0);

    // 4. Re-import with Update -> updates 4 cards while preserving SM-2 progress
    let rep_upd = import_apkg_into_db(
        &apkg_path,
        &mut conn,
        &images_dir,
        &audio_dir,
        Some(&image_index),
        &AnkiImportOptions {
            duplicate_policy: AnkiDuplicatePolicy::Update,
            ..opts.clone()
        },
    )
    .unwrap();
    assert_eq!(rep_upd.updated_cards, 4);
    let reps_after: i64 = conn
        .query_row(
            "SELECT p.repetitions FROM progress p
             JOIN anki_import_map m ON m.card_id = p.card_id
             WHERE m.anki_note_guid = 'guid-ohm' AND m.anki_card_ord = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(reps_after, 5);

    // 5. Re-import with Copy -> imports 4 new cards
    let rep_copy = import_apkg_into_db(
        &apkg_path,
        &mut conn,
        &images_dir,
        &audio_dir,
        Some(&image_index),
        &AnkiImportOptions {
            duplicate_policy: AnkiDuplicatePolicy::Copy,
            ..opts
        },
    )
    .unwrap();
    assert_eq!(rep_copy.imported_cards, 4);
}

#[test]
fn modern_zstd_anki21b_with_protobuf_media_imports_cleanly() {
    let tmp = TempDir::new().unwrap();
    let raw_db_path = tmp.path().join("raw.sqlite");
    create_modern_anki21b_db(&raw_db_path);
    let raw_db_bytes = std::fs::read(&raw_db_path).unwrap();
    let zstd_db = zstd::encode_all(raw_db_bytes.as_slice(), 3).unwrap();

    // `meta` protobuf: field 1 = version 3
    let meta_bytes = vec![0x08u8, 0x03u8];
    let media_proto = encode_modern_media_protobuf(&["wave.png"]);
    let zstd_media_index = zstd::encode_all(media_proto.as_slice(), 3).unwrap();
    let zstd_png = zstd::encode_all(&b"\x89PNG\r\n\x1a\nMODERNWAVE"[..], 3).unwrap();

    let apkg_path = tmp.path().join("modern.apkg");
    write_zip_file(
        &apkg_path,
        &[
            ("meta", &meta_bytes),
            ("collection.anki21b", &zstd_db),
            ("media", &zstd_media_index),
            ("0", &zstd_png),
        ],
    );

    let mut conn = open_in_memory().unwrap();
    let images_dir = tmp.path().join("imgs");
    let audio_dir = tmp.path().join("aud");

    let preview = inspect_apkg_preview(&apkg_path, &conn).unwrap();
    assert_eq!(preview.format, AnkiPackageFormat::ModernAnki21b);
    assert_eq!(preview.meta_version, Some(3));
    assert_eq!(preview.total_cards, 1);
    assert_eq!(preview.decks[0].full_name, "ModernRoot::ModernLeaf");
    assert_eq!(preview.image_count, 1);

    let rep = import_apkg_into_db(
        &apkg_path,
        &mut conn,
        &images_dir,
        &audio_dir,
        None,
        &AnkiImportOptions {
            subject: "MATH".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(rep.imported_cards, 1);
    assert_eq!(rep.media_images_saved, 1);

    let data: String = conn
        .query_row("SELECT data FROM cards LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let v: Value = serde_json::from_str(&data).unwrap();
    assert!(v["front"].as_str().unwrap().contains("$$\\int_0^1 x^2\\,dx$$"));
    assert!(v["back"].as_str().unwrap().contains("$\\frac{1}{3}$"));
}

#[test]
fn malicious_and_malformed_apkg_archives_are_rejected() {
    let tmp = TempDir::new().unwrap();
    let conn = open_in_memory().unwrap();

    // 1. Path traversal entry
    let trav_path = tmp.path().join("traversal.apkg");
    write_zip_file(
        &trav_path,
        &[
            ("collection.anki2", b"SQLite format 3\0dummy"),
            ("../escape.txt", b"evil"),
        ],
    );
    let err = inspect_apkg_preview(&trav_path, &conn).unwrap_err();
    assert!(err.to_string().to_lowercase().contains("traversal"));

    // 2. Missing collection DB
    let empty_apkg = tmp.path().join("empty.apkg");
    write_zip_file(&empty_apkg, &[("readme.txt", b"hello")]);
    assert!(inspect_apkg_preview(&empty_apkg, &conn).is_err());

    // 3. Invalid non-SQLite collection payload
    let corrupt_db = tmp.path().join("corrupt.apkg");
    write_zip_file(&corrupt_db, &[("collection.anki21", b"not a sqlite file")]);
    let err = inspect_apkg_preview(&corrupt_db, &conn).unwrap_err();
    assert!(err.to_string().contains("SQLite 3"));
}

#[test]
fn ecengine_export_to_apkg_roundtrips_flashcards_formulas_mcqs_media_and_scheduling() {
    let tmp = TempDir::new().unwrap();
    let src_conn = open_in_memory().unwrap();
    let src_images = tmp.path().join("src-imgs");
    let src_audio = tmp.path().join("src-aud");
    std::fs::create_dir_all(&src_images).unwrap();
    std::fs::create_dir_all(&src_audio).unwrap();
    std::fs::write(src_images.join("diagram.png"), b"\x89PNG\r\n\x1a\nDIAGRAM").unwrap();
    std::fs::write(src_audio.join("clip.mp3"), b"ID3\x03\x00CLIP").unwrap();

    // Seed ECEngine folder + topic + 3 cards (flashcard, formula, mcq) + progress
    src_conn
        .execute(
            "INSERT INTO folders (id, name, parent_id, order_index, scope) VALUES ('f1', 'RF Systems', NULL, 0, 'study')",
            [],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO topics (id, name, subject, folder_name, folder_id, created_at)
             VALUES ('t1', 'Transmission Lines', 'EST', 'RF Systems', 'f1', 1700000000)",
            [],
        )
        .unwrap();

    let fc_data = json!({
        "front": "Define VSWR",
        "back": "Voltage Standing Wave Ratio $S = \\frac{1+|\\Gamma|}{1-|\\Gamma|}$",
        "imagePathFront": "diagram.png",
        "audioBack": ["clip.mp3"]
    })
    .to_string();
    let form_data = json!({
        "name": "Characteristic Impedance",
        "latex": "Z_0 = \\sqrt{\\frac{L}{C}}",
        "description": "Lossless line impedance"
    })
    .to_string();
    let mcq_data = json!({
        "question": "A matched load has reflection coefficient equal to:",
        "choices": ["0", "1", "-1", "0.5"],
        "answer": 0,
        "explanation": "Zero reflection when $Z_L = Z_0$."
    })
    .to_string();

    src_conn
        .execute(
            "INSERT INTO cards (id, topic_id, type, data, tags, order_index) VALUES ('c1', 't1', 'flashcard', ?, '[\"rf\"]', 0)",
            params![fc_data],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO cards (id, topic_id, type, data, tags, order_index) VALUES ('c2', 't1', 'formula', ?, '[]', 1)",
            params![form_data],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO cards (id, topic_id, type, data, tags, order_index) VALUES ('c3', 't1', 'mcq', ?, '[]', 2)",
            params![mcq_data],
        )
        .unwrap();
    src_conn
        .execute(
            "INSERT INTO progress (card_id, ease_factor, interval, repetitions) VALUES ('c1', 2.6, 21, 6)",
            [],
        )
        .unwrap();

    let out_apkg = tmp.path().join("exported.apkg");
    let exp_rep = export_decks_to_apkg(
        &src_conn,
        &src_images,
        &src_audio,
        None,
        &out_apkg,
        &AnkiExportOptions {
            topic_ids: Some(vec!["t1".into()]),
            include_scheduling: true,
            card_types: None,
        },
    )
    .unwrap();
    assert_eq!(exp_rep.decks_exported, 1);
    assert_eq!(exp_rep.cards_exported, 3);
    assert_eq!(exp_rep.media_exported, 2);
    assert!(exp_rep.missing_media.is_empty());

    // Round-trip: re-import the exported `.apkg` into a fresh ECEngine DB!
    let mut dst_conn = open_in_memory().unwrap();
    let dst_images = tmp.path().join("dst-imgs");
    let dst_audio = tmp.path().join("dst-aud");
    let preview = inspect_apkg_preview(&out_apkg, &dst_conn).unwrap();
    assert_eq!(preview.format, AnkiPackageFormat::LegacyAnki21);
    assert_eq!(preview.total_cards, 3);
    assert_eq!(preview.decks[0].full_name, "RF Systems::Transmission Lines");
    assert_eq!(preview.image_count, 1);
    assert_eq!(preview.audio_count, 1);

    let imp_rep = import_apkg_into_db(
        &out_apkg,
        &mut dst_conn,
        &dst_images,
        &dst_audio,
        None,
        &AnkiImportOptions {
            subject: "EST".into(),
            import_scheduling: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(imp_rep.imported_cards, 3);
    assert_eq!(imp_rep.media_images_saved, 1);
    assert_eq!(imp_rep.media_audio_saved, 1);

    let sched_ivl: i64 = dst_conn
        .query_row("SELECT interval FROM progress LIMIT 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sched_ivl, 21);
}

#[test]
fn v102_anki_security_utf8_view_bomb_and_export_traversal_hardening() {
    use ecengine_core::import::anki::database::read_anki_database;
    use ecengine_core::import::anki::html::convert_anki_html;
    use ecengine_core::import::anki::media::{store_managed_media, MediaKind};
    use ecengine_core::import::anki::templates::{render_cloze, strip_dangerous_blocks};

    // 1. UTF-8 boundary inside cloze never panics
    assert_eq!(
        render_cloze("Value {{c1:Ω}} and {{c1—test}}", 1, false, false),
        "Value {{c1:Ω}} and {{c1—test}}"
    );

    // 2. `<scripting>` prefix cannot bypass `<script>` stripping
    let mut stripped = false;
    let clean = strip_dangerous_blocks(
        "<scripting>keep</scripting><script>alert(1)</script>OK",
        &mut stripped,
    );
    assert!(stripped);
    assert!(!clean.contains("alert(1)"));
    assert!(clean.contains("OK"));

    // 3. LaTeX `\\[6pt]` spacing and `$a<b$<br>` are preserved
    let conv = convert_anki_html(r"\[\begin{aligned} a&=b \\[6pt] c&=d \end{aligned}\] \(a<b\)<br>done");
    assert!(conv.text.contains(r"\\[6pt]"));
    assert!(conv.text.contains("$a<b$"));

    // 4. `MediaKind::Other` (e.g. `.js`) is NOT written to disk
    let tmp = tempfile::tempdir().unwrap();
    let img_dir = tmp.path().join("imgs");
    let aud_dir = tmp.path().join("aud");
    let (kind, managed) =
        store_managed_media("evil.js", b"alert(1)", &img_dir, &aud_dir, None).unwrap();
    assert_eq!(kind, MediaKind::Other);
    assert!(managed.is_empty());
    assert!(!aud_dir.exists());

    // 5. Malicious SQLite DB with recursive CTE VIEW named `cards` is rejected immediately
    let mal_db_path = tmp.path().join("malicious.anki2");
    {
        let c = Connection::open(&mal_db_path).unwrap();
        c.execute_batch(
            "CREATE TABLE col (crt INTEGER, models TEXT, decks TEXT);
             INSERT INTO col VALUES (1700000000, '{}', '{}');
             CREATE TABLE notes (id INTEGER PRIMARY KEY, guid TEXT, mid INTEGER, tags TEXT, flds TEXT);
             CREATE VIEW cards AS WITH RECURSIVE bomb(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM bomb)
               SELECT i, 1, 1, 0, 0, 0, 0, 0, 0 FROM bomb;",
        )
        .unwrap();
    }
    let err = read_anki_database(&mal_db_path).unwrap_err();
    assert!(err.to_string().contains("required real table"));

    // 6. Export with `image_index = None` blocks arbitrary file read / traversal
    let secret = tmp.path().join("secret.txt");
    std::fs::write(&secret, b"TOP_SECRET").unwrap();
    let src_conn = open_in_memory().unwrap();
    src_conn
        .execute(
            "INSERT INTO topics (id, name, subject, folder_name) VALUES ('t1', 'Sec', 'MATH', 'Uncategorized')",
            [],
        )
        .unwrap();
    let card_data = serde_json::json!({
        "front": "Probe",
        "back": "Test",
        "imagePathFront": "../secret.txt"
    })
    .to_string();
    src_conn
        .execute(
            "INSERT INTO cards (id, topic_id, type, data) VALUES ('c1', 't1', 'flashcard', ?)",
            [card_data],
        )
        .unwrap();
    std::fs::create_dir_all(&img_dir).unwrap();
    let out_apkg = tmp.path().join("sec_out.apkg");
    let rep = export_decks_to_apkg(
        &src_conn,
        &img_dir,
        &aud_dir,
        None,
        &out_apkg,
        &AnkiExportOptions::default(),
    )
    .unwrap();
    assert_eq!(rep.media_exported, 0);
    assert!(rep.missing_media.iter().any(|m| m.contains("secret.txt")));
}
