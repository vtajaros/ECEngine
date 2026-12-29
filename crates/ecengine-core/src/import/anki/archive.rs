//! Hardened `.apkg` ZIP archive reader with path-traversal, entry-count,
//! and decompression-bomb protections.

use crate::error::{CoreError, Result};
use crate::import::anki::format::{
    decompress_zstd_bounded, detect_package_format, parse_media_index, parse_package_meta_version,
    starts_with_zstd_magic, AnkiPackageFormat,
};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use tempfile::NamedTempFile;
use zip::ZipArchive;

/// Maximum number of ZIP entries allowed in an `.apkg` file.
pub const MAX_ARCHIVE_ENTRIES: usize = 50_000;
/// Maximum uncompressed SQLite database size (256 MiB).
pub const MAX_DB_BYTES: usize = 256 * 1024 * 1024;
/// Maximum size of any single extracted media file (64 MiB).
pub const MAX_SINGLE_MEDIA_BYTES: usize = 64 * 1024 * 1024;
/// Maximum cumulative size of all extracted media files (512 MiB).
pub const MAX_TOTAL_MEDIA_BYTES: usize = 512 * 1024 * 1024;
/// Maximum raw `media` index size (32 MiB).
const MAX_MEDIA_INDEX_RAW_BYTES: usize = 32 * 1024 * 1024;

/// Extracted, validated contents of an Anki `.apkg` archive ready for DB parsing.
pub struct ExtractedAnkiArchive {
    pub format: AnkiPackageFormat,
    pub meta_version: Option<u32>,
    /// Temporary SQLite database file (opened read-only by `database.rs`, auto-removed on drop).
    pub db_tempfile: NamedTempFile,
    /// Map of original Anki media filename (e.g. `"diagram.png"`, `"_logo.jpg"`) → raw file bytes.
    pub media_files: HashMap<String, Vec<u8>>,
    /// Any archive-level non-fatal warnings (e.g. media index entry missing from ZIP).
    pub warnings: Vec<String>,
}

