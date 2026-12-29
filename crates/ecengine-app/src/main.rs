#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(clippy::unusual_byte_groupings)]

mod anki_ui;
mod app;
mod assets;
mod audio;
mod components;
mod focus_drawer;
mod folder_panel;
mod math_editor;
mod models;
mod screens;
mod services;
mod theme;

use std::borrow::Cow;

use gpui::{px, size, AppContext, Bounds, WindowKind};
use gpui_component::Root;

use crate::app::EcEngineApp;
use crate::assets::{
    EcEngineAssets, FONT_JETBRAINS_BOLD, FONT_JETBRAINS_REGULAR, FONT_ORBITRON_BLACK,
    FONT_ORBITRON_BOLD, FONT_ORBITRON_REGULAR, FONT_RAJDHANI_BOLD, FONT_RAJDHANI_MEDIUM,
    FONT_RAJDHANI_REGULAR, FONT_RAJDHANI_SEMIBOLD,
};
use crate::components::app_window_options;

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("[ECEngine panic] {info}\n");
        eprint!("{msg}");
        let dir = ecengine_core::config::default_user_data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let log_path = dir.join("crash.log");
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
        {
            use std::io::Write as _;
            let _ = writeln!(f, "{} {msg}", chrono::Utc::now().to_rfc3339());
        }
    }));

    ecengine_core::updater::spawn_cleanup_old_binary_from_args();

    gpui_platform::application()
        .with_assets(EcEngineAssets)
        .run(|cx| {
            // Load bundled Electron font stack + New Computer Modern Math (from typst-assets) into GPUI.
            let mut fonts: Vec<Cow<'static, [u8]>> = vec![
                Cow::Borrowed(FONT_JETBRAINS_REGULAR),
                Cow::Borrowed(FONT_JETBRAINS_BOLD),
                Cow::Borrowed(FONT_ORBITRON_REGULAR),
                Cow::Borrowed(FONT_ORBITRON_BOLD),
                Cow::Borrowed(FONT_ORBITRON_BLACK),
                Cow::Borrowed(FONT_RAJDHANI_REGULAR),
                Cow::Borrowed(FONT_RAJDHANI_MEDIUM),
                Cow::Borrowed(FONT_RAJDHANI_SEMIBOLD),
                Cow::Borrowed(FONT_RAJDHANI_BOLD),
            ];
            for math_font in ecengine_core::math::bundled_math_fonts() {
                fonts.push(Cow::Borrowed(math_font));
            }
            let _ = cx.text_system().add_fonts(fonts);

            gpui_component::init(cx);
            theme::apply_theme(cx);

            let bounds = Bounds::centered(None, size(px(1360.0), px(860.0)), cx);
            let open_task = cx.open_window(
                app_window_options(
                    "ECEngine",
                    bounds,
                    size(px(960.0), px(640.0)),
                    WindowKind::Normal,
                ),
                |window, cx| {
                    let view = cx.new(|cx| EcEngineApp::new(window, cx));
                    cx.new(|cx| Root::new(view, window, cx))
                },
            );
            cx.spawn(async move |_cx| {
                if let Err(err) = open_task.await {
                    eprintln!("Failed to open ECEngine window: {err:#}");
                    std::process::exit(1);
                }
            })
            .detach();
            cx.activate(true);
        });
}
