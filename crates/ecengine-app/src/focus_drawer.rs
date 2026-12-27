//! Cross-platform Floating Focus Drawer (Classic & Progressive Pomodoro + Visual HR:MIN:SEC
//! Custom Timers + Opt-in Tether Quick Command Bar) for ECEngine.

use std::time::Duration;

use ecengine_core::db::today_local_day;
use ecengine_core::focus_timer::{
    format_duration_compact, format_mm_ss, parse_quick_command, FocusEngine, FocusTimerPersisted,
    PomoMode, PomoPhase, QuickCommand,
};
use gpui::{
    canvas, div, point, prelude::FluentBuilder, px, relative, rgba, Animation, AnimationExt,
    AnyElement, AppContext, BoxShadow, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, MouseButton, ParentElement, PathBuilder, Render, StatefulInteractiveElement,
    Styled, Subscription, WeakEntity, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::ScrollableElement;

use crate::app::EcEngineApp;
use crate::audio::SoundCue;
use crate::components::{icon, lab_button, BtnVariant};
use crate::theme::{
    c, card_shadows, font_ui, ACCENT, ACCENT_TINT, BG_BUTTON_DARK, BG_SURFACE_ALT,
    BG_SURFACE_HOVER, BORDER_ACCENT, BORDER_DEFAULT, BORDER_SUBTLE, FONT_MONO, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY, WARN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusDrawerTab {
    Pomodoro,
    Timers,
}

pub struct FocusDrawerView {
    app: WeakEntity<EcEngineApp>,
}

impl FocusDrawerView {
    pub fn new(app: WeakEntity<EcEngineApp>) -> Self {
        Self { app }
    }
}

impl Render for FocusDrawerView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(app_entity) = self.app.upgrade() else {
            return div().into_any_element();
        };
        if !app_entity.read(cx).focus.open {
            return div().into_any_element();
        }
        app_entity.update(cx, |this, cx| {
            this.render_focus_drawer(cx)
                .unwrap_or_else(|| div().into_any_element())
        })
    }
}

pub struct FocusDockView {
    app: WeakEntity<EcEngineApp>,
    collapsed: bool,
}

impl FocusDockView {
    pub fn new(app: WeakEntity<EcEngineApp>) -> Self {
        Self {
            app,
            collapsed: false,
        }
    }

    pub fn sync_collapsed(&mut self, collapsed: bool, cx: &mut Context<Self>) {
        if self.collapsed != collapsed {
            self.collapsed = collapsed;
            cx.notify();
        }
    }
}

impl Render for FocusDockView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(app_entity) = self.app.upgrade() else {
            return div().into_any_element();
        };
        app_entity.update(cx, |this, cx| {
            let collapsed = this.sidebar_collapsed || this.has_active_study_session();
            this.render_sidebar_focus_dock(collapsed, cx)
        })
    }
}

pub struct FocusDrawerState {
    pub open: bool,
    pub closing: bool,
    pub anim_nonce: usize,
    pub tab: FocusDrawerTab,
    pub engine: FocusEngine,
    // Visual HR : MIN : SEC custom timer creator
    pub custom_hours: u32,
    pub custom_mins: u32,
    pub custom_secs: u32,
    pub custom_label_input: Entity<InputState>,
    pub _custom_label_sub: Subscription,
    // Opt-in Power User Quick Command Bar
    pub quick_input: Entity<InputState>,
    pub _quick_input_sub: Subscription,
    pub show_command_help: bool,
    pub pulse_phase: bool,
}

impl FocusDrawerState {
    pub fn new(
        persisted: FocusTimerPersisted,
        window: &mut Window,
        cx: &mut Context<EcEngineApp>,
    ) -> Self {
        let today = today_local_day();
        let engine = FocusEngine::from_persisted(persisted, &today);
        let custom_label_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Label (optional, e.g. Math Drill)...")
        });
        let custom_label_sub = cx.subscribe_in(
            &custom_label_input,
            window,
            |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::PressEnter { .. }) {
                    this.focus_start_custom_timer(window, cx);
                }
            },
        );
        let quick_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("25m math · 5m break · pomo 50/10 · pomo prog")
        });
        let sub = cx.subscribe_in(&quick_input, window, |this, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.focus_run_quick_command(window, cx);
            }
        });
        Self {
            open: false,
            closing: false,
            anim_nonce: 0,
            tab: FocusDrawerTab::Pomodoro,
            engine,
            custom_hours: 0,
            custom_mins: 15,
            custom_secs: 0,
            custom_label_input,
            _custom_label_sub: custom_label_sub,
            quick_input,
            _quick_input_sub: sub,
            show_command_help: false,
            pulse_phase: false,
        }
    }
}

