use crate::error::{CoreError, Result};
use crate::window_controls::{detect_should_hide_window_controls, WindowControlsEnvResult};
use directories::BaseDirs;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::NamedTempFile;

pub const ZOOM_STEPS: [f64; 6] = [0.8, 0.9, 1.0, 1.1, 1.2, 1.3];
pub const DEFAULT_ZOOM_INDEX: usize = 2;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groq_api_key: Option<String>,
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
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub exam_date: Option<String>,
    /// Double Option distinguishes omitted vs explicit null
    #[serde(default, deserialize_with = "deserialize_double_option")]
    pub preboard_date: Option<Option<String>>,
    pub katex_scale: Option<f64>,
    pub katex_bold: Option<bool>,
    pub sidebar_collapsed: Option<bool>,
    pub window_controls_mode: Option<String>,
    pub auto_check_updates: Option<bool>,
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
        let loaded = std::fs::read_to_string(&config_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<AppConfig>(&raw).ok())
            .unwrap_or_default();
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
        tmp.write_all(json.as_bytes())?;
        tmp.flush()?;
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

    pub fn resolve_groq_api_key(&self) -> Option<String> {
        let cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref k) = cfg.groq_api_key {
            let trimmed = k.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        std::env::var("GROQ_API_KEY")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    pub fn set_api_key(&self, key: &str) -> Result<()> {
        let trimmed = key.trim();
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        cfg.groq_api_key = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        self.write_atomic(&cfg)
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
        let mut cfg = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref v) = patch.exam_date {
            cfg.exam_date = Some(v.clone());
        }
        if let Some(ref v) = patch.preboard_date {
            cfg.preboard_date = v.clone();
        }
        if let Some(v) = patch.katex_scale {
            cfg.katex_scale = Some(v);
        }
        if let Some(v) = patch.katex_bold {
            cfg.katex_bold = Some(v);
        }
        if let Some(v) = patch.sidebar_collapsed {
            cfg.sidebar_collapsed = Some(v);
        }
        if let Some(ref v) = patch.window_controls_mode {
            cfg.window_controls_mode = Some(v.clone());
        }
        if let Some(v) = patch.auto_check_updates {
            cfg.auto_check_updates = Some(v);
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
}
