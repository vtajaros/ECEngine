use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_UPDATE_BYTES: u64 = 256 * 1024 * 1024; // 256 MiB
const MAX_TAR_LONGNAME: u64 = 4096;

pub const REPO: &str = "vtajaros/ECEngine";
pub const COMPANION_REPO: &str = "vtajaros/ECEngine-companion-app";
pub const LATEST_API: &str = "https://api.github.com/repos/vtajaros/ECEngine/releases/latest";
pub const RELEASE_URL_PREFIX: &str = "https://github.com/vtajaros/ECEngine/releases";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub update_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<ReleaseAsset>,
    pub supports_auto_update: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Structured line parsed from GitHub Release Markdown changelog for crisp in-app display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReleaseNoteLine {
    Heading(String),
    Bullet(String),
    Text(String),
}

/// Live state of an in-progress self-update operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStage {
    Idle,
    Downloading {
        asset_name: String,
        downloaded: u64,
        total: Option<u64>,
    },
    Verifying,
    Installing,
    Restarting,
    DownloadedToFolder {
        path: PathBuf,
        message: String,
    },
    Cancelled,
    Failed(String),
}

/// Shared progress + cancellation handle between background Tokio updater task and UI.
#[derive(Clone)]
pub struct UpdateHandle {
    stage: Arc<Mutex<UpdateStage>>,
    cancelled: Arc<AtomicBool>,
    cancel_notify: Arc<tokio::sync::Notify>,
}

impl Default for UpdateHandle {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdateHandle {
    pub fn new() -> Self {
        Self {
            stage: Arc::new(Mutex::new(UpdateStage::Idle)),
            cancelled: Arc::new(AtomicBool::new(false)),
            cancel_notify: Arc::new(tokio::sync::Notify::new()),
        }
    }

    pub fn stage(&self) -> UpdateStage {
        self.stage
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_stage(&self, stage: UpdateStage) {
        let mut g = self.stage.lock().unwrap_or_else(|e| e.into_inner());
        *g = stage;
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.cancel_notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

pub fn supports_auto_update(is_packaged: bool) -> bool {
    if !is_packaged {
        return false;
    }
    cfg!(any(target_os = "windows", target_os = "linux"))
}

/// Returns `true` when the currently running binary appears to be a local Cargo dev/release
/// build inside `target/debug` or `target/release` rather than a distributed binary.
pub fn is_dev_build_path(exe_path: &Path) -> bool {
    let s = exe_path.to_string_lossy().replace('\\', "/");
    s.contains("/target/debug/") || s.contains("/target/release/")
}

pub fn parse_version(v: &str) -> Option<[u64; 3]> {
    let trimmed = v.trim();
    let trimmed = trimmed.strip_prefix('v').unwrap_or(trimmed);
    let mut parts = trimmed.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some([major, minor, patch])
}

/// Returns canonical `MAJOR.MINOR.PATCH` string, rejecting prerelease suffixes or path chars.
pub fn canonical_version(v: &str) -> Option<String> {
    let [maj, min, pat] = parse_version(v)?;
    Some(format!("{maj}.{min}.{pat}"))
}

pub fn is_safe_asset_filename(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains('/') || trimmed.contains('\\')
    {
        return false;
    }
    let mut comps = Path::new(trimmed).components();
    matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (parse_version(latest), parse_version(current)) else {
        return false;
    };
    a > b
}

pub fn is_allowed_release_url(url: &str) -> bool {
    url == RELEASE_URL_PREFIX
        || url.starts_with(&format!("{RELEASE_URL_PREFIX}/"))
        || url == format!("https://github.com/{REPO}")
        || url == format!("https://github.com/{COMPANION_REPO}")
}

pub fn is_allowed_asset_url(url: &str) -> bool {
    url.starts_with("https://github.com/vtajaros/ECEngine/releases/download/")
        || url.starts_with("https://objects.githubusercontent.com/")
        || url.starts_with("https://release-assets.githubusercontent.com/")
}

/// Extracts the focused changelog highlights from a GitHub Release body by removing
/// the redundant top title and boilerplate `### Downloads` / `### Notes` footer.
pub fn extract_clean_release_notes(raw_body: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut started = false;
    for line in raw_body.lines() {
        let t = line.trim();
        // Skip redundant top heading like `## ECEngine v1.0.2`
        if !started && t.starts_with("## ") && t.to_ascii_lowercase().contains("ecengine") {
            continue;
        }
        // Stop at standard GitHub release footer sections
        if t.starts_with("### Downloads")
            || t.starts_with("### Notes")
            || t.starts_with("See [CHANGELOG.md]")
            || t.starts_with("**Full Changelog**")
        {
            break;
        }
        if !started && t.is_empty() {
            continue;
        }
        started = true;
        out.push(line);
    }
    while out.last().is_some_and(|l| l.trim().is_empty() || l.trim() == "---") {
        out.pop();
    }
    let cleaned = out.join("\n").trim().to_string();
    if cleaned.is_empty() {
        raw_body.trim().to_string()
    } else {
        cleaned
    }
}

/// Parses cleaned release notes Markdown into lightweight structured lines for UI rendering.
pub fn parse_release_note_lines(notes: &str) -> Vec<ReleaseNoteLine> {
    let mut lines = Vec::new();
    for raw in notes.lines() {
        let t = raw.trim();
        if t.is_empty() || t == "---" {
            continue;
        }
        if let Some(h) = t
            .strip_prefix("#### ")
            .or_else(|| t.strip_prefix("### "))
            .or_else(|| t.strip_prefix("## "))
            .or_else(|| t.strip_prefix("# "))
        {
            let clean = h.trim().trim_matches('*').to_string();
            if !clean.is_empty() {
                lines.push(ReleaseNoteLine::Heading(clean));
            }
        } else if let Some(b) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            let clean = b.trim().to_string();
            if !clean.is_empty() {
                lines.push(ReleaseNoteLine::Bullet(clean));
            }
        } else {
            lines.push(ReleaseNoteLine::Text(t.to_string()));
        }
    }
    lines
}

/// Parses `SHA256SUMS.txt` into a map of lowercase filename -> lowercase 64-char hex digest.
/// Properly handles filenames containing spaces (e.g. `ECEngine v1.0.2.exe`).
pub fn parse_sha256sums(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some(ws_idx) = trimmed.find(char::is_whitespace) else {
            continue;
        };
        let hash = trimmed[..ws_idx].trim().to_ascii_lowercase();
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let mut fname = trimmed[ws_idx..].trim_start();
        if let Some(stripped) = fname.strip_prefix('*') {
            fname = stripped;
        }
        if let Some(stripped) = fname.strip_prefix("./") {
            fname = stripped;
        }
        let fname = fname.trim();
        if !fname.is_empty() {
            map.insert(fname.to_ascii_lowercase(), hash);
        }
    }
    map
}

/// Computes lowercase hex SHA-256 of an in-memory byte slice.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Versioned spaceless Windows executable filename (e.g. `ECEngine-v1.0.2.exe`).
/// Avoids spaces so GitHub Release uploads match `SHA256SUMS.txt` verbatim.
pub fn versioned_windows_exe_name(version: &str) -> String {
    let clean = canonical_version(version).unwrap_or_else(|| {
        version
            .trim()
            .strip_prefix('v')
            .unwrap_or(version.trim())
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
            .collect()
    });
    format!("ECEngine-v{clean}.exe")
}

/// Selects the best GitHub Release asset for the current OS and CPU architecture.
pub fn select_platform_asset<'a>(
    assets: &'a [ReleaseAsset],
    version: &str,
) -> Option<&'a ReleaseAsset> {
    select_asset_for_os_and_arch(assets, version, std::env::consts::OS, std::env::consts::ARCH)
}

