//! Anki-independent Intermediate Representation (IR) for `.apkg` imports,
//! preview inspection, duplicate policies, and final import reports.

use crate::import::anki::format::AnkiPackageFormat;
use crate::import::anki::media::MediaKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnkiDuplicatePolicy {
    /// Leave existing imported cards and their SM-2 progress untouched (default).
    #[default]
    Skip,
    /// Update existing card content/media/tags while preserving SM-2 progress.
    Update,
    /// Import as brand-new separate cards even if previously imported.
    Copy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiImportOptions {
    /// Target ECEngine subject (e.g. `"MATH"`, `"GEAS"`, `"ELECS"`, `"EST"`, `"ECT"`).
    pub subject: String,
    #[serde(default)]
    pub duplicate_policy: AnkiDuplicatePolicy,
    /// When true, imports Anki SM-2 interval/ease/reps into ECEngine's `progress` table.
    #[serde(default)]
    pub import_scheduling: bool,
    /// Optional top-level folder prefix placed above Anki's own subdeck hierarchy.
    #[serde(default)]
    pub root_folder_override: Option<String>,
}

impl Default for AnkiImportOptions {
    fn default() -> Self {
        Self {
            subject: "ELECS".to_string(),
            duplicate_policy: AnkiDuplicatePolicy::Skip,
            import_scheduling: false,
            root_folder_override: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportedField {
    pub name: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportedNote {
    pub anki_note_id: i64,
    pub anki_note_guid: String,
    pub note_type: String,
    pub is_cloze: bool,
    pub fields: Vec<ImportedField>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportedScheduling {
    pub interval_days: i64,
    pub ease_factor: f64,
    pub repetitions: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportedCard {
    pub anki_card_id: i64,
    pub anki_note_id: i64,
    pub anki_note_guid: String,
    pub card_ordinal: u32,
    pub note_type: String,
    pub template_name: String,
    pub is_cloze: bool,
    /// Full Anki deck hierarchy (`"ECE::Electronics::OpAmps"`).
    pub deck_name: String,
    /// Parent folder chain derived from deck hierarchy (`["ECE", "Electronics"]`).
    pub folder_segments: Vec<String>,
    /// Leaf deck name (`"OpAmps"`).
    pub leaf_deck_name: String,
    pub front_text: String,
    pub back_text: String,
    pub raw_front_html: String,
    pub raw_back_html: String,
    pub image_refs_front: Vec<String>,
    pub image_refs_back: Vec<String>,
    pub audio_refs_front: Vec<String>,
    pub audio_refs_back: Vec<String>,
    pub tts_directives: Vec<String>,
    pub tags: Vec<String>,
    pub fields: Vec<ImportedField>,
    pub scheduling: Option<ImportedScheduling>,
}

#[derive(Debug, Clone)]
pub struct ImportedMedia {
    pub original_filename: String,
    pub kind: MediaKind,
    pub is_static_template_media: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct ImportedDeck {
    pub full_name: String,
    pub folder_segments: Vec<String>,
    pub leaf_name: String,
    pub cards: Vec<ImportedCard>,
}

/// Complete parsed Anki package in ECEngine's intermediate representation.
pub struct ParsedAnkiPackage {
    pub format: AnkiPackageFormat,
    pub meta_version: Option<u32>,
    pub decks: Vec<ImportedDeck>,
    pub notes: Vec<ImportedNote>,
    pub media: Vec<ImportedMedia>,
    pub missing_media: Vec<String>,
    pub unsupported_features: Vec<String>,
    pub tts_directives_count: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewDeckInfo {
    pub full_name: String,
    pub folder_path: String,
    pub leaf_name: String,
    pub card_count: usize,
    pub cloze_count: usize,
    pub duplicate_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSampleCard {
    pub deck_name: String,
    pub template_name: String,
    pub is_cloze: bool,
    pub front_preview: String,
    pub back_preview: String,
    pub image_count: usize,
    pub audio_count: usize,
}

/// Summary displayed in the UI Import Preview modal before committing to SQLite.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiImportPreview {
    pub source_filename: String,
    pub format: AnkiPackageFormat,
    pub format_label: String,
    pub meta_version: Option<u32>,
    pub decks: Vec<PreviewDeckInfo>,
    pub total_notes: usize,
    pub total_cards: usize,
    pub total_cloze_cards: usize,
    pub total_duplicates: usize,
    pub image_count: usize,
    pub audio_count: usize,
    pub other_media_count: usize,
    pub static_template_media: Vec<String>,
    pub missing_media: Vec<String>,
    pub unsupported_features: Vec<String>,
    pub tts_directives_count: usize,
    pub warnings: Vec<String>,
    pub sample_cards: Vec<PreviewSampleCard>,
}

/// Final report returned after executing a transactional Anki import.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnkiImportReport {
    pub format_label: String,
    pub decks_created: usize,
    pub decks_reused: usize,
    pub folders_created: usize,
    pub total_notes: usize,
    pub imported_cards: usize,
    pub updated_cards: usize,
    pub skipped_cards: usize,
    pub media_images_saved: usize,
    pub media_audio_saved: usize,
    pub missing_media: Vec<String>,
    pub unsupported_features: Vec<String>,
    pub tts_directives_found: usize,
    pub warnings: Vec<String>,
    pub affected_topic_ids: Vec<String>,
}
