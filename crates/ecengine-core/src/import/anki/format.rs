//! Anki `.apkg` package generation detection & protobuf/JSON wire decoders.
//!
//! Handles all three Anki archive generations:
//! - Legacy 1 (`collection.anki2` + JSON `media`)
//! - Legacy 2 (`collection.anki21` + JSON `media`)
//! - Modern (`collection.anki21b` Zstd SQLite + optional `meta` + Zstd protobuf `media`)

use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;

/// Zstandard frame magic bytes (`0xFD2FB528` little-endian).
pub const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// Maximum uncompressed size allowed for the `media` index entry (32 MiB).
const MAX_MEDIA_INDEX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnkiPackageFormat {
    LegacyAnki2,
    LegacyAnki21,
    ModernAnki21b,
}

impl AnkiPackageFormat {
    pub fn db_entry_name(self) -> &'static str {
        match self {
            Self::LegacyAnki2 => "collection.anki2",
            Self::LegacyAnki21 => "collection.anki21",
            Self::ModernAnki21b => "collection.anki21b",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::LegacyAnki2 => "Anki Legacy (.anki2)",
            Self::LegacyAnki21 => "Anki 2.1 (.anki21)",
            Self::ModernAnki21b => "Anki Modern Zstd (.anki21b)",
        }
    }

    pub fn is_zstd_db(self) -> bool {
        matches!(self, Self::ModernAnki21b)
    }
}

/// Detects the highest-fidelity Anki collection database entry present in the ZIP.
///
/// Priority: `collection.anki21b` > `collection.anki21` > `collection.anki2`
/// (Anki 2.1+ packages often include a stub `collection.anki2` alongside the real DB).
pub fn detect_package_format<'a, I>(entry_names: I) -> Result<AnkiPackageFormat>
where
    I: IntoIterator<Item = &'a str>,
{
    let mut has_anki2 = false;
    let mut has_anki21 = false;
    let mut has_anki21b = false;

    for name in entry_names {
        match name {
            "collection.anki21b" => has_anki21b = true,
            "collection.anki21" => has_anki21 = true,
            "collection.anki2" => has_anki2 = true,
            _ => {}
        }
    }

    if has_anki21b {
        Ok(AnkiPackageFormat::ModernAnki21b)
    } else if has_anki21 {
        Ok(AnkiPackageFormat::LegacyAnki21)
    } else if has_anki2 {
        Ok(AnkiPackageFormat::LegacyAnki2)
    } else {
        Err(CoreError::Validation(
            "Not a valid Anki .apkg archive: missing collection.anki21b, collection.anki21, or collection.anki2."
                .into(),
        ))
    }
}

pub fn starts_with_zstd_magic(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes[..4] == ZSTD_MAGIC
}

/// Decompresses Zstd bytes with a strict upper bound to prevent decompression bombs.
pub fn decompress_zstd_bounded(compressed: &[u8], max_bytes: usize) -> Result<Vec<u8>> {
    let mut decoder = zstd::stream::read::Decoder::new(compressed)
        .map_err(|e| CoreError::Validation(format!("Invalid Zstandard stream: {e}")))?;
    let _ = decoder.window_log_max(25); // cap decode window at 32 MiB
    let mut limited = decoder.take((max_bytes as u64) + 1);
    let mut out = Vec::new();
    limited
        .read_to_end(&mut out)
        .map_err(|e| CoreError::Validation(format!("Failed to decompress Zstandard data: {e}")))?;
    if out.len() > max_bytes {
        return Err(CoreError::Validation(format!(
            "Decompressed stream exceeded safety limit of {} MiB.",
            max_bytes / (1024 * 1024)
        )));
    }
    Ok(out)
}