pub fn select_asset_for_os<'a>(
    assets: &'a [ReleaseAsset],
    version: &str,
    target_os: &str,
) -> Option<&'a ReleaseAsset> {
    select_asset_for_os_and_arch(assets, version, target_os, "")
}

fn asset_matches_arch(lower_name: &str, target_arch: &str) -> bool {
    if target_arch.is_empty() {
        return true;
    }
    match target_arch {
        "x86_64" => {
            !lower_name.contains("arm64")
                && !lower_name.contains("aarch64")
                && (lower_name.contains("x86_64")
                    || lower_name.contains("x64")
                    || lower_name.ends_with(".exe"))
        }
        "aarch64" => lower_name.contains("arm64") || lower_name.contains("aarch64"),
        other => lower_name.contains(other),
    }
}

pub fn select_asset_for_os_and_arch<'a>(
    assets: &'a [ReleaseAsset],
    version: &str,
    target_os: &str,
    target_arch: &str,
) -> Option<&'a ReleaseAsset> {
    let ver = version.trim().strip_prefix('v').unwrap_or(version.trim());
    match target_os {
        "windows" => {
            let exact_candidates = [
                format!("ecengine-v{ver}.exe"),
                format!("ecengine.v{ver}.exe"),
                format!("ecengine v{ver}.exe"),
            ];
            assets
                .iter()
                .find(|a| {
                    let lower = a.name.to_ascii_lowercase();
                    exact_candidates.contains(&lower)
                        && asset_matches_arch(&lower, target_arch)
                })
                .or_else(|| {
                    assets.iter().find(|a| {
                        let lower = a.name.to_ascii_lowercase();
                        lower.starts_with("ecengine")
                            && lower.ends_with(".exe")
                            && asset_matches_arch(&lower, target_arch)
                    })
                })
                .or_else(|| {
                    assets.iter().find(|a| {
                        let lower = a.name.to_ascii_lowercase();
                        lower.contains("windows")
                            && lower.ends_with(".zip")
                            && asset_matches_arch(&lower, target_arch)
                    })
                })
        }
        "linux" => assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.contains("linux")
                && lower.ends_with(".tar.gz")
                && asset_matches_arch(&lower, target_arch)
        }),
        "macos" => assets.iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.contains("macos")
                && lower.ends_with(".dmg")
                && asset_matches_arch(&lower, target_arch)
        }),
        _ => None,
    }
}

