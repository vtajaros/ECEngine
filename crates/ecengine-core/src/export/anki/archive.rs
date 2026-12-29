//! Packages an Anki collection SQLite database + media index + media blobs into a valid
//! `.apkg` ZIP archive using atomic temp-file + rename writes.

use crate::error::{CoreError, Result};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

#[derive(Debug, Clone)]
pub struct ExportMediaAsset {
    pub archive_filename: String,
    pub source_path: PathBuf,
}

/// Writes a universal Anki 2.1 `.apkg` package atomically to `dest_path`.
///
/// Includes both `collection.anki21` and `collection.anki2` (identical valid schema v11 SQLite)
/// alongside JSON `media` and numbered media entries for maximum compatibility across Anki Desktop
/// 2.1 through 25.x, AnkiDroid, and AnkiMobile.
pub fn write_apkg_archive(
    dest_path: &Path,
    db_path: &Path,
    media_assets: &[ExportMediaAsset],
) -> Result<()> {
    let parent_dir = match dest_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => {
            std::fs::create_dir_all(p)?;
            p
        }
        _ => Path::new("."),
    };
    let tmp_zip = NamedTempFile::new_in(parent_dir)?;
    let mut zip = ZipWriter::new(tmp_zip);

    let db_bytes = std::fs::read(db_path)?;
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("collection.anki21", deflated)?;
    zip.write_all(&db_bytes)?;

    zip.start_file("collection.anki2", deflated)?;
    zip.write_all(&db_bytes)?;

    // Build media index JSON (`{"0": "filename.png", "1": "clip.mp3"}`) and pack files
    let mut media_index: BTreeMap<String, String> = BTreeMap::new();
    for (idx, asset) in media_assets.iter().enumerate() {
        let key = idx.to_string();
        let ext = Path::new(&asset.archive_filename)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let method = match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "mp3" | "ogg" | "m4a" | "opus" => {
                CompressionMethod::Stored
            }
            _ => CompressionMethod::Deflated,
        };
        let opts = SimpleFileOptions::default().compression_method(method);
        zip.start_file(&key, opts)?;
        let mut src = File::open(&asset.source_path)?;
        std::io::copy(&mut src, &mut zip)?;
        media_index.insert(key, asset.archive_filename.clone());
    }

    let media_json = serde_json::to_string(&media_index)?;
    zip.start_file("media", deflated)?;
    zip.write_all(media_json.as_bytes())?;

    let finished = zip.finish()?;
    finished
        .persist(dest_path)
        .map_err(|e| CoreError::Io(e.error))?;
    Ok(())
}
