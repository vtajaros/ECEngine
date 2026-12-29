use ecengine_core::ai::{
    BulkTosControl, BulkTosMode, BulkTosOptions, BulkTosProgress, TOS_CONFIDENCE_THRESHOLD,
};
use ecengine_core::config::{is_valid_iso_date, AiConfigSummary, AiProvider, AppConfig, SettingsPatch};
use ecengine_core::db::list_distinct_deck_tags;
use ecengine_core::deck_transfer::{
    analyze_import, build_deck_export, get_deck_catalog, import_decks, DeckAnalysis,
    DeckCatalogRow, DeckPayload, ImportStatus, Resolution,
};
use ecengine_core::export::{clear_all_data, export_database_and_images, reset_progress};
use ecengine_core::gauntlet::reset_ratings;
use ecengine_core::tts::{check_voice_model_configured, TtsBackend, VoiceOption};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use ecengine_core::ui_state::UiState;
use ecengine_core::updater::check_for_update;
use gpui::{
    div, prelude::FluentBuilder, px, relative, AnyElement, AppContext, Context, Entity, FontWeight,
    Hsla, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    Subscription, Window,
};
use gpui_component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement;
use gpui_component::Sizable;

use crate::app::EcEngineApp;
use crate::audio::SoundCue;
use crate::components::{icon, lab_button, BtnVariant, IsolatedScrollExt};
use crate::services::AppServices;
use crate::theme::{
    apply_font_preset, c, subtle_card_shadows, ACCENT, ACCENT_TINT, BG_SURFACE, BG_SURFACE_ALT,
    BORDER_ACCENT, BORDER_DEFAULT, BORDER_SUBTLE, FONT_MONO, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

pub struct SettingsState {
    pub api_key_input: Entity<InputState>,
    pub manual_provider: AiProvider,
    pub exam_date_input: Entity<InputState>,
    pub preboard_date_input: Entity<InputState>,
    pub subj_math_input: Entity<InputState>,
    pub subj_geas_input: Entity<InputState>,
    pub subj_elecs_input: Entity<InputState>,
    pub subj_est_input: Entity<InputState>,
    pub subj_ect_input: Entity<InputState>,
    pub new_subject_input: Entity<InputState>,
    pub new_source_tag_input: Entity<InputState>,
    pub profile_name_input: Entity<InputState>,
    pub subject_color_pickers: std::collections::HashMap<String, Entity<ColorPickerState>>,
    pub _color_picker_subs: Vec<Subscription>,
    pub available_voices: Vec<VoiceOption>,
    pub ai_summary: AiConfigSummary,
    pub cached_db_path: PathBuf,
    pub cached_images_path: PathBuf,
    pub rate_limit_status: Option<String>,
    pub bulk_tos_mode: BulkTosMode,
    pub bulk_tos_free_tier_pacing: bool,
    pub bulk_tos_progress: Option<BulkTosProgress>,
    pub bulk_tos_control: Option<BulkTosControl>,
    pub update_status: Option<String>,
    pub update_release_url: Option<String>,
    pub checking_update: bool,
    pub reset_armed: bool,
    pub reset_elo_armed: bool,
    pub clear_all_armed: bool,
    // Multi-Deck JSON Export Modal state
    pub show_json_export_modal: bool,
    pub export_catalog: Vec<DeckCatalogRow>,
    pub export_selected_ids: HashSet<String>,
    pub export_types: HashSet<String>,
    pub export_subject_filter: Option<String>,
    pub export_search_input: Entity<InputState>,
    pub export_anki_scheduling: bool,
    // Conflict-Resolving JSON Import Modal state
    pub show_json_import_modal: bool,
    pub import_payload: Option<DeckPayload>,
    pub import_analysis: Vec<DeckAnalysis>,
    pub import_selected_ids: HashSet<String>,
    pub import_resolutions: HashMap<String, Resolution>,
}

impl SettingsState {
    pub fn new(
        services: &AppServices,
        config: &AppConfig,
        _ui_state: &UiState,
        window: &mut Window,
        cx: &mut Context<EcEngineApp>,
    ) -> Self {
        let api_key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Paste API key (gsk_, AIza..., sk-..., sk-or-..., sk-ant-...)...")
                .masked(true)
        });
        let exam_date_default = config.exam_date.clone().unwrap_or_default();
        let exam_date_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("YYYY-MM-DD")
                .default_value(exam_date_default)
        });
        let preboard_default = config.preboard_date.clone().unwrap_or_default();
        let preboard_date_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("YYYY-MM-DD (optional)")
                .default_value(preboard_default)
        });
        let make_subj_input = |code: &'static str, window: &mut Window, cx: &mut Context<EcEngineApp>| {
            let val = config.subject_labels.get(code).cloned().unwrap_or_default();
            cx.new(|cx| InputState::new(window, cx).placeholder(code).default_value(val))
        };
        let subj_math_input = make_subj_input("MATH", window, cx);
        let subj_geas_input = make_subj_input("GEAS", window, cx);
        let subj_elecs_input = make_subj_input("ELECS", window, cx);
        let subj_est_input = make_subj_input("EST", window, cx);
        let subj_ect_input = make_subj_input("ECT", window, cx);
        let new_subject_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Add custom subject (e.g. PHYSICS, DSP)...")
        });
        let new_source_tag_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Add source tag (e.g. MEDA, TOP, EXCEL)...")
        });
        let profile_name_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("New profile name (e.g. Grad School, CS)...")
        });
        let export_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter decks by name..."));

        let ai_summary = services.config.ai_summary();
        let cached_db_path = services.config.resolve_db_path();
        let cached_images_path = services.config.resolve_images_path();
        let mut export_types = HashSet::new();
        for t in ["flashcard", "concept", "mcq", "formula"] {
            export_types.insert(t.to_string());
        }

        Self {
            api_key_input,
            manual_provider: AiProvider::Groq,
            exam_date_input,
            preboard_date_input,
            subj_math_input,
            subj_geas_input,
            subj_elecs_input,
            subj_est_input,
            subj_ect_input,
            new_subject_input,
            new_source_tag_input,
            profile_name_input,
            subject_color_pickers: std::collections::HashMap::new(),
            _color_picker_subs: Vec::new(),
            available_voices: Vec::new(),
            ai_summary,
            cached_db_path,
            cached_images_path,
            rate_limit_status: None,
            bulk_tos_mode: BulkTosMode::UnclassifiedOnly,
            bulk_tos_free_tier_pacing: false,
            bulk_tos_progress: None,
            bulk_tos_control: None,
            update_status: None,
            update_release_url: None,
            checking_update: false,
            reset_armed: false,
            reset_elo_armed: false,
            clear_all_armed: false,
            show_json_export_modal: false,
            export_catalog: Vec::new(),
            export_selected_ids: HashSet::new(),
            export_types,
            export_subject_filter: None,
            export_search_input,
            export_anki_scheduling: false,
            show_json_import_modal: false,
            import_payload: None,
            import_analysis: Vec::new(),
            import_selected_ids: HashSet::new(),
            import_resolutions: HashMap::new(),
        }
    }

    pub fn refresh_config_cache(&mut self, services: &AppServices) {
        self.ai_summary = services.config.ai_summary();
        self.cached_db_path = services.config.resolve_db_path();
        self.cached_images_path = services.config.resolve_images_path();
    }

    pub fn ensure_subject_color_picker(
        &mut self,
        code: &str,
        rgb: u32,
        window: &mut Window,
        cx: &mut Context<EcEngineApp>,
    ) -> Entity<ColorPickerState> {
        let key = code.trim().to_ascii_uppercase();
        if let Some(existing) = self.subject_color_pickers.get(&key) {
            return existing.clone();
        }
        let initial_hsla: Hsla = gpui::rgba(((rgb & 0x00FF_FFFF) << 8) | 0xFF).into();
        let state = cx.new(|cx| ColorPickerState::new(window, cx).default_value(initial_hsla));
        let key_for_cb = key.clone();
        let sub = cx.subscribe(&state, move |this, _, event: &ColorPickerEvent, cx| {
            if let ColorPickerEvent::Change(Some(color)) = event {
                let rgb_c = color.to_rgb();
                let r = (rgb_c.r.clamp(0.0, 1.0) * 255.0).round() as u8;
                let g = (rgb_c.g.clamp(0.0, 1.0) * 255.0).round() as u8;
                let b = (rgb_c.b.clamp(0.0, 1.0) * 255.0).round() as u8;
                let hex = format!("#{r:02X}{g:02X}{b:02X}");
                if let Ok(updated) = this.services.config.set_subject_color(&key_for_cb, &hex) {
                    this.config = updated;
                    cx.notify();
                }
            }
        });
        self.subject_color_pickers.insert(key, state.clone());
        self._color_picker_subs.push(sub);
        state
    }

    pub fn sync_subject_color_pickers(
        &self,
        config: &AppConfig,
        window: &mut Window,
        cx: &mut Context<EcEngineApp>,
    ) {
        for (code, picker) in &self.subject_color_pickers {
            let rgb = config.subject_color_rgb(code);
            let hsla: Hsla = gpui::rgba(((rgb & 0x00FF_FFFF) << 8) | 0xFF).into();
            picker.update(cx, |st, cx| st.set_value(hsla, window, cx));
        }
    }
}

