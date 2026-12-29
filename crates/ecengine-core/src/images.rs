use crate::error::{CoreError, Result};
use image::imageops::FilterType;
use image::GenericImageView;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use webp::Encoder;

const ALLOWED_EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];
const MAX_EDGE_PX: u32 = 1280;

type CachedImageMap = Option<(PathBuf, HashMap<String, String>)>;

/// Thread-safe cached case-insensitive filename index for `ece-app://` image requests.
/// Replaces the Electron `fs.readdirSync` on every request with O(1) lookups.
#[derive(Clone, Default)]
pub struct ImageIndex {
    inner: Arc<RwLock<CachedImageMap>>,
}

impl ImageIndex {
    pub fn new() -> Self {
        Self::default()
    }

    fn scan_dir(dir: &Path) -> HashMap<String, String> {
        let mut map = HashMap::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    map.insert(name.to_lowercase(), name.to_string());
                }
            }
        }
        map
    }

    pub fn register_file(&self, images_dir: &Path, filename: &str) {
        if let Ok(mut guard) = self.inner.write() {
            if let Some((ref dir, ref mut map)) = *guard {
                if dir == images_dir {
                    map.insert(filename.to_lowercase(), filename.to_string());
                }
            }
        }
    }

    pub fn invalidate(&self) {
        if let Ok(mut guard) = self.inner.write() {
            *guard = None;
        }
    }

    /// Resolves a requested filename (possibly lowercased by WebView URL parsing)
    /// against `images_dir` with strict path-traversal protection.
    pub fn resolve_safe_path(&self, images_dir: &Path, requested: &str) -> Result<Option<PathBuf>> {
        let trimmed = requested.trim_matches('/');
        if trimmed.is_empty() || trimmed.contains("..") || trimmed.contains('\\') {
            return Err(CoreError::Validation("Invalid image path".into()));
        }

        // Direct hit first (fast path — exact case match)
        let direct = images_dir.join(trimmed);
        let candidate = if direct.is_file() {
            direct
        } else {
            let lower = trimmed.to_lowercase();
            // Check cached lowercase map
            let mut resolved_name = None;
            if let Ok(guard) = self.inner.read() {
                if let Some((ref cached_dir, ref map)) = *guard {
                    if cached_dir == images_dir {
                        resolved_name = map.get(&lower).cloned();
                    }
                }
            }
            // Refresh index once on miss
            if resolved_name.is_none() {
                let fresh = Self::scan_dir(images_dir);
                resolved_name = fresh.get(&lower).cloned();
                if let Ok(mut guard) = self.inner.write() {
                    *guard = Some((images_dir.to_path_buf(), fresh));
                }
            }
            match resolved_name {
                Some(actual) => images_dir.join(actual),
                None => return Ok(None),
            }
        };

        let canon_dir = std::fs::canonicalize(images_dir)?;
        let canon_file = match std::fs::canonicalize(&candidate) {
            Ok(p) => p,
            Err(_) => return Ok(None),
        };
        if !canon_file.starts_with(&canon_dir) {
            return Err(CoreError::Validation("Path traversal blocked".into()));
        }
        Ok(Some(canon_file))
    }
}

/// Validates, resizes (max edge 1280px, no upscaling), and encodes `src_path`
/// to WebP (q=85) inside `images_dir`. Returns the generated filename.
pub fn save_image(
    src_path: &Path,
    images_dir: &Path,
    index: Option<&ImageIndex>,
) -> Result<String> {
    if !src_path.exists() {
        return Err(CoreError::NotFound("Source file not found.".into()));
    }
    let ext = src_path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_lowercase)
        .unwrap_or_default();
    if !ALLOWED_EXTENSIONS.contains(&ext.as_str()) {
        return Err(CoreError::Validation(format!(
            "Invalid file type \".{ext}\". Allowed: .png, .jpg, .jpeg, .webp"
        )));
    }

    std::fs::create_dir_all(images_dir)?;

    let stem = src_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    let safe_base: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let short_id = &uuid::Uuid::new_v4().simple().to_string()[..8];
    let filename = format!(
        "{}_{}_{}.webp",
        chrono::Utc::now().timestamp_millis(),
        short_id,
        safe_base
    );
    let dest_path = images_dir.join(&filename);

    let img = image::open(src_path).map_err(|e| CoreError::Image(e.to_string()))?;
    let (w, h) = img.dimensions();
    let resized = if w > MAX_EDGE_PX || h > MAX_EDGE_PX {
        img.resize(MAX_EDGE_PX, MAX_EDGE_PX, FilterType::Lanczos3)
    } else {
        img
    };

    // webp::Encoder::from_image only supports RGB8/RGBA8; convert grayscale/16-bit images cleanly.
    let rgba = image::DynamicImage::ImageRgba8(resized.to_rgba8());
    let encoder = Encoder::from_image(&rgba).map_err(|e| CoreError::Image(e.to_string()))?;
    let webp_data = encoder.encode(85.0);
    {
        use std::io::Write as _;
        let mut tmp = tempfile::NamedTempFile::new_in(images_dir)?;
        tmp.write_all(&webp_data)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&dest_path).map_err(|e| CoreError::Io(e.error))?;
    }

    if let Some(idx) = index {
        idx.register_file(images_dir, &filename);
    }

    Ok(filename)
}

pub fn mime_type_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        _ => "image/webp",
    }
}

/// Reads an image's intrinsic `(width, height)` from its file header (cached in memory)
/// so native UIs can reserve exact aspect-ratio-preserving bounds without overflow.
pub fn read_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (u32, u32)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(&dims) = guard.get(path) {
            return Some(dims);
        }
    }
    let dims = image::image_dimensions(path).ok()?;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 1024 {
            guard.clear();
        }
        guard.insert(path.to_path_buf(), dims);
    }
    Some(dims)
}
