use ecengine_core::config::{AppConfig, SettingsPatch};
use ecengine_core::export::{export_database_and_images, reset_progress};
use ecengine_core::tts::find_installed_voice_models;
use ecengine_core::ui_state::UiState;
use ecengine_core::updater::{check_for_update, UpdateCheckResult};
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, AppContext, Context, Entity, FontWeight,
    IntoElement, ParentElement, Styled, Window,
};
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement;

use crate::app::EcEngineApp;
use crate::audio::SoundCue;
use crate::components::{icon, lab_button, BtnVariant};
use crate::services::AppServices;
use crate::theme::{
    apply_font_preset, c, subtle_card_shadows, ACCENT, ACCENT_TINT, BG_SURFACE, BG_SURFACE_ALT,
    BORDER_ACCENT, BORDER_DEFAULT, BORDER_SUBTLE, FONT_MONO, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

pub struct SettingsState {
    pub groq_key_input: Entity<InputState>,
    pub exam_date_input: Entity<InputState>,
    pub preboard_date_input: Entity<InputState>,
    pub piper_voices: Vec<(String, String)>,
    pub rate_limit_status: Option<String>,
    pub update_status: Option<String>,
    pub checking_update: bool,
    pub reset_armed: bool,
}

impl SettingsState {
    pub fn new(
        _services: &AppServices,
        config: &AppConfig,
        _ui_state: &UiState,
        window: &mut Window,
        cx: &mut Context<EcEngineApp>,
    ) -> Self {
        let groq_key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Paste Groq API key (gsk_...)...")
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

        let piper_voices = find_installed_voice_models()
            .into_iter()
            .map(|p| {
                let name = std::path::Path::new(&p)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| p.clone());
                (name, p)
            })
            .collect();

        Self {
            groq_key_input,
            exam_date_input,
            preboard_date_input,
            piper_voices,
            rate_limit_status: None,
            update_status: None,
            checking_update: false,
            reset_armed: false,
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

    pub fn render_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let has_groq = self
            .config
            .groq_api_key
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let db_path = self.services.config.resolve_db_path();
        let images_path = self.services.config.resolve_images_path();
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
            );

        // 2. AI Tutor (Groq)
        let mut groq_card = Self::settings_section(
            "AI Tutor (Groq)",
            "brain",
            Some((
                if has_groq {
                    "Key Configured".into()
                } else {
                    "Not Set".into()
                },
                has_groq,
            )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().child(Input::new(&self.settings.groq_key_input)))
                .child(lab_button(
                    "set-groq-save",
                    "Save Key",
                    Some("save"),
                    BtnVariant::Primary,
                    cx.listener(|this, _, window, cx| {
                        let key = this.settings.groq_key_input.read(cx).value().trim().to_string();
                        if key.is_empty() {
                            this.set_toast("Paste a Groq API key first.", true, cx);
                            return;
                        }
                        if this.services.config.set_api_key(&key).is_ok() {
                            this.config = this.services.config.get_config();
                            this.settings
                                .groq_key_input
                                .update(cx, |s, cx| s.set_value("", window, cx));
                            this.set_toast("Groq API key saved", false, cx);
                        }
                    }),
                ))
                .when(has_groq, |this| {
                    this.child(lab_button(
                        "set-groq-clear",
                        "Clear",
                        Some("trash"),
                        BtnVariant::Danger,
                        cx.listener(|this, _, _, cx| {
                            let _ = this.services.config.set_api_key("");
                            this.config = this.services.config.get_config();
                            this.set_toast("Groq API key cleared", false, cx);
                        }),
                    ))
                })
                .child(lab_button(
                    "set-groq-limits",
                    "Check Rate Limits",
                    Some("refresh"),
                    BtnVariant::Secondary,
                    cx.listener(|this, _, _, cx| {
                        let groq = this.services.groq.clone();
                        let rt = this.rt.clone();
                        this.settings.rate_limit_status = Some("Checking Groq limits...".into());
                        cx.notify();
                        cx.spawn(async move |entity, cx| {
                            let res = rt
                                .spawn(async move { groq.refresh_usage_limits().await })
                                .await;
                            let _ = entity.update(cx, |app, cx| {
                                match res {
                                    Ok(resp) => {
                                        if let Some(u) = resp.usage {
                                            app.settings.rate_limit_status = Some(format!(
                                                "Requests left: {}/{} · Tokens left: {}/{}",
                                                u.remaining_requests,
                                                u.limit_requests,
                                                u.remaining_tokens,
                                                u.limit_tokens,
                                            ));
                                        } else {
                                            app.settings.rate_limit_status = Some(
                                                resp.error
                                                    .unwrap_or_else(|| "API key not configured".into()),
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
                        })
                        .detach();
                    }),
                )),
        );

        if let Some(ref status) = self.settings.rate_limit_status {
            groq_card = groq_card.child(
                div()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_SECONDARY))
                    .child(status.clone()),
            );
        }

        // 3. Reading Voice (Piper TTS)
        let mut voice_pills = div().flex().items_center().gap(px(8.0)).flex_wrap();
        for (i, (v_name, v_path)) in self.settings.piper_voices.iter().enumerate() {
            let active = current_voice.as_deref() == Some(v_path.as_str());
            let path_owned = v_path.clone();
            voice_pills = voice_pills.child(lab_button(
                ("set-voice", i),
                v_name.clone(),
                None,
                if active {
                    BtnVariant::ActiveFilter
                } else {
                    BtnVariant::Secondary
                },
                cx.listener(move |this, _, _, cx| {
                    let p = path_owned.clone();
                    if let Ok(u) = this
                        .services
                        .ui_state
                        .update(|s| s.tts_piper_model_path = Some(p))
                    {
                        this.ui_state = u;
                    }
                    this.set_toast("Voice model updated", false, cx);
                }),
            ));
        }

        let tts_card = Self::settings_section(
            "Reading Voice (Piper TTS)",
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
                .child(lab_button(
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
                )),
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
        .when(!self.settings.piper_voices.is_empty(), |this| {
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
                        let ex_opt = if ex.is_empty() { None } else { Some(ex) };
                        let pb_opt = Some(if pb.is_empty() { None } else { Some(pb) });
                        let patch = SettingsPatch {
                            exam_date: ex_opt,
                            preboard_date: pb_opt,
                            ..Default::default()
                        };
                        if this.services.config.update_settings(&patch).is_ok() {
                            this.config = this.services.config.get_config();
                            this.set_toast("Exam target dates saved", false, cx);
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
                        cx.listener(|_this, _, _, cx| {
                            let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
                                files: false,
                                directories: true,
                                multiple: false,
                                prompt: Some("Select Backup Destination Folder".into()),
                            });
                            cx.spawn(async move |this, cx| {
                                let Some(dest_folder) = rx
                                    .await
                                    .ok()
                                    .and_then(|r| r.ok())
                                    .flatten()
                                    .and_then(|v| v.into_iter().next())
                                else {
                                    return;
                                };
                                let _ = this.update(cx, |app, cx| {
                                    let imgs = app.services.config.resolve_images_path();
                                    let res = app.services.db.call_blocking(move |conn| {
                                        export_database_and_images(conn, &imgs, &dest_folder)
                                    });
                                    match res {
                                        Ok(()) => app.set_toast(
                                            "Exported ecengine.sqlite + ece-images.zip",
                                            false,
                                            cx,
                                        ),
                                        Err(e) => {
                                            app.set_toast(format!("Backup failed: {e}"), true, cx)
                                        }
                                    }
                                });
                            })
                            .detach();
                        }),
                    ))
                    .child(lab_button(
                        "set-reset-prog",
                        if reset_armed {
                            "Click Again to Confirm Reset"
                        } else {
                            "Reset Study Progress"
                        },
                        Some("trash"),
                        BtnVariant::Danger,
                        cx.listener(|this, _, _, cx| {
                            if !this.settings.reset_armed {
                                this.settings.reset_armed = true;
                                cx.notify();
                                return;
                            }
                            this.settings.reset_armed = false;
                            let db_p = this.services.config.resolve_db_path();
                            let res = this
                                .services
                                .db
                                .call_blocking(move |conn| reset_progress(conn, Some(&db_p)));
                            match res {
                                Ok(()) => {
                                    this.reload_library();
                                    this.set_toast("Study progress reset", false, cx);
                                }
                                Err(e) => this.set_toast(format!("Reset failed: {e}"), true, cx),
                            }
                        }),
                    )),
            );

        // 6. Updates
        let version = env!("CARGO_PKG_VERSION");
        let checking = self.settings.checking_update;
        let update_card = Self::settings_section(
            "About & Updates",
            "shield",
            Some((format!("v{version} · GPUI Native"), true)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_sm()
                        .text_color(c(TEXT_SECONDARY))
                        .child(
                            self.settings
                                .update_status
                                .clone()
                                .unwrap_or_else(|| "Pure-Rust GPUI + Typst + SQLite engine".into()),
                        ),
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
                                .spawn(async move { check_for_update(&current, false).await })
                                .await;
                            let _ = entity.update(cx, |app, cx| {
                                app.settings.checking_update = false;
                                match res {
                                    Ok(UpdateCheckResult {
                                        update_available,
                                        latest_version,
                                        error,
                                        ..
                                    }) => {
                                        if let Some(err) = error {
                                            app.settings.update_status =
                                                Some(format!("Update check failed: {err}"));
                                        } else {
                                            let ver =
                                                latest_version.unwrap_or_else(|| "latest".into());
                                            app.settings.update_status = Some(if update_available {
                                                format!("Update available: v{ver}")
                                            } else {
                                                format!("Up to date (v{ver})")
                                            });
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
                            .child("Settings"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(c(TEXT_SECONDARY))
                            .child("Study environment, Groq AI tutor, Piper TTS voice, exam schedule, and SQLite backups"),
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
                                    .child(experience_card)
                                    .child(groq_card)
                                    .child(tts_card)
                                    .child(exam_card)
                                    .child(storage_card)
                                    .child(update_card),
                            ),
                    ),
            )
            .into_any_element()
    }
}
