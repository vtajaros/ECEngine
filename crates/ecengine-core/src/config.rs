use crate::error::{CoreError, Result};
use crate::window_controls::{detect_should_hide_window_controls, WindowControlsEnvResult};
use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::NamedTempFile;

pub const ZOOM_STEPS: [f64; 6] = [0.8, 0.9, 1.0, 1.1, 1.2, 1.3];
pub const DEFAULT_ZOOM_INDEX: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiProvider {
    Groq,
    Gemini,
    OpenAi,
    OpenRouter,
    Anthropic,
}

impl AiProvider {
    pub const ALL: [AiProvider; 5] = [
        AiProvider::Groq,
        AiProvider::Gemini,
        AiProvider::OpenAi,
        AiProvider::OpenRouter,
        AiProvider::Anthropic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AiProvider::Groq => "Groq",
            AiProvider::Gemini => "Gemini",
            AiProvider::OpenAi => "OpenAI",
            AiProvider::OpenRouter => "OpenRouter",
            AiProvider::Anthropic => "Anthropic",
        }
    }

    pub fn default_tutor_model(self) -> &'static str {
        match self {
            AiProvider::Groq => "openai/gpt-oss-120b",
            AiProvider::Gemini => "gemini-3.5-flash-lite",
            AiProvider::OpenAi => "gpt-4o-mini",
            AiProvider::OpenRouter => "google/gemini-3.5-flash-lite",
            AiProvider::Anthropic => "claude-haiku-4-5",
        }
    }

    pub fn env_var(self) -> &'static str {
        match self {
            AiProvider::Groq => "GROQ_API_KEY",
            AiProvider::Gemini => "GEMINI_API_KEY",
            AiProvider::OpenAi => "OPENAI_API_KEY",
            AiProvider::OpenRouter => "OPENROUTER_API_KEY",
            AiProvider::Anthropic => "ANTHROPIC_API_KEY",
        }
    }

    /// Detects the AI provider from common API key prefixes.
    /// Order matters: `sk-or-` and `sk-ant-` must be checked before generic `sk-`.
    pub fn detect_from_key(raw_key: &str) -> Option<Self> {
        let k = raw_key.trim();
        if k.starts_with("gsk_") {
            Some(AiProvider::Groq)
        } else if k.starts_with("AIza") {
            Some(AiProvider::Gemini)
        } else if k.starts_with("sk-or-") {
            Some(AiProvider::OpenRouter)
        } else if k.starts_with("sk-ant-") {
            Some(AiProvider::Anthropic)
        } else if k.starts_with("sk-") {
            Some(AiProvider::OpenAi)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceProfile {
    pub name: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub subject_labels: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub subject_colors: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_subjects: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_subjects: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_tabs: Vec<String>,
}

pub const DEFAULT_PROFILE_NAME: &str = "ECE";
pub const DEFAULT_SUBJECTS: [&str; 5] = ["MATH", "GEAS", "ELECS", "EST", "ECT"];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groq_api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gemini_api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub openai_api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub openrouter_api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anthropic_api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_ai_provider: Option<AiProvider>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exam_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preboard_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub db_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub katex_scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub katex_bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_collapsed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_controls_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_check_updates: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_update_version: Option<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub subject_labels: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub subject_colors: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_subjects: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_subjects: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_tags: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub source_tags_initialized: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_tabs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workspace_profiles: Vec<WorkspaceProfile>,
}

impl AppConfig {
    /// Returns the active workspace profile name (defaults to `"ECE"`).
    pub fn active_profile_name(&self) -> &str {
        self.active_profile
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_PROFILE_NAME)
    }

    /// Returns the ordered list of active subject codes: visible default ECE subjects
    /// (excluding any in `hidden_subjects`) followed by user-added custom subjects.
    pub fn active_subjects(&self) -> Vec<String> {
        let mut out: Vec<String> = DEFAULT_SUBJECTS
            .iter()
            .filter(|s| !self.hidden_subjects.iter().any(|h| h.eq_ignore_ascii_case(s)))
            .map(|s| (*s).to_string())
            .collect();
        for s in &self.custom_subjects {
            let trimmed = s.trim();
            if !trimmed.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(trimmed)) {
                out.push(trimmed.to_string());
            }
        }
        out
    }

    /// Returns the user-configured display title for a subject code (`MATH`, `GEAS`,
    /// `ELECS`, `EST`, or a custom subject), falling back to `code` when unset or blank.
    pub fn subject_label(&self, code: &str) -> String {
        let key = code.trim().to_ascii_uppercase();
        if let Some(custom) = self.subject_labels.get(&key) {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        code.to_string()
    }

    /// Returns the 24-bit RGB hex color (`0xRRGGBB`) for a subject code (built-in or custom),
    /// using the user's configured color override when set or the ECE default palette otherwise.
    pub fn subject_color_rgb(&self, code: &str) -> u32 {
        let key = code.trim().to_ascii_uppercase();
        if let Some(hex) = self.subject_colors.get(&key) {
            let clean = hex.trim().trim_start_matches('#');
            if clean.len() == 6 {
                if let Ok(rgb) = u32::from_str_radix(clean, 16) {
                    return rgb;
                }
            }
        }
        match key.as_str() {
            "MATH" => 0xF59E0B,
            "GEAS" => 0x3B82F6,
            "ELECS" => 0xEF4444,
            "EST" => 0x22C55E,
            "ECT" => 0x06B6D4,
            _ => 0x00FF41,
        }
    }

    /// Returns the configured equation scale factor clamped to `[0.8, 2.5]` (defaults to `1.0`).
    pub fn effective_katex_scale(&self) -> f32 {
        self.katex_scale
            .map(|s| (s as f32).clamp(0.8, 2.5))
            .unwrap_or(1.0)
    }

    /// Returns whether equations should be rendered bold (defaults to `false`).
    pub fn effective_katex_bold(&self) -> bool {
        self.katex_bold.unwrap_or(false)
    }

    /// Returns `true` when an optional sidebar tab key is disabled in config.
    /// `dashboard` and `settings` are always enabled so the user cannot lock themselves out.
    pub fn is_tab_disabled(&self, tab_key: &str) -> bool {
        let key = tab_key.trim().to_ascii_lowercase();
        if key == "dashboard" || key == "settings" {
            return false;
        }
        self.disabled_tabs.iter().any(|t| t.eq_ignore_ascii_case(&key))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    /// Double Option distinguishes omitted vs explicit null
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub exam_date: Option<Option<String>>,
    /// Double Option distinguishes omitted vs explicit null
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub preboard_date: Option<Option<String>>,
    pub katex_scale: Option<f64>,
    pub katex_bold: Option<bool>,
    pub sidebar_collapsed: Option<bool>,
    pub window_controls_mode: Option<String>,
    pub auto_check_updates: Option<bool>,
    /// Double Option distinguishes omitted vs explicit null
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub skipped_update_version: Option<Option<String>>,
}

/// Validates a `YYYY-MM-DD` calendar date string.
pub fn is_valid_iso_date(raw: &str) -> bool {
    chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").is_ok()
}

/// Single-lock snapshot of AI provider configuration for UI rendering.
#[derive(Debug, Clone, Default)]
pub struct AiConfigSummary {
    pub configured_providers: Vec<AiProvider>,
    pub active_provider: Option<AiProvider>,
    pub resolved_tutor: Option<AiProvider>,
    pub has_gemini: bool,
}

fn deserialize_double_option<'de, T, D>(deserializer: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exam_date: Option<String>,
    pub preboard_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub katex_scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub katex_bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_collapsed: Option<bool>,
    pub window_controls_mode: String,
    pub window_controls_auto_hide: bool,
    pub window_controls_auto_reason: Option<String>,
    pub auto_check_updates: bool,
}

