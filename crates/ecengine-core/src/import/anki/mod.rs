//! Native Rust Anki `.apkg` import engine.

pub mod archive;
pub mod converter;
pub mod database;
pub mod format;
pub mod html;
pub mod ir;
pub mod media;
pub mod templates;

pub use converter::{import_apkg_into_db, inspect_apkg_preview, parse_apkg_to_ir};
pub use format::AnkiPackageFormat;
pub use ir::{
    AnkiDuplicatePolicy, AnkiImportOptions, AnkiImportPreview, AnkiImportReport, ImportedCard,
    ImportedDeck, ImportedField, ImportedMedia, ImportedNote, ImportedScheduling,
    ParsedAnkiPackage, PreviewDeckInfo, PreviewSampleCard,
};
pub use media::{classify_media_kind, resolve_safe_audio_path, MediaKind};