impl EcEngineApp {
    fn settings_section(
        title: &'static str,
        icon_name: &'static str,
        badge: Option<(String, bool)>,
    ) -> gpui::Div {
        let mut head = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .child(icon(icon_name, 16.0, c(ACCENT)))
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child(title),
                    ),
            );
        if let Some((txt, ok)) = badge {
            head = head.child(
                div()
                    .px(px(9.0))
                    .py(px(3.0))
                    .rounded_full()
                    .bg(if ok { c(ACCENT_TINT) } else { c(BG_SURFACE_ALT) })
                    .border_1()
                    .border_color(if ok {
                        c(BORDER_ACCENT)
                    } else {
                        c(BORDER_SUBTLE)
                    })
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(if ok {
                        c(ACCENT)
                    } else {
                        c(TEXT_MUTED)
                    })
                    .child(txt),
            );
        }

        div()
            .w_full()
            .p(px(20.0))
            .rounded(px(14.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .shadow(subtle_card_shadows())
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(head)
    }

    pub fn render_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let configured_providers = self.settings.ai_summary.configured_providers.clone();
        let active_pref = self.settings.ai_summary.active_provider;
        let resolved_tutor = self.settings.ai_summary.resolved_tutor;
        let has_gemini = self.settings.ai_summary.has_gemini;
        let db_path = self.settings.cached_db_path.clone();
        let images_path = self.settings.cached_images_path.clone();
        let tts_on = self.ui_state.tts_enabled;
        let current_voice = self.ui_state.tts_piper_model_path.clone();
        let sound_on = self.ui_state.sound_enabled;
        let custom_wrong_on = self.ui_state.custom_wrong_sound;
        let ambient_on = self.ui_state.ambient_backdrop;

        // 1. Visual & Audio Preferences (Dark Lab Glow + Sound FX)
        let experience_card = Self::settings_section("Study Environment", "sparkles", None)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(4.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Tactile Sound Effects"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child("Play subtle audio feedback on card flips and MCQ answers"),
                            ),
                    )
                    .child(lab_button(
                        "set-sound-toggle",
                        if sound_on { "Enabled" } else { "Muted" },
                        Some(if sound_on { "volume" } else { "volume-off" }),
                        if sound_on {
                            BtnVariant::Primary
                        } else {
                            BtnVariant::Secondary
                        },
                        cx.listener(|this, _, _, cx| {
                            let next = !this.ui_state.sound_enabled;
                            this.sound.set_enabled(next);
                            if next {
                                this.sound.play(SoundCue::Flip);
                            }
                            if let Ok(u) = this
                                .services
                                .ui_state
                                .update(|s| s.sound_enabled = next)
                            {
                                this.ui_state = u;
                            }
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .w_full()
                    .h(px(1.0))
                    .bg(c(BORDER_SUBTLE)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(4.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Custom Wrong Sound"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child("Use classic wrong.wav on misses/Again (off = clean synth buzzer)"),
                            ),
                    )
                    .child(lab_button(
                        "set-custom-wrong-toggle",
                        if custom_wrong_on { "Custom SFX" } else { "Synth Tone" },
                        Some("volume"),
                        if custom_wrong_on {
                            BtnVariant::Primary
                        } else {
                            BtnVariant::Secondary
                        },
                        cx.listener(|this, _, _, cx| {
                            let next = !this.ui_state.custom_wrong_sound;
                            this.sound.set_custom_wrong(next);
                            if let Ok(u) = this
                                .services
                                .ui_state
                                .update(|s| s.custom_wrong_sound = next)
                            {
                                this.ui_state = u;
                            }
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .w_full()
                    .h(px(1.0))
                    .bg(c(BORDER_SUBTLE)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .py(px(4.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Ambient Emerald Glow"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child("Subtle GPU-rendered top emerald vignette behind study cards"),
                            ),
                    )
                    .child(lab_button(
                        "set-ambient-toggle",
                        if ambient_on { "On" } else { "Off" },
                        Some("sparkles"),
                        if ambient_on {
                            BtnVariant::Primary
                        } else {
                            BtnVariant::Secondary
                        },
                        cx.listener(|this, _, _, cx| {
                            let next = !this.ui_state.ambient_backdrop;
                            if let Ok(u) = this
                                .services
                                .ui_state
                                .update(|s| s.ambient_backdrop = next)
                            {
                                this.ui_state = u;
                            }
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Typography Preset (Electron Font Stack)"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child("Switch live between Orbitron + Rajdhani + JetBrains Mono vs System Default"),
                            ),
                    )
                    .child(lab_button(
                        "set-font-preset-toggle",
                        if self.ui_state.use_electron_fonts {
                            "Electron Stack"
                        } else {
                            "System Default"
                        },
                        Some("sparkles"),
                        if self.ui_state.use_electron_fonts {
                            BtnVariant::Primary
                        } else {
                            BtnVariant::Secondary
                        },
                        cx.listener(|this, _, _, cx| {
                            let next = !this.ui_state.use_electron_fonts;
                            if let Ok(u) = this
                                .services
                                .ui_state
                                .update(|s| s.use_electron_fonts = next)
                            {
                                this.ui_state = u;
                            }
                            apply_font_preset(cx, next);
                            this.set_toast(
                                if next {
                                    "Applied Electron font stack (Orbitron / Rajdhani / JetBrains Mono)"
                                } else {
                                    "Switched to System Default typography"
                                },
                                false,
                                cx,
                            );
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Reduce Background Motion"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child("Disable animated perspective grid, drifting ECE glyphs, and particles"),
                            ),
                    )
                    .child(lab_button(
                        "set-reduce-motion-toggle",
                        if self.ui_state.reduce_motion {
                            "Reduced"
                        } else {
                            "Animated"
                        },
                        Some("zap"),
                        if self.ui_state.reduce_motion {
                            BtnVariant::Secondary
                        } else {
                            BtnVariant::Primary
                        },
                        cx.listener(|this, _, _, cx| {
                            let next = !this.ui_state.reduce_motion;
                            if let Ok(u) = this
                                .services
                                .ui_state
                                .update(|s| s.reduce_motion = next)
                            {
                                this.ui_state = u;
                            }
                            cx.notify();
                        }),
                    )),
            )
            .child(div().w_full().h(px(1.0)).bg(c(BORDER_SUBTLE)))
            .child({
                let katex_scale = self.config.effective_katex_scale();
                let katex_bold = self.config.effective_katex_bold();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .flex_wrap()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Equation Display Scale & Weight"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child("Scale Typst/LaTeX equations across study cards, formulas, and AI explanations (0.8×–2.5×)"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(lab_button(
                                "set-katex-dec",
                                "−",
                                None,
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    let cur = this.config.effective_katex_scale() as f64;
                                    let next = (cur - 0.1).max(0.8);
                                    let bold = this.config.effective_katex_bold();
                                    if let Ok(updated) =
                                        this.services.config.set_katex_settings(next, bold)
                                    {
                                        this.config = updated;
                                        crate::components::set_math_display_prefs(
                                            next as f32,
                                            bold,
                                        );
                                        cx.notify();
                                    }
                                }),
                            ))
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(c(BG_SURFACE_ALT))
                                    .border_1()
                                    .border_color(c(BORDER_DEFAULT))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(ACCENT))
                                    .child(format!("{katex_scale:.1}×")),
                            )
                            .child(lab_button(
                                "set-katex-inc",
                                "+",
                                None,
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    let cur = this.config.effective_katex_scale() as f64;
                                    let next = (cur + 0.1).min(2.5);
                                    let bold = this.config.effective_katex_bold();
                                    if let Ok(updated) =
                                        this.services.config.set_katex_settings(next, bold)
                                    {
                                        this.config = updated;
                                        crate::components::set_math_display_prefs(
                                            next as f32,
                                            bold,
                                        );
                                        cx.notify();
                                    }
                                }),
                            ))
                            .child(lab_button(
                                "set-katex-bold",
                                if katex_bold { "Bold: On" } else { "Bold: Off" },
                                None,
                                if katex_bold {
                                    BtnVariant::Primary
                                } else {
                                    BtnVariant::Secondary
                                },
                                cx.listener(|this, _, _, cx| {
                                    let scale = this.config.effective_katex_scale() as f64;
                                    let next_bold = !this.config.effective_katex_bold();
                                    if let Ok(updated) =
                                        this.services.config.set_katex_settings(scale, next_bold)
                                    {
                                        this.config = updated;
                                        crate::components::set_math_display_prefs(
                                            scale as f32,
                                            next_bold,
                                        );
                                        cx.notify();
                                    }
                                }),
                            )),
                    )
            })
            .child(div().w_full().h(px(1.0)).bg(c(BORDER_SUBTLE)))
            .child({
                let quick_bar_on = self.ui_state.focus_quick_bar_enabled;
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Focus Timer Quick-Command Bar (Power Users)"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child("Show Tether-style command bar (e.g. '25m math', 'pomo 50/10') in the Focus Drawer"),
                            ),
                    )
                    .child(lab_button(
                        "set-focus-quick-bar",
                        if quick_bar_on { "Enabled" } else { "Off" },
                        Some("clock"),
                        if quick_bar_on {
                            BtnVariant::Primary
                        } else {
                            BtnVariant::Secondary
                        },
                        cx.listener(|this, _, _, cx| {
                            let next = !this.ui_state.focus_quick_bar_enabled;
                            if let Ok(u) = this
                                .services
                                .ui_state
                                .update(|s| s.focus_quick_bar_enabled = next)
                            {
                                this.ui_state = u;
                            }
                            cx.notify();
                        }),
                    ))
            })
            .child(div().w_full().h(px(1.0)).bg(c(BORDER_SUBTLE)))
            .child({
                let pub_cfg = self.services.config.get_public_settings();
                let current_mode = pub_cfg.window_controls_mode;
                let auto_subtitle = if let Some(ref reason) = pub_cfg.window_controls_auto_reason {
                    format!(
                        "Auto hides titlebar & window buttons on tiling WMs (detected: {reason}). Shortcuts: Alt+Enter maximize, F11 fullscreen."
                    )
                } else {
                    "Auto hides titlebar & window buttons on tiling WMs (e.g. Hyprland). Shortcuts: Alt+Enter maximize, F11 fullscreen.".to_string()
                };
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .py(px(4.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Window Titlebar & Controls"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child(auto_subtitle),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .children([
                                ("set-win-ctrl-auto", "auto", "Auto"),
                                ("set-win-ctrl-show", "show", "Show"),
                                ("set-win-ctrl-hide", "hide", "Hide"),
                            ].into_iter().map(|(id, mode, label)| {
                                let active = current_mode == mode;
                                lab_button(
                                    id,
                                    label,
                                    None,
                                    if active {
                                        BtnVariant::Primary
                                    } else {
                                        BtnVariant::Secondary
                                    },
                                    cx.listener(move |this, _, _, cx| {
                                        let patch = SettingsPatch {
                                            window_controls_mode: Some(mode.to_string()),
                                            ..Default::default()
                                        };
                                        if this.services.config.update_settings(&patch).is_ok() {
                                            this.config = this.services.config.get_config();
                                            cx.notify();
                                        }
                                    }),
                                )
                            })),
                    )
            });

        // 2. AI Integration (Multi-Provider BYOK + Gemini Decision 2 Bulk ToS)
        let pending_key = self.settings.api_key_input.read(cx).value().trim().to_string();
        let detected_provider = AiProvider::detect_from_key(&pending_key);
        let needs_manual_picker = !pending_key.is_empty() && detected_provider.is_none();
        let manual_provider = self.settings.manual_provider;

        let ai_badge_text = if configured_providers.is_empty() {
            "Not Set".to_string()
        } else if let Some(active) = resolved_tutor {
            format!(
                "{} Key{} · Active: {}",
                configured_providers.len(),
                if configured_providers.len() == 1 { "" } else { "s" },
                active.label()
            )
        } else {
            format!("{} Configured", configured_providers.len())
        };

        let mut groq_card = Self::settings_section(
            "AI Integration (BYOK)",
            "brain",
            Some((ai_badge_text, !configured_providers.is_empty())),
        )
        .child(
            div()
                .text_xs()
                .text_color(c(TEXT_MUTED))
                .child(
                    "Bring your own API key (Groq, Gemini, OpenAI, OpenRouter, or Anthropic) for AI Tutor explanations and Deck Summaries. Adding a Gemini key also unlocks Bulk ToS Classification via gemini-decision-2 (0 output tokens, calibrated confidence, multimodal image support).",
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().child(Input::new(&self.settings.api_key_input)))
                .when_some(detected_provider, |this, prov| {
                    this.child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(c(ACCENT_TINT))
                            .border_1()
                            .border_color(c(BORDER_ACCENT))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(ACCENT))
                            .child(format!("Detected: {}", prov.label())),
                    )
                })
                .child(lab_button(
                    "set-ai-key-save",
                    "Save Key",
                    Some("save"),
                    BtnVariant::Primary,
                    cx.listener(|this, _, window, cx| {
                        let key = this.settings.api_key_input.read(cx).value().trim().to_string();
                        if key.is_empty() {
                            this.set_toast("Paste an API key first.", true, cx);
                            return;
                        }
                        let target = AiProvider::detect_from_key(&key)
                            .unwrap_or(this.settings.manual_provider);
                        if this.services.config.set_provider_api_key(target, &key).is_ok() {
                            this.config = this.services.config.get_config();
                            this.settings.refresh_config_cache(&this.services);
                            this.settings
                                .api_key_input
                                .update(cx, |s, cx| s.set_value("", window, cx));
                            this.set_toast(
                                format!("{} API key saved", target.label()),
                                false,
                                cx,
                            );
                        }
                    }),
                )),
        );

        // Only show manual provider picker if pasted key has an unrecognized prefix
        if needs_manual_picker {
            let mut picker_row = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .flex_wrap()
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child("Unrecognized prefix — save as:"),
                );
            for (idx, prov) in AiProvider::ALL.into_iter().enumerate() {
                let selected = manual_provider == prov;
                picker_row = picker_row.child(lab_button(
                    ("set-ai-manual-prov", idx),
                    prov.label(),
                    None,
                    if selected {
                        BtnVariant::ActiveFilter
                    } else {
                        BtnVariant::Secondary
                    },
                    cx.listener(move |this, _, _, cx| {
                        this.settings.manual_provider = prov;
                        cx.notify();
                    }),
                ));
            }
            groq_card = groq_card.child(picker_row);
        }

        // Configured providers list + Active Tutor selector
        if !configured_providers.is_empty() {
            let mut active_row = div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .flex_wrap()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_SECONDARY))
                        .child("Active Tutor:"),
                )
                .child(lab_button(
                    "set-ai-active-auto",
                    "Auto",
                    None,
                    if active_pref.is_none() {
                        BtnVariant::ActiveFilter
                    } else {
                        BtnVariant::Secondary
                    },
                    cx.listener(|this, _, _, cx| {
                        let _ = this.services.config.set_active_ai_provider(None);
                        this.config = this.services.config.get_config();
                        this.settings.refresh_config_cache(&this.services);
                        this.set_toast("Active Tutor set to Auto", false, cx);
                    }),
                ));

            for (idx, &prov) in configured_providers.iter().enumerate() {
                let is_sel = active_pref == Some(prov);
                active_row = active_row.child(lab_button(
                    ("set-ai-active-prov", idx),
                    prov.label(),
                    None,
                    if is_sel {
                        BtnVariant::ActiveFilter
                    } else {
                        BtnVariant::Secondary
                    },
                    cx.listener(move |this, _, _, cx| {
                        let _ = this.services.config.set_active_ai_provider(Some(prov));
                        this.config = this.services.config.get_config();
                        this.settings.refresh_config_cache(&this.services);
                        this.set_toast(
                            format!("Active Tutor switched to {}", prov.label()),
                            false,
                            cx,
                        );
                    }),
                ));
            }
            groq_card = groq_card.child(active_row);

            let mut list_box = div().flex().flex_col().gap(px(6.0));
            for (idx, &prov) in configured_providers.iter().enumerate() {
                let is_active = resolved_tutor == Some(prov);
                let model_label = if prov == AiProvider::Gemini {
                    format!("{} + gemini-decision-2", prov.default_tutor_model())
                } else {
                    prov.default_tutor_model().to_string()
                };
                list_box = list_box.child(
                    div()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(if is_active {
                            c(BORDER_ACCENT)
                        } else {
                            c(BORDER_SUBTLE)
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if is_active {
                                            c(ACCENT)
                                        } else {
                                            c(TEXT_PRIMARY)
                                        })
                                        .child(prov.label()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_MUTED))
                                        .child(model_label),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(lab_button(
                                    ("set-ai-test", idx),
                                    if prov == AiProvider::Groq {
                                        "Limits"
                                    } else {
                                        "Test"
                                    },
                                    Some("refresh"),
                                    BtnVariant::Secondary,
                                    cx.listener(move |this, _, _, cx| {
                                        let ai = this.services.groq.clone();
                                        let rt = this.rt.clone();
                                        this.settings.rate_limit_status = Some(format!(
                                            "Checking {}...",
                                            prov.label()
                                        ));
                                        cx.notify();
                                        cx.spawn(async move |entity, cx| {
                                            if prov == AiProvider::Groq {
                                                let res = rt
                                                    .spawn(async move { ai.refresh_usage_limits().await })
                                                    .await;
                                                let _ = entity.update(cx, |app, cx| {
                                                    match res {
                                                        Ok(resp) => {
                                                            if let Some(u) = resp.usage {
                                                                app.settings.rate_limit_status = Some(format!(
                                                                    "Groq — Requests left: {}/{} · Tokens left: {}/{}",
                                                                    u.remaining_requests,
                                                                    u.limit_requests,
                                                                    u.remaining_tokens,
                                                                    u.limit_tokens,
                                                                ));
                                                            } else {
                                                                app.settings.rate_limit_status = Some(
                                                                    resp.error.unwrap_or_else(|| "Groq check failed".into()),
                                                                );
                                                            }
                                                        }
                                                        Err(e) => {
                                                            app.settings.rate_limit_status =
                                                                Some(format!("Task error: {e}"));
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            } else {
                                                let res = rt
                                                    .spawn(async move { ai.test_provider(prov).await })
                                                    .await;
                                                let _ = entity.update(cx, |app, cx| {
                                                    match res {
                                                        Ok(resp) => {
                                                            if resp.text.is_some() {
                                                                app.settings.rate_limit_status = Some(format!(
                                                                    "{} key verified ({})",
                                                                    prov.label(),
                                                                    prov.default_tutor_model()
                                                                ));
                                                            } else {
                                                                app.settings.rate_limit_status = Some(format!(
                                                                    "{} error: {} {}",
                                                                    prov.label(),
                                                                    resp.error.unwrap_or_else(|| "FAILED".into()),
                                                                    resp.detail.unwrap_or_default()
                                                                ));
                                                            }
                                                        }
                                                        Err(e) => {
                                                            app.settings.rate_limit_status =
                                                                Some(format!("Task error: {e}"));
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                    }),
                                ))
                                .child(lab_button(
                                    ("set-ai-remove", idx),
                                    "Remove",
                                    Some("trash"),
                                    BtnVariant::Danger,
                                    cx.listener(move |this, _, _, cx| {
                                        if prov == AiProvider::Gemini {
                                            if let Some(ref ctrl) = this.settings.bulk_tos_control {
                                                ctrl.cancel();
                                            }
                                        }
                                        let _ = this.services.config.set_provider_api_key(prov, "");
                                        if this.services.config.active_ai_provider() == Some(prov) {
                                            let _ = this.services.config.set_active_ai_provider(None);
                                        }
                                        this.config = this.services.config.get_config();
                                        this.settings.refresh_config_cache(&this.services);
                                        this.set_toast(
                                            format!("{} API key removed", prov.label()),
                                            false,
                                            cx,
                                        );
                                    }),
                                )),
                        ),
                );
            }
            groq_card = groq_card.child(list_box);
        }

        if let Some(ref status) = self.settings.rate_limit_status {
            groq_card = groq_card.child(
                div()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_SECONDARY))
                    .child(status.clone()),
            );
        }

        // Bulk ToS Classification (gemini-decision-2) subsection
        let bulk_running = self
            .settings
            .bulk_tos_progress
            .as_ref()
            .map(|p| p.running)
            .unwrap_or(false);
        let bulk_paused = self
            .settings
            .bulk_tos_progress
            .as_ref()
            .map(|p| p.paused)
            .unwrap_or(false);
        let bulk_mode = self.settings.bulk_tos_mode;
        let free_tier_pacing = self.settings.bulk_tos_free_tier_pacing;

        groq_card = groq_card
            .child(div().w_full().h(px(1.0)).bg(c(BORDER_SUBTLE)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Bulk ToS Classification (gemini-decision-2)"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child(if has_gemini {
                                        "Classifies text cards in subject batches of 25 and image cards multimodally. Checkpointed per batch to SQLite; flags <40% confidence for review."
                                    } else {
                                        "Add a Gemini API key (AIza...) above to unlock zero-output-token bulk PRC ToS classification."
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded_full()
                            .bg(if has_gemini {
                                c(ACCENT_TINT)
                            } else {
                                c(BG_SURFACE_ALT)
                            })
                            .border_1()
                            .border_color(if has_gemini {
                                c(BORDER_ACCENT)
                            } else {
                                c(BORDER_SUBTLE)
                            })
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(if has_gemini {
                                c(ACCENT)
                            } else {
                                c(TEXT_MUTED)
                            })
                            .child(if has_gemini {
                                "Unlocked"
                            } else {
                                "Needs Gemini Key"
                            }),
                    ),
            );

        if has_gemini {
            groq_card = groq_card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .flex_wrap()
                    .child(lab_button(
                        "set-tos-mode-unclassified",
                        "Unclassified Only",
                        None,
                        if bulk_mode == BulkTosMode::UnclassifiedOnly {
                            BtnVariant::ActiveFilter
                        } else {
                            BtnVariant::Secondary
                        },
                        cx.listener(|this, _, _, cx| {
                            if !this
                                .settings
                                .bulk_tos_progress
                                .as_ref()
                                .map(|p| p.running)
                                .unwrap_or(false)
                            {
                                this.settings.bulk_tos_mode = BulkTosMode::UnclassifiedOnly;
                                cx.notify();
                            }
                        }),
                    ))
                    .child(lab_button(
                        "set-tos-mode-all",
                        "Reclassify All",
                        None,
                        if bulk_mode == BulkTosMode::ReclassifyAll {
                            BtnVariant::ActiveFilter
                        } else {
                            BtnVariant::Secondary
                        },
                        cx.listener(|this, _, _, cx| {
                            if !this
                                .settings
                                .bulk_tos_progress
                                .as_ref()
                                .map(|p| p.running)
                                .unwrap_or(false)
                            {
                                this.settings.bulk_tos_mode = BulkTosMode::ReclassifyAll;
                                cx.notify();
                            }
                        }),
                    ))
                    .child(lab_button(
                        "set-tos-free-tier-pacing",
                        if free_tier_pacing {
                            "Free Tier Pacing (50k TPM): On"
                        } else {
                            "Free Tier Pacing (50k TPM): Off"
                        },
                        None,
                        if free_tier_pacing {
                            BtnVariant::Primary
                        } else {
                            BtnVariant::Secondary
                        },
                        cx.listener(|this, _, _, cx| {
                            if !this
                                .settings
                                .bulk_tos_progress
                                .as_ref()
                                .map(|p| p.running)
                                .unwrap_or(false)
                            {
                                this.settings.bulk_tos_free_tier_pacing =
                                    !this.settings.bulk_tos_free_tier_pacing;
                                cx.notify();
                            }
                        }),
                    ))
                    .when(!bulk_running, |this| {
                        this.child(lab_button(
                            "set-tos-bulk-start",
                            "Classify Database",
                            Some("sparkles"),
                            BtnVariant::Primary,
                            cx.listener(|this, _, _, cx| {
                                let ai = this.services.groq.clone();
                                let db = this.services.db.clone();
                                let images_dir = this.services.config.resolve_images_path();
                                let images_index = this.services.images.clone();
                                let rt = this.rt.clone();
                                let control = BulkTosControl::default();
                                let opts = BulkTosOptions {
                                    mode: this.settings.bulk_tos_mode,
                                    free_tier_pacing: this.settings.bulk_tos_free_tier_pacing,
                                    confidence_threshold: TOS_CONFIDENCE_THRESHOLD,
                                };
                                this.settings.bulk_tos_control = Some(control.clone());
                                this.settings.bulk_tos_progress = Some(BulkTosProgress {
                                    running: true,
                                    status_message: "Starting Gemini Decision 2...".into(),
                                    ..Default::default()
                                });
                                cx.notify();

                                let (tx, mut rx) =
                                    tokio::sync::mpsc::unbounded_channel::<BulkTosProgress>();
                                let handle = rt.spawn(async move {
                                    ai.run_bulk_tos_classification(
                                        &db,
                                        &images_dir,
                                        &images_index,
                                        opts,
                                        control,
                                        move |p| {
                                            let _ = tx.send(p);
                                        },
                                    )
                                    .await
                                });

                                cx.spawn(async move |entity, cx| {
                                    while let Some(prog) = rx.recv().await {
                                        let _ = entity.update(cx, |app, cx| {
                                            app.settings.bulk_tos_progress = Some(prog);
                                            cx.notify();
                                        });
                                    }
                                    match handle.await {
                                        Ok(final_res) => {
                                            let _ = entity.update(cx, |app, cx| {
                                                match final_res {
                                                    Ok(final_prog) => {
                                                        let msg = final_prog.status_message.clone();
                                                        app.settings.bulk_tos_progress =
                                                            Some(final_prog);
                                                        app.settings.bulk_tos_control = None;
                                                        app.reload_library();
                                                        app.set_toast(msg, false, cx);
                                                    }
                                                    Err(err) => {
                                                        if let Some(ref mut p) =
                                                            app.settings.bulk_tos_progress
                                                        {
                                                            p.running = false;
                                                            p.paused = false;
                                                            p.status_message = err.clone();
                                                        }
                                                        app.settings.bulk_tos_control = None;
                                                        app.set_toast(err, true, cx);
                                                    }
                                                }
                                                cx.notify();
                                            });
                                        }
                                        Err(join_err) => {
                                            let err = format!("Classification task crashed: {join_err}");
                                            let _ = entity.update(cx, |app, cx| {
                                                if let Some(ref mut p) =
                                                    app.settings.bulk_tos_progress
                                                {
                                                    p.running = false;
                                                    p.paused = false;
                                                    p.status_message = err.clone();
                                                }
                                                app.settings.bulk_tos_control = None;
                                                app.set_toast(err, true, cx);
                                                cx.notify();
                                            });
                                        }
                                    }
                                })
                                .detach();
                            }),
                        ))
                    })
                    .when(bulk_running, |this| {
                        this.child(lab_button(
                            "set-tos-bulk-pause",
                            if bulk_paused { "Resume" } else { "Pause" },
                            Some(if bulk_paused { "play" } else { "pause" }),
                            BtnVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                if let Some(ref ctrl) = this.settings.bulk_tos_control {
                                    let next = !ctrl.is_paused();
                                    ctrl.set_paused(next);
                                    if let Some(ref mut p) = this.settings.bulk_tos_progress {
                                        p.paused = next;
                                    }
                                    cx.notify();
                                }
                            }),
                        ))
                        .child(lab_button(
                            "set-tos-bulk-stop",
                            "Stop",
                            Some("trash"),
                            BtnVariant::Danger,
                            cx.listener(|this, _, _, cx| {
                                if let Some(ref ctrl) = this.settings.bulk_tos_control {
                                    ctrl.cancel();
                                    cx.notify();
                                }
                            }),
                        ))
                    }),
            );

            if let Some(ref prog) = self.settings.bulk_tos_progress {
                let pct = if prog.total > 0 {
                    (prog.processed as f32 / prog.total as f32).clamp(0.0, 1.0)
                } else if prog.done {
                    1.0
                } else {
                    0.0
                };
                groq_card = groq_card.child(
                    div()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_SECONDARY))
                                .child(prog.status_message.clone())
                                .child(format!(
                                    "{}/{} ({:.0}%)",
                                    prog.processed,
                                    prog.total,
                                    pct * 100.0
                                )),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded_full()
                                .bg(c(BORDER_SUBTLE))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(pct))
                                        .bg(c(ACCENT)),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_MUTED))
                                .child(format!(
                                    "Applied: {} · Flagged (<40%): {} · Images: {} · Errors: {}",
                                    prog.applied,
                                    prog.flagged_low_conf,
                                    prog.multimodal_processed,
                                    prog.errors
                                )),
                        ),
                );
            }
        }

        // 3. Reading Voice (Auto-detected per OS: Linux Piper / macOS Native / Windows Native)
        let tts_backend = TtsBackend::current();
        let is_linux_piper = tts_backend == TtsBackend::PiperLinux;
        let mut voice_pills = div().flex().items_center().gap(px(8.0)).flex_wrap();
        for (i, voice) in self.settings.available_voices.iter().enumerate() {
            let active = current_voice.as_deref() == Some(voice.id.as_str());
            let id_owned = voice.id.clone();
            let pill_label = if voice.recommended {
                format!("{} ★ Recommended", voice.label)
            } else {
                voice.label.clone()
            };
            voice_pills = voice_pills.child(lab_button(
                ("set-voice", i),
                pill_label,
                None,
                if active {
                    BtnVariant::ActiveFilter
                } else {
                    BtnVariant::Secondary
                },
                cx.listener(move |this, _, _, cx| {
                    let v = id_owned.clone();
                    if let Ok(u) = this
                        .services
                        .ui_state
                        .update(|s| s.tts_piper_model_path = Some(v))
                    {
                        this.ui_state = u;
                    }
                    this.set_toast("Reading voice updated", false, cx);
                }),
            ));
        }

        let tts_subtitle = match tts_backend {
            TtsBackend::PiperLinux => {
                "Offline neural TTS via Piper on Linux. Recommended voice model: en_US-ryan-medium.onnx."
            }
            TtsBackend::MacOsNative => {
                "Automatically detected macOS — using native system voices (Enhanced / Premium / Siri voices prioritized)."
            }
            TtsBackend::WindowsNative => {
                "Automatically detected Windows — using native OneCore / Natural system voices."
            }
        };

        let tts_card = Self::settings_section(
            tts_backend.display_title(),
            "volume",
            Some((
                if tts_on {
                    "Enabled".into()
                } else {
                    "Off".into()
                },
                tts_on,
            )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .flex_wrap()
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child(tts_subtitle),
                )
                .when(is_linux_piper, |this| {
                    this.child(lab_button(
                        "set-piper-repo-link",
                        "github.com/rhasspy/piper",
                        Some("external-link"),
                        BtnVariant::Ghost,
                        cx.listener(|_this, _, _, cx| {
                            cx.open_url("https://github.com/rhasspy/piper");
                        }),
                    ))
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .flex_wrap()
                .child(lab_button(
                    "set-tts-toggle",
                    if tts_on {
                        "Voice Reading: On"
                    } else {
                        "Voice Reading: Off"
                    },
                    Some("volume"),
                    if tts_on {
                        BtnVariant::Primary
                    } else {
                        BtnVariant::Secondary
                    },
                    cx.listener(|this, _, _, cx| {
                        let next = !this.ui_state.tts_enabled;
                        if let Ok(u) = this.services.ui_state.update(|s| s.tts_enabled = next) {
                            this.ui_state = u;
                        }
                        cx.notify();
                    }),
                ))
                .child(lab_button(
                    "set-tts-test",
                    "Test Voice",
                    Some("play"),
                    BtnVariant::Secondary,
                    cx.listener(|this, _, _, cx| {
                        this.speak_text(
                            "ECEngine native Rust engine ready for board exam review.".into(),
                            cx,
                        );
                    }),
                ))
                .when(is_linux_piper, |this| {
                    this.child(lab_button(
                        "set-tts-browse",
                        "Browse .onnx...",
                        Some("folder"),
                        BtnVariant::Secondary,
                        cx.listener(|_this, _, _, cx| {
                            let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                                files: true,
                                directories: false,
                                multiple: false,
                                prompt: Some("Select Piper ONNX Voice Model".into()),
                            });
                            cx.spawn(async move |this, cx| {
                                let Some(p) = rx
                                    .await
                                    .ok()
                                    .and_then(|r| r.ok())
                                    .flatten()
                                    .and_then(|v| v.into_iter().next())
                                else {
                                    return;
                                };
                                let _ = this.update(cx, |app, cx| {
                                    let s = p.to_string_lossy().to_string();
                                    if !check_voice_model_configured(&s) {
                                        app.set_toast(
                                            "Missing matching .onnx.json sidecar next to selected voice model",
                                            true,
                                            cx,
                                        );
                                        return;
                                    }
                                    if let Ok(u) = app
                                        .services
                                        .ui_state
                                        .update(|st| st.tts_piper_model_path = Some(s))
                                    {
                                        app.ui_state = u;
                                    }
                                    app.set_toast("Custom voice model selected", false, cx);
                                });
                            })
                            .detach();
                        }),
                    ))
                }),
        )
        .when_some(current_voice, |this, vp| {
            this.child(
                div()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child(vp),
            )
        })
        .when(!self.settings.available_voices.is_empty(), |this| {
            this.child(voice_pills)
        });

        // 4. Board Exam Schedule
        let exam_card = Self::settings_section("Board Exam Schedule", "calendar", None).child(
            div()
                .flex()
                .items_end()
                .gap(px(12.0))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(TEXT_SECONDARY))
                                .child("Exam target (YYYY-MM-DD)"),
                        )
                        .child(Input::new(&self.settings.exam_date_input)),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(TEXT_SECONDARY))
                                .child("Preboard target (optional)"),
                        )
                        .child(Input::new(&self.settings.preboard_date_input)),
                )
                .child(lab_button(
                    "set-save-dates",
                    "Save Dates",
                    Some("save"),
                    BtnVariant::Primary,
                    cx.listener(|this, _, _, cx| {
                        let ex = this.settings.exam_date_input.read(cx).value().trim().to_string();
                        let pb = this
                            .settings
                            .preboard_date_input
                            .read(cx)
                            .value()
                            .trim()
                            .to_string();
                        if !ex.is_empty() && !is_valid_iso_date(&ex) {
                            this.set_toast(
                                "Invalid exam target date — use YYYY-MM-DD",
                                true,
                                cx,
                            );
                            return;
                        }
                        if !pb.is_empty() && !is_valid_iso_date(&pb) {
                            this.set_toast(
                                "Invalid preboard date — use YYYY-MM-DD",
                                true,
                                cx,
                            );
                            return;
                        }
                        let ex_opt = Some(if ex.is_empty() { None } else { Some(ex) });
                        let pb_opt = Some(if pb.is_empty() { None } else { Some(pb) });
                        let patch = SettingsPatch {
                            exam_date: ex_opt,
                            preboard_date: pb_opt,
                            ..Default::default()
                        };
                        match this.services.config.update_settings(&patch) {
                            Ok(()) => {
                                this.config = this.services.config.get_config();
                                this.set_toast("Exam target dates saved", false, cx);
                            }
                            Err(e) => {
                                this.set_toast(format!("Failed to save dates: {e}"), true, cx);
                            }
                        }
                    }),
                )),
        );

        // 5. Storage & Backups
        let reset_armed = self.settings.reset_armed;
        let storage_card = Self::settings_section("Storage & Backups", "database", None)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_MUTED))
                                    .child("SQLite database"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(db_path.to_string_lossy().to_string()),
                            ),
                    )
                    .child(lab_button(
                        "set-change-db",
                        "Change DB...",
                        Some("folder"),
                        BtnVariant::Secondary,
                        cx.listener(|_this, _, _, cx| {
                            let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                                files: true,
                                directories: false,
                                multiple: false,
                                prompt: Some("Select SQLite Database".into()),
                            });
                            cx.spawn(async move |this, cx| {
                                let Some(p) = rx
                                    .await
                                    .ok()
                                    .and_then(|r| r.ok())
                                    .flatten()
                                    .and_then(|v| v.into_iter().next())
                                else {
                                    return;
                                };
                                let _ = this.update(cx, |app, cx| {
                                    let _ = app.services.config.set_db_path(&p.to_string_lossy());
                                    app.config = app.services.config.get_config();
                                    app.settings.refresh_config_cache(&app.services);
                                    app.set_toast(
                                        "Database path saved (restart app to switch DB)",
                                        false,
                                        cx,
                                    );
                                });
                            })
                            .detach();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_MUTED))
                                    .child("Images directory"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(images_path.to_string_lossy().to_string()),
                            ),
                    )
                    .child(lab_button(
                        "set-change-img",
                        "Change Folder...",
                        Some("folder"),
                        BtnVariant::Secondary,
                        cx.listener(|_this, _, _, cx| {
                            let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                                files: false,
                                directories: true,
                                multiple: false,
                                prompt: Some("Select Images Directory".into()),
                            });
                            cx.spawn(async move |this, cx| {
                                let Some(p) = rx
                                    .await
                                    .ok()
                                    .and_then(|r| r.ok())
                                    .flatten()
                                    .and_then(|v| v.into_iter().next())
                                else {
                                    return;
                                };
                                let _ = this.update(cx, |app, cx| {
                                    let _ =
                                        app.services.config.set_images_path(&p.to_string_lossy());
                                    app.services.images.invalidate();
                                    app.config = app.services.config.get_config();
                                    app.settings.refresh_config_cache(&app.services);
                                    app.set_toast("Images folder updated", false, cx);
                                });
                            })
                            .detach();
                        }),
                    )),
            )
            .child(div().w_full().h(px(1.0)).bg(c(BORDER_SUBTLE)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(lab_button(
                        "set-backup",
                        "Export Full Backup (SQLite + Images Folder)",
                        Some("download"),
                        BtnVariant::Primary,
                        cx.listener(|this, _, _, cx| {
                            let db = this.services.db.clone();
                            let imgs = this.services.config.resolve_images_path();
                            let rt = this.rt.clone();
                            let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                                files: false,
                                directories: true,
                                multiple: false,
                                prompt: Some("Select Backup Destination Folder".into()),
                            });
                            cx.spawn(async move |entity, cx| {
                                let Some(dest_folder) = rx
                                    .await
                                    .ok()
                                    .and_then(|r| r.ok())
                                    .flatten()
                                    .and_then(|v| v.into_iter().next())
                                else {
                                    return;
                                };
                                let _ = entity.update(cx, |app, cx| {
                                    app.set_toast("Exporting full backup...", false, cx);
                                });
                                let res = rt
                                    .spawn(async move {
                                        db.call(move |conn| {
                                            export_database_and_images(conn, &imgs, &dest_folder)
                                        })
                                        .await
                                    })
                                    .await;
                                let _ = entity.update(cx, |app, cx| match res {
                                    Ok(Ok(())) => app.set_toast(
                                        "Exported ecengine.sqlite + ece-images.zip",
                                        false,
                                        cx,
                                    ),
                                    Ok(Err(e)) => {
                                        app.set_toast(format!("Backup failed: {e}"), true, cx)
                                    }
                                    Err(e) => {
                                        app.set_toast(format!("Backup task error: {e}"), true, cx)
                                    }
                                });
                            })
                            .detach();
                        }),
                    ))
                    .child(lab_button(
                        "set-import-anki",
                        "Import Anki .apkg",
                        Some("upload"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.anki_open_import_picker(cx);
                        }),
                    ))
                    .child(lab_button(
                        "set-export-json-decks",
                        "Export Decks (JSON / .apkg)",
                        Some("download"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            if let Ok(catalog) =
                                this.services.db.call_blocking(|conn| get_deck_catalog(conn))
                            {
                                this.settings.export_selected_ids =
                                    catalog.iter().map(|r| r.id.clone()).collect();
                                this.settings.export_catalog = catalog;
                                this.settings.export_subject_filter = None;
                                this.settings.show_json_export_modal = true;
                                cx.notify();
                            }
                        }),
                    ))
                    .child(lab_button(
                        "set-import-json-decks",
                        "Import JSON Decks",
                        Some("upload"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                                files: true,
                                directories: false,
                                multiple: false,
                                prompt: Some("Select ECEngine JSON Deck Bundle".into()),
                            });
                            let db = this.services.db.clone();
                            let rt = this.rt.clone();
                            cx.spawn(async move |entity, cx| {
                                let Some(path) = rx
                                    .await
                                    .ok()
                                    .and_then(|r| r.ok())
                                    .flatten()
                                    .and_then(|v| v.into_iter().next())
                                else {
                                    return;
                                };
                                let analyzed = rt
                                    .spawn(async move {
                                        let raw = std::fs::read_to_string(&path).map_err(|e| {
                                            ecengine_core::CoreError::Other(format!(
                                                "Failed to read JSON file: {e}"
                                            ))
                                        })?;
                                        let payload: DeckPayload = serde_json::from_str(&raw)
                                            .map_err(|e| {
                                                ecengine_core::CoreError::Other(format!(
                                                    "Invalid deck JSON format: {e}"
                                                ))
                                            })?;
                                        let payload_for_db = payload.clone();
                                        let rows = db
                                            .call(move |conn| {
                                                analyze_import(conn, &payload_for_db)
                                            })
                                            .await?;
                                        Ok::<_, ecengine_core::CoreError>((payload, rows))
                                    })
                                    .await;
                                let _ = entity.update(cx, |app, cx| match analyzed {
                                    Ok(Ok((payload, rows))) => {
                                        let mut sel = HashSet::new();
                                        let mut res = HashMap::new();
                                        for r in &rows {
                                            if r.status != ImportStatus::Identical {
                                                sel.insert(r.id.clone());
                                            }
                                            if r.status == ImportStatus::Conflict {
                                                res.insert(r.id.clone(), Resolution::Overwrite);
                                            }
                                        }
                                        app.settings.import_payload = Some(payload);
                                        app.settings.import_analysis = rows;
                                        app.settings.import_selected_ids = sel;
                                        app.settings.import_resolutions = res;
                                        app.settings.show_json_import_modal = true;
                                        cx.notify();
                                    }
                                    Ok(Err(e)) => app.set_toast(
                                        format!("Import analysis failed: {e}"),
                                        true,
                                        cx,
                                    ),
                                    Err(e) => {
                                        app.set_toast(format!("Import task error: {e}"), true, cx)
                                    }
                                });
                            })
                            .detach();
                        }),
                    )),
            )
            .child(div().w_full().h(px(1.0)).bg(c(BORDER_SUBTLE)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_MUTED))
                            .child("DANGER ZONE (AUTOMATICALLY CREATES A WAL BACKUP FIRST)"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .flex_wrap()
                            .child(lab_button(
                                "set-reset-prog",
                                if reset_armed {
                                    "Click Again to Confirm Progress Reset"
                                } else {
                                    "Reset Study Progress"
                                },
                                Some("trash"),
                                BtnVariant::Danger,
                                cx.listener(|this, _, _, cx| {
                                    if !this.settings.reset_armed {
                                        this.settings.reset_armed = true;
                                        this.settings.reset_elo_armed = false;
                                        this.settings.clear_all_armed = false;
                                        cx.notify();
                                        return;
                                    }
                                    this.settings.reset_armed = false;
                                    let db = this.services.db.clone();
                                    let db_p = this.services.config.resolve_db_path();
                                    let rt = this.rt.clone();
                                    this.set_toast(
                                        "Backing up & resetting study progress...",
                                        false,
                                        cx,
                                    );
                                    cx.spawn(async move |entity, cx| {
                                        let res = rt
                                            .spawn(async move {
                                                db.call(move |conn| {
                                                    reset_progress(conn, Some(&db_p))
                                                })
                                                .await
                                            })
                                            .await;
                                        let _ = entity.update(cx, |app, cx| match res {
                                            Ok(Ok(())) => {
                                                app.reload_library();
                                                app.dashboard_refresh();
                                                app.set_toast("Study progress reset", false, cx);
                                            }
                                            Ok(Err(e)) => app.set_toast(
                                                format!("Reset failed: {e}"),
                                                true,
                                                cx,
                                            ),
                                            Err(e) => app.set_toast(
                                                format!("Reset task error: {e}"),
                                                true,
                                                cx,
                                            ),
                                        });
                                    })
                                    .detach();
                                }),
                            ))
                            .child(lab_button(
                                "set-reset-elo",
                                if self.settings.reset_elo_armed {
                                    "Click Again to Confirm ELO Reset"
                                } else {
                                    "Reset Gauntlet ELO"
                                },
                                Some("refresh"),
                                BtnVariant::Danger,
                                cx.listener(|this, _, _, cx| {
                                    if !this.settings.reset_elo_armed {
                                        this.settings.reset_elo_armed = true;
                                        this.settings.reset_armed = false;
                                        this.settings.clear_all_armed = false;
                                        cx.notify();
                                        return;
                                    }
                                    this.settings.reset_elo_armed = false;
                                    let db = this.services.db.clone();
                                    let rt = this.rt.clone();
                                    cx.spawn(async move |entity, cx| {
                                        let res = rt
                                            .spawn(async move {
                                                db.call(|conn| reset_ratings(conn)).await
                                            })
                                            .await;
                                        let _ = entity.update(cx, |app, cx| match res {
                                            Ok(Ok(())) => {
                                                app.dashboard_refresh();
                                                app.set_toast(
                                                    "Gauntlet ELO ratings reset to 500",
                                                    false,
                                                    cx,
                                                );
                                            }
                                            Ok(Err(e)) => app.set_toast(
                                                format!("ELO reset failed: {e}"),
                                                true,
                                                cx,
                                            ),
                                            Err(e) => app.set_toast(
                                                format!("ELO reset task error: {e}"),
                                                true,
                                                cx,
                                            ),
                                        });
                                    })
                                    .detach();
                                }),
                            ))
                            .child(lab_button(
                                "set-clear-all-decks",
                                if self.settings.clear_all_armed {
                                    "Click Again to Wipe ALL Decks"
                                } else {
                                    "Clear All Decks"
                                },
                                Some("trash"),
                                BtnVariant::Danger,
                                cx.listener(|this, _, _, cx| {
                                    if !this.settings.clear_all_armed {
                                        this.settings.clear_all_armed = true;
                                        this.settings.reset_armed = false;
                                        this.settings.reset_elo_armed = false;
                                        cx.notify();
                                        return;
                                    }
                                    this.settings.clear_all_armed = false;
                                    if let Some(ref ctrl) = this.settings.bulk_tos_control {
                                        ctrl.cancel();
                                    }
                                    let db = this.services.db.clone();
                                    let db_p = this.services.config.resolve_db_path();
                                    let rt = this.rt.clone();
                                    this.set_toast("Backing up & clearing all decks...", false, cx);
                                    cx.spawn(async move |entity, cx| {
                                        let res = rt
                                            .spawn(async move {
                                                db.call(move |conn| {
                                                    clear_all_data(conn, Some(&db_p))
                                                })
                                                .await
                                            })
                                            .await;
                                        let _ = entity.update(cx, |app, cx| match res {
                                            Ok(Ok(())) => {
                                                app.analytics.loaded = false;
                                                app.analytics.card_search_loaded = false;
                                                app.analytics.card_search_cards.clear();
                                                app.analytics.inspected_cards.clear();
                                                app.analytics.ai_explanations.clear();
                                                app.gauntlet.summary = None;
                                                app.reload_library();
                                                app.dashboard_refresh();
                                                app.gauntlet_refresh();
                                                app.set_toast(
                                                    "All decks & progress cleared (backup saved)",
                                                    false,
                                                    cx,
                                                );
                                            }
                                            Ok(Err(e)) => app.set_toast(
                                                format!("Clear failed: {e}"),
                                                true,
                                                cx,
                                            ),
                                            Err(e) => app.set_toast(
                                                format!("Clear task error: {e}"),
                                                true,
                                                cx,
                                            ),
                                        });
                                    })
                                    .detach();
                                }),
                            )),
                    ),
            );

        // 6. About & Updates
        let version = env!("CARGO_PKG_VERSION");
        let checking = self.settings.checking_update;
        let auto_check_updates = self.config.auto_check_updates.unwrap_or(true);
        let update_card = Self::settings_section(
            "About & Updates",
            "shield",
            Some((format!("v{version} · GPUI Native"), true)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_sm()
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_PRIMARY))
                        .child(format!(
                            "ECEngine v{version} © vtajaros · Pure-Rust GPUI + Typst + SQLite engine"
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .flex_wrap()
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_MUTED))
                                .child("Repo:"),
                        )
                        .child(lab_button(
                            "set-about-repo",
                            "github.com/vtajaros/ECEngine",
                            Some("external-link"),
                            BtnVariant::Ghost,
                            cx.listener(|_this, _, _, cx| {
                                cx.open_url("https://github.com/vtajaros/ECEngine");
                            }),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .flex_wrap()
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_MUTED))
                                .child("Companion Mobile App:"),
                        )
                        .child(lab_button(
                            "set-about-companion",
                            "github.com/vtajaros/ECEngine-companion-app",
                            Some("external-link"),
                            BtnVariant::Ghost,
                            cx.listener(|_this, _, _, cx| {
                                cx.open_url("https://github.com/vtajaros/ECEngine-companion-app");
                            }),
                        )),
                ),
        )
        .child(div().w_full().h(px(1.0)).bg(c(BORDER_SUBTLE)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(TEXT_PRIMARY))
                                .child("Auto-Check Updates on Start"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(c(TEXT_MUTED))
                                .child("Automatically check GitHub for new ECEngine releases when the app launches"),
                        ),
                )
                .child(lab_button(
                    "set-auto-check-updates",
                    if auto_check_updates { "On" } else { "Off" },
                    Some("refresh"),
                    if auto_check_updates {
                        BtnVariant::Primary
                    } else {
                        BtnVariant::Secondary
                    },
                    cx.listener(|this, _, _, cx| {
                        let next = !this.config.auto_check_updates.unwrap_or(true);
                        let patch = SettingsPatch {
                            auto_check_updates: Some(next),
                            ..Default::default()
                        };
                        if this.services.config.update_settings(&patch).is_ok() {
                            this.config = this.services.config.get_config();
                            cx.notify();
                        }
                    }),
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .flex_wrap()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_SECONDARY))
                                .child(
                                    self.settings
                                        .update_status
                                        .clone()
                                        .unwrap_or_else(|| "GitHub Releases updater ready".into()),
                                ),
                        )
                        .when_some(self.update_modal_info.clone(), |this, info| {
                            let ver = info
                                .latest_version
                                .clone()
                                .unwrap_or_else(|| "latest".into());
                            this.child(lab_button(
                                "set-open-update-modal",
                                format!("View Update v{ver}"),
                                Some("download"),
                                BtnVariant::Primary,
                                cx.listener(move |this, _, _, cx| {
                                    this.open_update_modal(info.clone(), cx);
                                }),
                            ))
                        })
                        .when_some(self.settings.update_release_url.clone(), |this, url| {
                            this.child(lab_button(
                                "set-open-release-url",
                                "GitHub Release",
                                Some("external-link"),
                                BtnVariant::Secondary,
                                cx.listener(move |_this, _, _, cx| {
                                    cx.open_url(&url);
                                }),
                            ))
                        }),
                )
                .child(lab_button(
                    "set-check-update",
                    if checking {
                        "Checking..."
                    } else {
                        "Check for Updates"
                    },
                    Some("refresh"),
                    BtnVariant::Secondary,
                    cx.listener(|this, _, _, cx| {
                        if this.settings.checking_update {
                            return;
                        }
                        this.settings.checking_update = true;
                        let rt = this.rt.clone();
                        let current = env!("CARGO_PKG_VERSION").to_string();
                        cx.notify();
                        cx.spawn(async move |entity, cx| {
                            let res = rt
                                .spawn(async move { check_for_update(&current, true).await })
                                .await;
                            let _ = entity.update(cx, |app, cx| {
                                app.settings.checking_update = false;
                                match res {
                                    Ok(info) => {
                                        if let Some(err) = info.error {
                                            app.settings.update_status =
                                                Some(format!("Update check failed: {err}"));
                                            app.settings.update_release_url = None;
                                        } else {
                                            let ver = info
                                                .latest_version
                                                .clone()
                                                .unwrap_or_else(|| "latest".into());
                                            app.settings.update_release_url =
                                                if info.update_available {
                                                    info.release_url.clone()
                                                } else {
                                                    None
                                                };
                                            app.settings.update_status = Some(if info.update_available {
                                                format!("Update available: v{ver}")
                                            } else {
                                                format!("Up to date (v{ver})")
                                            });
                                            if info.update_available {
                                                app.open_update_modal(info, cx);
                                            } else {
                                                app.update_modal_info = None;
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        app.settings.update_status =
                                            Some(format!("Task error: {e}"));
                                    }
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    }),
                )),
        );

        // Workspace Customization (Profiles, Custom Subjects & 2-Col Sidebar Module Switches)
        const OPTIONAL_TABS: &[(&str, &str, &str)] = &[
            ("looksfam", "LooksFam", "brain"),
            ("flashcards", "Flashcards", "layers"),
            ("formulas", "Formulas", "sigma"),
            ("gauntlet", "Gauntlet", "flame"),
            ("analytics", "Analytics", "bar-chart"),
            ("tos", "EELE ToS", "book-open"),
            ("checklist", "Checklist", "check-square"),
            ("editor", "Add Decks", "edit"),
        ];
        let active_profile_name = self.config.active_profile_name().to_string();

        // Profile selector chips: built-in ECE default + user-saved profiles
        let mut profile_chips = div().flex().flex_wrap().items_center().gap(px(7.0));
        let ece_active = active_profile_name.eq_ignore_ascii_case("ECE");
        profile_chips = profile_chips.child(
            div()
                .id("settings-profile-ece")
                .px(px(11.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .bg(if ece_active {
                    c(ACCENT_TINT)
                } else {
                    c(BG_SURFACE_ALT)
                })
                .border_1()
                .border_color(if ece_active {
                    c(ACCENT)
                } else {
                    c(BORDER_SUBTLE)
                })
                .flex()
                .items_center()
                .gap(px(6.0))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| {
                    if let Ok(updated) = this.services.config.load_workspace_profile("ECE") {
                        this.config = updated.clone();
                        for (code, input) in [
                            ("MATH", &this.settings.subj_math_input),
                            ("GEAS", &this.settings.subj_geas_input),
                            ("ELECS", &this.settings.subj_elecs_input),
                            ("EST", &this.settings.subj_est_input),
                            ("ECT", &this.settings.subj_ect_input),
                        ] {
                            let val = updated
                                .subject_labels
                                .get(code)
                                .cloned()
                                .unwrap_or_default();
                            input.update(cx, |st, cx| st.set_value(val, window, cx));
                        }
                        this.settings
                            .sync_subject_color_pickers(&updated, window, cx);
                        this.sound.play(SoundCue::Flip);
                        this.set_toast("Switched to ECE default profile", false, cx);
                    }
                }))
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(if ece_active {
                            c(ACCENT)
                        } else {
                            c(TEXT_PRIMARY)
                        })
                        .child("ECE"),
                )
                .child(
                    div()
                        .text_size(px(9.5))
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child("DEFAULT"),
                ),
        );

        for (pi, prof) in self.config.workspace_profiles.iter().enumerate() {
            if prof.name.eq_ignore_ascii_case("ECE") {
                continue;
            }
            let is_active = active_profile_name.eq_ignore_ascii_case(&prof.name);
            let pname_load = prof.name.clone();
            let pname_del = prof.name.clone();
            profile_chips = profile_chips.child(
                div()
                    .id(("settings-profile-item", pi))
                    .pl(px(11.0))
                    .pr(px(7.0))
                    .py(px(5.5))
                    .rounded(px(7.0))
                    .bg(if is_active {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_SURFACE_ALT)
                    })
                    .border_1()
                    .border_color(if is_active {
                        c(ACCENT)
                    } else {
                        c(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Ok(updated) =
                            this.services.config.load_workspace_profile(&pname_load)
                        {
                            this.config = updated.clone();
                            for (code, input) in [
                                ("MATH", &this.settings.subj_math_input),
                                ("GEAS", &this.settings.subj_geas_input),
                                ("ELECS", &this.settings.subj_elecs_input),
                                ("EST", &this.settings.subj_est_input),
                                ("ECT", &this.settings.subj_ect_input),
                            ] {
                                let val = updated
                                    .subject_labels
                                    .get(code)
                                    .cloned()
                                    .unwrap_or_default();
                                input.update(cx, |st, cx| st.set_value(val, window, cx));
                            }
                            this.settings
                                .sync_subject_color_pickers(&updated, window, cx);
                            this.sound.play(SoundCue::Flip);
                            this.set_toast(
                                format!("Loaded profile '{}'", pname_load),
                                false,
                                cx,
                            );
                        }
                    }))
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(if is_active {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(if is_active {
                                c(ACCENT)
                            } else {
                                c(TEXT_PRIMARY)
                            })
                            .child(prof.name.clone()),
                    )
                    .child(
                        div()
                            .id(("settings-profile-del", pi))
                            .p(px(2.0))
                            .rounded(px(4.0))
                            .hover(|s| s.bg(c(BG_SURFACE)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Ok(updated) =
                                    this.services.config.delete_workspace_profile(&pname_del)
                                {
                                    this.config = updated;
                                    this.set_toast(
                                        format!("Deleted profile '{}'", pname_del),
                                        false,
                                        cx,
                                    );
                                }
                            }))
                            .child(icon("x", 11.0, c(TEXT_MUTED))),
                    ),
            );
        }

        // Unified 2-Column Subject Cards Grid (built-in ECE + custom subjects, all with
        // native square ColorPicker popover + hex readout + remove button)
        let active_subjects = self.config.active_subjects();
        let has_builtin_visible = active_subjects
            .iter()
            .any(|s| matches!(s.as_str(), "MATH" | "GEAS" | "ELECS" | "EST" | "ECT"));
        let mut subject_cards_grid = div().w_full().flex().flex_col().gap(px(6.0));
        for (si, subj) in active_subjects.into_iter().enumerate() {
            let rgb = self.config.subject_color_rgb(&subj);
            let rgb_shift = (rgb & 0x00FF_FFFF) << 8;
            let hex_label = format!("#{:06X}", rgb & 0x00FF_FFFF);
            let picker_state = self
                .settings
                .ensure_subject_color_picker(&subj, rgb, window, cx);
            let builtin_input = match subj.as_str() {
                "MATH" => Some(&self.settings.subj_math_input),
                "GEAS" => Some(&self.settings.subj_geas_input),
                "ELECS" => Some(&self.settings.subj_elecs_input),
                "EST" => Some(&self.settings.subj_est_input),
                "ECT" => Some(&self.settings.subj_ect_input),
                _ => None,
            };
            let subj_rm = subj.clone();
            let title_body: AnyElement = if let Some(input_entity) = builtin_input {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(input_entity).appearance(true)),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.0))
                            .font_family(FONT_MONO)
                            .text_color(gpui::rgba(rgb_shift | 0xDD))
                            .child(hex_label),
                    )
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .bg(gpui::rgba(rgb_shift | 0x24))
                            .border_1()
                            .border_color(gpui::rgba(rgb_shift | 0xA8))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(gpui::rgba(rgb_shift | 0xFF))
                            .child(subj.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.0))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(hex_label),
                    )
                    .into_any_element()
            };

            subject_cards_grid = subject_cards_grid.child(
                div()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(9.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_1()
                    .border_color(gpui::rgba(rgb_shift | 0x55))
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .child(ColorPicker::new(&picker_state).small())
                    .child(title_body)
                    .child(
                        div()
                            .id(("settings-rm-subj", si))
                            .p(px(4.0))
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(BG_SURFACE)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Ok(updated) =
                                    this.services.config.remove_custom_subject(&subj_rm)
                                {
                                    this.config = updated;
                                    this.sound.play(SoundCue::Flip);
                                    this.set_toast(
                                        format!("Removed subject '{}'", subj_rm),
                                        false,
                                        cx,
                                    );
                                }
                            }))
                            .child(icon("x", 12.0, c(TEXT_MUTED))),
                    ),
            );
        }

        // 2-Column Sidebar Module Toggle Switches (balanced 4x2 grid)
        let mut tab_grid = div().w_full().grid().grid_cols(2).gap(px(8.0));
        for (ti, &(tab_key, tab_label, tab_icon)) in OPTIONAL_TABS.iter().enumerate() {
            let enabled = !self.config.is_tab_disabled(tab_key);
            tab_grid = tab_grid.child(
                div()
                    .id(("settings-tab-toggle", ti))
                    .px(px(12.0))
                    .py(px(9.0))
                    .rounded(px(9.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_1()
                    .border_color(if enabled {
                        c(BORDER_DEFAULT)
                    } else {
                        c(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(BORDER_ACCENT)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let currently_disabled = this.config.is_tab_disabled(tab_key);
                        if let Ok(updated) = this
                            .services
                            .config
                            .set_tab_disabled(tab_key, !currently_disabled)
                        {
                            this.config = updated;
                            this.sound.play(SoundCue::Flip);
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(9.0))
                            .child(icon(
                                tab_icon,
                                15.0,
                                if enabled { c(ACCENT) } else { c(TEXT_MUTED) },
                            ))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(if enabled {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if enabled {
                                        c(TEXT_PRIMARY)
                                    } else {
                                        c(TEXT_MUTED)
                                    })
                                    .child(tab_label),
                            ),
                    )
                    .child(
                        // Sleek toggle switch pill
                        div()
                            .w(px(34.0))
                            .h(px(18.0))
                            .px(px(2.0))
                            .rounded_full()
                            .bg(if enabled {
                                c(ACCENT)
                            } else {
                                c(BG_SURFACE)
                            })
                            .border_1()
                            .border_color(if enabled {
                                c(ACCENT)
                            } else {
                                c(BORDER_DEFAULT)
                            })
                            .flex()
                            .items_center()
                            .justify_end()
                            .when(!enabled, |d| d.justify_start())
                            .child(
                                div()
                                    .size(px(12.0))
                                    .rounded_full()
                                    .bg(if enabled {
                                        c(0x0A0E0C_FF)
                                    } else {
                                        c(TEXT_MUTED)
                                    }),
                            ),
                    ),
            );
        }

        let workspace_card = Self::settings_section(
            "Workspace Customization",
            "sliders",
            Some((format!("PROFILE: {}", active_profile_name.to_uppercase()), true)),
        )
        .child(
            // 1. Workspace Profiles
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_SECONDARY))
                        .child("WORKSPACE PROFILES"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child("Save and switch between subject & tab presets. ECE is always available as the built-in default."),
                )
                .child(profile_chips)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.settings.profile_name_input).appearance(true)),
                        )
                        .child(lab_button(
                            "settings-save-profile",
                            "Save Profile",
                            Some("check"),
                            BtnVariant::Primary,
                            cx.listener(|this, _, window, cx| {
                                let name = this
                                    .settings
                                    .profile_name_input
                                    .read(cx)
                                    .value()
                                    .to_string();
                                match this.services.config.save_workspace_profile(&name) {
                                    Ok(updated) => {
                                        this.config = updated;
                                        this.settings
                                            .profile_name_input
                                            .update(cx, |st, cx| st.set_value("", window, cx));
                                        this.sound.play(SoundCue::Correct);
                                        this.set_toast(
                                            format!("Saved workspace profile '{}'", name.trim()),
                                            false,
                                            cx,
                                        );
                                    }
                                    Err(e) => {
                                        this.set_toast(format!("{e}"), true, cx);
                                    }
                                }
                            }),
                        )),
                ),
        )
        .child(
            // 2. Subject Titles & Custom Subjects
            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(9.0))
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_SECONDARY))
                        .child("SUBJECT TITLES & CUSTOM SUBJECTS"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child("Click any color square to pick a custom hex/spectrum color, rename or remove subjects, or add new ones."),
                )
                .child(subject_cards_grid)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.settings.new_subject_input).appearance(true)),
                        )
                        .child(lab_button(
                            "settings-add-custom-subj",
                            "Add Subject",
                            Some("plus"),
                            BtnVariant::Secondary,
                            cx.listener(|this, _, window, cx| {
                                let name = this
                                    .settings
                                    .new_subject_input
                                    .read(cx)
                                    .value()
                                    .to_string();
                                match this.services.config.add_custom_subject(&name) {
                                    Ok(updated) => {
                                        this.config = updated;
                                        this.settings
                                            .new_subject_input
                                            .update(cx, |st, cx| st.set_value("", window, cx));
                                        this.sound.play(SoundCue::Correct);
                                        this.set_toast(
                                            format!("Added subject '{}'", name.trim()),
                                            false,
                                            cx,
                                        );
                                    }
                                    Err(e) => {
                                        this.set_toast(format!("{e}"), true, cx);
                                    }
                                }
                            }),
                        ))
                        .when(has_builtin_visible, |d| {
                            d.child(lab_button(
                                "settings-save-subj-labels",
                                "Save Titles",
                                Some("check"),
                                BtnVariant::Primary,
                                cx.listener(|this, _, _, cx| {
                                    let mut map = std::collections::HashMap::new();
                                    map.insert(
                                        "MATH".to_string(),
                                        this.settings.subj_math_input.read(cx).value().to_string(),
                                    );
                                    map.insert(
                                        "GEAS".to_string(),
                                        this.settings.subj_geas_input.read(cx).value().to_string(),
                                    );
                                    map.insert(
                                        "ELECS".to_string(),
                                        this.settings.subj_elecs_input.read(cx).value().to_string(),
                                    );
                                    map.insert(
                                        "EST".to_string(),
                                        this.settings.subj_est_input.read(cx).value().to_string(),
                                    );
                                    map.insert(
                                        "ECT".to_string(),
                                        this.settings.subj_ect_input.read(cx).value().to_string(),
                                    );
                                    match this.services.config.set_subject_labels(map) {
                                        Ok(updated) => {
                                            this.config = updated;
                                            this.sound.play(SoundCue::Correct);
                                            this.set_toast("Subject titles saved", false, cx);
                                        }
                                        Err(e) => {
                                            this.set_toast(
                                                format!("Failed to save subject titles: {e}"),
                                                true,
                                                cx,
                                            );
                                        }
                                    }
                                }),
                            ))
                        })
                        .child(lab_button(
                            "settings-reset-subj-labels",
                            "Reset ECE Defaults",
                            Some("refresh"),
                            BtnVariant::Secondary,
                            cx.listener(|this, _, window, cx| {
                                if let Ok(updated) =
                                    this.services.config.reset_subjects_to_defaults()
                                {
                                    this.config = updated.clone();
                                    for input in [
                                        &this.settings.subj_math_input,
                                        &this.settings.subj_geas_input,
                                        &this.settings.subj_elecs_input,
                                        &this.settings.subj_est_input,
                                        &this.settings.subj_ect_input,
                                    ] {
                                        input.update(cx, |st, cx| st.set_value("", window, cx));
                                    }
                                    this.settings
                                        .sync_subject_color_pickers(&updated, window, cx);
                                    this.sound.play(SoundCue::Flip);
                                    this.set_toast(
                                        "Restored default ECE subjects, titles & colors",
                                        false,
                                        cx,
                                    );
                                }
                            }),
                        )),
                ),
        )
        .child({
            // 2B. Editable Source Tags (per workspace profile, empty on fresh DB, auto-populated from loaded DB)
            let mut tag_chips = div().flex().flex_wrap().items_center().gap(px(6.0));
            if self.config.source_tags.is_empty() {
                tag_chips = tag_chips.child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child("No source tags yet — add tags below or click Scan DB Tags."),
                );
            } else {
                for (ti, tag) in self.config.source_tags.iter().enumerate() {
                    let tag_rm = tag.clone();
                    tag_chips = tag_chips.child(
                        div()
                            .px(px(8.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(c(BG_SURFACE_ALT))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(tag.clone()),
                            )
                            .child(
                                div()
                                    .id(("settings-rm-source-tag", ti))
                                    .cursor_pointer()
                                    .text_color(c(TEXT_MUTED))
                                    .hover(|s| s.text_color(c(crate::theme::DANGER)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Ok(updated) =
                                            this.services.config.remove_source_tag(&tag_rm)
                                        {
                                            this.config = updated;
                                            cx.notify();
                                        }
                                    }))
                                    .child(icon("x", 11.0, c(TEXT_MUTED))),
                            ),
                    );
                }
            }

            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_SECONDARY))
                                .child("SOURCE TAGS"),
                        )
                        .child(lab_button(
                            "settings-scan-db-tags",
                            "Scan DB Tags",
                            Some("refresh"),
                            BtnVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                match this
                                    .services
                                    .db
                                    .call_blocking(|conn| list_distinct_deck_tags(conn))
                                {
                                    Ok(db_tags) => {
                                        let count = db_tags.len();
                                        if let Ok(updated) =
                                            this.services.config.sync_source_tags_from_db(db_tags)
                                        {
                                            this.config = updated;
                                            this.set_toast(
                                                format!("Synced {count} source tag(s) from database"),
                                                false,
                                                cx,
                                            );
                                        }
                                    }
                                    Err(e) => {
                                        this.set_toast(
                                            format!("Failed to scan DB tags: {e}"),
                                            true,
                                            cx,
                                        );
                                    }
                                }
                            }),
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child("Quick-select source tags shown in Add/Edit Deck and Filters. Auto-populated when loading an existing DB."),
                )
                .child(tag_chips)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&self.settings.new_source_tag_input).appearance(true)),
                        )
                        .child(lab_button(
                            "settings-add-source-tag",
                            "Add Tag",
                            Some("plus"),
                            BtnVariant::Secondary,
                            cx.listener(|this, _, window, cx| {
                                let raw = this
                                    .settings
                                    .new_source_tag_input
                                    .read(cx)
                                    .value()
                                    .trim()
                                    .to_string();
                                if raw.is_empty() {
                                    return;
                                }
                                match this.services.config.add_source_tag(&raw) {
                                    Ok(updated) => {
                                        this.config = updated;
                                        this.settings
                                            .new_source_tag_input
                                            .update(cx, |st, cx| st.set_value("", window, cx));
                                        this.sound.play(SoundCue::Flip);
                                        cx.notify();
                                    }
                                    Err(e) => {
                                        this.set_toast(format!("{e}"), true, cx);
                                    }
                                }
                            }),
                        )),
                )
        })
        .child(
            // 3. Visible Sidebar Tabs (2-Column Switch Grid)
            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_SECONDARY))
                        .child("VISIBLE SIDEBAR TABS"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child("Toggle optional modules in the navigation rail. Dashboard and Settings always stay visible."),
                )
                .child(tab_grid),
        );

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .w_full()
                    .px(px(28.0))
                    .pt(px(24.0))
                    .pb(px(16.0))
                    .border_b_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .font_family(crate::theme::font_display())
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child("Settings & Configuration"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(c(TEXT_SECONDARY))
                            .child("Study environment, workspace customization, BYOK AI & ToS classifier, reading voice, exam schedule, and SQLite backups"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .w_full()
                            .px(px(28.0))
                            .py(px(22.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(860.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(16.0))
                                    .child(exam_card)
                                    .child(workspace_card)
                                    .child(groq_card)
                                    .child(storage_card)
                                    .child(experience_card)
                                    .child(tts_card)
                                    .child(update_card),
                            ),
                    ),
            )
            .when(self.settings.show_json_export_modal, |this| {
                this.child(self.render_json_export_modal(cx))
            })
            .when(self.settings.show_json_import_modal, |this| {
                this.child(self.render_json_import_modal(cx))
            })
            .into_any_element()
    }

    fn render_json_export_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let search = self
            .settings
            .export_search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let subj_filter = self.settings.export_subject_filter.clone();
        let types = &self.settings.export_types;
        let selected_ids = &self.settings.export_selected_ids;

        let filtered: Vec<&DeckCatalogRow> = self
            .settings
            .export_catalog
            .iter()
            .filter(|r| {
                let matches_subj = subj_filter
                    .as_deref()
                    .map(|sf| r.subject.eq_ignore_ascii_case(sf))
                    .unwrap_or(true);
                let matches_q = search.is_empty() || r.name.to_lowercase().contains(&search);
                matches_subj && matches_q
            })
            .collect();

        let type_options = [
            ("flashcard", "Flashcards"),
            ("concept", "Concepts"),
            ("mcq", "MCQs"),
            ("formula", "Formulas"),
        ];
        let mut type_row = div().flex().flex_wrap().items_center().gap(px(6.0));
        for (tk, label) in type_options {
            let active = types.contains(tk);
            let tk_s = tk.to_string();
            type_row = type_row.child(lab_button(
                format!("exp-type-{tk}"),
                label,
                Some(if active { "check" } else { "plus" }),
                if active {
                    BtnVariant::Primary
                } else {
                    BtnVariant::Secondary
                },
                cx.listener(move |this, _, _, cx| {
                    if this.settings.export_types.contains(&tk_s) {
                        this.settings.export_types.remove(&tk_s);
                    } else {
                        this.settings.export_types.insert(tk_s.clone());
                    }
                    cx.notify();
                }),
            ));
        }

        let mut list = div()
            .w_full()
            .max_h(px(320.0))
            .overflow_y_scrollbar_isolated()
            .flex()
            .flex_col()
            .gap(px(6.0));
        let mut total_selected_cards: i64 = 0;
        for (idx, row) in filtered.iter().enumerate() {
            let is_sel = selected_ids.contains(&row.id);
            let matching_cards = (if types.contains("flashcard") { row.flashcard } else { 0 })
                + (if types.contains("concept") { row.concept } else { 0 })
                + (if types.contains("mcq") { row.mcq } else { 0 })
                + (if types.contains("formula") { row.formula } else { 0 });
            if is_sel {
                total_selected_cards += matching_cards;
            }
            let row_id = row.id.clone();
            list = list.child(
                div()
                    .id(("exp-deck-row", idx))
                    .cursor_pointer()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(7.0))
                    .bg(if is_sel {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_SURFACE_ALT)
                    })
                    .border_1()
                    .border_color(if is_sel {
                        c(BORDER_ACCENT)
                    } else {
                        c(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.settings.export_selected_ids.contains(&row_id) {
                            this.settings.export_selected_ids.remove(&row_id);
                        } else {
                            this.settings.export_selected_ids.insert(row_id.clone());
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .min_w_0()
                            .child(icon(
                                if is_sel { "check" } else { "plus" },
                                12.0,
                                if is_sel { c(ACCENT) } else { c(TEXT_MUTED) },
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .truncate()
                                    .child(row.name.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .flex_shrink_0()
                            .child(format!("{} · {matching_cards} cards", row.subject)),
                    ),
            );
        }

        let sel_count = selected_ids.len();
        div()
            .id("json-export-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::rgba(0x000000_B8))
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(640.0))
                    .p(px(18.0))
                    .rounded(px(12.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_ACCENT))
                    .shadow(subtle_card_shadows())
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Export JSON Deck Bundle"),
                            )
                            .child(lab_button(
                                "exp-close",
                                "Close",
                                Some("x"),
                                BtnVariant::Ghost,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.show_json_export_modal = false;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(type_row)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .child(Input::new(&self.settings.export_search_input).appearance(true)),
                            )
                            .child(lab_button(
                                "exp-sel-all",
                                "Select All",
                                None,
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.export_selected_ids = this
                                        .settings
                                        .export_catalog
                                        .iter()
                                        .map(|r| r.id.clone())
                                        .collect();
                                    cx.notify();
                                }),
                            ))
                            .child(lab_button(
                                "exp-sel-none",
                                "None",
                                None,
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.export_selected_ids.clear();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(list)
                    .child(
                        div()
                            .pt(px(8.0))
                            .border_t_1()
                            .border_color(c(BORDER_SUBTLE))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(format!(
                                        "{sel_count} deck(s) · {total_selected_cards} matching card(s)"
                                    )),
                            )
                            .child({
                                let include_sched = self.settings.export_anki_scheduling;
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .id("exp-anki-sched-toggle")
                                            .px(px(9.0))
                                            .py(px(5.0))
                                            .rounded(px(6.0))
                                            .bg(if include_sched {
                                                c(ACCENT_TINT)
                                            } else {
                                                c(BG_SURFACE_ALT)
                                            })
                                            .border_1()
                                            .border_color(if include_sched {
                                                c(ACCENT)
                                            } else {
                                                c(BORDER_DEFAULT)
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.settings.export_anki_scheduling =
                                                    !this.settings.export_anki_scheduling;
                                                cx.notify();
                                            }))
                                            .font_family(crate::theme::font_ui())
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(if include_sched {
                                                c(ACCENT)
                                            } else {
                                                c(TEXT_SECONDARY)
                                            })
                                            .child(if include_sched {
                                                "✓ Include SM-2"
                                            } else {
                                                "Include SM-2"
                                            }),
                                    )
                                    .child(lab_button(
                                        "exp-save-apkg",
                                        "Save Anki .apkg",
                                        Some("download"),
                                        BtnVariant::Secondary,
                                        cx.listener(|this, _, _, cx| {
                                            let ids: Vec<String> = this
                                                .settings
                                                .export_selected_ids
                                                .iter()
                                                .cloned()
                                                .collect();
                                            let types: Vec<String> =
                                                this.settings.export_types.iter().cloned().collect();
                                            if ids.is_empty() || types.is_empty() {
                                                this.set_toast(
                                                    "Select at least one deck and card type",
                                                    true,
                                                    cx,
                                                );
                                                return;
                                            }
                                            let include_sched =
                                                this.settings.export_anki_scheduling;
                                            this.anki_export_decks_picker(
                                                Some(ids),
                                                Some(types),
                                                "ecengine-anki-export.apkg".to_string(),
                                                include_sched,
                                                cx,
                                            );
                                        }),
                                    ))
                                    .child(lab_button(
                                        "exp-save-json",
                                        "Save .json Bundle",
                                        Some("download"),
                                        BtnVariant::Primary,
                                        cx.listener(|this, _, _, cx| {
                                            let ids: Vec<String> = this
                                                .settings
                                                .export_selected_ids
                                                .iter()
                                                .cloned()
                                                .collect();
                                            let types: Vec<String> =
                                                this.settings.export_types.iter().cloned().collect();
                                            if ids.is_empty() || types.is_empty() {
                                                this.set_toast(
                                                    "Select at least one deck and card type",
                                                    true,
                                                    cx,
                                                );
                                                return;
                                            }
                                            let rx = cx.prompt_for_new_path(
                                                &crate::app::default_save_dir(),
                                                Some("ecengine-decks-export.json"),
                                            );
                                            let db = this.services.db.clone();
                                            let rt = this.rt.clone();
                                            cx.spawn(async move |entity, cx| {
                                                let Some(dest) =
                                                    rx.await.ok().and_then(|r| r.ok()).flatten()
                                                else {
                                                    return;
                                                };
                                                let res = rt
                                                    .spawn(async move {
                                                        let payload = db
                                                            .call(move |conn| {
                                                                build_deck_export(
                                                                    conn,
                                                                    Some(&ids),
                                                                    Some(&types),
                                                                )
                                                            })
                                                            .await?;
                                                        let json = serde_json::to_string_pretty(&payload)
                                                            .map_err(|e| {
                                                            ecengine_core::CoreError::Other(e.to_string())
                                                        })?;
                                                        let tmp = dest.with_extension("json.tmp");
                                                        std::fs::write(&tmp, &json)?;
                                                        if let Err(e) = std::fs::rename(&tmp, &dest) {
                                                            let _ = std::fs::remove_file(&tmp);
                                                            return Err(ecengine_core::CoreError::Io(e));
                                                        }
                                                        Ok::<(usize, usize), ecengine_core::CoreError>((
                                                            payload.topics.len(),
                                                            payload.cards.len(),
                                                        ))
                                                    })
                                                    .await;
                                                let _ = entity.update(cx, |app, cx| match res {
                                                    Ok(Ok((t, c_cnt))) => {
                                                        app.settings.show_json_export_modal = false;
                                                        app.set_toast(
                                                            format!(
                                                                "Exported {t} deck(s) ({c_cnt} cards) to JSON"
                                                            ),
                                                            false,
                                                            cx,
                                                        );
                                                    }
                                                    Ok(Err(e)) => app.set_toast(
                                                        format!("JSON export failed: {e}"),
                                                        true,
                                                        cx,
                                                    ),
                                                    Err(e) => app.set_toast(
                                                        format!("JSON export task error: {e}"),
                                                        true,
                                                        cx,
                                                    ),
                                                });
                                            })
                                            .detach();
                                        }),
                                    ))
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_json_import_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let selected_ids = &self.settings.import_selected_ids;
        let resolutions = &self.settings.import_resolutions;
        let mut list = div()
            .w_full()
            .max_h(px(340.0))
            .overflow_y_scrollbar_isolated()
            .flex()
            .flex_col()
            .gap(px(6.0));

        for (idx, row) in self.settings.import_analysis.iter().enumerate() {
            let is_sel = selected_ids.contains(&row.id);
            let row_id = row.id.clone();
            let (status_label, status_col) = match row.status {
                ImportStatus::New => ("NEW", c(ACCENT)),
                ImportStatus::Identical => ("IDENTICAL", c(TEXT_MUTED)),
                ImportStatus::Conflict => ("CONFLICT", c(crate::theme::WARN)),
            };
            let res_mode = resolutions
                .get(&row.id)
                .copied()
                .unwrap_or(Resolution::Overwrite);
            let row_id_res = row.id.clone();

            list = list.child(
                div()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(7.0))
                    .bg(if is_sel {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_SURFACE_ALT)
                    })
                    .border_1()
                    .border_color(if is_sel {
                        c(BORDER_ACCENT)
                    } else {
                        c(BORDER_SUBTLE)
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id(("imp-deck-toggle", idx))
                            .cursor_pointer()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.settings.import_selected_ids.contains(&row_id) {
                                    this.settings.import_selected_ids.remove(&row_id);
                                } else {
                                    this.settings.import_selected_ids.insert(row_id.clone());
                                }
                                cx.notify();
                            }))
                            .child(icon(
                                if is_sel { "check" } else { "plus" },
                                12.0,
                                if is_sel { c(ACCENT) } else { c(TEXT_MUTED) },
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .truncate()
                                    .child(row.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(9.5))
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(status_col)
                                    .child(status_label),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child(format!("{} cards", row.total)),
                            )
                            .when(row.status == ImportStatus::Conflict, |this| {
                                this.child(lab_button(
                                    format!("imp-res-{idx}"),
                                    match res_mode {
                                        Resolution::Overwrite => "Overwrite",
                                        Resolution::Copy => "Keep Copy",
                                    },
                                    None,
                                    BtnVariant::Secondary,
                                    cx.listener(move |this, _, _, cx| {
                                        let cur = this
                                            .settings
                                            .import_resolutions
                                            .get(&row_id_res)
                                            .copied()
                                            .unwrap_or(Resolution::Overwrite);
                                        let next = match cur {
                                            Resolution::Overwrite => Resolution::Copy,
                                            Resolution::Copy => Resolution::Overwrite,
                                        };
                                        this.settings
                                            .import_resolutions
                                            .insert(row_id_res.clone(), next);
                                        cx.notify();
                                    }),
                                ))
                            }),
                    ),
            );
        }

        let sel_count = selected_ids.len();
        div()
            .id("json-import-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::rgba(0x000000_B8))
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(660.0))
                    .p(px(18.0))
                    .rounded(px(12.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_ACCENT))
                    .shadow(subtle_card_shadows())
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Import JSON Deck Bundle — Preview & Conflict Resolution"),
                            )
                            .child(lab_button(
                                "imp-close",
                                "Cancel",
                                Some("x"),
                                BtnVariant::Ghost,
                                cx.listener(|this, _, _, cx| {
                                    this.settings.show_json_import_modal = false;
                                    this.settings.import_payload = None;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(list)
                    .child(
                        div()
                            .pt(px(8.0))
                            .border_t_1()
                            .border_color(c(BORDER_SUBTLE))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(format!("{sel_count} deck(s) selected to import")),
                            )
                            .child(lab_button(
                                "imp-confirm",
                                "Import Selected Decks",
                                Some("upload"),
                                BtnVariant::Primary,
                                cx.listener(|this, _, _, cx| {
                                    let Some(payload) = this.settings.import_payload.clone() else {
                                        return;
                                    };
                                    let ids: Vec<String> = this
                                        .settings
                                        .import_selected_ids
                                        .iter()
                                        .cloned()
                                        .collect();
                                    if ids.is_empty() {
                                        this.set_toast("Select at least one deck to import", true, cx);
                                        return;
                                    }
                                    let resolutions = this.settings.import_resolutions.clone();
                                    let db = this.services.db.clone();
                                    let rt = this.rt.clone();
                                    cx.spawn(async move |entity, cx| {
                                        let res = rt
                                            .spawn(async move {
                                                db.call(move |conn| {
                                                    import_decks(
                                                        conn,
                                                        &payload,
                                                        Some(&ids),
                                                        Some(&resolutions),
                                                    )
                                                })
                                                .await
                                            })
                                            .await;
                                        let _ = entity.update(cx, |app, cx| match res {
                                            Ok(Ok((_msg, summary))) => {
                                                app.settings.show_json_import_modal = false;
                                                app.settings.import_payload = None;
                                                app.reload_library();
                                                app.dashboard_refresh();
                                                app.set_toast(
                                                    format!(
                                                        "Imported {} · Overwrote {} · Copied {}",
                                                        summary.imported,
                                                        summary.overwritten,
                                                        summary.copied
                                                    ),
                                                    false,
                                                    cx,
                                                );
                                            }
                                            Ok(Err(e)) => app.set_toast(
                                                format!("JSON import failed: {e}"),
                                                true,
                                                cx,
                                            ),
                                            Err(e) => app.set_toast(
                                                format!("JSON import task error: {e}"),
                                                true,
                                                cx,
                                            ),
                                        });
                                    })
                                    .detach();
                                }),
                            )),
                    ),
            )
            .into_any_element()
    }
}