/// Decodes Anki's optional `meta` entry (`PackageMetadata { uint32 version = 1; }`).
pub fn parse_package_meta_version(raw: &[u8]) -> Option<u32> {
    let mut pos = 0;
    while pos < raw.len() {
        let tag = read_varint(raw, &mut pos)?;
        let field_num = tag >> 3;
        let wire_type = tag & 0x7;
        match (field_num, wire_type) {
            (1, 0) => {
                let v = read_varint(raw, &mut pos)?;
                return u32::try_from(v).ok();
            }
            _ => skip_wire_field(raw, &mut pos, wire_type)?,
        }
    }
    None
}

/// Decodes Anki's `media` archive index into `archive_key ("0", "1", ...) -> original_filename`.
///
/// Supports:
/// - Legacy uncompressed JSON (`{"0": "img.png", ...}`)
/// - Zstd-compressed JSON
/// - Modern Zstd-compressed (or raw) protobuf `MediaEntries { repeated MediaEntry entries = 1; }`
///   where `MediaEntry { string name = 1; uint32 size = 2; bytes sha1 = 3; }`.
pub fn parse_media_index(raw: &[u8]) -> Result<HashMap<String, String>> {
    if raw.is_empty() {
        return Ok(HashMap::new());
    }
    let decoded_owned;
    let payload: &[u8] = if starts_with_zstd_magic(raw) {
        decoded_owned = decompress_zstd_bounded(raw, MAX_MEDIA_INDEX_BYTES)?;
        &decoded_owned
    } else {
        raw
    };

    if payload.is_empty() {
        return Ok(HashMap::new());
    }

    const MAX_MEDIA_ENTRIES: usize = 50_000;

    // 1. Try JSON object first (legacy `anki2` / `anki21`, stripping optional UTF-8 BOM)
    let payload_no_bom = payload.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(payload);
    let trimmed = payload_no_bom
        .iter()
        .copied()
        .find(|b| !b.is_ascii_whitespace());
    if trimmed == Some(b'{') {
        if let Ok(map) = serde_json::from_slice::<HashMap<String, String>>(payload_no_bom) {
            if map.len() > MAX_MEDIA_ENTRIES {
                return Err(CoreError::Validation(format!(
                    "Anki media index exceeds safety limit of {MAX_MEDIA_ENTRIES} entries."
                )));
            }
            return Ok(map);
        }
    }

    // 2. Decode modern protobuf `MediaEntries`
    let map = parse_media_entries_protobuf(payload, MAX_MEDIA_ENTRIES).ok_or_else(|| {
        CoreError::Validation(
            "Unable to parse Anki media index (neither valid JSON nor protobuf MediaEntries, or exceeded entry limit)."
                .into(),
        )
    })?;
    Ok(map)
}

fn parse_media_entries_protobuf(data: &[u8], max_entries: usize) -> Option<HashMap<String, String>> {
    let mut map = HashMap::new();
    let mut pos = 0usize;
    let mut idx = 0usize;

    while pos < data.len() {
        let tag = read_varint(data, &mut pos)?;
        let field_num = tag >> 3;
        let wire_type = tag & 0x7;

        if field_num == 1 && wire_type == 2 {
            if idx >= max_entries {
                return None;
            }
            let entry_bytes = read_length_delimited(data, &mut pos)?;
            if let Some(name) = parse_single_media_entry(entry_bytes) {
                if !name.is_empty() {
                    map.insert(idx.to_string(), name);
                }
            }
            idx += 1;
        } else {
            skip_wire_field(data, &mut pos, wire_type)?;
        }
    }

    Some(map)
}

fn parse_single_media_entry(entry: &[u8]) -> Option<String> {
    let mut pos = 0usize;
    while pos < entry.len() {
        let tag = read_varint(entry, &mut pos)?;
        let field_num = tag >> 3;
        let wire_type = tag & 0x7;
        if field_num == 1 && wire_type == 2 {
            let bytes = read_length_delimited(entry, &mut pos)?;
            return std::str::from_utf8(bytes).ok().map(str::to_string);
        } else {
            skip_wire_field(entry, &mut pos, wire_type)?;
        }
    }
    None
}