fn amber_glow_shadow() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x000000_70).into(),
            offset: point(px(0.0), px(12.0)),
            blur_radius: px(28.0),
            spread_radius: px(-4.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(0xF59E0B_3A).into(),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(16.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

/// GPU-rendered circular progress ring for the Focus Drawer centerpiece.
fn render_pomo_ring(
    progress: f32,
    ring_color: Hsla,
    countdown_text: String,
    phase_label: String,
    sub_label: String,
) -> gpui::Div {
    let frac = progress.clamp(0.0, 1.0);
    let ring_canvas = canvas(
        |bounds, _window, _cx| bounds,
        move |bounds, _, window, _cx| {
            let cx_pt = bounds.origin.x.as_f32() + bounds.size.width.as_f32() * 0.5;
            let cy_pt = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
            let r_outer = (bounds.size.width.as_f32().min(bounds.size.height.as_f32()) * 0.5 - 3.0)
                .max(40.0);
            let r_inner = r_outer - 7.5;

            let paint_arc = |window: &mut gpui::Window, start_rad: f32, sweep: f32, col: Hsla| {
                if sweep <= 0.005 {
                    return;
                }
                let steps = ((sweep / 0.09).ceil() as usize).max(8);
                let mut pb = PathBuilder::fill();
                for i in 0..=steps {
                    let a = start_rad + sweep * (i as f32 / steps as f32);
                    let pt = point(px(cx_pt + r_outer * a.cos()), px(cy_pt + r_outer * a.sin()));
                    if i == 0 {
                        pb.move_to(pt);
                    } else {
                        pb.line_to(pt);
                    }
                }
                for i in (0..=steps).rev() {
                    let a = start_rad + sweep * (i as f32 / steps as f32);
                    pb.line_to(point(
                        px(cx_pt + r_inner * a.cos()),
                        px(cy_pt + r_inner * a.sin()),
                    ));
                }
                pb.close();
                if let Ok(path) = pb.build() {
                    window.paint_path(path, col);
                }
            };

            paint_arc(
                window,
                -std::f32::consts::FRAC_PI_2,
                std::f32::consts::TAU,
                c(0x22272C_FF),
            );
            if frac > 0.001 {
                paint_arc(
                    window,
                    -std::f32::consts::FRAC_PI_2,
                    frac * std::f32::consts::TAU,
                    ring_color,
                );
            }
        },
    )
    .size(px(164.0));

    div()
        .relative()
        .size(px(164.0))
        .flex()
        .items_center()
        .justify_center()
        .child(ring_canvas)
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(9.5))
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(ring_color)
                        .child(phase_label),
                )
                .child(
                    div()
                        .text_size(px(30.0))
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child(countdown_text),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child(sub_label),
                ),
        )
}

