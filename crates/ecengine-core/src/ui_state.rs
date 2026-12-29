use crate::electron_storage::read_electron_local_storage;
use crate::error::{CoreError, Result};
use crate::focus_timer::FocusTimerPersisted;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::NamedTempFile;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiState {
    #[serde(default)]
    pub bookmarked_ids: HashSet<String>,
    #[serde(default)]
    pub tts_enabled: bool,
    #[serde(default)]
    pub tts_piper_model_path: Option<String>,
    #[serde(default)]
    pub flashcards_include_mcq: bool,
    #[serde(default = "default_true")]
    pub learn_shuffle_questions: bool,
    #[serde(default = "default_true")]
    pub learn_shuffle_choices: bool,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    #[serde(default = "default_true")]
    pub custom_wrong_sound: bool,
    #[serde(default = "default_true")]
    pub ambient_backdrop: bool,
    #[serde(default = "default_true")]
    pub use_electron_fonts: bool,
    #[serde(default)]
    pub reduce_motion: bool,
    #[serde(default)]
    pub folder_sidebar_collapsed: bool,
    #[serde(default = "default_checklist_subject")]
    pub checklist_subject: String,
    #[serde(default = "default_bgm_volume")]
    pub bgm_volume: f32,
    #[serde(default)]
    pub checklist_reviewed: HashMap<String, bool>,
    #[serde(default)]
    pub checklist_refresher: HashMap<String, bool>,
    #[serde(default)]
    pub checklist_self_review: HashMap<String, bool>,
    #[serde(default)]
    pub focus_timer: FocusTimerPersisted,
    #[serde(default)]
    pub focus_quick_bar_enabled: bool,
    #[serde(default)]
    pub electron_migrated: bool,
}

fn default_true() -> bool {
    true
}

fn default_checklist_subject() -> String {
    "MATH".to_string()
}

fn default_bgm_volume() -> f32 {
    0.35
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            bookmarked_ids: HashSet::new(),
            tts_enabled: false,
            tts_piper_model_path: None,
            flashcards_include_mcq: false,
            learn_shuffle_questions: true,
            learn_shuffle_choices: true,
            sidebar_collapsed: false,
            sound_enabled: true,
            custom_wrong_sound: true,
            ambient_backdrop: true,
            use_electron_fonts: true,
            reduce_motion: false,
            folder_sidebar_collapsed: false,
            checklist_subject: default_checklist_subject(),
            bgm_volume: default_bgm_volume(),
            checklist_reviewed: HashMap::new(),
            checklist_refresher: HashMap::new(),
            checklist_self_review: HashMap::new(),
            focus_timer: FocusTimerPersisted::default(),
            focus_quick_bar_enabled: false,
            electron_migrated: false,
        }
    }
}

#[derive(Clone)]
pub struct UiStateStore {
    user_data_dir: PathBuf,
    state: Arc<Mutex<UiState>>,
}

impl UiStateStore {
    pub fn new(user_data_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&user_data_dir);
        let path = user_data_dir.join("ui_state.json");
        let (mut loaded, preserve_existing) = match std::fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str::<UiState>(&raw) {
                Ok(parsed) => (parsed, false),
                Err(_) => {
                    let backup = user_data_dir.join(format!(
                        "ui_state.json.corrupt.{}",
                        chrono::Utc::now().timestamp()
                    ));
                    let _ = std::fs::copy(&path, &backup);
                    (UiState::default(), false)
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (UiState::default(), false),
            Err(_) => (UiState::default(), true),
        };

        let store = Self {
            user_data_dir: user_data_dir.clone(),
            state: Arc::new(Mutex::new(loaded.clone())),
        };

        if !loaded.electron_migrated && !preserve_existing {
            if let Ok(legacy) = read_electron_local_storage(&user_data_dir) {
                if !legacy.is_empty() {
                    if let Some(raw) = legacy.get("bookmarkedIds") {
                        if let Ok(ids) = serde_json::from_str::<Vec<String>>(raw) {
                            loaded.bookmarked_ids.extend(ids);
                        }
                    }
                    if let Some(v) = legacy.get("ecengine:tts:enabled") {
                        loaded.tts_enabled = v == "true";
                    }
                    if let Some(v) = legacy.get("ecengine:tts:piperModelPath") {
                        if !v.trim().is_empty() {
                            loaded.tts_piper_model_path = Some(v.trim().to_string());
                        }
                    }
                    if let Some(v) = legacy.get("ecengine:flashcards:includeMCQ") {
                        loaded.flashcards_include_mcq = v == "true";
                    }
                    if let Some(v) = legacy.get("ecengine:sidebar-collapsed") {
                        loaded.sidebar_collapsed = v == "true";
                    }
                    if let Some(v) = legacy.get("ecengine:wrongSound:enabled") {
                        loaded.custom_wrong_sound = v != "false";
                    }
                    if let Some(raw) = legacy.get("tos_checklist_reviewed_v1") {
                        if let Ok(m) = serde_json::from_str::<HashMap<String, bool>>(raw) {
                            loaded.checklist_reviewed = m;
                        }
                    }
                    if let Some(raw) = legacy.get("tos_checklist_refresher_v1") {
                        if let Ok(m) = serde_json::from_str::<HashMap<String, bool>>(raw) {
                            loaded.checklist_refresher = m;
                        }
                    }
                    if let Some(raw) = legacy.get("tos_checklist_selfReview_v1") {
                        if let Ok(m) = serde_json::from_str::<HashMap<String, bool>>(raw) {
                            loaded.checklist_self_review = m;
                        }
                    }
                }
            }
            loaded.electron_migrated = true;
            *store.state.lock().unwrap_or_else(|e| e.into_inner()) = loaded.clone();
            let _ = store.write_atomic(&loaded);
        }

        store
    }

    pub fn path(&self) -> PathBuf {
        self.user_data_dir.join("ui_state.json")
    }

    pub fn user_data_dir(&self) -> &Path {
        &self.user_data_dir
    }

    fn write_atomic(&self, state: &UiState) -> Result<()> {
        std::fs::create_dir_all(&self.user_data_dir)?;
        let json = serde_json::to_string_pretty(state)?;
        let mut tmp = NamedTempFile::new_in(&self.user_data_dir)?;
        tmp.write_all(json.as_bytes())?;
        tmp.flush()?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.path())
            .map_err(|e| CoreError::Io(e.error))?;
        Ok(())
    }

    pub fn snapshot(&self) -> UiState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn update<F>(&self, f: F) -> Result<UiState>
    where
        F: FnOnce(&mut UiState),
    {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut next = guard.clone();
        f(&mut next);
        self.write_atomic(&next)?;
        *guard = next.clone();
        Ok(next)
    }

    pub fn toggle_bookmark(&self, card_id: &str) -> Result<bool> {
        let mut is_now_bookmarked = false;
        self.update(|s| {
            if s.bookmarked_ids.contains(card_id) {
                s.bookmarked_ids.remove(card_id);
                is_now_bookmarked = false;
            } else {
                s.bookmarked_ids.insert(card_id.to_string());
                is_now_bookmarked = true;
            }
        })?;
        Ok(is_now_bookmarked)
    }
}
