pub mod anki;

use crate::error::{CoreError, Result};
use crate::gauntlet::clear_gauntlet_data;
use crate::mcq_serializer::serialize_mcq_card;
use rusqlite::{backup::Backup, params, Connection};
use std::path::Path;
use std::time::Duration;
use tempfile::NamedTempFile;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Builds the plain-text TOS export content for all valid MCQs in a topic.
pub fn export_deck_to_text_content(conn: &Connection, topic_id: &str) -> Result<String> {
    let clean_id = topic_id.trim();
    if clean_id.is_empty() {
        return Err(CoreError::Validation("Invalid deck ID provided.".into()));
    }

    let mut stmt = conn.prepare("SELECT type, data FROM cards WHERE topic_id = ? ORDER BY rowid ASC")?;
    let rows: Vec<(String, String)> = stmt
        .query_map(params![clean_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    if rows.is_empty() {
        return Err(CoreError::NotFound(
            "No cards found for this deck. The deck may be empty or the ID is incorrect.".into(),
        ));
    }

    let mcq_cards: Vec<&str> = rows
        .iter()
        .filter(|(t, _)| t == "mcq")
        .map(|(_, d)| d.as_str())
        .collect();
    if mcq_cards.is_empty() {
        return Err(CoreError::Validation(
            "No MCQ questions found in this deck to export.".into(),
        ));
    }

    let blocks: Vec<String> = mcq_cards
        .iter()
        .filter_map(|raw| serialize_mcq_card(raw))
        .collect();
    if blocks.is_empty() {
        return Err(CoreError::Validation(
            "No valid MCQ cards could be serialized. Cards may be missing question or choice data."
                .into(),
        ));
    }

    Ok(blocks.join("\n\n"))
}

/// Online SQLite backup using `rusqlite::backup::Backup`.
pub fn backup_sqlite_connection(conn: &Connection, dest_path: &Path) -> Result<()> {
    if let Some(parent) = dest_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let mut dst = Connection::open(dest_path)?;
    let backup = Backup::new(conn, &mut dst)?;
    backup.run_to_completion(100, Duration::from_millis(5), None)?;
    Ok(())
}

fn create_timestamped_backup(conn: &Connection, active_db_path: Option<&Path>) -> Result<()> {
    let Some(src) = active_db_path else {
        return Ok(());
    };
    if !src.exists() {
        return Ok(());
    }
    if let Some(parent) = src.parent() {
        let ts = chrono::Utc::now()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            .replace([':', '.'], "-");
        let dest = parent.join(format!("ecengine_backup_{ts}.sqlite"));
        backup_sqlite_connection(conn, &dest)?;
    }
    Ok(())
}

pub fn reset_progress(conn: &mut Connection, active_db_path: Option<&Path>) -> Result<()> {
    create_timestamped_backup(conn, active_db_path)?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM progress", [])?;
    tx.execute("DELETE FROM study_activity", [])?;
    tx.execute("DELETE FROM exam_sessions", [])?;
    tx.execute("DELETE FROM attempt_log", [])?;
    tx.commit()?;
    Ok(())
}

pub fn clear_all_data(conn: &mut Connection, active_db_path: Option<&Path>) -> Result<()> {
    create_timestamped_backup(conn, active_db_path)?;
    let tx = conn.transaction()?;
    clear_gauntlet_data(&tx)?;
    tx.execute("DELETE FROM progress", [])?;
    tx.execute("DELETE FROM study_activity", [])?;
    tx.execute("DELETE FROM exam_sessions", [])?;
    tx.execute("DELETE FROM attempt_log", [])?;
    tx.execute("DELETE FROM cards", [])?;
    tx.execute("DELETE FROM topics", [])?;
    tx.commit()?;
    Ok(())
}

/// Exports `ecengine.sqlite` (online backup) and `ece-images.zip` into `target_folder`.
/// Uses `CompressionMethod::Stored` for already-compressed image formats (`.webp`/`.jpg`/`.png`)
/// for 5-15x faster backups without wasting CPU on incompressible image bytes.
pub fn export_database_and_images(
    conn: &Connection,
    images_dir: &Path,
    target_folder: &Path,
) -> Result<()> {
    std::fs::create_dir_all(target_folder)?;
    let dest_db = target_folder.join("ecengine.sqlite");
    let dest_zip = target_folder.join("ece-images.zip");

    backup_sqlite_connection(conn, &dest_db)?;

    let tmp_zip = NamedTempFile::new_in(target_folder)?;
    let mut zip = ZipWriter::new(tmp_zip);

    if images_dir.is_dir() {
        for entry in std::fs::read_dir(images_dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_lowercase)
                .unwrap_or_default();
            let method = match ext.as_str() {
                "webp" | "jpg" | "jpeg" | "png" | "gif" => CompressionMethod::Stored,
                _ => CompressionMethod::Deflated,
            };
            let options = SimpleFileOptions::default().compression_method(method);
            zip.start_file(&name, options)?;
            let mut src_file = std::fs::File::open(&path)?;
            std::io::copy(&mut src_file, &mut zip)?;
        }
    }

    let tmp_zip = zip.finish()?;
    tmp_zip
        .persist(&dest_zip)
        .map_err(|e| CoreError::Io(e.error))?;
    Ok(())
}