fn duration_stepper(
    id_prefix: &'static str,
    label: &'static str,
    value_text: String,
    on_dec: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_inc: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .px(px(8.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .bg(c(BG_SURFACE_ALT))
        .border_1()
        .border_color(c(BORDER_SUBTLE))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(5.0))
        .child(
            div()
                .text_size(px(9.5))
                .font_family(FONT_MONO)
                .text_color(c(TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .id(format!("{id_prefix}-dec"))
                        .size(px(22.0))
                        .rounded(px(5.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_SECONDARY))
                        .hover(|s| s.bg(c(BG_SURFACE_HOVER)).text_color(c(TEXT_PRIMARY)))
                        .on_click(on_dec)
                        .child("−"),
                )
                .child(
                    div()
                        .min_w(px(30.0))
                        .text_center()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child(value_text),
                )
                .child(
                    div()
                        .id(format!("{id_prefix}-inc"))
                        .size(px(22.0))
                        .rounded(px(5.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_SECONDARY))
                        .hover(|s| s.bg(c(BG_SURFACE_HOVER)).text_color(c(TEXT_PRIMARY)))
                        .on_click(on_inc)
                        .child("+"),
                ),
        )
}

impl EcEngineApp {
    /// Notifies ONLY the isolated FocusDrawerView & FocusDockView entities so opening,
    /// closing, or ticking the timer NEVER re-renders Dashboard or active study screens.
    pub fn focus_notify(&self, cx: &mut Context<Self>) {
        self.focus_drawer_view.update(cx, |_, cx| cx.notify());
        self.focus_dock_view.update(cx, |_, cx| cx.notify());
    }

    pub fn focus_open_drawer(&mut self, cx: &mut Context<Self>) {
        if self.focus.open && !self.focus.closing {
            return;
        }
        self.focus.open = true;
        self.focus.closing = false;
        self.focus.anim_nonce = self.focus.anim_nonce.wrapping_add(1);
        self.focus_notify(cx);
    }

    pub fn focus_close_drawer(&mut self, cx: &mut Context<Self>) {
        if !self.focus.open || self.focus.closing {
            return;
        }
        self.focus.closing = true;
        self.focus.anim_nonce = self.focus.anim_nonce.wrapping_add(1);
        let nonce = self.focus.anim_nonce;
        self.focus_notify(cx);
        cx.spawn(async move |entity, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(230))
                .await;
            let _ = entity.update(cx, |app, cx| {
                if app.focus.closing && app.focus.anim_nonce == nonce {
                    app.focus.open = false;
                    app.focus.closing = false;
                    app.focus_notify(cx);
                }
            });
        })
        .detach();
    }

    pub fn focus_toggle_drawer(&mut self, cx: &mut Context<Self>) {
        if self.focus.open && !self.focus.closing {
            self.focus_close_drawer(cx);
        } else {
            self.focus_open_drawer(cx);
        }
    }

    pub fn focus_persist_prefs(&mut self) {
        let snapshot = self.focus.engine.prefs.clone();
        if let Ok(updated) = self.services.ui_state.update(|s| {
            s.focus_timer = snapshot;
        }) {
            self.ui_state = updated;
        }
    }

    pub fn focus_tick_one_sec(&mut self, cx: &mut Context<Self>) {
        if !self.focus.engine.has_active_activity() {
            return;
        }
        self.focus.pulse_phase = !self.focus.pulse_phase;
        let today = today_local_day();
        let ev = self.focus.engine.tick_one_sec(&today);
        if ev.stats_changed {
            self.focus_persist_prefs();
        }
        if ev.pomo_chime {
            self.sound.play(SoundCue::PomoChime);
            self.focus.tab = FocusDrawerTab::Pomodoro;
        }
        if ev.timer_alarm {
            self.sound.play(SoundCue::TimerAlarm);
            self.focus.tab = FocusDrawerTab::Timers;
        }
        if ev.auto_open_drawer {
            self.focus_open_drawer(cx);
        }
        if let Some(msg) = ev.alert_message {
            self.focus_notify(cx);
            self.set_toast(msg, false, cx);
        } else {
            self.focus_notify(cx);
        }
    }

    pub fn focus_start_custom_timer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let total_secs = (self.focus.custom_hours as u64) * 3600
            + (self.focus.custom_mins as u64) * 60
            + (self.focus.custom_secs as u64);
        if total_secs == 0 {
            self.set_toast("Set a duration greater than 0 seconds", true, cx);
            return;
        }
        let raw_lbl = self
            .focus
            .custom_label_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let label = if raw_lbl.is_empty() {
            format!("Timer {}", format_duration_compact(total_secs))
        } else {
            raw_lbl
        };
        self.focus.engine.add_timer(total_secs, label.clone());
        self.focus
            .custom_label_input
            .update(cx, |st, cx| st.set_value("", window, cx));
        self.sound.play(SoundCue::Flip);
        self.focus_notify(cx);
        self.set_toast(
            format!("Started {label} ({})", format_duration_compact(total_secs)),
            false,
            cx,
        );
    }

    pub fn focus_run_quick_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.focus.quick_input.read(cx).value().trim().to_string();
        if raw.is_empty() {
            return;
        }
        match parse_quick_command(&raw) {
            Ok(cmd) => {
                let is_timer = matches!(cmd, QuickCommand::Timer { .. });
                let msg = self.focus.engine.execute_quick_command(cmd);
                self.focus.tab = if is_timer {
                    FocusDrawerTab::Timers
                } else {
                    FocusDrawerTab::Pomodoro
                };
                self.focus_persist_prefs();
                self.focus
                    .quick_input
                    .update(cx, |st, cx| st.set_value("", window, cx));
                self.sound.play(SoundCue::Flip);
                self.focus_notify(cx);
                self.set_toast(msg, false, cx);
            }
            Err(err) => {
                self.set_toast(err, true, cx);
            }
        }
    }

    /// Quiet dock button in the left sidebar footer (right above Settings).
    /// Neon green for Focus & standalone Timers; Warm Amber for Break & Ringing/Checkpoint alerts.
    pub fn render_sidebar_focus_dock(&self, collapsed: bool, cx: &mut Context<Self>) -> AnyElement {
        let status = self.focus.engine.sidebar_status();
        let is_open = self.focus.open;
        let pulse = self.focus.pulse_phase;

        let (bg, border, text_col, tag_col, use_amber_glow) = match status.as_ref().map(|s| s.2) {
            Some("focus") | Some("timer") => (
                c(ACCENT_TINT),
                c(BORDER_ACCENT),
                c(ACCENT),
                c(ACCENT),
                false,
            ),
            Some("break") => (
                rgba(0xF59E0B_1E).into(),
                rgba(0xF59E0B_66).into(),
                c(WARN),
                c(WARN),
                false,
            ),
            Some("alert") => (
                rgba(0xF59E0B_26).into(),
                if pulse {
                    c(WARN)
                } else {
                    rgba(0xF59E0B_77).into()
                },
                c(WARN),
                c(WARN),
                pulse,
            ),
            _ => (
                if is_open {
                    c(BG_SURFACE_ALT)
                } else {
                    rgba(0x000000_00).into()
                },
                if is_open {
                    c(BORDER_DEFAULT)
                } else {
                    rgba(0x000000_00).into()
                },
                c(TEXT_SECONDARY),
                c(TEXT_MUTED),
                false,
            ),
        };

        let mut btn = div()
            .id("sidebar-focus-dock")
            .w_full()
            .px(px(if collapsed { 6.0 } else { 10.0 }))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .when(use_amber_glow, |d| d.shadow(amber_glow_shadow()))
            .cursor_pointer()
            .hover(|s| s.bg(c(BG_SURFACE_HOVER)).border_color(c(BORDER_DEFAULT)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.focus_toggle_drawer(cx);
            }))
            .flex()
            .items_center()
            .when(collapsed, |d| d.justify_center())
            .when(!collapsed, |d| d.justify_between().gap(px(8.0)));

        if collapsed {
            btn = btn.child(match status {
                Some((ref time_txt, _, _)) => div()
                    .text_size(px(9.5))
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_color(text_col)
                    .child(time_txt.clone())
                    .into_any_element(),
                None => icon("clock", 16.0, c(TEXT_SECONDARY)).into_any_element(),
            });
        } else if let Some((time_txt, phase_tag, _)) = status {
            btn = btn
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .min_w_0()
                        .child(icon("clock", 15.0, text_col))
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_PRIMARY))
                                .child(time_txt),
                        ),
                )
                .child(
                    div()
                        .text_size(px(9.5))
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(tag_col)
                        .child(phase_tag),
                );
        } else {
            btn = btn
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(icon("clock", 16.0, c(TEXT_SECONDARY)))
                        .child(
                            div()
                                .text_sm()
                                .font_family(font_ui())
                                .text_color(c(TEXT_SECONDARY))
                                .child("Focus Timer"),
                        ),
                )
                .child(
                    div()
                        .px(px(5.0))
                        .py(px(1.5))
                        .rounded(px(4.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .text_size(px(9.5))
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child("Ctrl+T"),
                );
        }

        btn.into_any_element()
    }

    /// Compact auto-sized floating right-edge Focus Drawer overlay.
    pub fn render_focus_drawer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.focus.open {
            return None;
        }
        let eng = &self.focus.engine;
        let tab = self.focus.tab;
        let focus_mins_today = eng.prefs.focus_seconds_today / 60;
        let pomos_today = eng.prefs.completed_pomos_today;
        let active_timer_count = eng.timers.len();
        let ringing_count = eng.timers.iter().filter(|t| t.ringing).count();
        let is_alerting = eng.has_ringing_or_checkpoint();
        let quick_bar_enabled = self.ui_state.focus_quick_bar_enabled;

        let body: AnyElement = match tab {
            FocusDrawerTab::Pomodoro => {
                let is_classic = eng.prefs.mode == PomoMode::Classic;
                let (ring_col, phase_label, sub_label) = match eng.phase {
                    PomoPhase::Idle => (
                        c(ACCENT),
                        if is_classic {
                            "CLASSIC READY".to_string()
                        } else {
                            "PROGRESSIVE READY".to_string()
                        },
                        if is_classic {
                            format!(
                                "{}m focus · {}m break",
                                eng.prefs.classic_work_mins, eng.prefs.classic_break_mins
                            )
                        } else {
                            format!(
                                "{}m chunk → {}m cap",
                                eng.prefs.prog_chunk_mins, eng.prefs.prog_cap_mins
                            )
                        },
                    ),
                    PomoPhase::Focus => (
                        c(ACCENT),
                        if eng.running {
                            "FOCUS".to_string()
                        } else {
                            "FOCUS · PAUSED".to_string()
                        },
                        if is_classic {
                            format!("Cycle {}", eng.cycle_count + 1)
                        } else {
                            let done_m = eng.prog_session_focus_secs / 60;
                            format!("{done_m}m / {}m soft cap", eng.prefs.prog_cap_mins)
                        },
                    ),
                    PomoPhase::Checkpoint => (
                        c(WARN),
                        "CHECKPOINT".to_string(),
                        format!(
                            "{}m completed · keep going?",
                            eng.prog_session_focus_secs / 60
                        ),
                    ),
                    PomoPhase::SoftCap => (
                        c(WARN),
                        "SOFT CAP REACHED".to_string(),
                        format!(
                            "{}m focused · break advised",
                            eng.prog_session_focus_secs / 60
                        ),
                    ),
                    PomoPhase::Break => (
                        c(WARN),
                        if eng.running {
                            "BREAK".to_string()
                        } else {
                            "BREAK · PAUSED".to_string()
                        },
                        "Step away & reset focus".to_string(),
                    ),
                };

                let countdown_display = match eng.phase {
                    PomoPhase::Checkpoint | PomoPhase::SoftCap => {
                        format!("{}m", eng.prog_session_focus_secs / 60)
                    }
                    _ => format_mm_ss(eng.remaining_secs),
                };

                let mode_switcher = div()
                    .w_full()
                    .p(px(3.0))
                    .rounded(px(8.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("focus-mode-classic")
                            .flex_1()
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(if is_classic {
                                c(ACCENT_TINT)
                            } else {
                                rgba(0x000000_00).into()
                            })
                            .border_1()
                            .border_color(if is_classic {
                                c(BORDER_ACCENT)
                            } else {
                                rgba(0x000000_00).into()
                            })
                            .cursor_pointer()
                            .text_center()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(if is_classic {
                                c(ACCENT)
                            } else {
                                c(TEXT_MUTED)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focus.engine.set_mode(PomoMode::Classic);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }))
                            .child("Classic"),
                    )
                    .child(
                        div()
                            .id("focus-mode-prog")
                            .flex_1()
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(if !is_classic {
                                c(ACCENT_TINT)
                            } else {
                                rgba(0x000000_00).into()
                            })
                            .border_1()
                            .border_color(if !is_classic {
                                c(BORDER_ACCENT)
                            } else {
                                rgba(0x000000_00).into()
                            })
                            .cursor_pointer()
                            .text_center()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(if !is_classic {
                                c(ACCENT)
                            } else {
                                c(TEXT_MUTED)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.focus.engine.set_mode(PomoMode::Progressive);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }))
                            .child("Progressive"),
                    );

                let controls: AnyElement = match eng.phase {
                    PomoPhase::Checkpoint => div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(8.0))
                        .child(lab_button(
                            "focus-prog-continue",
                            format!("+{}m Continue", eng.prefs.prog_chunk_mins),
                            Some("play"),
                            BtnVariant::SolidAccent,
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.continue_progressive_chunk();
                                this.sound.play(SoundCue::Flip);
                                this.focus_notify(cx);
                            }),
                        ))
                        .child(lab_button(
                            "focus-prog-break",
                            "Take Break",
                            Some("clock"),
                            BtnVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.start_break();
                                this.sound.play(SoundCue::Flip);
                                this.focus_notify(cx);
                            }),
                        ))
                        .into_any_element(),
                    PomoPhase::SoftCap => div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(8.0))
                        .child(lab_button(
                            "focus-cap-break",
                            "Take Break",
                            Some("check"),
                            BtnVariant::SolidAccent,
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.start_break();
                                this.sound.play(SoundCue::Flip);
                                this.focus_notify(cx);
                            }),
                        ))
                        .child(lab_button(
                            "focus-cap-override",
                            format!("Override +{}m", eng.prefs.prog_chunk_mins),
                            Some("play"),
                            BtnVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.continue_progressive_chunk();
                                this.sound.play(SoundCue::Flip);
                                this.focus_notify(cx);
                            }),
                        ))
                        .into_any_element(),
                    _ => div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(8.0))
                        .child(lab_button(
                            "focus-pomo-toggle",
                            if eng.running {
                                "Pause"
                            } else if eng.phase == PomoPhase::Idle {
                                "Start Focus"
                            } else {
                                "Resume"
                            },
                            Some(if eng.running { "pause" } else { "play" }),
                            BtnVariant::SolidAccent,
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.start_or_toggle_pomo();
                                this.sound.play(SoundCue::Flip);
                                this.focus_notify(cx);
                            }),
                        ))
                        .child(lab_button(
                            "focus-pomo-reset",
                            "Reset",
                            Some("refresh"),
                            BtnVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.reset_pomo();
                                this.focus_notify(cx);
                            }),
                        ))
                        .child(lab_button(
                            "focus-pomo-skip",
                            "Skip",
                            Some("arrow-right"),
                            BtnVariant::Ghost,
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.skip_phase();
                                this.focus_notify(cx);
                            }),
                        ))
                        .into_any_element(),
                };

                let steppers: AnyElement = if is_classic {
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(duration_stepper(
                            "focus-cw",
                            "WORK",
                            format!("{}m", eng.prefs.classic_work_mins),
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.adjust_classic_work(-5);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.adjust_classic_work(5);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }),
                        ))
                        .child(duration_stepper(
                            "focus-cb",
                            "BREAK",
                            format!("{}m", eng.prefs.classic_break_mins),
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.adjust_classic_break(-1);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.adjust_classic_break(1);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }),
                        ))
                        .into_any_element()
                } else {
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(duration_stepper(
                            "focus-pc",
                            "CHUNK",
                            format!("{}m", eng.prefs.prog_chunk_mins),
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.adjust_prog_chunk(-5);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.adjust_prog_chunk(5);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }),
                        ))
                        .child(duration_stepper(
                            "focus-pcap",
                            "SOFT CAP",
                            format!("{}m", eng.prefs.prog_cap_mins),
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.adjust_prog_cap(-5);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.adjust_prog_cap(5);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }),
                        ))
                        .child(duration_stepper(
                            "focus-pb",
                            "BREAK",
                            format!("{}m", eng.prefs.prog_break_mins),
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.adjust_prog_break(-1);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.adjust_prog_break(1);
                                this.focus_persist_prefs();
                                this.focus_notify(cx);
                            }),
                        ))
                        .into_any_element()
                };

                let ring_el: AnyElement = if matches!(
                    eng.phase,
                    PomoPhase::Checkpoint | PomoPhase::SoftCap
                ) {
                    render_pomo_ring(
                        eng.pomo_progress_fraction(),
                        ring_col,
                        countdown_display,
                        phase_label,
                        sub_label,
                    )
                    .with_animation(
                        "focus-pomo-shake",
                        Animation::new(Duration::from_millis(850)).repeat(),
                        |el, delta| {
                            let dx = (delta * 6.0 * std::f32::consts::PI).sin()
                                * (1.0 - delta)
                                * 5.0;
                            el.ml(px(dx))
                        },
                    )
                    .into_any_element()
                } else {
                    render_pomo_ring(
                        eng.pomo_progress_fraction(),
                        ring_col,
                        countdown_display,
                        phase_label,
                        sub_label,
                    )
                    .into_any_element()
                };

                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .child(mode_switcher)
                    .child(ring_el)
                    .child(controls)
                    .child(steppers)
                    .into_any_element()
            }
            FocusDrawerTab::Timers => {
                // 1. Quick 1-click study sprint presets
                let presets: [(&str, u64); 5] = [
                    ("5m", 300),
                    ("10m", 600),
                    ("15m", 900),
                    ("30m", 1800),
                    ("60m", 3600),
                ];
                let mut preset_row = div().w_full().flex().items_center().gap(px(6.0));
                for (pi, (lbl, secs)) in presets.into_iter().enumerate() {
                    preset_row = preset_row.child(
                        div()
                            .id(("focus-preset", pi))
                            .flex_1()
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(c(BG_SURFACE_ALT))
                            .border_1()
                            .border_color(c(BORDER_SUBTLE))
                            .cursor_pointer()
                            .text_center()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_SECONDARY))
                            .hover(|s| {
                                s.bg(c(ACCENT_TINT))
                                    .border_color(c(BORDER_ACCENT))
                                    .text_color(c(ACCENT))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.focus
                                    .engine
                                    .add_timer(secs, format!("{lbl} Study Sprint"));
                                this.sound.play(SoundCue::Flip);
                                this.focus_notify(cx);
                            }))
                            .child(format!("+{lbl}")),
                    );
                }

                // 2. Visual HR : MIN : SEC custom timer creator
                let custom_creator = div()
                    .w_full()
                    .p(px(10.0))
                    .rounded(px(10.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(duration_stepper(
                                "fc-hrs",
                                "HRS",
                                format!("{:02}", self.focus.custom_hours),
                                cx.listener(|this, _, _, cx| {
                                    this.focus.custom_hours =
                                        this.focus.custom_hours.saturating_sub(1);
                                    this.focus_notify(cx);
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.focus.custom_hours = (this.focus.custom_hours + 1).min(12);
                                    this.focus_notify(cx);
                                }),
                            ))
                            .child(duration_stepper(
                                "fc-min",
                                "MIN",
                                format!("{:02}", self.focus.custom_mins),
                                cx.listener(|this, _, _, cx| {
                                    this.focus.custom_mins = if this.focus.custom_mins == 0 {
                                        59
                                    } else {
                                        this.focus.custom_mins - 1
                                    };
                                    this.focus_notify(cx);
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.focus.custom_mins = (this.focus.custom_mins + 1) % 60;
                                    this.focus_notify(cx);
                                }),
                            ))
                            .child(duration_stepper(
                                "fc-sec",
                                "SEC",
                                format!("{:02}", self.focus.custom_secs),
                                cx.listener(|this, _, _, cx| {
                                    this.focus.custom_secs = if this.focus.custom_secs < 15 {
                                        45
                                    } else {
                                        this.focus.custom_secs - 15
                                    };
                                    this.focus_notify(cx);
                                }),
                                cx.listener(|this, _, _, cx| {
                                    this.focus.custom_secs = (this.focus.custom_secs + 15) % 60;
                                    this.focus_notify(cx);
                                }),
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.focus.custom_label_input).appearance(true)),
                            )
                            .child(lab_button(
                                "fc-start-custom",
                                "Start",
                                Some("play"),
                                BtnVariant::SolidAccent,
                                cx.listener(|this, _, window, cx| {
                                    this.focus_start_custom_timer(window, cx);
                                }),
                            )),
                    );

                // 3. Active timers list (fills remaining uniform drawer height cleanly)
                let mut timers_list = div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .flex()
                    .flex_col()
                    .gap(px(8.0));

                if eng.timers.is_empty() {
                    timers_list = timers_list.child(
                        div()
                            .w_full()
                            .flex_1()
                            .py(px(18.0))
                            .rounded(px(9.0))
                            .bg(c(BG_SURFACE_ALT))
                            .border_1()
                            .border_color(c(BORDER_SUBTLE))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(4.0))
                            .child(icon("clock", 18.0, c(TEXT_MUTED)))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child("No active timers"),
                            ),
                    );
                }

                for (idx, t) in eng.timers.iter().enumerate() {
                    let tid = t.id;
                    let is_ringing = t.ringing;
                    let frac = t.progress_fraction();
                    let time_str = if is_ringing {
                        format!("+{}", format_mm_ss(t.overdue_secs))
                    } else {
                        format_mm_ss(t.remaining_secs)
                    };

                    let card_div = div()
                        .w_full()
                        .px(px(11.0))
                        .py(px(9.0))
                        .rounded(px(9.0))
                        .bg(if is_ringing {
                            rgba(0xF59E0B_1E).into()
                        } else {
                            c(BG_SURFACE_ALT)
                        })
                        .border_1()
                        .border_color(if is_ringing {
                            c(WARN)
                        } else {
                            c(BORDER_SUBTLE)
                        })
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(c(TEXT_PRIMARY))
                                                .truncate()
                                                .child(t.label.clone()),
                                        )
                                        .when(is_ringing, |row| {
                                            row.child(
                                                div()
                                                    .px(px(5.0))
                                                    .py(px(1.0))
                                                    .rounded(px(4.0))
                                                    .bg(rgba(0xF59E0B_30))
                                                    .text_size(px(9.0))
                                                    .font_family(FONT_MONO)
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(WARN))
                                                    .child("TIME UP"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_base()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if is_ringing {
                                            c(WARN)
                                        } else if t.running {
                                            c(ACCENT)
                                        } else {
                                            c(TEXT_SECONDARY)
                                        })
                                        .child(time_str),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(3.5))
                                .rounded_full()
                                .bg(c(BG_BUTTON_DARK))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(frac))
                                        .rounded_full()
                                        .bg(if is_ringing { c(WARN) } else { c(ACCENT) }),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .when(!is_ringing, |row| {
                                            row.child(lab_button(
                                                ("ft-tog", idx),
                                                if t.running { "Pause" } else { "Resume" },
                                                Some(if t.running { "pause" } else { "play" }),
                                                BtnVariant::Secondary,
                                                cx.listener(move |this, _, _, cx| {
                                                    this.focus.engine.toggle_timer(tid);
                                                    this.focus_notify(cx);
                                                }),
                                            ))
                                            .child(lab_button(
                                                ("ft-m1", idx),
                                                "-1m",
                                                None,
                                                BtnVariant::Ghost,
                                                cx.listener(move |this, _, _, cx| {
                                                    this.focus.engine.adjust_timer(tid, -60);
                                                    this.focus_notify(cx);
                                                }),
                                            ))
                                            .child(lab_button(
                                                ("ft-p1", idx),
                                                "+1m",
                                                None,
                                                BtnVariant::Ghost,
                                                cx.listener(move |this, _, _, cx| {
                                                    this.focus.engine.adjust_timer(tid, 60);
                                                    this.focus_notify(cx);
                                                }),
                                            ))
                                        })
                                        .when(is_ringing, |row| {
                                            row.child(lab_button(
                                                ("ft-dismiss", idx),
                                                "Dismiss",
                                                Some("check"),
                                                BtnVariant::Primary,
                                                cx.listener(move |this, _, _, cx| {
                                                    this.focus.engine.dismiss_or_remove_timer(tid);
                                                    this.focus_notify(cx);
                                                }),
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .id(("ft-rst", idx))
                                                .size(px(24.0))
                                                .rounded(px(5.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.focus.engine.reset_timer(tid);
                                                    this.focus_notify(cx);
                                                }))
                                                .child(icon("refresh", 12.0, c(TEXT_MUTED))),
                                        )
                                        .child(
                                            div()
                                                .id(("ft-del", idx))
                                                .size(px(24.0))
                                                .rounded(px(5.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.focus.engine.dismiss_or_remove_timer(tid);
                                                    this.focus_notify(cx);
                                                }))
                                                .child(icon("trash", 12.0, c(TEXT_MUTED))),
                                        ),
                                ),
                        );

                    let final_card: AnyElement = if is_ringing {
                        card_div
                            .with_animation(
                                ("ft-shake", idx),
                                Animation::new(Duration::from_millis(750)).repeat(),
                                |el, delta| {
                                    let dx = (delta * 6.0 * std::f32::consts::PI).sin()
                                        * (1.0 - delta)
                                        * 6.0;
                                    el.ml(px(dx))
                                },
                            )
                            .into_any_element()
                    } else {
                        card_div.into_any_element()
                    };

                    timers_list = timers_list.child(final_card);
                }

                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .when(ringing_count >= 2, |d| {
                        d.child(lab_button(
                            "focus-dismiss-all",
                            format!("Dismiss All ({ringing_count}) Alarms"),
                            Some("check"),
                            BtnVariant::Primary,
                            cx.listener(|this, _, _, cx| {
                                this.focus.engine.dismiss_all_ringing();
                                this.focus_notify(cx);
                            }),
                        ))
                    })
                    .child(preset_row)
                    .child(custom_creator)
                    .child(timers_list)
                    .into_any_element()
            }
        };

        let tab_bar = div()
            .w_full()
            .p(px(3.0))
            .rounded(px(9.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_SUBTLE))
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(
                div()
                    .id("focus-tab-pomo")
                    .flex_1()
                    .py(px(6.5))
                    .rounded(px(7.0))
                    .bg(if tab == FocusDrawerTab::Pomodoro {
                        c(BG_SURFACE_ALT)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .border_1()
                    .border_color(if tab == FocusDrawerTab::Pomodoro {
                        c(BORDER_DEFAULT)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .cursor_pointer()
                    .text_center()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_color(if tab == FocusDrawerTab::Pomodoro {
                        c(TEXT_PRIMARY)
                    } else {
                        c(TEXT_MUTED)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.focus.tab = FocusDrawerTab::Pomodoro;
                        this.focus_notify(cx);
                    }))
                    .child("Pomodoro"),
            )
            .child(
                div()
                    .id("focus-tab-timers")
                    .flex_1()
                    .py(px(6.5))
                    .rounded(px(7.0))
                    .bg(if tab == FocusDrawerTab::Timers {
                        c(BG_SURFACE_ALT)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .border_1()
                    .border_color(if tab == FocusDrawerTab::Timers {
                        c(BORDER_DEFAULT)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .cursor_pointer()
                    .text_center()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_color(if tab == FocusDrawerTab::Timers {
                        c(TEXT_PRIMARY)
                    } else {
                        c(TEXT_MUTED)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.focus.tab = FocusDrawerTab::Timers;
                        this.focus_notify(cx);
                    }))
                    .child(if active_timer_count > 0 {
                        format!("Timers ({active_timer_count})")
                    } else {
                        "Timers".to_string()
                    }),
            );

        // Opt-in Power User Quick Command Bar (with ? command syntax guide)
        let quick_bar_opt: Option<AnyElement> = if quick_bar_enabled {
            let raw_quick = self.focus.quick_input.read(cx).value().trim().to_string();
            let parsed_preview = if raw_quick.is_empty() {
                None
            } else {
                Some(parse_quick_command(&raw_quick))
            };
            let show_help = self.focus.show_command_help;
            Some(
                div()
                    .w_full()
                    .pt(px(10.0))
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .when(show_help, |d| {
                        d.child(
                            div()
                                .w_full()
                                .p(px(8.0))
                                .rounded(px(7.0))
                                .bg(c(BG_BUTTON_DARK))
                                .border_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .text_size(px(10.0))
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_SECONDARY))
                                .child("Quick Commands:")
                                .child("• 25m math   · 1h30m mock   · 45s")
                                .child("• pomo 50/10 · pomo prog 10/30/5"),
                        )
                    })
                    .when_some(parsed_preview, |d, res| {
                        let (txt, col) = match res {
                            Ok(cmd) => (format!("↳ {}", cmd.preview_label()), c(ACCENT)),
                            Err(e) => (e, c(TEXT_MUTED)),
                        };
                        d.child(
                            div()
                                .text_size(px(10.0))
                                .font_family(FONT_MONO)
                                .text_color(col)
                                .truncate()
                                .child(txt),
                        )
                    })
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.focus.quick_input).appearance(true)),
                            )
                            .child(
                                div()
                                    .id("focus-cmd-help")
                                    .size(px(28.0))
                                    .rounded(px(6.0))
                                    .bg(if show_help {
                                        c(ACCENT_TINT)
                                    } else {
                                        c(BG_SURFACE_ALT)
                                    })
                                    .border_1()
                                    .border_color(if show_help {
                                        c(BORDER_ACCENT)
                                    } else {
                                        c(BORDER_DEFAULT)
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if show_help {
                                        c(ACCENT)
                                    } else {
                                        c(TEXT_MUTED)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.focus.show_command_help =
                                            !this.focus.show_command_help;
                                        this.focus_notify(cx);
                                    }))
                                    .child("?"),
                            )
                            .child(lab_button(
                                "focus-quick-run",
                                "Run",
                                Some("play"),
                                BtnVariant::Primary,
                                cx.listener(|this, _, window, cx| {
                                    this.focus_run_quick_command(window, cx);
                                }),
                            )),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        let header_clock: AnyElement = if is_alerting {
            div()
                .child(icon("clock", 16.0, c(WARN)))
                .with_animation(
                    "focus-hdr-shake",
                    Animation::new(Duration::from_millis(650)).repeat(),
                    |el, delta| {
                        let dx = (delta * 6.0 * std::f32::consts::PI).sin() * (1.0 - delta) * 3.0;
                        el.ml(px(dx))
                    },
                )
                .into_any_element()
        } else {
            icon("clock", 16.0, c(ACCENT)).into_any_element()
        };

        let closing = self.focus.closing;
        let anim_nonce = self.focus.anim_nonce;
        let drawer_height = if quick_bar_enabled { 520.0 } else { 468.0 };

        let panel = div()
            .id("focus-drawer-panel")
            .w(px(368.0))
            .h(px(drawer_height))
            .rounded(px(14.0))
            .bg(rgba(0x0D1114_F2))
            .border_1()
            .border_color(if is_alerting {
                c(WARN)
            } else {
                c(BORDER_DEFAULT)
            })
            .shadow(if is_alerting {
                amber_glow_shadow()
            } else {
                card_shadows()
            })
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(header_clock)
                            .child(
                                div()
                                    .text_sm()
                                    .font_family(font_ui())
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Focus Timer"),
                            ),
                    )
                    .child(
                        div()
                            .px(px(7.0))
                            .py(px(2.5))
                            .rounded(px(5.0))
                            .bg(c(BG_SURFACE_ALT))
                            .border_1()
                            .border_color(c(BORDER_SUBTLE))
                            .text_size(px(10.0))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_SECONDARY))
                            .child(format!("{pomos_today}p · {focus_mins_today}m today")),
                    ),
            )
            .child(tab_bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .child(body),
            )
            .when_some(quick_bar_opt, |d, qb| d.child(qb))
            .with_animation(
                ("focus-drawer-slide", anim_nonce),
                Animation::new(Duration::from_millis(220)),
                move |el, delta| {
                    // Smooth cubic ease-out glide & fade without heavy layout thrash
                    let eased = 1.0 - (1.0 - delta).powi(3);
                    let t = if closing { 1.0 - eased } else { eased };
                    let offset_y = 16.0 * (1.0 - t);
                    el.mt(px(offset_y)).opacity(t.clamp(0.0, 1.0))
                },
            );

        Some(
            div()
                .id("focus-drawer-scrim")
                .absolute()
                .inset_0()
                .occlude()
                .overflow_hidden()
                .bg(rgba(if closing { 0x000000_00 } else { 0x000000_66 }))
                .flex()
                .items_center()
                .justify_center()
                .p(px(16.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.focus_close_drawer(cx);
                }))
                .child(panel)
                .into_any_element(),
        )
    }
}