/// Formats bytes into a clean human-readable string (e.g. `14.2 MB`).
pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[derive(Deserialize)]
struct GithubAssetRaw {
    name: Option<String>,
    browser_download_url: Option<String>,
    size: Option<u64>,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: Option<String>,
    name: Option<String>,
    body: Option<String>,
    published_at: Option<String>,
    html_url: Option<String>,
    draft: Option<bool>,
    prerelease: Option<bool>,
    #[serde(default)]
    assets: Vec<GithubAssetRaw>,
}

pub async fn check_for_update(current_version: &str, is_packaged: bool) -> UpdateCheckResult {
    let can_auto = supports_auto_update(is_packaged);
    let empty_err = |msg: String| UpdateCheckResult {
        current_version: current_version.to_string(),
        update_available: false,
        latest_version: None,
        release_url: None,
        release_name: None,
        release_notes: None,
        published_at: None,
        assets: Vec::new(),
        supports_auto_update: can_auto,
        error: Some(msg),
    };

    let client = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                return attempt.error("Too many redirects");
            }
            let u = attempt.url().as_str();
            if u.starts_with("https://api.github.com/repos/vtajaros/ECEngine/") {
                attempt.follow()
            } else {
                attempt.error("Blocked redirect to untrusted host")
            }
        }))
        .user_agent("ECEngine-UpdateChecker")
        .build();
    let Ok(client) = client else {
        return empty_err("Failed to build HTTP client".into());
    };

    let resp = match client
        .get(LATEST_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return empty_err(e.to_string()),
    };

    if !resp.status().is_success() {
        return empty_err(format!("HTTP {}", resp.status().as_u16()));
    }

    let data: GithubRelease = match resp.json().await {
        Ok(d) => d,
        Err(e) => return empty_err(e.to_string()),
    };

    let Some(tag) = data.tag_name else {
        return UpdateCheckResult {
            current_version: current_version.to_string(),
            update_available: false,
            latest_version: None,
            release_url: None,
            release_name: None,
            release_notes: None,
            published_at: None,
            assets: Vec::new(),
            supports_auto_update: can_auto,
            error: None,
        };
    };
    if data.draft.unwrap_or(false) || data.prerelease.unwrap_or(false) {
        return UpdateCheckResult {
            current_version: current_version.to_string(),
            update_available: false,
            latest_version: None,
            release_url: None,
            release_name: None,
            release_notes: None,
            published_at: None,
            assets: Vec::new(),
            supports_auto_update: can_auto,
            error: None,
        };
    }

    let Some(latest_ver) = canonical_version(&tag) else {
        return empty_err(format!("Invalid release tag format: {tag}"));
    };
    let release_url = match data.html_url {
        Some(u) if is_allowed_release_url(&u) => u,
        _ => format!("{RELEASE_URL_PREFIX}/tag/v{latest_ver}"),
    };

    let assets: Vec<ReleaseAsset> = data
        .assets
        .into_iter()
        .filter_map(|a| {
            let name = a.name?;
            let download_url = a.browser_download_url?;
            if !is_safe_asset_filename(&name) || !is_allowed_asset_url(&download_url) {
                return None;
            }
            Some(ReleaseAsset {
                name,
                download_url,
                size: a.size.unwrap_or(0),
            })
        })
        .collect();

    let cleaned_notes = data
        .body
        .as_deref()
        .map(extract_clean_release_notes)
        .filter(|s| !s.is_empty());

    let has_asset = select_platform_asset(&assets, &latest_ver).is_some();

    UpdateCheckResult {
        current_version: current_version.to_string(),
        update_available: is_newer_version(&latest_ver, current_version),
        latest_version: Some(latest_ver),
        release_url: Some(release_url),
        release_name: data.name,
        release_notes: cleaned_notes,
        published_at: data.published_at,
        assets,
        supports_auto_update: can_auto || has_asset,
        error: None,
    }
}

/// Extracts the first regular `.exe` file from a Windows release `.zip` archive in memory.
pub fn extract_exe_from_zip(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let reader = Cursor::new(zip_bytes);
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|e| format!("Failed to open release zip: {e}"))?;
    for i in 0..archive.len() {
        let file = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading zip entry: {e}"))?;
        if file.is_dir() || file.is_symlink() {
            continue;
        }
        let name = file.name().to_ascii_lowercase();
        if name.ends_with(".exe") {
            if file.size() > MAX_UPDATE_BYTES {
                return Err("Release zip executable exceeds maximum allowed size".into());
            }
            let cap = (file.size() as usize).min(16 * 1024 * 1024);
            let mut buf = Vec::with_capacity(cap);
            file.take(MAX_UPDATE_BYTES + 1)
                .read_to_end(&mut buf)
                .map_err(|e| format!("Failed extracting executable from zip: {e}"))?;
            if buf.len() as u64 > MAX_UPDATE_BYTES {
                return Err("Release zip executable exceeded maximum allowed size".into());
            }
            return Ok(buf);
        }
    }
    Err("No .exe binary found inside the release zip archive".into())
}

