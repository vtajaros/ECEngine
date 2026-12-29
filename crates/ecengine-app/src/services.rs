use ecengine_core::ai::GroqClient;
use ecengine_core::config::{default_user_data_dir, ConfigStore};
use ecengine_core::images::ImageIndex;
use ecengine_core::tts::TtsManager;
use ecengine_core::{DbWorker, UiStateStore};

#[derive(Clone)]
pub struct AppServices {
    pub db: DbWorker,
    pub config: ConfigStore,
    pub ui_state: UiStateStore,
    pub images: ImageIndex,
    pub groq: GroqClient,
    pub tts: TtsManager,
}

impl AppServices {
    pub fn init() -> Result<Self, String> {
        let user_data_dir = default_user_data_dir();
        let config = ConfigStore::new(user_data_dir.clone());
        let ui_state = UiStateStore::new(user_data_dir);
        let db_path = config.resolve_db_path();
        let db = DbWorker::open(&db_path)
            .map_err(|e| format!("Failed to open SQLite DB at {}: {e}", db_path.display()))?;
        let images = ImageIndex::new();
        let groq = GroqClient::new(config.clone());
        let tts = TtsManager::new();

        Ok(Self {
            db,
            config,
            ui_state,
            images,
            groq,
            tts,
        })
    }

    pub fn resolve_image(&self, filename: &str) -> Option<std::path::PathBuf> {
        let dir = self.config.resolve_images_path();
        self.images.resolve_safe_path(&dir, filename).ok().flatten()
    }

    pub fn resolve_audio_media(&self, filename: &str) -> Option<std::path::PathBuf> {
        let dir = self.config.resolve_audio_media_path();
        ecengine_core::import::anki::resolve_safe_audio_path(&dir, filename)
            .ok()
            .flatten()
    }
}