/// Resolves the legacy Electron userData directory (`~/.config/ECEngine` on Linux,
/// `~/Library/Application Support/ECEngine` on macOS, `%APPDATA%\ECEngine` on Windows)
/// so existing `ecengine.sqlite`, `config.json`, and `ece-images/` work seamlessly.
pub fn default_user_data_dir() -> PathBuf {
    if let Some(base) = BaseDirs::new() {
        return base.config_dir().join("ECEngine");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("ECEngine")
}

#[derive(Clone)]
pub struct ConfigStore {
    user_data_dir: PathBuf,
    state: Arc<Mutex<AppConfig>>,
    window_controls_env: WindowControlsEnvResult,
}

impl ConfigStore {
    pub fn new(user_data_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&user_data_dir);
        let config_path = user_data_dir.join("config.json");
        let loaded = match std::fs::read_to_string(&config_path) {
            Ok(raw) => match serde_json::from_str::<AppConfig>(&raw) {
                Ok(cfg) => cfg,
                Err(_) => {
                    // Preserve corrupt config.json before defaulting so user keys/paths aren't silently lost
                    let ts = chrono::Utc::now()
                        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
                        .replace(':', "-");
                    let backup = user_data_dir.join(format!("config.json.corrupt.{ts}"));
                    let _ = std::fs::copy(&config_path, &backup);
                    AppConfig::default()
                }
            },
            Err(_) => AppConfig::default(),
        };
        let window_controls_env = detect_should_hide_window_controls();
        Self {
            user_data_dir,
            state: Arc::new(Mutex::new(loaded)),
            window_controls_env,
        }
    }

    pub fn user_data_dir(&self) -> &Path {
        &self.user_data_dir
    }

    pub fn config_path(&self) -> PathBuf {
        self.user_data_dir.join("config.json")
    }

    fn write_atomic(&self, cfg: &AppConfig) -> Result<()> {
        std::fs::create_dir_all(&self.user_data_dir)?;
        let json = serde_json::to_string_pretty(cfg)?;
        let mut tmp = NamedTempFile::new_in(&self.user_data_dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = tmp
                .as_file()
                .set_permissions(std::fs::Permissions::from_mode(0o600));
        }
        tmp.write_all(json.as_bytes())?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.config_path())
            .map_err(|e| CoreError::Io(e.error))?;
        Ok(())
    }

    pub fn get_config(&self) -> AppConfig {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn resolve_zoom_index(&self) -> usize {
        let cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.zoom_index
            .filter(|&idx| idx < ZOOM_STEPS.len())
            .unwrap_or(DEFAULT_ZOOM_INDEX)
    }

    pub fn set_zoom_index(&self, index: usize) -> Result<usize> {
        let clamped = index.min(ZOOM_STEPS.len() - 1);
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.zoom_index = Some(clamped);
        self.write_atomic(&cfg)?;
        Ok(clamped)
    }

    pub fn resolve_provider_api_key(&self, provider: AiProvider) -> Option<String> {
        let cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let stored = match provider {
            AiProvider::Groq => cfg.groq_api_key.as_deref(),
            AiProvider::Gemini => cfg.gemini_api_key.as_deref(),
            AiProvider::OpenAi => cfg.openai_api_key.as_deref(),
            AiProvider::OpenRouter => cfg.openrouter_api_key.as_deref(),
            AiProvider::Anthropic => cfg.anthropic_api_key.as_deref(),
        };
        if let Some(k) = stored {
            let trimmed = k.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        std::env::var(provider.env_var())
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn set_provider_api_key(&self, provider: AiProvider, key: &str) -> Result<()> {
        let trimmed = key.trim();
        let val = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match provider {
            AiProvider::Groq => cfg.groq_api_key = val,
            AiProvider::Gemini => cfg.gemini_api_key = val,
            AiProvider::OpenAi => cfg.openai_api_key = val,
            AiProvider::OpenRouter => cfg.openrouter_api_key = val,
            AiProvider::Anthropic => cfg.anthropic_api_key = val,
        }
        self.write_atomic(&cfg)
    }

    /// Computes all AI provider UI status in a single lock acquisition.
    pub fn ai_summary(&self) -> AiConfigSummary {
        let cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let has_key = |provider: AiProvider| -> bool {
            let stored = match provider {
                AiProvider::Groq => cfg.groq_api_key.as_deref(),
                AiProvider::Gemini => cfg.gemini_api_key.as_deref(),
                AiProvider::OpenAi => cfg.openai_api_key.as_deref(),
                AiProvider::OpenRouter => cfg.openrouter_api_key.as_deref(),
                AiProvider::Anthropic => cfg.anthropic_api_key.as_deref(),
            };
            if stored.map(str::trim).is_some_and(|s| !s.is_empty()) {
                return true;
            }
            std::env::var(provider.env_var())
                .ok()
                .is_some_and(|s| !s.trim().is_empty())
        };
        let configured_providers: Vec<AiProvider> = AiProvider::ALL
            .into_iter()
            .filter(|&p| has_key(p))
            .collect();
        let active_provider = cfg.active_ai_provider;
        let resolved_tutor = active_provider
            .filter(|p| configured_providers.contains(p))
            .or_else(|| configured_providers.first().copied());
        let has_gemini = configured_providers.contains(&AiProvider::Gemini);
        AiConfigSummary {
            configured_providers,
            active_provider,
            resolved_tutor,
            has_gemini,
        }
    }

    pub fn configured_providers(&self) -> Vec<AiProvider> {
        AiProvider::ALL
            .into_iter()
            .filter(|&p| self.resolve_provider_api_key(p).is_some())
            .collect()
    }

    pub fn active_ai_provider(&self) -> Option<AiProvider> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active_ai_provider
    }

    pub fn set_active_ai_provider(&self, provider: Option<AiProvider>) -> Result<()> {
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.active_ai_provider = provider;
        self.write_atomic(&cfg)
    }

    /// Resolves the active `(AiProvider, api_key)` for Tutor/Explanation/Summary calls.
    /// Honors explicit `active_ai_provider` if configured, else falls back to Auto priority.
    pub fn resolve_tutor_provider(&self) -> Option<(AiProvider, String)> {
        if let Some(pref) = self.active_ai_provider() {
            if let Some(key) = self.resolve_provider_api_key(pref) {
                return Some((pref, key));
            }
        }
        for provider in AiProvider::ALL {
            if let Some(key) = self.resolve_provider_api_key(provider) {
                return Some((provider, key));
            }
        }
        None
    }

    pub fn resolve_groq_api_key(&self) -> Option<String> {
        self.resolve_provider_api_key(AiProvider::Groq)
    }

    pub fn set_api_key(&self, key: &str) -> Result<()> {
        self.set_provider_api_key(AiProvider::Groq, key)
    }

    pub fn get_public_settings(&self) -> PublicSettings {
        let cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        PublicSettings {
            exam_date: cfg.exam_date.clone(),
            preboard_date: cfg.preboard_date.clone(),
            katex_scale: cfg.katex_scale,
            katex_bold: cfg.katex_bold,
            sidebar_collapsed: cfg.sidebar_collapsed,
            window_controls_mode: cfg
                .window_controls_mode
                .clone()
                .unwrap_or_else(|| "auto".to_string()),
            window_controls_auto_hide: self.window_controls_env.should_hide,
            window_controls_auto_reason: self.window_controls_env.reason.clone(),
            auto_check_updates: cfg.auto_check_updates.unwrap_or(true),
        }
    }

    pub fn update_settings(&self, patch: &SettingsPatch) -> Result<()> {
        if let Some(Some(ref date)) = patch.exam_date {
            if !is_valid_iso_date(date) {
                return Err(CoreError::Validation(format!(
                    "Invalid exam_date '{date}' — expected YYYY-MM-DD"
                )));
            }
        }
        if let Some(Some(ref date)) = patch.preboard_date {
            if !is_valid_iso_date(date) {
                return Err(CoreError::Validation(format!(
                    "Invalid preboard_date '{date}' — expected YYYY-MM-DD"
                )));
            }
        }
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref v) = patch.exam_date {
            cfg.exam_date = v.as_deref().map(|s| s.trim().to_string());
        }
        if let Some(ref v) = patch.preboard_date {
            cfg.preboard_date = v.as_deref().map(|s| s.trim().to_string());
        }
        if let Some(v) = patch.katex_scale {
            if v.is_finite() {
                cfg.katex_scale = Some(v.clamp(0.8, 2.5));
            }
        }
        if let Some(v) = patch.katex_bold {
            cfg.katex_bold = Some(v);
        }
        if let Some(v) = patch.sidebar_collapsed {
            cfg.sidebar_collapsed = Some(v);
        }
        if let Some(ref v) = patch.window_controls_mode {
            let norm = v.trim().to_ascii_lowercase();
            if matches!(norm.as_str(), "auto" | "show" | "hide") {
                cfg.window_controls_mode = Some(norm);
            }
        }
        if let Some(v) = patch.auto_check_updates {
            cfg.auto_check_updates = Some(v);
        }
        if let Some(ref v) = patch.skipped_update_version {
            cfg.skipped_update_version = v.clone();
        }
        self.write_atomic(&cfg)
    }

    pub fn resolve_images_path(&self) -> PathBuf {
        let cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref p) = cfg.images_path {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        if let Ok(env_path) = std::env::var("ECE_IMAGES_PATH") {
            let trimmed = env_path.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        self.user_data_dir.join("ece-images")
    }

    /// Managed directory for imported audio clips (`.mp3`, `.wav`, `.ogg`, etc.).
    pub fn resolve_audio_media_path(&self) -> PathBuf {
        if let Ok(env_path) = std::env::var("ECE_AUDIO_MEDIA_PATH") {
            let trimmed = env_path.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        self.user_data_dir.join("ece-media").join("audio")
    }

    pub fn set_images_path(&self, path: &str) -> Result<Option<String>> {
        let trimmed = path.trim();
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.images_path = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        self.write_atomic(&cfg)?;
        Ok(cfg.images_path.clone())
    }

    pub fn resolve_db_path(&self) -> PathBuf {
        let cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref p) = cfg.db_path {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        self.user_data_dir.join("ecengine.sqlite")
    }

    pub fn set_db_path(&self, path: &str) -> Result<Option<String>> {
        let trimmed = path.trim();
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.db_path = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        self.write_atomic(&cfg)?;
        Ok(cfg.db_path.clone())
    }

    /// Replaces custom subject display labels (keys normalized to uppercase; blank values removed).
    pub fn set_subject_labels(&self, labels: HashMap<String, String>) -> Result<AppConfig> {
        let mut cleaned = HashMap::new();
        for (k, v) in labels {
            let key = k.trim().to_ascii_uppercase();
            let val = v.trim();
            if !key.is_empty() && !val.is_empty() && val != key {
                cleaned.insert(key, val.to_string());
            }
        }
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.subject_labels = cleaned;
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Enables or disables an optional sidebar navigation tab (`dashboard` and `settings` cannot be disabled).
    pub fn set_tab_disabled(&self, tab_key: &str, disabled: bool) -> Result<AppConfig> {
        let key = tab_key.trim().to_ascii_lowercase();
        if key.is_empty() || key == "dashboard" || key == "settings" {
            return Ok(self.get_config());
        }
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.disabled_tabs.retain(|t| !t.eq_ignore_ascii_case(&key));
        if disabled {
            cfg.disabled_tabs.push(key);
        }
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Adds a user-defined custom subject title (or restores a built-in subject if it was hidden).
    pub fn add_custom_subject(&self, name: &str) -> Result<AppConfig> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CoreError::Validation("Subject title cannot be empty".into()));
        }
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if DEFAULT_SUBJECTS.iter().any(|d| d.eq_ignore_ascii_case(trimmed)) {
            let was_hidden = cfg
                .hidden_subjects
                .iter()
                .any(|h| h.eq_ignore_ascii_case(trimmed));
            if was_hidden {
                cfg.hidden_subjects
                    .retain(|h| !h.eq_ignore_ascii_case(trimmed));
                self.write_atomic(&cfg)?;
                return Ok(cfg.clone());
            }
            return Err(CoreError::Validation(format!(
                "'{trimmed}' is already active"
            )));
        }
        if !cfg
            .custom_subjects
            .iter()
            .any(|s| s.eq_ignore_ascii_case(trimmed))
        {
            cfg.custom_subjects.push(trimmed.to_string());
        }
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Removes a subject from the active filter bar: hides built-in ECE subjects (`MATH`/`GEAS`/
    /// `ELECS`/`EST`) or deletes user-added custom subjects.
    pub fn remove_custom_subject(&self, name: &str) -> Result<AppConfig> {
        let trimmed = name.trim();
        let key = trimmed.to_ascii_uppercase();
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if DEFAULT_SUBJECTS.iter().any(|d| d.eq_ignore_ascii_case(trimmed)) {
            if !cfg
                .hidden_subjects
                .iter()
                .any(|h| h.eq_ignore_ascii_case(trimmed))
            {
                cfg.hidden_subjects.push(key);
            }
        } else {
            cfg.custom_subjects
                .retain(|s| !s.eq_ignore_ascii_case(trimmed));
            cfg.subject_colors.remove(&key);
        }
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Restores the 5 default ECE subjects, clearing custom labels, custom colors, and hidden slots.
    pub fn reset_subjects_to_defaults(&self) -> Result<AppConfig> {
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.subject_labels.clear();
        cfg.subject_colors.clear();
        cfg.hidden_subjects.clear();
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Returns `true` if `tag` is an internal AI/review workflow flag that should never
    /// be exposed as a user-facing deck source tag.
    fn is_internal_workflow_tag(tag: &str) -> bool {
        let lower = tag.trim().to_ascii_lowercase();
        lower.starts_with("needs-")
            || lower == "needs_tos_review"
            || lower == "needs_image_review"
    }

    /// Adds a source tag to the active workspace profile.
    pub fn add_source_tag(&self, tag: &str) -> Result<AppConfig> {
        let trimmed = tag.trim();
        if trimmed.is_empty() {
            return Err(CoreError::Validation("Source tag cannot be empty".into()));
        }
        if Self::is_internal_workflow_tag(trimmed) {
            return Err(CoreError::Validation(format!(
                "'{trimmed}' is a reserved internal card workflow flag"
            )));
        }
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.source_tags_initialized = true;
        if !cfg
            .source_tags
            .iter()
            .any(|t| t.eq_ignore_ascii_case(trimmed))
        {
            cfg.source_tags.push(trimmed.to_string());
        }
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Removes a source tag from the active workspace profile.
    pub fn remove_source_tag(&self, tag: &str) -> Result<AppConfig> {
        let trimmed = tag.trim();
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.source_tags_initialized = true;
        cfg.source_tags
            .retain(|t| !t.eq_ignore_ascii_case(trimmed));
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Populates `source_tags` from an existing DB's distinct tags on first load (fresh config).
    /// No-op once `source_tags_initialized` is true so user deletions/edits are respected.
    pub fn seed_source_tags_if_uninitialized(&self, db_tags: Vec<String>) -> Result<AppConfig> {
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if cfg.source_tags_initialized {
            return Ok(cfg.clone());
        }
        for tag in db_tags {
            let t = tag.trim();
            if !t.is_empty()
                && !Self::is_internal_workflow_tag(t)
                && !cfg.source_tags.iter().any(|x| x.eq_ignore_ascii_case(t))
            {
                cfg.source_tags.push(t.to_string());
            }
        }
        cfg.source_tags_initialized = true;
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Merges distinct tags from the currently loaded DB into `source_tags`.
    pub fn sync_source_tags_from_db(&self, db_tags: Vec<String>) -> Result<AppConfig> {
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.source_tags_initialized = true;
        for tag in db_tags {
            let t = tag.trim();
            if !t.is_empty()
                && !Self::is_internal_workflow_tag(t)
                && !cfg.source_tags.iter().any(|x| x.eq_ignore_ascii_case(t))
            {
                cfg.source_tags.push(t.to_string());
            }
        }
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Updates equation display scale (`0.8..=2.5`) and bold rendering toggle.
    pub fn set_katex_settings(&self, scale: f64, bold: bool) -> Result<AppConfig> {
        let clamped = scale.clamp(0.8, 2.5);
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.katex_scale = Some((clamped * 100.0).round() / 100.0);
        cfg.katex_bold = Some(bold);
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Sets or clears (`hex` empty) a custom `#RRGGBB` color for a subject code (built-in or custom).
    pub fn set_subject_color(&self, code: &str, hex: &str) -> Result<AppConfig> {
        let key = code.trim().to_ascii_uppercase();
        if key.is_empty() {
            return Err(CoreError::Validation("Subject code cannot be empty".into()));
        }
        let clean = hex.trim().trim_start_matches('#');
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if clean.is_empty() {
            cfg.subject_colors.remove(&key);
        } else if clean.len() == 6 && u32::from_str_radix(clean, 16).is_ok() {
            cfg.subject_colors
                .insert(key, format!("#{}", clean.to_ascii_uppercase()));
        } else {
            return Err(CoreError::Validation(format!("Invalid hex color: {hex}")));
        }
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Saves the current subject titles, colors, custom subjects, and disabled tabs as a named workspace profile.
    pub fn save_workspace_profile(&self, name: &str) -> Result<AppConfig> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CoreError::Validation("Profile name cannot be empty".into()));
        }
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let snapshot = WorkspaceProfile {
            name: trimmed.to_string(),
            subject_labels: cfg.subject_labels.clone(),
            subject_colors: cfg.subject_colors.clone(),
            custom_subjects: cfg.custom_subjects.clone(),
            hidden_subjects: cfg.hidden_subjects.clone(),
            source_tags: cfg.source_tags.clone(),
            disabled_tabs: cfg.disabled_tabs.clone(),
        };
        if let Some(existing) = cfg
            .workspace_profiles
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(trimmed))
        {
            *existing = snapshot;
        } else {
            cfg.workspace_profiles.push(snapshot);
        }
        cfg.active_profile = Some(trimmed.to_string());
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Loads a saved workspace profile (or restores the built-in `ECE` default profile).
    pub fn load_workspace_profile(&self, name: &str) -> Result<AppConfig> {
        let trimmed = name.trim();
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(profile) = cfg
            .workspace_profiles
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(trimmed))
            .cloned()
        {
            cfg.subject_labels = profile.subject_labels;
            cfg.subject_colors = profile.subject_colors;
            cfg.custom_subjects = profile.custom_subjects;
            cfg.hidden_subjects = profile.hidden_subjects;
            cfg.source_tags = profile.source_tags;
            cfg.source_tags_initialized = true;
            cfg.disabled_tabs = profile.disabled_tabs;
            cfg.active_profile = Some(profile.name);
        } else if trimmed.eq_ignore_ascii_case(DEFAULT_PROFILE_NAME) {
            cfg.subject_labels.clear();
            cfg.subject_colors.clear();
            cfg.custom_subjects.clear();
            cfg.hidden_subjects.clear();
            cfg.disabled_tabs.clear();
            cfg.active_profile = Some(DEFAULT_PROFILE_NAME.to_string());
        } else {
            return Err(CoreError::Validation(format!(
                "Workspace profile '{trimmed}' not found"
            )));
        }
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }

    /// Deletes a saved workspace profile (if it was active, falls back to `"ECE"`).
    pub fn delete_workspace_profile(&self, name: &str) -> Result<AppConfig> {
        let trimmed = name.trim();
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.workspace_profiles
            .retain(|p| !p.name.eq_ignore_ascii_case(trimmed));
        if cfg
            .active_profile
            .as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case(trimmed))
        {
            cfg.active_profile = Some(DEFAULT_PROFILE_NAME.to_string());
        }
        self.write_atomic(&cfg)?;
        Ok(cfg.clone())
    }
}
