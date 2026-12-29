use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use ecengine_core::config::{AppConfig, SettingsPatch};
use ecengine_core::decks::{
    get_bookmark_counts_by_topic, get_folders, get_formula_mastery, get_topics_with_card_counts,
    get_tos_subtopic_deck_stats, FolderRow,
};
use ecengine_core::ui_state::UiState;
use ecengine_core::updater::{
    download_and_install_update, format_bytes, open_folder_containing, parse_release_note_lines,
    select_platform_asset, ReleaseNoteLine, UpdateCheckResult, UpdateHandle, UpdateStage,
};
use gpui::{
    div, img, prelude::FluentBuilder, px, relative, rgba, size, AppContext, Bounds, Context,
    Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, Subscription, Window, WindowHandle, WindowKind,
};
use gpui_component::input::InputState;
use gpui_component::scroll::ScrollableElement;
use gpui_component::Root;

use crate::assets::APP_LOGO_PATH;
use crate::audio::{MusicRegion, SoundPlayer};
use crate::focus_drawer::{FocusDockView, FocusDrawerState, FocusDrawerView};
use crate::components::{
    ambient_glow_layer, app_window_options, handle_window_shortcuts, icon, icon_button, lab_button,
    render_app_titlebar, rich_text_block, should_show_titlebar, BackdropView, BtnVariant,
    IsolatedScrollExt,
};
use crate::models::DeckItem;
use crate::screens::analytics::AnalyticsState;
use crate::screens::dashboard::DashboardState;
use crate::screens::editor::EditorState;
use crate::screens::flashcards::FlashcardsState;
use crate::screens::gauntlet::GauntletState;
use crate::screens::looksfam::{LooksFamMode, LooksFamState};
use crate::screens::print_view::PrintViewWindow;
use crate::screens::settings::SettingsState;
use crate::screens::tos::TosState;
use crate::services::AppServices;
use crate::theme::{
    accent_glow_shadow, c, card_shadows, danger_glow_shadow, font_display, font_ui, ACCENT,
    ACCENT_TINT, BG_BUTTON_DARK, BG_CANVAS, BG_SIDEBAR, BG_SURFACE, BG_SURFACE_ALT, BORDER_ACCENT,
    BORDER_DEFAULT, BORDER_SUBTLE, DANGER, DANGER_BORDER, DANGER_TINT, FONT_MONO, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Dashboard,
    LooksFam,
    Flashcards,
    Formulas,
    Gauntlet,
    Analytics,
    Tos,
    Checklist,
    Editor,
    Settings,
}

impl NavTab {
    pub fn title_label(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::LooksFam => "LooksFam",
            Self::Flashcards => "Flashcards",
            Self::Formulas => "Formulas",
            Self::Gauntlet => "Gauntlet",
            Self::Analytics => "Analytics",
            Self::Tos => "EELE ToS",
            Self::Checklist => "Checklist",
            Self::Editor => "Add Decks",
            Self::Settings => "Settings",
        }
    }
}