/// Extracts the `ecengine` executable from a Linux `.tar.gz` release archive in memory.
/// Pure-Rust POSIX ustar / GNU tar reader (zero extra dependencies).
pub fn extract_linux_binary_from_targz(targz_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut gz = GzDecoder::new(Cursor::new(targz_bytes));
    let mut header = [0u8; 512];
    let mut long_name: Option<String> = None;

    loop {
        match gz.read_exact(&mut header) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("Failed reading tar.gz header: {e}")),
        }
        // Two consecutive zero blocks mark end of archive
        if header.iter().all(|&b| b == 0) {
            break;
        }

        let raw_name = parse_tar_cstr(&header[0..100]);
        let prefix = parse_tar_cstr(&header[345..500]);
        let entry_name = if let Some(ln) = long_name.take() {
            ln
        } else if !prefix.is_empty() {
            format!("{prefix}/{raw_name}")
        } else {
            raw_name
        };

        let size = parse_tar_octal(&header[124..136])
            .ok_or_else(|| format!("Invalid tar entry size for {entry_name}"))?;
        if size > MAX_UPDATE_BYTES {
            return Err(format!("Tar entry {entry_name} exceeds maximum allowed size"));
        }
        let typeflag = header[156];

        let padded = size.div_ceil(512) * 512;
        let pad_len = (padded - size) as usize;

        // GNU long-name extension ('L')
        if typeflag == b'L' {
            if size > MAX_TAR_LONGNAME {
                return Err("Tar GNU long name exceeds maximum allowed length".into());
            }
            let mut name_buf = vec![0u8; size as usize];
            gz.read_exact(&mut name_buf)
                .map_err(|e| format!("Failed reading GNU long tar name: {e}"))?;
            if pad_len > 0 {
                let mut skip = vec![0u8; pad_len];
                gz.read_exact(&mut skip)
                    .map_err(|e| format!("Failed reading GNU long tar name padding: {e}"))?;
            }
            let s = String::from_utf8_lossy(&name_buf)
                .trim_end_matches('\0')
                .to_string();
            long_name = Some(s);
            continue;
        }

        let file_name = Path::new(&entry_name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let is_regular = typeflag == 0 || typeflag == b'0';

        if is_regular && (file_name == "ecengine" || file_name == "ecengine-app") {
            let mut bin = vec![0u8; size as usize];
            gz.read_exact(&mut bin)
                .map_err(|e| format!("Failed extracting Linux binary from tar.gz: {e}"))?;
            return Ok(bin);
        }

        // Skip unread entry + padding
        let mut remaining = padded;
        let mut discard = [0u8; 4096];
        while remaining > 0 {
            let to_read = (remaining as usize).min(discard.len());
            gz.read_exact(&mut discard[..to_read])
                .map_err(|e| format!("Failed skipping tar entry {entry_name}: {e}"))?;
            remaining -= to_read as u64;
        }
    }

    Err("No `ecengine` binary found inside the Linux release archive".into())
}

fn parse_tar_cstr(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).to_string()
}

fn parse_tar_octal(slice: &[u8]) -> Option<u64> {
    let s = parse_tar_cstr(slice);
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(trimmed, 8).ok()
}

fn user_downloads_dir() -> PathBuf {
    if let Some(ud) = directories::UserDirs::new() {
        if let Some(dl) = ud.download_dir() {
            return dl.to_path_buf();
        }
        return ud.home_dir().to_path_buf();
    }
    std::env::temp_dir()
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn is_dir_writable(dir: &Path) -> bool {
    tempfile::NamedTempFile::new_in(dir).is_ok()
}

fn write_file_atomic(target: &Path, bytes: &[u8], executable: bool) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| "Invalid target path for update".to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| format!("Failed to create temp file: {e}"))?;
    tmp.write_all(bytes)
        .map_err(|e| format!("Failed to write update payload: {e}"))?;
    tmp.as_file()
        .sync_all()
        .map_err(|e| format!("Failed to flush update payload: {e}"))?;

    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("Failed to mark updated binary executable: {e}"))?;
    }
    #[cfg(not(unix))]
    let _ = executable;

    tmp.persist(target)
        .map_err(|e| format!("Failed to finalize update binary: {}", e.error))?;
    Ok(())
}

/// Downloads the platform release asset with live byte progress, verifies its SHA-256
/// against `SHA256SUMS.txt` (fail-closed), installs it atomically, and launches the
/// updated binary.
///
/// Guarantees `handle.stage()` transitions to `Failed(...)` or `Cancelled` on any error
/// so UI progress pollers always terminate cleanly.
pub async fn download_and_install_update(
    info: UpdateCheckResult,
    handle: UpdateHandle,
) -> Result<bool, String> {
    let res = download_and_install_update_inner(info, &handle).await;
    if let Err(ref e) = res {
        if handle.is_cancelled() || matches!(handle.stage(), UpdateStage::Cancelled) {
            handle.set_stage(UpdateStage::Cancelled);
        } else {
            handle.set_stage(UpdateStage::Failed(e.clone()));
        }
    }
    res
}