/// Validates and extracts an `.apkg` ZIP archive from `path`.
pub fn extract_apkg_archive(path: &Path) -> Result<ExtractedAnkiArchive> {
    if !path.is_file() {
        return Err(CoreError::NotFound(format!(
            "Anki package file not found: {}",
            path.display()
        )));
    }
    let file = File::open(path)?;
    let mut zip = ZipArchive::new(file)
        .map_err(|e| CoreError::Validation(format!("Invalid ZIP/.apkg archive: {e}")))?;

    if zip.len() > MAX_ARCHIVE_ENTRIES {
        return Err(CoreError::Validation(format!(
            "Archive contains {} entries, exceeding safety limit of {MAX_ARCHIVE_ENTRIES}.",
            zip.len()
        )));
    }

    // 1. Validate every entry name against path traversal before reading anything
    let mut entry_names: Vec<String> = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let entry = zip
            .by_index(i)
            .map_err(|e| CoreError::Validation(format!("Corrupt ZIP entry at index {i}: {e}")))?;
        let name = entry.name().to_string();
        validate_zip_entry_name(&name)?;
        entry_names.push(name);
    }

    // 2. Detect Anki format generation
    let format = detect_package_format(entry_names.iter().map(String::as_str))?;

    // 3. Optional `meta` entry
    let meta_version = if entry_names.iter().any(|n| n == "meta") {
        let mut entry = zip
            .by_name("meta")
            .map_err(|e| CoreError::Validation(format!("Failed reading meta entry: {e}")))?;
        let bytes = read_bounded(&mut entry, 64 * 1024, "meta")?;
        parse_package_meta_version(&bytes)
    } else {
        None
    };

    // 4. Extract & (if modern) Zstd-decompress the collection SQLite database into a temp file
    let db_entry_name = format.db_entry_name();
    let db_bytes = {
        let mut db_entry = zip.by_name(db_entry_name).map_err(|e| {
            CoreError::Validation(format!("Failed opening {db_entry_name} in archive: {e}"))
        })?;
        let raw_db = read_bounded(&mut db_entry, MAX_DB_BYTES, db_entry_name)?;
        if format.is_zstd_db() || starts_with_zstd_magic(&raw_db) {
            decompress_zstd_bounded(&raw_db, MAX_DB_BYTES)?
        } else {
            raw_db
        }
    };

    // Basic SQLite file header verification ("SQLite format 3\0")
    if !db_bytes.starts_with(b"SQLite format 3\0") {
        return Err(CoreError::Validation(format!(
            "Entry '{db_entry_name}' is not a valid SQLite 3 database."
        )));
    }

    let mut db_tempfile = NamedTempFile::new()?;
    db_tempfile.write_all(&db_bytes)?;
    db_tempfile.flush()?;

    // 5. Parse media index (`media` entry) and extract referenced media blobs safely
    let mut warnings = Vec::new();
    let media_index: HashMap<String, String> = if entry_names.iter().any(|n| n == "media") {
        let mut entry = zip
            .by_name("media")
            .map_err(|e| CoreError::Validation(format!("Failed reading media index: {e}")))?;
        let raw_index = read_bounded(&mut entry, MAX_MEDIA_INDEX_RAW_BYTES, "media")?;
        parse_media_index(&raw_index)?
    } else {
        HashMap::new()
    };

    let mut media_files: HashMap<String, Vec<u8>> = HashMap::with_capacity(media_index.len());
    let mut total_media_bytes = 0usize;

    for (archive_key, orig_filename) in media_index {
        let Some(safe_display_name) = sanitize_anki_media_filename(&orig_filename) else {
            warnings.push(format!(
                "Skipped media entry '{archive_key}' with unsafe filename '{orig_filename}'."
            ));
            continue;
        };
        let Ok(mut entry) = zip.by_name(&archive_key) else {
            warnings.push(format!(
                "Media index references '{safe_display_name}' (entry '{archive_key}') which is missing from the archive."
            ));
            continue;
        };

        let raw_blob = read_bounded(&mut entry, MAX_SINGLE_MEDIA_BYTES, &safe_display_name)?;
        // Modern Anki 23.10+ Zstd-compresses individual numbered media entries too
        let blob = if starts_with_zstd_magic(&raw_blob) {
            decompress_zstd_bounded(&raw_blob, MAX_SINGLE_MEDIA_BYTES)?
        } else {
            raw_blob
        };

        total_media_bytes = total_media_bytes.saturating_add(blob.len());
        if total_media_bytes > MAX_TOTAL_MEDIA_BYTES {
            return Err(CoreError::Validation(format!(
                "Extracted media exceeded cumulative safety limit of {} MiB.",
                MAX_TOTAL_MEDIA_BYTES / (1024 * 1024)
            )));
        }

        media_files.insert(safe_display_name, blob);
    }

    Ok(ExtractedAnkiArchive {
        format,
        meta_version,
        db_tempfile,
        media_files,
        warnings,
    })
}

/// Rejects ZIP path-traversal payloads (`../`, absolute paths, backslashes, NUL bytes).
pub fn validate_zip_entry_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.contains('\0')
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains('\\')
    {
        return Err(CoreError::Validation(format!(
            "Unsafe ZIP entry path rejected: '{name}'"
        )));
    }
    for segment in name.split('/') {
        if segment == ".." {
            return Err(CoreError::Validation(format!(
                "ZIP path traversal attempt rejected: '{name}'"
            )));
        }
    }
    Ok(())
}

/// Normalizes an Anki media filename from the index to a safe basename (no directory traversal).
pub fn sanitize_anki_media_filename(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('\0')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains("..")
    {
        return None;
    }
    Some(trimmed.to_string())
}

fn read_bounded<R: Read>(reader: &mut R, max_bytes: usize, label: &str) -> Result<Vec<u8>> {
    let mut limited = reader.take((max_bytes as u64) + 1);
    let mut buf = Vec::new();
    limited
        .read_to_end(&mut buf)
        .map_err(|e| CoreError::Validation(format!("Failed reading '{label}': {e}")))?;
    if buf.len() > max_bytes {
        return Err(CoreError::Validation(format!(
            "Entry '{label}' exceeded safety limit of {} MiB (possible decompression bomb).",
            max_bytes / (1024 * 1024)
        )));
    }
    Ok(buf)
}
