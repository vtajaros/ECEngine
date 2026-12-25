use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use ecengine_core::config::AppConfig;
use ecengine_core::decks::{
    get_bookmark_counts_by_topic, get_folders, get_formula_mastery, get_topics_with_card_counts,
    get_tos_subtopic_deck_stats, FolderRow,
};
use ecengine_core::ui_state::UiState;
use gpui::{
    div, img, prelude::FluentBuilder, px, rgba, size, AppContext, Bounds, Context, Entity,
    FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ObjectFit,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
    WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use gpui_component::input::InputState;
use gpui_component::Root;

use crate::assets::APP_LOGO_PATH;
use crate::audio::{MusicRegion, SoundPlayer};
use crate::components::{ambient_glow_layer, icon, icon_button, lab_button, BtnVariant};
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
    accent_glow_shadow, c, card_shadows, danger_glow_shadow, ACCENT, ACCENT_TINT, BG_BUTTON_DARK,
    BG_CANVAS, BG_SIDEBAR, BG_SURFACE, BG_SURFACE_ALT, BORDER_ACCENT, BORDER_DEFAULT,
    BORDER_SUBTLE, DANGER, DANGER_BORDER, DANGER_TINT, FONT_MONO, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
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

pub fn default_save_dir() -> PathBuf {
    std::env::var_os("HOME")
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
    pub collapsed_folders: HashSet<String>,
    pub creating_folder: bool,
    pub new_folder_input: Entity<InputState>,
    pub ui_state: UiState,
    pub config: AppConfig,

    pub decks: Vec<DeckItem>,
    pub folders: Vec<FolderRow>,
    pub total_cards: i64,

    pub dashboard: DashboardState,
    pub looksfam: LooksFamState,
    pub flashcards: FlashcardsState,
    pub gauntlet: GauntletState,
    pub analytics: AnalyticsState,
    pub tos: TosState,
    pub editor: EditorState,
    pub settings: SettingsState,

    pub print_window: Option<WindowHandle<Root>>,
    pub lightbox_image: Option<PathBuf>,
    pub toast: Option<(String, bool)>,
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
        let rt = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("failed to build Tokio runtime"),
        );

        let focus_handle = cx.focus_handle();
        let new_folder_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Folder name..."));
        let dashboard = DashboardState::new();
        let looksfam = LooksFamState::new(window, cx);
        let flashcards = FlashcardsState::new(window, cx, ui_state.flashcards_include_mcq);
        let gauntlet = GauntletState::new();
        let analytics = AnalyticsState::new();
        let tos = TosState::new(window, cx);
        let editor = EditorState::new(window, cx);
        let settings = SettingsState::new(&services, &config, &ui_state, window, cx);

        let mut app = Self {
            services,
            sound,
            rt,
            focus_handle,
            nav: NavTab::Dashboard,
            pending_nav: None,
            sidebar_collapsed: ui_state.sidebar_collapsed,
            folder_panel_collapsed: false,
            collapsed_folders: HashSet::new(),
            creating_folder: false,
            new_folder_input,
            ui_state,
            config,
            decks: Vec::new(),
            folders: Vec::new(),
            total_cards: 0,
            dashboard,
            looksfam,
            flashcards,
            gauntlet,
            analytics,
            tos,
            editor,
            settings,
            print_window: None,
            lightbox_image: None,
            toast: None,
        };
        app.reload_library();
        app.dashboard_refresh();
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
            let tos_stats = get_tos_subtopic_deck_stats(conn, &bookmarked).unwrap_or_default();
            Ok((topics, mastery_rows, bookmarks, folders, tos_stats))
        });

        if let Ok((topics, mastery_rows, bookmarks, folders, tos_stats)) = res {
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
            self.looksfam.tos_stats = tos_stats;
        }
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        self.toast = Some((msg.into(), is_error));
        cx.notify();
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

    /// Returns true if the user currently has an active, unfinished study session
    /// that must be guarded by `LeaveConfirmModal` before switching tabs.
    fn has_active_session(&self) -> bool {
        match self.nav {
            NavTab::LooksFam => {
                matches!(self.looksfam.mode, LooksFamMode::Learn(_) | LooksFamMode::Test(_))
            }
            NavTab::Flashcards | NavTab::Formulas => self.flashcards.session.is_some(),
            NavTab::Gauntlet => self.gauntlet_is_active_run(),
            _ => false,
        }
    }

    fn abort_active_session(&mut self) {
        self.services.tts.kill_all();
        self.looksfam.mode = LooksFamMode::Browser;
        self.flashcards.session = None;
        self.gauntlet_abort_run();
        self.reload_library();
    }

    fn perform_switch_nav(&mut self, tab: NavTab, cx: &mut Context<Self>) {
        self.services.tts.kill_all();
        if self.nav == NavTab::Gauntlet && tab != NavTab::Gauntlet {
            self.sound.music_stop();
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
            return;
        }
        if self.has_active_session() {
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
        let bounds = Bounds::centered(None, size(px(900.0), px(800.0)), cx);

        let open_task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                kind: WindowKind::Floating,
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(win_title.into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(680.0), px(540.0))),
                app_id: Some("ecengine".into()),
                ..Default::default()
            },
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
            &self.looksfam.search_input,
            &self.looksfam.learn_custom_count_input,
            &self.looksfam.test_custom_count_input,
            &self.flashcards.search_input,
            &self.tos.search_input,
            &self.editor.title_input,
            &self.editor.desc_input,
            &self.editor.custom_tag_input,
            &self.editor.choice_inputs[0],
            &self.editor.choice_inputs[1],
            &self.editor.choice_inputs[2],
            &self.editor.choice_inputs[3],
            &self.editor.latex_input,
            &self.settings.groq_key_input,
            &self.settings.exam_date_input,
            &self.settings.preboard_date_input,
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
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.control
            || event.keystroke.modifiers.alt
            || event.keystroke.modifiers.platform
        {
            return;
        }
        let key = event.keystroke.key.as_str();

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
        }

        if self.pending_nav.is_some() {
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
        let collapsed = self.sidebar_collapsed;
        let width = if collapsed { px(68.0) } else { px(228.0) };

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
                row = row.justify_center().child(icon(icon_name, 17.0, text_col));
            } else {
                let left = div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(icon(icon_name, 16.0, text_col))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(if active {
                                FontWeight::SEMIBOLD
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
                                        .text_base()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child("ECEngine"),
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
                            .child(nav_item(
                                "nav-looksfam",
                                NavTab::LooksFam,
                                "LooksFam",
                                "brain",
                                Some(mcq_count),
                                cx,
                            ))
                            .child(nav_item(
                                "nav-flashcards",
                                NavTab::Flashcards,
                                "Flashcards",
                                "layers",
                                Some(fc_count),
                                cx,
                            ))
                            .child(nav_item(
                                "nav-formulas",
                                NavTab::Formulas,
                                "Formulas",
                                "sigma",
                                Some(formula_count),
                                cx,
                            ))
                            .child(nav_item(
                                "nav-gauntlet",
                                NavTab::Gauntlet,
                                "Gauntlet",
                                "flame",
                                None,
                                cx,
                            ))
                            .child(nav_item(
                                "nav-analytics",
                                NavTab::Analytics,
                                "Analytics",
                                "bar-chart",
                                None,
                                cx,
                            ))
                            .child(nav_item(
                                "nav-tos",
                                NavTab::Tos,
                                "EELE ToS",
                                "book-open",
                                None,
                                cx,
                            ))
                            .child(nav_item(
                                "nav-checklist",
                                NavTab::Checklist,
                                "Checklist",
                                "check-square",
                                None,
                                cx,
                            ))
                            .child(nav_item(
                                "nav-editor",
                                NavTab::Editor,
                                "Add Decks",
                                "edit",
                                None,
                                cx,
                            )),
                    ),
            )
            .child(footer)
    }

    /// Electron `LeaveConfirmModal.tsx` parity: guards active study sessions
    /// from accidental tab-switching and resets session state cleanly on confirm.
    fn render_leave_confirm_modal(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let target_tab = self.pending_nav?;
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
            _ => "You have an active study session. Leaving now will end your current progress. Are you sure you want to exit?",
        };

        Some(
            div()
                .id("leave-confirm-backdrop")
                .absolute()
                .inset_0()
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
                                        .text_size(px(20.0))
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child("ABORT SESSION?"),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .text_sm()
                                        .text_color(c(TEXT_MUTED))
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
                                                .text_sm()
                                                .font_family(FONT_MONO)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c(0xFFFFFF_FF))
                                                .cursor_pointer()
                                                .hover(|s| s.opacity(0.90))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.abort_active_session();
                                                    this.perform_switch_nav(target_tab, cx);
                                                }))
                                                .child("LEAVE SESSION"),
                                        )
                                        .child(
                                            div().w_full().child(lab_button(
                                                "leave-confirm-no",
                                                "KEEP STUDYING",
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
                        .max_w(px(1080.0))
                        .max_h(px(760.0))
                        .p(px(16.0))
                        .rounded(px(14.0))
                        .bg(c(BG_SURFACE))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .shadow(card_shadows())
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_SECONDARY))
                                        .child("Diagram Preview · Click anywhere or press Esc to close"),
                                )
                                .child(icon("x", 16.0, c(TEXT_SECONDARY))),
                        )
                        .child(
                            img(path)
                                .max_w(px(1020.0))
                                .max_h(px(680.0))
                                .rounded(px(8.0))
                                .object_fit(ObjectFit::Contain),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_toast(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (msg, is_err) = self.toast.as_ref()?;
        let (bg, border, fg, ic) = if *is_err {
            (c(DANGER_TINT), c(DANGER_BORDER), c(DANGER), "x")
        } else {
            (c(ACCENT_TINT), c(BORDER_ACCENT), c(ACCENT), "check")
        };
        Some(
            div()
                .id("toast-banner")
                .absolute()
                .bottom(px(20.0))
                .right(px(24.0))
                .px(px(14.0))
                .py(px(10.0))
                .rounded(px(10.0))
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
                .child(
                    div()
                        .size(px(22.0))
                        .rounded(px(6.0))
                        .bg(bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(ic, 13.0, fg)),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(c(TEXT_PRIMARY))
                        .child(SharedString::from(msg.clone())),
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

        let mut root = div()
            .id("ecengine-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .relative()
            .flex()
            .size_full()
            .bg(c(BG_CANVAS))
            .text_color(c(TEXT_PRIMARY))
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h_full()
                    .overflow_hidden()
                    .child(ambient_glow_layer(self.ui_state.ambient_backdrop))
                    .child(div().relative().size_full().flex().flex_col().child(content)),
            );

        if let Some(toast) = self.render_toast(cx) {
            root = root.child(toast);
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
