#![allow(clippy::unusual_byte_groupings)]

pub mod ai;
pub mod analytics;
pub mod config;
pub mod db;
pub mod deck_transfer;
pub mod decks;
pub mod electron_storage;
pub mod error;
pub mod export;
pub mod focus_timer;
pub mod gauntlet;
pub mod gauntlet_engine;
pub mod images;
pub mod import;
pub mod math;
pub mod math_ast;
pub mod mcq_serializer;
pub mod parser;
pub mod pdf_export;
pub mod progress;
pub mod sm2;
pub mod stats;
pub mod tos;
pub mod tts;
pub mod ui_state;
pub mod updater;
pub mod window_controls;

pub use config::ConfigStore;
pub use db::DbWorker;
pub use error::{CoreError, Result};
pub use rusqlite::Connection as DbConnection;
pub use ui_state::UiStateStore;
