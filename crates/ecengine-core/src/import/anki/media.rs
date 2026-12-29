//! Managed content-addressed storage for imported Anki images and audio clips.
//!
//! Files are stored under deterministic SHA-256 names (`anki_<hash12>.<ext>`) so:
//! - Re-importing the same deck deduplicates media automatically with zero disk bloat.
//! - Original formats (PNG, JPG, WebP, GIF, SVG, MP3, WAV, OGG) are preserved losslessly
//!   for clean round-trip `.apkg` exports.
//! - Writes are atomic (temp file + rename).

use crate::error::{CoreError, Result};
use crate::images::ImageIndex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Audio,
    Other,
}

/// Classifies an Anki media filename into Image, Audio, or Other by extension.
pub fn classify_media_kind(filename: &str) -> MediaKind {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" => MediaKind::Image,
        "mp3" | "wav" | "ogg" | "oga" | "flac" | "m4a" | "opus" => MediaKind::Audio,
        _ => MediaKind::Other,
    }
}

/// Computes a safe, deterministic content-addressed filename (`anki_<sha256_12>.<ext>`).
pub fn content_addressed_filename(original_name: &str, bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(12);
    for b in &digest[..6] {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    let ext = Path::new(original_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| {
            s.chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_lowercase()
        })
        .filter(|e| !e.is_empty() && e.len() <= 8)
        .unwrap_or_else(|| "bin".to_string());
    format!("anki_{hex}.{ext}")
}

/// Persists a single media file into ECEngine's managed `images_dir` or `audio_dir`
/// atomically (idempotent: skips rewriting if content-addressed target already exists).
pub fn store_managed_media(
    original_name: &str,
    bytes: &[u8],
    images_dir: &Path,
    audio_dir: &Path,
    image_index: Option<&ImageIndex>,
) -> Result<(MediaKind, String)> {
    let kind = classify_media_kind(original_name);
    let target_dir = match kind {
        MediaKind::Image => images_dir,
        MediaKind::Audio => audio_dir,
        // Never persist unsupported/untrusted non-media files (`.js`, `.html`, `.exe`, etc.)
        MediaKind::Other => return Ok((MediaKind::Other, String::new())),
    };
    let managed_name = content_addressed_filename(original_name, bytes);
    std::fs::create_dir_all(target_dir)?;
    let dest_path = target_dir.join(&managed_name);

    if !dest_path.exists() {
        let mut tmp = NamedTempFile::new_in(target_dir)?;
        tmp.write_all(bytes)?;
        tmp.flush()?;
        tmp.persist(&dest_path)
            .map_err(|e| CoreError::Io(e.error))?;
    }

    if kind == MediaKind::Image {
        if let Some(idx) = image_index {
            idx.register_file(images_dir, &managed_name);
        }
    }

    Ok((kind, managed_name))
}

/// Resolves a managed audio filename safely inside `audio_dir` (blocking path traversal).
pub fn resolve_safe_audio_path(audio_dir: &Path, filename: &str) -> Result<Option<PathBuf>> {
    let trimmed = filename.trim_matches('/');
    if trimmed.is_empty() || trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\')
    {
        return Err(CoreError::Validation("Invalid audio filename".into()));
    }
    let candidate = audio_dir.join(trimmed);
    if !candidate.is_file() {
        return Ok(None);
    }
    let canon_dir = std::fs::canonicalize(audio_dir)?;
    let canon_file = std::fs::canonicalize(&candidate)?;
    if !canon_file.starts_with(&canon_dir) {
        return Err(CoreError::Validation("Path traversal blocked".into()));
    }
    Ok(Some(canon_file))
}

/// Case-insensitive lookup helper for resolving Anki field media references against archive blobs.
pub fn lookup_archive_media<'a>(
    media_files: &'a HashMap<String, Vec<u8>>,
    lower_index: &HashMap<String, String>,
    requested: &str,
) -> Option<(&'a str, &'a [u8])> {
    if let Some((k, v)) = media_files.get_key_value(requested) {
        return Some((k.as_str(), v.as_slice()));
    }
    let actual_key = lower_index.get(&requested.to_ascii_lowercase())?;
    media_files
        .get_key_value(actual_key)
        .map(|(k, v)| (k.as_str(), v.as_slice()))
}
