use crate::error::Result;
use rusty_leveldb::{LdbIterator, Options, DB};
use std::collections::HashMap;
use std::path::Path;
use tempfile::TempDir;

fn decode_chromium_string(bytes: &[u8]) -> Option<String> {
    let (&tag, rest) = bytes.split_first()?;
    match tag {
        // 0x01 = Latin1 / ASCII / UTF-8 single-byte string
        1 => Some(String::from_utf8_lossy(rest).into_owned()),
        // 0x00 = UTF-16LE
        0 => {
            if rest.len() % 2 != 0 {
                return None;
            }
            let units: Vec<u16> = rest
                .as_chunks::<2>().0.iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16(&units).ok()
        }
        _ => None,
    }
}

fn parse_leveldb_key(raw_key: &[u8]) -> Option<(String, String)> {
    // Chromium Local Storage key format:
    // b'_' + origin_utf8 + b'\x00' + (0x01 + key_latin1 | 0x00 + key_utf16le)
    if raw_key.first() != Some(&b'_') {
        return None;
    }
    let after_underscore = &raw_key[1..];
    let nul_pos = after_underscore.iter().position(|&b| b == 0)?;
    let origin = std::str::from_utf8(&after_underscore[..nul_pos]).ok()?.to_string();
    let key_bytes = &after_underscore[nul_pos + 1..];
    let key = decode_chromium_string(key_bytes)?;
    if key.is_empty() {
        return None;
    }
    Some((origin, key))
}

fn origin_priority(origin: &str) -> u8 {
    if origin.starts_with("file://") {
        3
    } else if origin.starts_with("http://localhost") || origin.starts_with("http://127.0.0.1") {
        2
    } else {
        1
    }
}

/// Safely reads Chromium/Electron's `Local Storage/leveldb` from `user_data_dir`
/// by copying its files into a temporary directory first (never touching or
/// locking Electron's live files). Returns a merged `key -> value` map suitable
/// for hydrating Tauri's `window.localStorage` on first launch.
pub fn read_electron_local_storage(user_data_dir: &Path) -> Result<HashMap<String, String>> {
    let leveldb_dir = user_data_dir.join("Local Storage").join("leveldb");
    if !leveldb_dir.is_dir() {
        return Ok(HashMap::new());
    }

    let tmp = TempDir::new()?;
    let copy_dir = tmp.path().join("leveldb");
    std::fs::create_dir_all(&copy_dir)?;

    for entry in std::fs::read_dir(&leveldb_dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if name == "LOCK" {
            continue;
        }
        let _ = std::fs::copy(&path, copy_dir.join(&name));
    }

    let opts = Options {
        create_if_missing: false,
        ..Options::default()
    };
    let mut db = match DB::open(&copy_dir, opts) {
        Ok(d) => d,
        Err(_) => return Ok(HashMap::new()),
    };

    let mut per_origin: HashMap<String, HashMap<String, String>> = HashMap::new();
    if let Ok(mut iter) = db.new_iter() {
        let mut k = Vec::new();
        let mut v = Vec::new();
        while iter.advance() {
            if iter.current(&mut k, &mut v) {
                if let (Some((origin, key)), Some(val)) =
                    (parse_leveldb_key(&k), decode_chromium_string(&v))
                {
                    per_origin.entry(origin).or_default().insert(key, val);
                }
            }
        }
    }

    // Merge origins from lowest to highest priority so `file://` (packaged Electron)
    // wins if both packaged and dev origins exist for the same key.
    let mut origins: Vec<String> = per_origin.keys().cloned().collect();
    origins.sort_by_key(|o| (origin_priority(o), o.clone()));

    let mut merged = HashMap::new();
    for origin in origins {
        if let Some(entries) = per_origin.remove(&origin) {
            for (k, v) in entries {
                // Skip Electron's cached window-controls flag so Tauri computes fresh
                if k == "ecengine:window-controls-hidden" {
                    continue;
                }
                merged.insert(k, v);
            }
        }
    }

    Ok(merged)
}