async fn download_and_install_update_inner(
    info: UpdateCheckResult,
    handle: &UpdateHandle,
) -> Result<bool, String> {
    let raw_version = info
        .latest_version
        .clone()
        .ok_or_else(|| "Missing target version for update".to_string())?;
    let version = canonical_version(&raw_version)
        .ok_or_else(|| format!("Invalid target version '{raw_version}'"))?;
    let asset = select_platform_asset(&info.assets, &version)
        .cloned()
        .ok_or_else(|| {
            format!(
                "No downloadable release asset found for {}-{} in v{version}.",
                std::env::consts::OS,
                std::env::consts::ARCH
            )
        })?;

    if !is_safe_asset_filename(&asset.name) {
        return Err("Refused release asset with unsafe filename".into());
    }
    if !is_allowed_asset_url(&asset.download_url) {
        return Err("Refused to download from untrusted host".into());
    }

    let client = reqwest::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                return attempt.error("Too many redirects");
            }
            if is_allowed_asset_url(attempt.url().as_str()) {
                attempt.follow()
            } else {
                attempt.error("Blocked redirect to untrusted host")
            }
        }))
        .user_agent("ECEngine-Updater")
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))?;

    // 1. Stream-download the release asset with live byte progress & responsive cancellation
    handle.set_stage(UpdateStage::Downloading {
        asset_name: asset.name.clone(),
        downloaded: 0,
        total: (asset.size > 0).then_some(asset.size),
    });

    let mut resp = tokio::select! {
        _ = handle.cancel_notify.notified() => {
            handle.set_stage(UpdateStage::Cancelled);
            return Err("Update cancelled".into());
        }
        res = client.get(&asset.download_url).send() => {
            res.map_err(|e| format!("Download failed: {e}"))?
        }
    };
    if !resp.status().is_success() {
        return Err(format!("Download returned HTTP {}", resp.status().as_u16()));
    }
    let total = resp
        .content_length()
        .or_else(|| (asset.size > 0).then_some(asset.size));
    if let Some(t) = total {
        if t > MAX_UPDATE_BYTES {
            return Err("Release asset exceeds maximum allowed size (256 MB)".into());
        }
    }

    let init_cap = total.unwrap_or(0).min(16 * 1024 * 1024) as usize;
    let mut bytes = Vec::with_capacity(init_cap);
    let mut last_reported: usize = 0;
    loop {
        if handle.is_cancelled() {
            handle.set_stage(UpdateStage::Cancelled);
            return Err("Update cancelled".into());
        }
        let next_chunk = tokio::select! {
            _ = handle.cancel_notify.notified() => {
                handle.set_stage(UpdateStage::Cancelled);
                return Err("Update cancelled".into());
            }
            chunk = resp.chunk() => {
                chunk.map_err(|e| format!("Download interrupted: {e}"))?
            }
        };
        let Some(chunk) = next_chunk else {
            break;
        };
        if (bytes.len() as u64).saturating_add(chunk.len() as u64) > MAX_UPDATE_BYTES {
            return Err("Download exceeded maximum allowed size (256 MB)".into());
        }
        bytes.extend_from_slice(&chunk);
        if bytes.len().saturating_sub(last_reported) >= 64 * 1024 || total.is_some_and(|t| bytes.len() as u64 >= t) {
            last_reported = bytes.len();
            handle.set_stage(UpdateStage::Downloading {
                asset_name: asset.name.clone(),
                downloaded: bytes.len() as u64,
                total,
            });
        }
    }

    // 2. Verify SHA-256 against SHA256SUMS.txt (fail-closed)
    handle.set_stage(UpdateStage::Verifying);
    let sums_asset = info
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .ok_or_else(|| "Release is missing SHA256SUMS.txt; refusing unverified install".to_string())?;
    if !is_allowed_asset_url(&sums_asset.download_url) {
        return Err("Refused to fetch SHA256SUMS.txt from untrusted host".into());
    }
    let sums_resp = client
        .get(&sums_asset.download_url)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch SHA256SUMS.txt: {e}"))?;
    if !sums_resp.status().is_success() {
        return Err(format!(
            "Failed to fetch SHA256SUMS.txt (HTTP {})",
            sums_resp.status().as_u16()
        ));
    }
    let sums_text = sums_resp
        .text()
        .await
        .map_err(|e| format!("Failed to read SHA256SUMS.txt: {e}"))?;
    let map = parse_sha256sums(&sums_text);
    let lower_asset = asset.name.to_ascii_lowercase();
    let expected = map
        .get(&lower_asset)
        .or_else(|| map.get(&lower_asset.replace('.', " ")))
        .ok_or_else(|| {
            format!(
                "SHA256SUMS.txt does not contain a checksum entry for {}",
                asset.name
            )
        })?;
    let actual = sha256_hex(&bytes);
    if &actual != expected {
        return Err(format!(
            "SHA-256 checksum mismatch for {} (expected {}, got {})",
            asset.name,
            &expected[..12],
            &actual[..12]
        ));
    }

    if handle.is_cancelled() {
        handle.set_stage(UpdateStage::Cancelled);
        return Err("Update cancelled".into());
    }

    // 3. Install / replace binary on current platform
    handle.set_stage(UpdateStage::Installing);

    #[cfg(target_os = "windows")]
    {
        let current_exe = std::env::current_exe()
            .map_err(|e| format!("Could not resolve current exe path: {e}"))?;
        let current_dir = current_exe
            .parent()
            .ok_or_else(|| "Could not resolve executable directory".to_string())?;
        let can_replace_in_place = !is_dev_build_path(&current_exe) && is_dir_writable(current_dir);

        let exe_bytes = if asset.name.to_ascii_lowercase().ends_with(".zip") {
            extract_exe_from_zip(&bytes)?
        } else {
            bytes
        };
        if !exe_bytes.starts_with(b"MZ") {
            return Err("Downloaded Windows update is not a valid PE executable".into());
        }
        let new_name = versioned_windows_exe_name(&version);

        if can_replace_in_place {
            let target_path = current_dir.join(&new_name);
            let mut old_to_clean = current_exe.clone();
            let mut renamed_backup: Option<PathBuf> = None;

            if target_path
                .to_string_lossy()
                .eq_ignore_ascii_case(&current_exe.to_string_lossy())
            {
                let backup = current_dir.join(format!("{new_name}.old"));
                let _ = std::fs::remove_file(&backup);
                std::fs::rename(&current_exe, &backup)
                    .map_err(|e| format!("Failed staging current binary for swap: {e}"))?;
                old_to_clean = backup.clone();
                renamed_backup = Some(backup);
            }

            if let Err(e) = write_file_atomic(&target_path, &exe_bytes, true) {
                if let Some(ref b) = renamed_backup {
                    let _ = std::fs::rename(b, &current_exe);
                }
                return Err(e);
            }
            handle.set_stage(UpdateStage::Restarting);
            if let Err(e) = Command::new(&target_path)
                .arg("--cleanup-old")
                .arg(&old_to_clean)
                .spawn()
            {
                if let Some(ref b) = renamed_backup {
                    let _ = std::fs::remove_file(&target_path);
                    let _ = std::fs::rename(b, &current_exe);
                }
                return Err(format!("Installed {new_name}, but failed to relaunch: {e}"));
            }
            return Ok(true);
        }

        // Read-only directory or dev build: save cleanly to Downloads
        let dl_dir = user_downloads_dir();
        let saved = dl_dir.join(&new_name);
        write_file_atomic(&saved, &exe_bytes, true)?;
        handle.set_stage(UpdateStage::DownloadedToFolder {
            path: saved.clone(),
            message: format!(
                "Verified {new_name} saved to {} (current folder is read-only or a dev build).",
                dl_dir.display()
            ),
        });
        Ok(false)
    }

    #[cfg(target_os = "linux")]
    {
        let current_exe = std::env::current_exe()
            .map_err(|e| format!("Could not resolve current exe path: {e}"))?;
        let current_dir = current_exe
            .parent()
            .ok_or_else(|| "Could not resolve executable directory".to_string())?;
        let can_replace_in_place = !is_dev_build_path(&current_exe) && is_dir_writable(current_dir);

        let bin_bytes = extract_linux_binary_from_targz(&bytes)?;
        if !bin_bytes.starts_with(b"\x7fELF") {
            return Err("Downloaded Linux update is not a valid ELF executable".into());
        }
        if can_replace_in_place {
            write_file_atomic(&current_exe, &bin_bytes, true)?;
            handle.set_stage(UpdateStage::Restarting);
            Command::new(&current_exe)
                .spawn()
                .map_err(|e| format!("Updated binary, but failed to relaunch: {e}"))?;
            return Ok(true);
        }

        let dl_dir = user_downloads_dir();
        let saved = dl_dir.join(format!("ecengine-v{version}"));
        write_file_atomic(&saved, &bin_bytes, true)?;
        handle.set_stage(UpdateStage::DownloadedToFolder {
            path: saved.clone(),
            message: format!(
                "Verified Linux binary saved to {} (current folder is read-only or a dev build).",
                dl_dir.display()
            ),
        });
        Ok(false)
    }

    #[cfg(target_os = "macos")]
    {
        let dl_dir = user_downloads_dir();
        let saved = dl_dir.join(&asset.name);
        write_file_atomic(&saved, &bytes, false)?;
        let _ = Command::new("open").arg(&saved).spawn();
        handle.set_stage(UpdateStage::DownloadedToFolder {
            path: saved.clone(),
            message: format!(
                "Verified {} downloaded to {} and opened — drag ECEngine.app to Applications.",
                asset.name,
                dl_dir.display()
            ),
        });
        Ok(false)
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        let dl_dir = user_downloads_dir();
        let saved = dl_dir.join(&asset.name);
        write_file_atomic(&saved, &bytes, false)?;
        handle.set_stage(UpdateStage::DownloadedToFolder {
            path: saved,
            message: "Downloaded verified release asset to Downloads.".into(),
        });
        Ok(false)
    }
}