pub fn default_save_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .map(|h| {
            let docs = h.join("Documents");
            if docs.is_dir() { docs } else { h }
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

pub struct EcEngineApp {
    pub services: AppServices,
    pub sound: SoundPlayer,
    pub rt: Arc<tokio::runtime::Runtime>,
    pub focus_handle: FocusHandle,

    pub nav: NavTab,
    pub pending_nav: Option<NavTab>,
    pub sidebar_collapsed: bool,
    pub folder_panel_collapsed: bool,
    pub folder_expanded: HashSet<String>,
    pub folder_sort_alpha: bool,
    /// `None` = idle, `Some(None)` = creating root folder, `Some(Some(pid))` = creating subfolder under `pid`.
    pub folder_creating_parent: Option<Option<String>>,
    pub new_folder_input: Entity<InputState>,
    pub folder_renaming_id: Option<String>,
    pub rename_folder_input: Entity<InputState>,
    pub folder_delete_confirm: Option<(String, String)>,
    /// `(folder_id, folder_name, has_parent)` for right-click context menu.
    pub folder_context_menu: Option<(String, String, bool)>,
    pub folder_focused_key: Option<String>,
    pub ui_state: UiState,
    pub config: AppConfig,

    pub decks: Vec<DeckItem>,
    pub folders: Vec<FolderRow>,
    pub formula_folders: Vec<FolderRow>,
    pub total_cards: i64,

    pub dashboard: DashboardState,
    pub looksfam: LooksFamState,
    pub flashcards: FlashcardsState,
    pub gauntlet: GauntletState,
    pub analytics: AnalyticsState,
    pub tos: TosState,
    pub editor: EditorState,
    pub settings: SettingsState,
    pub focus: FocusDrawerState,
    pub focus_drawer_view: Entity<FocusDrawerView>,
    pub focus_dock_view: Entity<FocusDockView>,
    pub _global_key_sub: Subscription,

    pub print_window: Option<WindowHandle<Root>>,
    pub lightbox_image: Option<PathBuf>,
    pub open_context_menu: Option<String>,
    pub toast: Option<(String, bool)>,
    pub toast_seq: u64,
    pub hovered_nav: Option<NavTab>,
    pub backdrop_view: Entity<BackdropView>,
    pub update_modal_info: Option<UpdateCheckResult>,
    pub update_modal_open: bool,
    pub update_handle: Option<UpdateHandle>,
    pub update_stage: UpdateStage,
    pub update_seq: u64,
    pub anki_modal: crate::anki_ui::AnkiModalState,
}

impl Focusable for EcEngineApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EcEngineApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let services = AppServices::init().expect("failed to initialize ECEngine core services");
        let ui_state = services.ui_state.snapshot();
        let config = services.config.get_config();
        let sound = SoundPlayer::new(ui_state.sound_enabled, ui_state.custom_wrong_sound);
        sound.music_set_volume(ui_state.bgm_volume);
        let rt = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("failed to build Tokio runtime"),
        );

        let focus_handle = cx.focus_handle();
        let backdrop_view = cx.new(|cx| BackdropView::new(ui_state.reduce_motion, cx));
        let new_folder_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Folder name..."));
        let rename_folder_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Rename folder..."));
        let dashboard = DashboardState::new();
        let looksfam = LooksFamState::new(window, cx);
        let flashcards = FlashcardsState::new(window, cx, ui_state.flashcards_include_mcq);
        let gauntlet = GauntletState::new();
        let analytics = AnalyticsState::new(window, cx);
        let tos = TosState::new(window, cx);
        let editor = EditorState::new(window, cx);
        let settings = SettingsState::new(&services, &config, &ui_state, window, cx);
        let focus = FocusDrawerState::new(ui_state.focus_timer.clone(), window, cx);
        let weak_self = cx.weak_entity();
        let focus_drawer_view = cx.new(|_| FocusDrawerView::new(weak_self.clone()));
        let focus_dock_view = cx.new(|_| FocusDockView::new(weak_self));
        // Window-level keystroke observer so Ctrl+T (Cmd+T) and Esc work globally from ANY screen
        // even before clicking inside the window or when focus is inside an input/button.
        let global_key_sub = cx.observe_keystrokes(|this, ev, _window, cx| {
            let ks = &ev.keystroke;
            if (ks.modifiers.control || ks.modifiers.platform)
                && !ks.modifiers.alt
                && !ks.modifiers.shift
                && ks.key.eq_ignore_ascii_case("t")
            {
                this.focus_toggle_drawer(cx);
            } else if ks.key == "escape"
                && !ks.modifiers.control
                && !ks.modifiers.alt
                && !ks.modifiers.platform
                && this.focus.open
            {
                this.focus_close_drawer(cx);
            }
        });

        let mut app = Self {
            services,
            sound,
            rt,
            focus_handle,
            nav: NavTab::Dashboard,
            pending_nav: None,
            sidebar_collapsed: ui_state.sidebar_collapsed,
            folder_panel_collapsed: ui_state.folder_sidebar_collapsed,
            folder_expanded: HashSet::new(),
            folder_sort_alpha: false,
            folder_creating_parent: None,
            new_folder_input,
            folder_renaming_id: None,
            rename_folder_input,
            folder_delete_confirm: None,
            folder_context_menu: None,
            folder_focused_key: None,
            ui_state,
            config,
            decks: Vec::new(),
            folders: Vec::new(),
            formula_folders: Vec::new(),
            total_cards: 0,
            dashboard,
            looksfam,
            flashcards,
            gauntlet,
            analytics,
            tos,
            editor,
            settings,
            focus,
            focus_drawer_view,
            focus_dock_view,
            _global_key_sub: global_key_sub,
            print_window: None,
            lightbox_image: None,
            open_context_menu: None,
            toast: None,
            toast_seq: 0,
            hovered_nav: None,
            backdrop_view,
            update_modal_info: None,
            update_modal_open: false,
            update_handle: None,
            update_stage: UpdateStage::Idle,
            update_seq: 0,
            anki_modal: crate::anki_ui::AnkiModalState::default(),
        };
        crate::theme::apply_font_preset(cx, app.ui_state.use_electron_fonts);
        window.focus(&app.focus_handle, cx);
        crate::components::set_math_display_prefs(
            app.config.effective_katex_scale(),
            app.config.effective_katex_bold(),
        );
        if !app.config.source_tags_initialized {
            if let Ok(db_tags) = app
                .services
                .db
                .call_blocking(|conn| ecengine_core::db::list_distinct_deck_tags(conn))
            {
                if let Ok(updated) = app
                    .services
                    .config
                    .seed_source_tags_if_uninitialized(db_tags)
                {
                    app.config = updated;
                }
            }
        }
        app.reload_library();
        app.dashboard_refresh();
        app.editor_mark_clean(cx);
        // Startup auto-update check (respects config.auto_check_updates, off UI thread)
        if app.config.auto_check_updates.unwrap_or(true) {
            let rt = app.rt.clone();
            let current = env!("CARGO_PKG_VERSION").to_string();
            cx.spawn(async move |entity, cx| {
                let res = rt
                    .spawn(async move {
                        ecengine_core::updater::check_for_update(&current, true).await
                    })
                    .await;
                let _ = entity.update(cx, |app, cx| {
                    if let Ok(info) = res {
                        if info.error.is_none() {
                            let ver = info
                                .latest_version
                                .clone()
                                .unwrap_or_else(|| "latest".into());
                            app.settings.update_release_url = if info.update_available {
                                info.release_url.clone()
                            } else {
                                None
                            };
                            if info.update_available {
                                app.settings.update_status =
                                    Some(format!("Update available: v{ver}"));
                                let skipped = app
                                    .config
                                    .skipped_update_version
                                    .as_deref()
                                    .is_some_and(|s| s == ver);
                                app.update_modal_info = Some(info);
                                if !skipped {
                                    app.update_stage = UpdateStage::Idle;
                                    app.update_modal_open = true;
                                }
                            } else {
                                app.settings.update_status = Some(format!("Up to date (v{ver})"));
                                app.update_modal_info = None;
                            }
                            cx.notify();
                        }
                    }
                });
            })
            .detach();
        }
        // Load available OS TTS voices off the UI thread so startup never blocks
        {
            let rt = app.rt.clone();
            cx.spawn(async move |entity, cx| {
                if let Ok(voices) = rt
                    .spawn_blocking(ecengine_core::tts::list_available_voices)
                    .await
                {
                    let _ = entity.update(cx, |app, cx| {
                        app.settings.available_voices = voices;
                        cx.notify();
                    });
                }
            })
            .detach();
        }
        // Lightweight 1-second tick for live Dashboard Exam Countdown & Focus Timer / Pomodoro
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                let alive = entity.update(cx, |app, cx| {
                    app.focus_tick_one_sec(cx);
                    if app.nav == NavTab::Dashboard
                        && (app.config.exam_date.is_some() || app.config.preboard_date.is_some())
                    {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        if let Ok(tab) = std::env::var("ECENGINE_START_TAB") {
            match tab.to_ascii_lowercase().as_str() {
                "looksfam" => app.perform_switch_nav(NavTab::LooksFam, cx),
                "flashcards" => app.perform_switch_nav(NavTab::Flashcards, cx),
                "formulas" => app.perform_switch_nav(NavTab::Formulas, cx),
                "gauntlet" => app.perform_switch_nav(NavTab::Gauntlet, cx),
                "analytics" => app.perform_switch_nav(NavTab::Analytics, cx),
                "tos" => app.perform_switch_nav(NavTab::Tos, cx),
                "checklist" => app.perform_switch_nav(NavTab::Checklist, cx),
                "editor" => app.perform_switch_nav(NavTab::Editor, cx),
                "editor-math" => {
                    app.perform_switch_nav(NavTab::Editor, cx);
                    if let Some(d) = app
                        .decks
                        .iter()
                        .find(|d| d.types.iter().any(|t| t == "formula"))
                        .or_else(|| app.decks.first())
                        .cloned()
                    {
                        app.editor_load_deck(&d.id, window, cx);
                        app.editor.math_keypad_open = true;
                        app.editor.math_show_latex = true;
                    }
                }
                "focus-timer" => {
                    app.focus.open = true;
                }
                "anki-import" => {
                    app.perform_switch_nav(NavTab::Flashcards, cx);
                    if let Ok(apkg) = std::env::var("ECENGINE_DEMO_APKG") {
                        let p = PathBuf::from(apkg);
                        if p.is_file() {
                            if let Ok(preview) = app
                                .services
                                .db
                                .call_blocking({
                                    let p = p.clone();
                                    move |conn| ecengine_core::import::anki::inspect_apkg_preview(&p, conn)
                                })
                            {
                                app.anki_modal.open = true;
                                app.anki_modal.source_path = Some(p);
                                app.anki_modal.selected_subject = "EST".into();
                                app.anki_modal.preview = Some(preview);
                            }
                        }
                    }
                }
                "settings" => app.perform_switch_nav(NavTab::Settings, cx),
                "printview" => {
                    app.perform_switch_nav(NavTab::LooksFam, cx);
                    if let Some(d) = app
                        .decks
                        .iter()
                        .find(|d| d.name.eq_ignore_ascii_case("AM and FM Modulation"))
                        .or_else(|| app.decks.first())
                        .cloned()
                    {
                        app.export_deck_pdf(&d.id, &d.name, cx);
                    }
                }
                _ => {}
            }
        }
        app
    }

    pub fn reload_library(&mut self) {
        self.ui_state = self.services.ui_state.snapshot();
        self.config = self.services.config.get_config();
        let bookmarked: Vec<String> = self.ui_state.bookmarked_ids.iter().cloned().collect();

        let res = self.services.db.call_blocking(move |conn| {
            let topics = get_topics_with_card_counts(conn)?;
            let mastery_rows = get_formula_mastery(conn).unwrap_or_default();
            let bookmarks = get_bookmark_counts_by_topic(conn, &bookmarked).unwrap_or_default();
            let folders = get_folders(conn, "study").unwrap_or_default();
            let formula_folders = get_folders(conn, "formula").unwrap_or_default();
            let tos_stats = get_tos_subtopic_deck_stats(conn, &bookmarked).unwrap_or_default();
            Ok((
                topics,
                mastery_rows,
                bookmarks,
                folders,
                formula_folders,
                tos_stats,
            ))
        });

        if let Ok((topics, mastery_rows, bookmarks, folders, formula_folders, tos_stats)) = res {
            let mastery_map: HashMap<String, f64> = mastery_rows
                .into_iter()
                .filter_map(|m| m.mastery.map(|v| (m.topic_id, v)))
                .collect();
            self.decks = topics
                .into_iter()
                .map(|r| {
                    let m = mastery_map.get(&r.id).copied().unwrap_or(0.0);
                    let b = bookmarks.get(&r.id).copied().unwrap_or(0);
                    DeckItem::from_row(r, m, b)
                })
                .collect();
            self.total_cards = self.decks.iter().map(|d| d.card_count).sum();
            self.folders = folders;
            self.formula_folders = formula_folders;
            self.looksfam.tos_stats = tos_stats;
        }
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.toast_seq = self.toast_seq.wrapping_add(1);
        let seq = self.toast_seq;
        self.toast = Some((msg.into(), is_error));
        cx.notify();

        // Auto-dismiss after 3 seconds (unless superseded by a newer toast)
        cx.spawn(async move |entity, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(3))
                .await;
            let _ = entity.update(cx, |app, cx| {
                if app.toast_seq == seq {
                    app.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn toggle_bookmark(&mut self, card_id: &str, cx: &mut Context<Self>) {
        if let Ok(bookmarked) = self.services.ui_state.toggle_bookmark(card_id) {
            self.ui_state = self.services.ui_state.snapshot();
            self.set_toast(
                if bookmarked {
                    "Bookmarked card"
                } else {
                    "Removed bookmark"
                },
                false,
                cx,
            );
            self.reload_library();
        }
    }

    pub fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        let collapsed = self.sidebar_collapsed;
        if let Ok(updated) = self
            .services
            .ui_state
            .update(|s| s.sidebar_collapsed = collapsed)
        {
            self.ui_state = updated;
        }
        self.focus_dock_view.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    pub fn speak_text(&self, text: String, cx: &mut Context<Self>) {
        let model = self.ui_state.tts_piper_model_path.clone();
        let tts = self.services.tts.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |_this, _cx| {
            let _ = rt
                .spawn(async move {
                    tts.speak(&text, model.as_deref(), Some(1.0), || {}).await;
                })
                .await;
        })
        .detach();
    }

    /// Returns true if the user currently has an active study session (used for sidebar auto-collapse).
    pub(crate) fn has_active_study_session(&self) -> bool {
        match self.nav {
            NavTab::LooksFam => {
                matches!(self.looksfam.mode, LooksFamMode::Learn(_) | LooksFamMode::Test(_))
            }
            NavTab::Flashcards | NavTab::Formulas => self.flashcards.session.is_some(),
            NavTab::Gauntlet => self.gauntlet_is_active_run(),
            _ => false,
        }
    }

    /// Returns true if leaving the current tab must be guarded by `LeaveConfirmModal`
    /// (active study session or unsaved deck editor changes).
    fn has_active_session(&self, cx: &Context<Self>) -> bool {
        self.has_active_study_session() || (self.nav == NavTab::Editor && self.editor_is_dirty(cx))
    }

    fn abort_active_session(&mut self) {
        self.services.tts.kill_all();
        self.sound.stop_media();
        if self.nav == NavTab::Editor {
            self.editor.pending_reset_new = true;
        }
        self.looksfam.mode = LooksFamMode::Browser;
        self.flashcards.session = None;
        self.gauntlet_abort_run();
        self.reload_library();
    }

    fn perform_switch_nav(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        self.services.tts.kill_all();
        self.sound.stop_media();
        if self.nav == NavTab::Gauntlet && tab != NavTab::Gauntlet {
            if self.gauntlet_is_active_run() {
                self.gauntlet_abort_run();
            } else {
                self.sound.music_stop();
            }
        }
        if self.nav == NavTab::Editor && tab != NavTab::Editor && self.editor.edit_deck_id.is_some()
        {
            self.editor.pending_reset_new = true;
        }
        self.pending_nav = None;
        self.nav = tab;
        self.toast = None;
        match tab {
            NavTab::Dashboard => self.dashboard_refresh(),
            NavTab::Formulas => {
                self.flashcards.formulas_mode = true;
                self.flashcards.session = None;
            }
            NavTab::Flashcards => {
                self.flashcards.formulas_mode = false;
                self.flashcards.session = None;
            }
            NavTab::Gauntlet => {
                self.gauntlet_refresh();
                self.sound.music_set_region(MusicRegion::Stealth);
            }
            NavTab::Analytics => self.analytics_refresh(),
            _ => {}
        }
        cx.notify();
    }

    pub fn switch_nav(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        if self.nav == tab {
            if tab == NavTab::Editor && self.editor.edit_deck_id.is_some() {
                if self.editor_is_dirty(cx) {
                    self.pending_nav = Some(NavTab::Editor);
                } else {
                    self.editor.pending_reset_new = true;
                }
                cx.notify();
            }
            return;
        }
        if self.has_active_session(cx) {
            self.pending_nav = Some(tab);
            cx.notify();
            return;
        }
        self.perform_switch_nav(tab, cx);
    }

    /// Opens a native floating child window (`WindowKind::Floating`, 900×800) titled
    /// `Test Paper View — <Deck Name>` matching Electron's PrintView & Hyprland rules.
    pub fn export_deck_pdf(&mut self, deck_id: &str, deck_name: &str, cx: &mut Context<Self>) {
        // Close any existing Test Paper View window so clicking a different deck always opens fresh.
        if let Some(existing) = self.print_window.take() {
            let _ = existing.update(cx, |_, window, _| {
                window.remove_window();
            });
        }

        let services = self.services.clone();
        let did = deck_id.to_string();
        let dname = deck_name.to_string();
        let win_title = format!("Test Paper View — {deck_name}");
        let bounds = Bounds::centered(None, size(px(1160.0), px(860.0)), cx);

        let open_task = cx.open_window(
            app_window_options(
                win_title,
                bounds,
                size(px(680.0), px(540.0)),
                WindowKind::Floating,
            ),
            move |window, cx| {
                let view = cx.new(|cx| PrintViewWindow::new(services, did, dname, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            },
        );

        cx.spawn(async move |this, cx| {
            match open_task.await {
                Ok(handle) => {
                    let _ = this.update(cx, |app, _cx| {
                        app.print_window = Some(handle);
                    });
                }
                Err(err) => {
                    let _ = this.update(cx, |app, cx| {
                        app.set_toast(format!("Failed to open Test Paper View: {err}"), true, cx);
                    });
                }
            }
        })
        .detach();
    }

    fn is_text_input_focused(&self, window: &Window, cx: &Context<Self>) -> bool {
        let single_inputs = [
            &self.new_folder_input,
            &self.rename_folder_input,
            &self.focus.custom_label_input,
            &self.focus.quick_input,
            &self.looksfam.search_input,
            &self.looksfam.learn_custom_count_input,
            &self.looksfam.test_custom_count_input,
            &self.flashcards.search_input,
            &self.analytics.tos_search_input,
            &self.analytics.inspector_search_input,
            &self.analytics.card_search_input,
            &self.tos.search_input,
            &self.editor.title_input,
            &self.editor.desc_input,
            &self.editor.custom_tag_input,
            &self.editor.choice_inputs[0],
            &self.editor.choice_inputs[1],
            &self.editor.choice_inputs[2],
            &self.editor.choice_inputs[3],
            &self.editor.latex_input,
            &self.settings.api_key_input,
            &self.settings.exam_date_input,
            &self.settings.preboard_date_input,
            &self.settings.subj_math_input,
            &self.settings.subj_geas_input,
            &self.settings.subj_elecs_input,
            &self.settings.subj_est_input,
            &self.settings.subj_ect_input,
            &self.settings.new_subject_input,
            &self.settings.new_source_tag_input,
            &self.settings.profile_name_input,
            &self.settings.export_search_input,
        ];
        if single_inputs
            .iter()
            .any(|inp| inp.read(cx).focus_handle(cx).is_focused(window))
        {
            return true;
        }
        let multi_inputs = [
            &self.editor.paste_textarea,
            &self.editor.question_input,
            &self.editor.front_input,
            &self.editor.back_input,
            &self.editor.explanation_input,
        ];
        multi_inputs
            .iter()
            .any(|inp| inp.read(cx).focus_handle(cx).is_focused(window))
            || self.editor.is_any_math_focused(window)
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if handle_window_shortcuts(event, window) {
            cx.notify();
            return;
        }
        let key = event.keystroke.key.as_str();

        // Editor markdown formatting shortcuts: Ctrl+B, Ctrl+I, Ctrl+U
        if self.nav == NavTab::Editor
            && (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
            && !event.keystroke.modifiers.alt
        {
            let snippet = match key {
                "b" | "B" => Some("**bold**"),
                "i" | "I" => Some("*italic*"),
                "u" | "U" => Some("__underline__"),
                _ => None,
            };
            if let Some(tok) = snippet {
                let targets = [
                    &self.editor.question_input,
                    &self.editor.front_input,
                    &self.editor.back_input,
                    &self.editor.explanation_input,
                ];
                for inp in targets {
                    if inp.read(cx).focus_handle(cx).is_focused(window) {
                        inp.update(cx, |state, cx| {
                            let cur = state.value().to_string();
                            state.set_value(format!("{cur}{tok}"), window, cx);
                        });
                        cx.notify();
                        return;
                    }
                }
            }
            return;
        }

        if event.keystroke.modifiers.control
            || event.keystroke.modifiers.alt
            || event.keystroke.modifiers.platform
        {
            return;
        }

        // Editor Tab indent (4 spaces) when focused in a card textarea
        if self.nav == NavTab::Editor && key == "tab" {
            let targets = [
                &self.editor.question_input,
                &self.editor.front_input,
                &self.editor.back_input,
                &self.editor.explanation_input,
            ];
            for inp in targets {
                if inp.read(cx).focus_handle(cx).is_focused(window) {
                    inp.update(cx, |state, cx| {
                        let cur = state.value().to_string();
                        state.set_value(format!("{cur}    "), window, cx);
                    });
                    cx.notify();
                    return;
                }
            }
        }

        if key == "escape" {
            if self.lightbox_image.is_some() {
                self.lightbox_image = None;
                cx.notify();
                return;
            }
            if self.pending_nav.is_some() {
                self.pending_nav = None;
                cx.notify();
                return;
            }
            if self.anki_modal.open {
                if !self.anki_modal.importing {
                    self.anki_modal.reset();
                    cx.notify();
                }
                return;
            }
            if self.update_modal_open {
                if !self.is_update_busy() {
                    self.update_modal_open = false;
                    cx.notify();
                }
                return;
            }
            if self.focus.open {
                self.focus_close_drawer(cx);
                return;
            }
            if self.open_context_menu.is_some() {
                self.open_context_menu = None;
                cx.notify();
                return;
            }
            if self.editor.show_formatting_guide {
                self.editor.show_formatting_guide = false;
                cx.notify();
                return;
            }
            if self.editor.paste_modal.is_some() {
                self.editor.paste_modal = None;
                cx.notify();
                return;
            }
            if self.folder_context_menu.is_some()
                || self.folder_creating_parent.is_some()
                || self.folder_renaming_id.is_some()
                || self.folder_delete_confirm.is_some()
            {
                self.folder_context_menu = None;
                self.folder_creating_parent = None;
                self.folder_renaming_id = None;
                self.folder_delete_confirm = None;
                cx.notify();
                return;
            }
        }

        // Inline folder create / rename Enter commit even when folder input is focused
        if key == "enter" {
            if self.folder_creating_parent.is_some()
                && self
                    .new_folder_input
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
            {
                self.commit_create_folder(window, cx);
                return;
            }
            if self.folder_renaming_id.is_some()
                && self
                    .rename_folder_input
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
            {
                self.commit_rename_folder(window, cx);
                return;
            }
        }

        // Block study hotkeys whenever any top-level modal or overlay is active
        if self.pending_nav.is_some()
            || self.update_modal_open
            || self.anki_modal.open
            || self.lightbox_image.is_some()
            || self.focus.open
        {
            return;
        }

        if self.is_text_input_focused(window, cx) {
            return;
        }

        match self.nav {
            NavTab::LooksFam => self.looksfam_handle_key(key, cx),
            NavTab::Flashcards | NavTab::Formulas => self.flashcards_handle_key(key, cx),
            NavTab::Gauntlet => self.gauntlet_handle_key(key, cx),
            _ => {}
        }
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let collapsed = self.sidebar_collapsed || self.has_active_study_session();
        self.focus_dock_view
            .update(cx, |dv, cx| dv.sync_collapsed(collapsed, cx));
        let width = if collapsed { px(64.0) } else { px(220.0) };

        let mcq_count = self.decks.iter().filter(|d| d.has_mcq()).count();
        let fc_count = self
            .decks
            .iter()
            .filter(|d| d.has_flashcard_or_formula() && !d.is_formula_only())
            .count();
        let formula_count = self
            .decks
            .iter()
            .filter(|d| d.types.iter().any(|t| t == "formula"))
            .count();

        let nav_item = |id: &'static str,
                        tab: NavTab,
                        label: &'static str,
                        icon_name: &'static str,
                        count: Option<usize>,
                        cx: &mut Context<Self>| {
            let active = self.nav == tab;
            let text_col = if active { c(ACCENT) } else { c(TEXT_MUTED) };
            let bg = if active {
                c(ACCENT_TINT)
            } else {
                rgba(0x000000_00).into()
            };

            let mut row = div()
                .id(id)
                .relative()
                .flex()
                .items_center()
                .justify_between()
                .h(px(36.0))
                .px(if collapsed { px(0.0) } else { px(12.0) })
                .rounded(px(8.0))
                .bg(bg)
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(if active {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_SURFACE_ALT)
                    })
                    .text_color(c(TEXT_PRIMARY))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.switch_nav(tab, cx);
                }));

            if active {
                row = row.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(6.0))
                        .bottom(px(6.0))
                        .w(px(3.0))
                        .rounded_r(px(3.0))
                        .bg(c(ACCENT))
                        .shadow(accent_glow_shadow()),
                );
            }

            if collapsed {
                let is_hovered = self.hovered_nav == Some(tab);
                row = row
                    .justify_center()
                    .on_hover(cx.listener(move |this, hovering: &bool, _, cx| {
                        if *hovering {
                            this.hovered_nav = Some(tab);
                        } else if this.hovered_nav == Some(tab) {
                            this.hovered_nav = None;
                        }
                        cx.notify();
                    }))
                    .child(icon(icon_name, 17.0, text_col))
                    .when(is_hovered, |this| {
                        this.child(
                            div()
                                .absolute()
                                .left(px(52.0))
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(c(BG_SURFACE))
                                .border_1()
                                .border_color(c(BORDER_ACCENT))
                                .shadow(card_shadows())
                                .font_family(font_ui())
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .whitespace_nowrap()
                                .child(label),
                        )
                    });
            } else {
                let left = div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(icon(icon_name, 16.0, text_col))
                    .child(
                        div()
                            .font_family(font_ui())
                            .text_size(px(14.5))
                            .font_weight(if active {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if active {
                                c(TEXT_PRIMARY)
                            } else {
                                c(TEXT_SECONDARY)
                            })
                            .child(label),
                    );
                row = row.child(left);
                if let Some(n) = count {
                    row = row.child(
                        div()
                            .px(px(6.0))
                            .py(px(1.5))
                            .rounded(px(5.0))
                            .bg(if active {
                                c(ACCENT_TINT)
                            } else {
                                c(BG_BUTTON_DARK)
                            })
                            .border_1()
                            .border_color(if active {
                                c(BORDER_ACCENT)
                            } else {
                                c(BORDER_SUBTLE)
                            })
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(if active { c(ACCENT) } else { c(TEXT_MUTED) })
                            .child(n.to_string()),
                    );
                }
            }

            row
        };

        let header = if collapsed {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.0))
                .pb(px(12.0))
                .border_b_1()
                .border_color(c(BORDER_SUBTLE))
                .child(
                    img(APP_LOGO_PATH)
                        .size(px(28.0))
                        .rounded(px(7.0))
                        .object_fit(ObjectFit::Contain),
                )
                .child(icon_button(
                    "toggle-sidebar-btn",
                    "panel-left",
                    false,
                    c(ACCENT),
                    cx.listener(|this, _, _, cx| this.toggle_sidebar(cx)),
                ))
        } else {
            div()
                .flex()
                .items_center()
                .justify_between()
                .pb(px(12.0))
                .border_b_1()
                .border_color(c(BORDER_SUBTLE))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            img(APP_LOGO_PATH)
                                .size(px(28.0))
                                .rounded(px(7.0))
                                .object_fit(ObjectFit::Contain),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .font_family(font_display())
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::BOLD)
                                        .child(div().text_color(c(ACCENT)).child("ECE"))
                                        .child(div().text_color(c(TEXT_PRIMARY)).child("ngine")),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_MUTED))
                                        .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                                ),
                        ),
                )
                .child(icon_button(
                    "toggle-sidebar-btn",
                    "panel-left",
                    false,
                    c(ACCENT),
                    cx.listener(|this, _, _, cx| this.toggle_sidebar(cx)),
                ))
        };

        let footer = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .pt(px(10.0))
            .border_t_1()
            .border_color(c(BORDER_SUBTLE))
            .child(self.focus_dock_view.clone())
            .child(nav_item(
                "nav-settings",
                NavTab::Settings,
                "Settings",
                "settings",
                None,
                cx,
            ))
            .when(!collapsed, |this| {
                this.child(
                    div()
                        .px(px(10.0))
                        .pt(px(4.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.0))
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child(format!("{} decks", self.decks.len()))
                        .child(format!("{} cards", self.total_cards)),
                )
            });

        div()
            .flex()
            .flex_col()
            .w(width)
            .h_full()
            .flex_shrink_0()
            .bg(c(BG_SIDEBAR))
            .border_r_1()
            .border_color(c(BORDER_SUBTLE))
            .px(px(12.0))
            .py(px(14.0))
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .flex_1()
                    .min_h_0()
                    .child(header)
                    .child(
                        div()
                            .id("sidebar-nav-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(nav_item(
                                "nav-dashboard",
                                NavTab::Dashboard,
                                "Dashboard",
                                "home",
                                None,
                                cx,
                            ))
                            .when(!self.config.is_tab_disabled("looksfam"), |d| {
                                d.child(nav_item(
                                    "nav-looksfam",
                                    NavTab::LooksFam,
                                    "LooksFam",
                                    "brain",
                                    Some(mcq_count),
                                    cx,
                                ))
                            })
                            .when(!self.config.is_tab_disabled("flashcards"), |d| {
                                d.child(nav_item(
                                    "nav-flashcards",
                                    NavTab::Flashcards,
                                    "Flashcards",
                                    "layers",
                                    Some(fc_count),
                                    cx,
                                ))
                            })
                            .when(!self.config.is_tab_disabled("formulas"), |d| {
                                d.child(nav_item(
                                    "nav-formulas",
                                    NavTab::Formulas,
                                    "Formulas",
                                    "sigma",
                                    Some(formula_count),
                                    cx,
                                ))
                            })
                            .when(!self.config.is_tab_disabled("gauntlet"), |d| {
                                d.child(nav_item(
                                    "nav-gauntlet",
                                    NavTab::Gauntlet,
                                    "Gauntlet",
                                    "flame",
                                    None,
                                    cx,
                                ))
                            })
                            .when(!self.config.is_tab_disabled("analytics"), |d| {
                                d.child(nav_item(
                                    "nav-analytics",
                                    NavTab::Analytics,
                                    "Analytics",
                                    "bar-chart",
                                    None,
                                    cx,
                                ))
                            })
                            .when(!self.config.is_tab_disabled("tos"), |d| {
                                d.child(nav_item(
                                    "nav-tos",
                                    NavTab::Tos,
                                    "EELE ToS",
                                    "book-open",
                                    None,
                                    cx,
                                ))
                            })
                            .when(!self.config.is_tab_disabled("checklist"), |d| {
                                d.child(nav_item(
                                    "nav-checklist",
                                    NavTab::Checklist,
                                    "Checklist",
                                    "check-square",
                                    None,
                                    cx,
                                ))
                            })
                            .when(!self.config.is_tab_disabled("editor"), |d| {
                                d.child(nav_item(
                                    "nav-editor",
                                    NavTab::Editor,
                                    "Add Decks",
                                    "edit",
                                    None,
                                    cx,
                                ))
                            }),
                    ),
            )
            .child(footer)
    }

    /// Electron `LeaveConfirmModal.tsx` parity: guards active study sessions
    /// from accidental tab-switching and resets session state cleanly on confirm.
    fn render_leave_confirm_modal(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let target_tab = self.pending_nav?;
        let is_editor = self.nav == NavTab::Editor;
        let modal_title = if is_editor {
            "DISCARD UNSAVED CHANGES?"
        } else {
            "ABORT SESSION?"
        };
        let confirm_label = if is_editor {
            "DISCARD & LEAVE"
        } else {
            "LEAVE SESSION"
        };
        let stay_label = if is_editor {
            "KEEP EDITING"
        } else {
            "KEEP STUDYING"
        };
        let session_label = match self.nav {
            NavTab::LooksFam => match self.looksfam.mode {
                LooksFamMode::Test(_) => "You have an active Test Mode exam in progress. Leaving now will discard your unsubmitted answers. Are you sure you want to exit?",
                _ => "You have an active Learn Mode session in progress. Leaving now will exit this round. Are you sure you want to leave?",
            },
            NavTab::Flashcards | NavTab::Formulas => {
                "You have an active SM-2 flashcard drill in progress. Leaving now will end your current review session. Are you sure you want to exit?"
            }
            NavTab::Gauntlet => {
                "You have an active Gauntlet run in progress. Leaving now will abandon this run without saving your score. Are you sure you want to exit?"
            }
            NavTab::Editor => {
                "You have unsaved changes in the Deck Editor. Leaving now will discard your edits. Are you sure you want to exit?"
            }
            _ => "You have an active study session. Leaving now will end your current progress. Are you sure you want to exit?",
        };

        Some(
            div()
                .id("leave-confirm-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000_CC))
                .flex()
                .items_center()
                .justify_center()
                .p(px(28.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.pending_nav = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("leave-confirm-card")
                        .w(px(440.0))
                        .rounded(px(14.0))
                        .bg(c(0x111111_FF))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .shadow(card_shadows())
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        // Crimson top accent bar matching Electron LeaveConfirmModal
                        .child(div().w_full().h(px(3.0)).bg(c(DANGER)))
                        .child(
                            div()
                                .p(px(28.0))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(16.0))
                                .child(
                                    div()
                                        .size(px(58.0))
                                        .rounded_full()
                                        .bg(c(DANGER_TINT))
                                        .border_1()
                                        .border_color(c(DANGER_BORDER))
                                        .shadow(danger_glow_shadow())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon("alert-triangle", 26.0, c(DANGER))),
                                )
                                .child(
                                    div()
                                        .text_size(px(17.5))
                                        .font_family(font_display())
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .text_center()
                                        .child(modal_title),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .font_family(font_ui())
                                        .text_size(px(14.5))
                                        .text_color(c(TEXT_SECONDARY))
                                        .text_center()
                                        .child(session_label),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .pt(px(8.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .id("leave-confirm-yes")
                                                .w_full()
                                                .py(px(11.0))
                                                .rounded(px(8.0))
                                                .bg(c(DANGER))
                                                .shadow(danger_glow_shadow())
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .font_family(font_ui())
                                                .text_size(px(14.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c(0xFFFFFF_FF))
                                                .cursor_pointer()
                                                .hover(|s| s.opacity(0.90))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.abort_active_session();
                                                    this.perform_switch_nav(target_tab, cx);
                                                }))
                                                .child(confirm_label),
                                        )
                                        .child(
                                            div().w_full().child(lab_button(
                                                "leave-confirm-no",
                                                stay_label,
                                                None,
                                                BtnVariant::Secondary,
                                                cx.listener(|this, _, _, cx| {
                                                    this.pending_nav = None;
                                                    cx.notify();
                                                }),
                                            )),
                                        ),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_lightbox(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let path = self.lightbox_image.clone()?;
        Some(
            div()
                .id("image-lightbox-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000_CC))
                .flex()
                .items_center()
                .justify_center()
                .p(px(36.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.lightbox_image = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("image-lightbox-card")
                        .w_full()
                        .max_w(px(1000.0))
                        .max_h(px(800.0))
                        .rounded(px(14.0))
                        .bg(c(BG_SURFACE))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .shadow(card_shadows())
                        .overflow_hidden()
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(16.0))
                                .py(px(10.0))
                                .border_b_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_SECONDARY))
                                        .child("Diagram / Solution Preview · Scroll to inspect · Click backdrop or Esc to close"),
                                )
                                .child(icon_button(
                                    "image-lightbox-close",
                                    "x",
                                    false,
                                    c(TEXT_PRIMARY),
                                    cx.listener(|this, _, _, cx| {
                                        this.lightbox_image = None;
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scrollbar()
                                .p(px(16.0))
                                .flex()
                                .justify_center()
                                .child(crate::components::lightbox_image_view(path, 940.0)),
                        ),
                )
                .into_any_element(),
        )
    }

    pub fn is_update_busy(&self) -> bool {
        matches!(
            self.update_stage,
            UpdateStage::Downloading { .. }
                | UpdateStage::Verifying
                | UpdateStage::Installing
                | UpdateStage::Restarting
        )
    }

    pub fn open_update_modal(&mut self, info: UpdateCheckResult, cx: &mut Context<Self>) {
        self.update_modal_info = Some(info);
        if !self.is_update_busy() {
            self.update_stage = UpdateStage::Idle;
        }
        self.update_modal_open = true;
        cx.notify();
    }

    pub fn start_self_update(&mut self, cx: &mut Context<Self>) {
        if self.is_update_busy() {
            return;
        }
        let Some(info) = self.update_modal_info.clone() else {
            return;
        };
        self.update_seq = self.update_seq.wrapping_add(1);
        let seq = self.update_seq;
        let handle = UpdateHandle::new();
        self.update_handle = Some(handle.clone());
        self.update_stage = UpdateStage::Downloading {
            asset_name: info
                .latest_version
                .as_deref()
                .and_then(|v| select_platform_asset(&info.assets, v))
                .map(|a| a.name.clone())
                .unwrap_or_else(|| "release asset".into()),
            downloaded: 0,
            total: None,
        };
        cx.notify();

        let rt = self.rt.clone();
        let poll_handle = handle.clone();
        // Progress poller updates the modal smoothly while download/verify/install runs
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                let st = poll_handle.stage();
                let done = matches!(
                    st,
                    UpdateStage::DownloadedToFolder { .. }
                        | UpdateStage::Cancelled
                        | UpdateStage::Failed(_)
                        | UpdateStage::Restarting
                );
                let keep_polling = entity
                    .update(cx, |app, cx| {
                        if app.update_seq != seq {
                            return false;
                        }
                        app.update_stage = st.clone();
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep_polling || done {
                    break;
                }
            }
        })
        .detach();

        cx.spawn(async move |entity, cx| {
            let task_handle = handle.clone();
            let res = rt
                .spawn(async move { download_and_install_update(info, task_handle).await })
                .await;
            let _ = entity.update(cx, |app, cx| {
                if app.update_seq != seq {
                    return;
                }
                app.update_handle = None;
                match res {
                    Ok(Ok(true)) => {
                        handle.set_stage(UpdateStage::Restarting);
                        app.update_stage = UpdateStage::Restarting;
                        cx.notify();
                        cx.quit();
                    }
                    Ok(Ok(false)) => {
                        app.update_stage = handle.stage();
                        cx.notify();
                    }
                    Ok(Err(err)) => {
                        if matches!(handle.stage(), UpdateStage::Cancelled) {
                            handle.set_stage(UpdateStage::Cancelled);
                            app.update_stage = UpdateStage::Cancelled;
                        } else {
                            let failed = UpdateStage::Failed(err);
                            handle.set_stage(failed.clone());
                            app.update_stage = failed;
                        }
                        cx.notify();
                    }
                    Err(e) => {
                        let failed = UpdateStage::Failed(format!("Update task failed: {e}"));
                        handle.set_stage(failed.clone());
                        app.update_stage = failed;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn render_update_modal(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        if !self.update_modal_open {
            return None;
        }
        let info = self.update_modal_info.as_ref()?;
        let latest_ver = info
            .latest_version
            .clone()
            .unwrap_or_else(|| "latest".into());
        let current_ver = info.current_version.clone();
        let release_url = info.release_url.clone();
        let asset = select_platform_asset(&info.assets, &latest_ver).cloned();
        let busy = self.is_update_busy();

        // Parse cleaned release notes into structured Markdown blocks
        let notes_lines = info
            .release_notes
            .as_deref()
            .map(parse_release_note_lines)
            .unwrap_or_default();

        let mut notes_body = div().w_full().flex().flex_col().gap(px(8.0));
        if notes_lines.is_empty() {
            notes_body = notes_body.child(
                div()
                    .text_sm()
                    .text_color(c(TEXT_MUTED))
                    .child("Release notes were not included for this version. You can view full details on GitHub Releases."),
            );
        } else {
            for line in notes_lines {
                match line {
                    ReleaseNoteLine::Heading(h) => {
                        notes_body = notes_body.child(
                            div()
                                .pt(px(4.0))
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(ACCENT))
                                .child(h.to_uppercase()),
                        );
                    }
                    ReleaseNoteLine::Bullet(b) => {
                        notes_body = notes_body.child(
                            div()
                                .w_full()
                                .flex()
                                .items_start()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .mt(px(7.0))
                                        .size(px(5.0))
                                        .rounded_full()
                                        .bg(c(ACCENT))
                                        .flex_shrink_0(),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(rich_text_block(&b, 13.0, c(TEXT_SECONDARY))),
                                ),
                        );
                    }
                    ReleaseNoteLine::Text(t) => {
                        notes_body =
                            notes_body.child(rich_text_block(&t, 13.0, c(TEXT_SECONDARY)));
                    }
                }
            }
        }

        // Live progress / status panel shown when update starts, completes to folder, or fails
        let status_panel: Option<gpui::AnyElement> = match &self.update_stage {
            UpdateStage::Idle | UpdateStage::Cancelled => None,
            UpdateStage::Downloading {
                asset_name,
                downloaded,
                total,
            } => {
                let pct = total
                    .filter(|&t| t > 0)
                    .map(|t| ((*downloaded as f64 / t as f64) * 100.0).clamp(0.0, 100.0))
                    .unwrap_or(0.0);
                let progress_label = match total.filter(|&t| t > 0) {
                    Some(t) => format!(
                        "{} / {} ({pct:.0}%)",
                        format_bytes(*downloaded),
                        format_bytes(t)
                    ),
                    None => format!("{} downloaded", format_bytes(*downloaded)),
                };
                Some(
                    div()
                        .w_full()
                        .p(px(12.0))
                        .rounded(px(9.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_ACCENT))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .truncate()
                                        .child(format!("Downloading {asset_name}...")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(ACCENT))
                                        .flex_shrink_0()
                                        .child(progress_label),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(7.0))
                                .rounded_full()
                                .bg(c(BG_BUTTON_DARK))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative((pct as f32 / 100.0).max(0.02)))
                                        .rounded_full()
                                        .bg(c(ACCENT))
                                        .shadow(accent_glow_shadow()),
                                ),
                        )
                        .into_any_element(),
                )
            }
            UpdateStage::Verifying | UpdateStage::Installing | UpdateStage::Restarting => {
                let msg = match self.update_stage {
                    UpdateStage::Verifying => "Verifying SHA-256 checksum...",
                    UpdateStage::Installing => "Installing update atomically...",
                    UpdateStage::Restarting => "Launching updated ECEngine...",
                    _ => "",
                };
                Some(
                    div()
                        .w_full()
                        .p(px(12.0))
                        .rounded(px(9.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_ACCENT))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(icon("shield", 15.0, c(ACCENT)))
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(ACCENT))
                                .child(msg),
                        )
                        .into_any_element(),
                )
            }
            UpdateStage::DownloadedToFolder { path, message } => {
                let folder_path = path.clone();
                Some(
                    div()
                        .w_full()
                        .p(px(12.0))
                        .rounded(px(9.0))
                        .bg(c(ACCENT_TINT))
                        .border_1()
                        .border_color(c(BORDER_ACCENT))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_PRIMARY))
                                .child(message.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(lab_button(
                                    "upd-open-folder",
                                    "Open Folder",
                                    Some("folder"),
                                    BtnVariant::Primary,
                                    cx.listener(move |_this, _, _, _cx| {
                                        open_folder_containing(&folder_path);
                                    }),
                                ))
                                .child(lab_button(
                                    "upd-done-close",
                                    "Close",
                                    Some("x"),
                                    BtnVariant::Secondary,
                                    cx.listener(|this, _, _, cx| {
                                        this.update_modal_open = false;
                                        this.update_stage = UpdateStage::Idle;
                                        cx.notify();
                                    }),
                                )),
                        )
                        .into_any_element(),
                )
            }
            UpdateStage::Failed(err) => {
                let gh_url = release_url.clone();
                Some(
                    div()
                        .w_full()
                        .p(px(12.0))
                        .rounded(px(9.0))
                        .bg(c(DANGER_TINT))
                        .border_1()
                        .border_color(c(DANGER_BORDER))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(DANGER))
                                .child(err.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(lab_button(
                                    "upd-retry",
                                    "Retry Update",
                                    Some("refresh"),
                                    BtnVariant::Primary,
                                    cx.listener(|this, _, _, cx| {
                                        this.start_self_update(cx);
                                    }),
                                ))
                                .when_some(gh_url, |this, url| {
                                    this.child(lab_button(
                                        "upd-err-github",
                                        "Open GitHub Release",
                                        Some("external-link"),
                                        BtnVariant::Secondary,
                                        cx.listener(move |_this, _, _, cx| {
                                            cx.open_url(&url);
                                        }),
                                    ))
                                }),
                        )
                        .into_any_element(),
                )
            }
        };

        let ver_for_skip = latest_ver.clone();
        let footer: gpui::AnyElement = if busy {
            let can_cancel = matches!(self.update_stage, UpdateStage::Downloading { .. });
            div()
                .w_full()
                .px(px(20.0))
                .py(px(14.0))
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .bg(c(BG_SURFACE_ALT))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child("Please keep ECEngine open until installation completes."),
                )
                .when(can_cancel, |this| {
                    this.child(lab_button(
                        "upd-cancel-btn",
                        "Cancel",
                        Some("x"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            if let Some(ref h) = this.update_handle {
                                h.cancel();
                            }
                            this.update_stage = UpdateStage::Cancelled;
                            cx.notify();
                        }),
                    ))
                })
                .into_any_element()
        } else {
            let has_asset = asset.is_some();
            let gh_fallback = release_url.clone();
            div()
                .w_full()
                .px(px(20.0))
                .py(px(14.0))
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .bg(c(BG_SURFACE_ALT))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(lab_button(
                    "upd-skip-ver",
                    format!("Skip v{latest_ver}"),
                    None,
                    BtnVariant::Ghost,
                    cx.listener(move |this, _, _, cx| {
                        let patch = SettingsPatch {
                            skipped_update_version: Some(Some(ver_for_skip.clone())),
                            ..Default::default()
                        };
                        if this.services.config.update_settings(&patch).is_ok() {
                            this.config = this.services.config.get_config();
                        }
                        this.update_modal_open = false;
                        this.update_stage = UpdateStage::Idle;
                        this.set_toast(
                            format!("Skipped v{ver_for_skip} (re-check anytime in Settings)"),
                            false,
                            cx,
                        );
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(lab_button(
                            "upd-remind-later",
                            "Remind Later",
                            None,
                            BtnVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                this.update_modal_open = false;
                                this.update_stage = UpdateStage::Idle;
                                cx.notify();
                            }),
                        ))
                        .child(if has_asset {
                            lab_button(
                                "upd-install-now",
                                "Update Now",
                                Some("download"),
                                BtnVariant::SolidAccent,
                                cx.listener(|this, _, _, cx| {
                                    this.start_self_update(cx);
                                }),
                            )
                            .into_any_element()
                        } else if let Some(url) = gh_fallback {
                            lab_button(
                                "upd-open-gh",
                                "Open Release Page",
                                Some("external-link"),
                                BtnVariant::SolidAccent,
                                cx.listener(move |_this, _, _, cx| {
                                    cx.open_url(&url);
                                }),
                            )
                            .into_any_element()
                        } else {
                            div().into_any_element()
                        }),
                )
                .into_any_element()
        };

        let asset_meta = asset
            .as_ref()
            .map(|a| {
                if a.size > 0 {
                    format!("{} · {}", a.name, format_bytes(a.size))
                } else {
                    a.name.clone()
                }
            });

        Some(
            div()
                .id("update-modal-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000_CC))
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.is_update_busy() {
                        this.update_modal_open = false;
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .id("update-modal-dialog")
                        .w_full()
                        .max_w(px(580.0))
                        .rounded(px(14.0))
                        .bg(c(BG_SURFACE))
                        .border_1()
                        .border_color(c(BORDER_ACCENT))
                        .shadow(card_shadows())
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        // Header
                        .child(
                            div()
                                .w_full()
                                .px(px(20.0))
                                .py(px(16.0))
                                .border_b_1()
                                .border_color(c(BORDER_SUBTLE))
                                .bg(c(BG_SURFACE_ALT))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(12.0))
                                        .child(
                                            div()
                                                .size(px(38.0))
                                                .rounded(px(10.0))
                                                .bg(c(ACCENT_TINT))
                                                .border_1()
                                                .border_color(c(BORDER_ACCENT))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .flex_shrink_0()
                                                .child(icon("download", 18.0, c(ACCENT))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(3.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_wrap()
                                                        .items_center()
                                                        .gap(px(8.0))
                                                        .child(
                                                            div()
                                                                .font_family(font_display())
                                                                .text_base()
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(c(TEXT_PRIMARY))
                                                                .child(format!(
                                                                    "Update v{latest_ver} Available"
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .px(px(7.0))
                                                                .py(px(1.5))
                                                                .rounded(px(5.0))
                                                                .bg(c(ACCENT_TINT))
                                                                .border_1()
                                                                .border_color(c(BORDER_ACCENT))
                                                                .font_family(FONT_MONO)
                                                                .text_size(px(10.5))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(c(ACCENT))
                                                                .child(format!(
                                                                    "v{current_ver} → v{latest_ver}"
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(FONT_MONO)
                                                        .text_color(c(TEXT_MUTED))
                                                        .child(asset_meta.unwrap_or_else(|| {
                                                            "Do you want to update ECEngine now?"
                                                                .into()
                                                        })),
                                                ),
                                        ),
                                )
                                .when(!busy, |this| {
                                    this.child(icon_button(
                                        "upd-close-x",
                                        "x",
                                        false,
                                        c(TEXT_PRIMARY),
                                        cx.listener(|this, _, _, cx| {
                                            this.update_modal_open = false;
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        )
                        // Release Notes Body + Live Progress
                        .child(
                            div()
                                .w_full()
                                .p(px(20.0))
                                .flex()
                                .flex_col()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c(TEXT_MUTED))
                                                .child("RELEASE NOTES"),
                                        )
                                        .when_some(release_url, |this, url| {
                                            this.child(
                                                div()
                                                    .id("upd-github-link")
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(4.0))
                                                    .text_xs()
                                                    .font_family(FONT_MONO)
                                                    .text_color(c(TEXT_MUTED))
                                                    .cursor_pointer()
                                                    .hover(|s| s.text_color(c(ACCENT)))
                                                    .on_click(cx.listener(move |_this, _, _, cx| {
                                                        cx.open_url(&url);
                                                    }))
                                                    .child("GitHub Release")
                                                    .child(icon(
                                                        "external-link",
                                                        11.0,
                                                        c(TEXT_MUTED),
                                                    )),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .max_h(px(300.0))
                                        .rounded(px(9.0))
                                        .bg(c(BG_SURFACE_ALT))
                                        .border_1()
                                        .border_color(c(BORDER_SUBTLE))
                                        .overflow_y_scrollbar_isolated()
                                        .p(px(14.0))
                                        .child(notes_body),
                                )
                                .when_some(status_panel, |this, panel| this.child(panel)),
                        )
                        .child(footer),
                )
                .into_any_element(),
        )
    }

    fn render_toast(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (msg, is_err) = self.toast.as_ref()?;
        let (border, fg, dot_shadow) = if *is_err {
            (c(DANGER_BORDER), c(DANGER), danger_glow_shadow())
        } else {
            (c(BORDER_ACCENT), c(ACCENT), accent_glow_shadow())
        };
        Some(
            div()
                .absolute()
                .bottom(px(22.0))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("toast-banner")
                        .px(px(16.0))
                        .py(px(9.0))
                        .rounded_full()
                        .bg(c(BG_SURFACE))
                        .border_1()
                        .border_color(border)
                        .shadow(card_shadows())
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toast = None;
                            cx.notify();
                        }))
                        .child(div().size(px(8.0)).rounded_full().bg(fg).shadow(dot_shadow))
                        .child(
                            div()
                                .font_family(font_ui())
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .child(SharedString::from(msg.clone())),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl Render for EcEngineApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: gpui::AnyElement = match self.nav {
            NavTab::Dashboard => self.render_dashboard(cx).into_any_element(),
            NavTab::LooksFam => self.render_looksfam(window, cx).into_any_element(),
            NavTab::Flashcards | NavTab::Formulas => {
                self.render_flashcards(window, cx).into_any_element()
            }
            NavTab::Gauntlet => self.render_gauntlet(cx).into_any_element(),
            NavTab::Analytics => self.render_analytics(cx).into_any_element(),
            NavTab::Tos => self.render_tos(cx).into_any_element(),
            NavTab::Checklist => self.render_checklist(cx).into_any_element(),
            NavTab::Editor => self.render_editor(window, cx).into_any_element(),
            NavTab::Settings => self.render_settings(window, cx).into_any_element(),
        };

        let full_backdrop = self.nav == NavTab::Gauntlet
            && self.gauntlet.phase != crate::screens::gauntlet::GauntletPhase::Playing;
        let reduced_motion = self.ui_state.reduce_motion;
        self.backdrop_view
            .update(cx, |bv, cx| bv.sync_mode(full_backdrop, reduced_motion, cx));

        let show_titlebar = should_show_titlebar(&self.services, window);

        let mut root = div()
            .id("ecengine-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(c(BG_CANVAS))
            .font_family(font_ui())
            .text_color(c(TEXT_PRIMARY))
            .when(show_titlebar, |el| {
                el.child(render_app_titlebar(Some(self.nav.title_label())))
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .child(self.render_sidebar(cx))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .h_full()
                            .overflow_hidden()
                            .child(ambient_glow_layer(self.ui_state.ambient_backdrop))
                            .child(self.backdrop_view.clone())
                            .child(div().relative().size_full().flex().flex_col().child(content)),
                    ),
            );

        root = root.child(self.focus_drawer_view.clone());
        if let Some(toast) = self.render_toast(cx) {
            root = root.child(toast);
        }
        if let Some(update_modal) = self.render_update_modal(cx) {
            root = root.child(update_modal);
        }
        if let Some(anki_modal) = self.render_anki_import_modal(cx) {
            root = root.child(anki_modal);
        }
        if let Some(leave_modal) = self.render_leave_confirm_modal(cx) {
            root = root.child(leave_modal);
        }
        if let Some(lightbox) = self.render_lightbox(cx) {
            root = root.child(lightbox);
        }

        root
    }
}
