use ecengine_core::ai::GroqClient;
use ecengine_core::config::{default_user_data_dir, ConfigStore};
use ecengine_core::images::ImageIndex;
use ecengine_core::tts::TtsManager;
use ecengine_core::DbWorker;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

pub struct AppState {
    pub db: DbWorker,
    pub config: ConfigStore,
    pub images: ImageIndex,
    pub groq: GroqClient,
    pub tts: TtsManager,
    pub zoom_index: Mutex<usize>,
    pub script_path: PathBuf,
    pub is_packaged: bool,
}

impl AppState {
    pub fn initialize(app: &AppHandle) -> Result<Self, String> {
        let user_data_dir = default_user_data_dir();
        let config = ConfigStore::new(user_data_dir);
        let db_path = config.resolve_db_path();
        let db = DbWorker::open(&db_path).map_err(|e| format!("Failed to open DB at {}: {e}", db_path.display()))?;
        let images = ImageIndex::new();
        let groq = GroqClient::new(config.clone());
        let tts = TtsManager::new();
        let zoom_index = Mutex::new(config.resolve_zoom_index());
        let script_path = resolve_tos_script_path(app);
        let is_packaged = !cfg!(debug_assertions);

        Ok(Self {
            db,
            config,
            images,
            groq,
            tts,
            zoom_index,
            script_path,
            is_packaged,
        })
    }
}

fn resolve_tos_script_path(app: &AppHandle) -> PathBuf {
    let mut candidates = Vec::new();
    if let Ok(res_dir) = app.path().resource_dir() {
        candidates.push(res_dir.join("scripts").join("classify_database_tos.py"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("scripts").join("classify_database_tos.py"));
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.join("scripts").join("classify_database_tos.py"));
        }
    }
    for p in &candidates {
        if p.exists() {
            return p.clone();
        }
    }
    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from("scripts/classify_database_tos.py"))
}