/// Safely removes the previous version binary passed via `--cleanup-old <path>` after
/// self-updating. Runs asynchronously in a background thread with short retries so the
/// old process has time to release its file handle on Windows.
///
/// Safety guard: ONLY deletes a sibling file in the same directory as the running binary
/// whose filename starts with `ecengine` (case-insensitive) and ends with `.exe` or `.old`.
pub fn spawn_cleanup_old_binary_from_args() {
    let args: Vec<String> = std::env::args().collect();
    let Some(pos) = args.iter().position(|a| a == "--cleanup-old") else {
        return;
    };
    let Some(target_str) = args.get(pos + 1).cloned() else {
        return;
    };
    let target = PathBuf::from(target_str);

    let Ok(current) = std::env::current_exe() else {
        return;
    };
    if !is_safe_cleanup_target(&current, &target) {
        return;
    }

    std::thread::spawn(move || {
        for _ in 0..20 {
            if !target.exists() {
                break;
            }
            if std::fs::remove_file(&target).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    });
}

pub fn is_safe_cleanup_target(current_exe: &Path, candidate: &Path) -> bool {
    let paths_equal = |a: &Path, b: &Path| {
        #[cfg(target_os = "windows")]
        {
            a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
        }
        #[cfg(not(target_os = "windows"))]
        {
            a == b
        }
    };
    if paths_equal(current_exe, candidate) {
        return false;
    }
    let (Some(cur_dir), Some(cand_dir)) = (current_exe.parent(), candidate.parent()) else {
        return false;
    };
    if !paths_equal(cur_dir, cand_dir) {
        return false;
    }
    let Some(name) = candidate.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    lower.starts_with("ecengine") && (lower.ends_with(".exe") || lower.ends_with(".old"))
}

/// Opens the directory containing `path` in the OS file manager (for Downloads fallback).
pub fn open_folder_containing(path: &Path) {
    let dir = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer").arg("/select,").arg(path).spawn();
        let _ = dir;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg("-R").arg(path).spawn();
        let _ = dir;
    }
    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("xdg-open").arg(dir).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("v0.2.0", "0.1.1"));
        assert!(is_newer_version("1.0.0", "0.9.9"));
        assert!(is_newer_version("v1.0.2", "1.0.1"));
        assert!(!is_newer_version("0.1.1", "0.1.1"));
        assert!(!is_newer_version("0.1.0", "0.1.1"));
        assert!(is_allowed_release_url(
            "https://github.com/vtajaros/ECEngine/releases/tag/v0.2.0"
        ));
        assert!(!is_allowed_release_url("https://evil.example/releases"));
    }

    #[test]
    fn parses_sha256sums_with_spaces_in_filenames() {
        let sample = "\
e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  ECEngine v1.0.2.exe\n\
0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef *ECEngine-1.0.2-windows-x86_64.zip\n\
fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210  ./ECEngine-1.0.2-linux-x86_64.tar.gz\n";
        let map = parse_sha256sums(sample);
        assert_eq!(
            map.get("ecengine v1.0.2.exe").map(String::as_str),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        );
        assert_eq!(
            map.get("ecengine-1.0.2-windows-x86_64.zip").map(String::as_str),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            map.get("ecengine-1.0.2-linux-x86_64.tar.gz").map(String::as_str),
            Some("fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210")
        );
    }

    #[test]
    fn cleans_github_release_notes_boilerplate() {
        let body = "\
## ECEngine v1.0.2

### Added
- Full-text Card Search inside Analytics ToS Matrix.
- In-app self-updater with changelog preview.

### Fixed
- Locked modal backdrop scroll and isolated nested scrollable panels.

See [CHANGELOG.md](https://github.com/vtajaros/ECEngine/blob/v1.0.2/CHANGELOG.md) for the full release history.

### Downloads
- **Windows:** `ECEngine v1.0.2.exe`
";
        let cleaned = extract_clean_release_notes(body);
        assert!(cleaned.contains("### Added"));
        assert!(cleaned.contains("Full-text Card Search"));
        assert!(cleaned.contains("### Fixed"));
        assert!(!cleaned.contains("### Downloads"));
        assert!(!cleaned.contains("See [CHANGELOG.md]"));

        let parsed = parse_release_note_lines(&cleaned);
        assert_eq!(parsed[0], ReleaseNoteLine::Heading("Added".into()));
        assert_eq!(
            parsed[1],
            ReleaseNoteLine::Bullet("Full-text Card Search inside Analytics ToS Matrix.".into())
        );
    }

    #[test]
    fn selects_versioned_windows_exe_over_zip() {
        let assets = vec![
            ReleaseAsset {
                name: "ECEngine-1.0.2-windows-x86_64.zip".into(),
                download_url: "https://github.com/vtajaros/ECEngine/releases/download/v1.0.2/zip".into(),
                size: 100,
            },
            ReleaseAsset {
                name: "ECEngine v1.0.2.exe".into(),
                download_url: "https://github.com/vtajaros/ECEngine/releases/download/v1.0.2/exe".into(),
                size: 90,
            },
            ReleaseAsset {
                name: "ECEngine-1.0.2-linux-x86_64.tar.gz".into(),
                download_url: "https://github.com/vtajaros/ECEngine/releases/download/v1.0.2/tgz".into(),
                size: 80,
            },
        ];
        assert_eq!(
            select_asset_for_os(&assets, "1.0.2", "windows").map(|a| a.name.as_str()),
            Some("ECEngine v1.0.2.exe")
        );
        assert_eq!(
            select_asset_for_os(&assets, "1.0.2", "linux").map(|a| a.name.as_str()),
            Some("ECEngine-1.0.2-linux-x86_64.tar.gz")
        );
    }

    #[test]
    fn extracts_linux_binary_from_targz_archive() {
        // Construct a minimal POSIX tar.gz in memory containing `ECEngine-1.0.2/ecengine`
        let payload = b"FAKE-ELF-BINARY-DATA";
        let mut header = [0u8; 512];
        let name = b"ECEngine-1.0.2-linux-x86_64/ecengine";
        header[..name.len()].copy_from_slice(name);
        let size_oct = format!("{:011o}\0", payload.len());
        header[124..136].copy_from_slice(size_oct.as_bytes());
        header[156] = b'0';
        let mut tar_raw = Vec::new();
        tar_raw.extend_from_slice(&header);
        tar_raw.extend_from_slice(payload);
        let pad = 512 - (payload.len() % 512);
        tar_raw.resize(tar_raw.len() + pad, 0);
        tar_raw.resize(tar_raw.len() + 1024, 0); // EOF blocks

        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&tar_raw).unwrap();
        let gz_bytes = enc.finish().unwrap();

        let extracted = extract_linux_binary_from_targz(&gz_bytes).unwrap();
        assert_eq!(extracted, payload);
    }

    #[test]
    fn cleanup_safety_guard_only_allows_sibling_ecengine_binaries() {
        let cur = Path::new("/apps/ECEngine-v1.0.2.exe");
        assert!(is_safe_cleanup_target(cur, Path::new("/apps/ECEngine-v1.0.1.exe")));
        assert!(is_safe_cleanup_target(cur, Path::new("/apps/ECEngine.exe")));
        assert!(!is_safe_cleanup_target(cur, cur));
        assert!(!is_safe_cleanup_target(cur, Path::new("/other/ECEngine-v1.0.1.exe")));
        assert!(!is_safe_cleanup_target(cur, Path::new("/apps/important.sqlite")));
    }

    #[test]
    fn updater_hardening_rejects_traversal_wrong_arch_and_sets_failed_stage() {
        assert_eq!(canonical_version("v1.0.2"), Some("1.0.2".into()));
        assert_eq!(canonical_version("v1.0.2-/../../evil"), None);
        assert!(!is_safe_asset_filename("../evil.exe"));
        assert!(!is_safe_asset_filename("sub/evil.exe"));
        assert!(is_safe_asset_filename("ECEngine-v1.0.2.exe"));
        assert_eq!(versioned_windows_exe_name("v1.0.2"), "ECEngine-v1.0.2.exe");

        let assets = vec![
            ReleaseAsset {
                name: "ECEngine-1.0.2-linux-x86_64.tar.gz".into(),
                download_url: "https://github.com/vtajaros/ECEngine/releases/download/v1.0.2/l.tgz".into(),
                size: 100,
            },
            ReleaseAsset {
                name: "ECEngine-1.0.2-macos-arm64.dmg".into(),
                download_url: "https://github.com/vtajaros/ECEngine/releases/download/v1.0.2/m.dmg".into(),
                size: 100,
            },
            ReleaseAsset {
                name: "ECEngine-v1.0.2.exe".into(),
                download_url: "https://github.com/vtajaros/ECEngine/releases/download/v1.0.2/w.exe".into(),
                size: 100,
            },
        ];
        // Architecture filtering prevents bricking ARM64 Linux or Intel macOS
        assert!(select_asset_for_os_and_arch(&assets, "1.0.2", "linux", "aarch64").is_none());
        assert!(select_asset_for_os_and_arch(&assets, "1.0.2", "macos", "x86_64").is_none());
        assert_eq!(
            select_asset_for_os_and_arch(&assets, "1.0.2", "windows", "x86_64")
                .map(|a| a.name.as_str()),
            Some("ECEngine-v1.0.2.exe")
        );

        // Error inside download_and_install_update must transition handle stage to Failed(_)
        let rt = tokio::runtime::Runtime::new().unwrap();
        let handle = UpdateHandle::new();
        let bad_info = UpdateCheckResult {
            current_version: "1.0.1".into(),
            update_available: true,
            latest_version: Some("1.0.2".into()),
            release_url: None,
            release_name: None,
            release_notes: None,
            published_at: None,
            assets: Vec::new(),
            supports_auto_update: true,
            error: None,
        };
        let res = rt.block_on(download_and_install_update(bad_info, handle.clone()));
        assert!(res.is_err());
        assert!(matches!(handle.stage(), UpdateStage::Failed(_)));
    }
}