/// Decodes Anki modern `templates.config` protobuf (`TemplateConfig { string q_format = 1; string a_format = 2; }`).
pub fn parse_template_config_protobuf(data: &[u8]) -> (String, String) {
    let mut qfmt = String::new();
    let mut afmt = String::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let Some(tag) = read_varint(data, &mut pos) else {
            break;
        };
        let field_num = tag >> 3;
        let wire_type = tag & 0x7;
        match (field_num, wire_type) {
            (1, 2) => {
                if let Some(b) = read_length_delimited(data, &mut pos) {
                    if let Ok(s) = std::str::from_utf8(b) {
                        qfmt = s.to_string();
                    }
                } else {
                    break;
                }
            }
            (2, 2) => {
                if let Some(b) = read_length_delimited(data, &mut pos) {
                    if let Ok(s) = std::str::from_utf8(b) {
                        afmt = s.to_string();
                    }
                } else {
                    break;
                }
            }
            _ => {
                if skip_wire_field(data, &mut pos, wire_type).is_none() {
                    break;
                }
            }
        }
    }
    (qfmt, afmt)
}

/// Decodes Anki modern `notetypes.config` protobuf (`NotetypeConfig { Kind kind = 1; ... }`).
/// Returns `true` if `kind == 1` (Cloze).
pub fn parse_notetype_is_cloze_protobuf(data: &[u8]) -> bool {
    let mut pos = 0usize;
    while pos < data.len() {
        let Some(tag) = read_varint(data, &mut pos) else {
            break;
        };
        let field_num = tag >> 3;
        let wire_type = tag & 0x7;
        if field_num == 1 && wire_type == 0 {
            if let Some(val) = read_varint(data, &mut pos) {
                return val == 1;
            }
            break;
        } else if skip_wire_field(data, &mut pos, wire_type).is_none() {
            break;
        }
    }
    false
}

/// Encodes a protobuf `MediaEntries` payload (used by modern `.apkg` test fixtures).
#[cfg(test)]
pub fn encode_media_entries_protobuf(filenames: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for name in filenames {
        let mut entry = Vec::new();
        // field 1 (name), wire type 2 (bytes/string)
        entry.push((1 << 3) | 2);
        write_varint(&mut entry, name.len() as u64);
        entry.extend_from_slice(name.as_bytes());
        // outer field 1 (entries), wire type 2
        out.push((1 << 3) | 2);
        write_varint(&mut out, entry.len() as u64);
        out.extend_from_slice(&entry);
    }
    out
}

#[cfg(test)]
pub fn encode_template_config_protobuf(qfmt: &str, afmt: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.push((1 << 3) | 2);
    write_varint(&mut out, qfmt.len() as u64);
    out.extend_from_slice(qfmt.as_bytes());
    out.push((2 << 3) | 2);
    write_varint(&mut out, afmt.len() as u64);
    out.extend_from_slice(afmt.as_bytes());
    out
}

#[cfg(test)]
fn write_varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut byte = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

fn read_varint(data: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result = 0u64;
    let mut shift = 0u32;
    while *pos < data.len() {
        let b = data[*pos];
        *pos += 1;
        if shift >= 64 {
            return None;
        }
        result |= u64::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

fn read_length_delimited<'a>(data: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let len = usize::try_from(read_varint(data, pos)?).ok()?;
    let end = pos.checked_add(len)?;
    if end > data.len() {
        return None;
    }
    let slice = &data[*pos..end];
    *pos = end;
    Some(slice)
}

fn skip_wire_field(data: &[u8], pos: &mut usize, wire_type: u64) -> Option<()> {
    match wire_type {
        0 => {
            read_varint(data, pos)?;
            Some(())
        }
        1 => {
            let end = pos.checked_add(8)?;
            if end > data.len() {
                return None;
            }
            *pos = end;
            Some(())
        }
        2 => {
            read_length_delimited(data, pos)?;
            Some(())
        }
        5 => {
            let end = pos.checked_add(4)?;
            if end > data.len() {
                return None;
            }
            *pos = end;
            Some(())
        }
        _ => None,
    }
}
