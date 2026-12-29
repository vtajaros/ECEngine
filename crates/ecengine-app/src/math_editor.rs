//! Pure-Rust GPUI WYSIWYG Math Editor widget & Mathway-inspired Split-Grid Virtual Keyboard.
//!
//! Features:
//! - Authentic LaTeX Computer Modern Math serif (`NewComputerModern` / `NewComputerModern Math`)
//!   at a refined 15.5px base size with tight contiguous character kerning.
//! - Live visual stacked fractions (`/`), superscripts (`^`), subscripts (`_`), square/nth roots,
//!   stretchy delimiters, logarithms with custom base (`log_b`), definite & indefinite integrals,
//!   derivatives, interactive resizable matrices (`[ ]`, `( )`, `| |`, `{ cases`) with auto-appearing
//!   `+Row / +Col / -Row / -Col` controls, dotted `□` placeholders, and inline `\command` mode.
//! - Mathway-inspired 12-column split-grid keyboard: pinned 8-col left core (numpad, `x/y/z`,
//!   delimiters, visual fraction/sup/sub/root, operators, `abc` toggle) + switchable 4-col right
//!   context module (`Basic | Trig | Calc | Matrix | Greek`) + phosphor-green bottom-right
//!   `← → ⌫ ↵` action cluster + full `abc` QWERTY with `Shift`.

use std::time::Duration;

use ecengine_core::math_ast::{
    AccentKind, MathEditorDoc, MathNode, MathRow, MatrixKind, PathStep, SlotKind,
};
use gpui::{
    canvas, div, point, prelude::FluentBuilder, px, rgba, Animation, AnimationExt, AnyElement,
    ClipboardItem, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, PathBuilder, SharedString, StatefulInteractiveElement, Styled,
};

use crate::app::EcEngineApp;
use crate::components::{icon, lab_button, BtnVariant};
use crate::theme::{
    accent_glow_shadow, c, card_shadows, font_ui, ACCENT, ACCENT_TINT, ACCENT_TINT_HOVER,
    BG_BUTTON_DARK, BG_CANVAS, BG_SURFACE_ALT, BG_SURFACE_HOVER, BORDER_ACCENT,
    BORDER_DEFAULT, BORDER_SUBTLE, FONT_MATH, FONT_MATH_SYM, FONT_MONO, INFO,
    TEXT_MUTED, TEXT_ON_LIGHT, TEXT_PRIMARY, TEXT_SECONDARY,
};

/// Identifies which card field in Add/Edit Decks a WYSIWYG Math Editor targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MathFieldTarget {
    Question,
    Choice(usize),
    Front,
    Back,
    FormulaLatex,
    Explanation,
}

impl MathFieldTarget {
    pub fn label(self) -> &'static str {
        match self {
            Self::Question => "Question",
            Self::Choice(0) => "Choice A",
            Self::Choice(1) => "Choice B",
            Self::Choice(2) => "Choice C",
            Self::Choice(3) => "Choice D",
            Self::Choice(_) => "Choice",
            Self::Front => "Front / Name",
            Self::Back => "Back / Definition",
            Self::FormulaLatex => "Formula Equation",
            Self::Explanation => "Explanation",
        }
    }
}

/// Right-hand 4-column context module on the Mathway split-grid keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathKeyboardModule {
    Basic,
    Trig,
    Calc,
    Matrix,
    Greek,
}

/// Actions triggered by buttons on the docked Virtual Math Keyboard.
#[derive(Debug, Clone)]
pub enum KeypadAction {
    Char(char),
    Symbol(&'static str, &'static str, bool),
    FracFromPrev,
    EmptyFrac,
    Sup,
    Squared,
    PresetSup(&'static str, &'static str),
    Sub,
    Sqrt(bool),
    Parens(&'static str, &'static str, &'static str, &'static str),
    Func(&'static str, &'static str),
    LogBase,
    Fx,
    EPower,
    SciNotation,
    Derivative(bool),
    Limit,
    BigOp(&'static str, &'static str, bool),
    Matrix(MatrixKind, usize, usize),
    MatrixAddRow,
    MatrixRemoveRow,
    MatrixAddCol,
    MatrixRemoveCol,
    Accent(AccentKind),
    MoveLeft,
    MoveRight,
    TabNext,
    Backspace,
    EnterOrDone,
    ToggleAbc,
    ToggleShift,
}

pub fn apply_keypad_action(doc: &mut MathEditorDoc, action: KeypadAction) {
    match action {
        KeypadAction::Char(ch) => doc.insert_char(ch),
        KeypadAction::Symbol(disp, tex, is_op) => doc.insert_symbol(disp, tex, is_op),
        KeypadAction::FracFromPrev => doc.insert_fraction_from_preceding(),
        KeypadAction::EmptyFrac => doc.insert_empty_fraction(),
        KeypadAction::Sup => doc.insert_superscript(),
        KeypadAction::Squared => doc.insert_squared(),
        KeypadAction::PresetSup(d, t) => doc.insert_preset_superscript(d, t),
        KeypadAction::Sub => doc.insert_subscript(),
        KeypadAction::Sqrt(with_idx) => doc.insert_sqrt(with_idx),
        KeypadAction::Parens(o, c_s, ol, cl) => doc.insert_parens(o, c_s, ol, cl),
        KeypadAction::Func(name, tex) => doc.insert_function_call(name, tex),
        KeypadAction::LogBase => doc.insert_log_base(),
        KeypadAction::Fx => doc.insert_fx(),
        KeypadAction::EPower => doc.insert_e_power(),
        KeypadAction::SciNotation => doc.insert_sci_notation(),
        KeypadAction::Derivative(partial) => doc.insert_derivative(partial),
        KeypadAction::Limit => doc.insert_limit(),
        KeypadAction::BigOp(disp, tex, limits) => doc.insert_big_op(disp, tex, limits),
        KeypadAction::Matrix(kind, r, c_n) => doc.insert_matrix(kind, r, c_n),
        KeypadAction::MatrixAddRow => doc.matrix_add_row(),
        KeypadAction::MatrixRemoveRow => doc.matrix_remove_row(),
        KeypadAction::MatrixAddCol => doc.matrix_add_col(),
        KeypadAction::MatrixRemoveCol => doc.matrix_remove_col(),
        KeypadAction::Accent(kind) => doc.insert_accent(kind),
        KeypadAction::MoveLeft => doc.move_left(),
        KeypadAction::MoveRight => doc.move_right(),
        KeypadAction::TabNext => doc.tab_next(),
        KeypadAction::Backspace => doc.backspace(),
        KeypadAction::EnterOrDone => {
            if !doc.commit_cmd_if_any() {
                doc.tab_next();
            }
        }
        KeypadAction::ToggleAbc | KeypadAction::ToggleShift => {}
    }
}

/// Handles physical keyboard input when the WYSIWYG Math Editor has GPUI focus.
pub fn handle_math_key_down(
    doc: &mut MathEditorDoc,
    ev: &KeyDownEvent,
    cx: &mut Context<EcEngineApp>,
) -> bool {
    let ks = &ev.keystroke;
    let key = ks.key.as_str();
    let mods = ks.modifiers;

    if (mods.control || mods.platform) && !mods.alt {
        if key.eq_ignore_ascii_case("c") {
            let tex = doc.to_latex();
            if !tex.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(tex));
            }
            return true;
        }
        if key.eq_ignore_ascii_case("v") {
            if let Some(item) = cx.read_from_clipboard() {
                if let Some(pasted) = item.text() {
                    let parsed = MathEditorDoc::from_latex(&pasted);
                    if doc.is_empty() {
                        *doc = parsed;
                    } else {
                        doc.insert_row(parsed.root);
                    }
                }
            }
            return true;
        }
        return false;
    }

    match key {
        "left" => {
            doc.move_left();
            true
        }
        "right" => {
            doc.move_right();
            true
        }
        "up" => {
            doc.move_up();
            true
        }
        "down" => {
            doc.move_down();
            true
        }
        "home" => {
            doc.move_home();
            true
        }
        "end" => {
            doc.move_end();
            true
        }
        "tab" => {
            doc.tab_next();
            true
        }
        "backspace" => {
            doc.backspace();
            true
        }
        "delete" => {
            doc.delete_forward();
            true
        }
        "escape" => doc.cmd_buf.take().is_some(),
        "enter" => {
            doc.commit_cmd_if_any();
            true
        }
        "space" => {
            doc.insert_char(' ');
            true
        }
        _ => {
            if mods.alt {
                return false;
            }
            if let Some(ref kc) = ks.key_char {
                let mut handled = false;
                for ch in kc.chars() {
                    if !ch.is_control() {
                        doc.insert_char(ch);
                        handled = true;
                    }
                }
                return handled;
            }
            let mut chars = key.chars();
            if let (Some(ch), None) = (chars.next(), chars.next()) {
                if !ch.is_control() {
                    let actual = if mods.shift {
                        shift_ascii_char(ch)
                    } else {
                        ch
                    };
                    doc.insert_char(actual);
                    return true;
                }
            }
            false
        }
    }
}

fn shift_ascii_char(ch: char) -> char {
    match ch {
        'a'..='z' => ch.to_ascii_uppercase(),
        '1' => '!',
        '2' => '@',
        '3' => '#',
        '4' => '$',
        '5' => '%',
        '6' => '^',
        '7' => '&',
        '8' => '*',
        '9' => '(',
        '0' => ')',
        '-' => '_',
        '=' => '+',
        '[' => '{',
        ']' => '}',
        '\\' => '|',
        ',' => '<',
        '.' => '>',
        '/' => '?',
        _ => ch,
    }
}

// ── Live Visual Math AST Rendering (Computer Modern Serif at 15.5px) ─────────

#[allow(clippy::too_many_arguments)]
pub fn render_wysiwyg_math_field(
    id_prefix: &'static str,
    target: MathFieldTarget,
    doc: &MathEditorDoc,
    is_focused: bool,
    keypad_open: bool,
    show_latex: bool,
    focus_handle: &FocusHandle,
    min_height_px: f32,
    placeholder: &'static str,
    cx: &mut Context<EcEngineApp>,
) -> AnyElement {
    let raw_latex = doc.to_latex();
    let in_matrix = is_focused && doc.cursor_in_matrix();

    let visual_tree = if doc.is_empty() && !is_focused {
        div()
            .text_sm()
            .font_family(font_ui())
            .text_color(c(TEXT_MUTED))
            .child(placeholder)
            .into_any_element()
    } else {
        render_math_row(
            id_prefix,
            target,
            &doc.root,
            &[],
            doc,
            is_focused,
            15.5,
            cx,
        )
    };

    let matrix_chip = |id: &'static str,
                       lbl: &'static str,
                       act: KeypadAction,
                       cx: &mut Context<EcEngineApp>| {
        div()
            .id(SharedString::from(format!("mat-{id_prefix}-{id}")))
            .px(px(6.0))
            .py(px(1.5))
            .rounded(px(4.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .cursor_pointer()
            .hover(|s| s.border_color(c(ACCENT)).text_color(c(ACCENT)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.editor_apply_keypad(act.clone(), window, cx);
            }))
            .font_family(font_ui())
            .text_size(px(11.0))
            .font_weight(FontWeight::BOLD)
            .text_color(c(TEXT_SECONDARY))
            .child(lbl)
    };

    let mut box_el = div()
        .id(SharedString::from(format!("math-box-{id_prefix}")))
        .w_full()
        .min_h(px(min_height_px))
        .rounded(px(9.0))
        .bg(c(BG_BUTTON_DARK))
        .border_1()
        .border_color(if is_focused {
            c(ACCENT)
        } else {
            c(BORDER_DEFAULT)
        })
        .when(is_focused, |this| this.shadow(accent_glow_shadow()))
        .flex()
        .flex_col()
        .overflow_hidden()
        .track_focus(focus_handle)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                this.editor_focus_math_target(target, window, cx);
            }),
        )
        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
            this.editor_handle_math_key(target, ev, window, cx);
        }))
        // Compact header strip
        .child(
            div()
                .w_full()
                .px(px(10.0))
                .py(px(5.0))
                .bg(c(BG_SURFACE_ALT))
                .border_b_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .px(px(5.5))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .bg(c(ACCENT_TINT))
                                .border_1()
                                .border_color(c(BORDER_ACCENT))
                                .font_family(font_ui())
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(ACCENT))
                                .child("∑ LIVE MATH"),
                        )
                        .when(in_matrix, |this| {
                            this.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(matrix_chip(
                                        "add-r",
                                        "+Row",
                                        KeypadAction::MatrixAddRow,
                                        cx,
                                    ))
                                    .child(matrix_chip(
                                        "add-c",
                                        "+Col",
                                        KeypadAction::MatrixAddCol,
                                        cx,
                                    ))
                                    .child(matrix_chip(
                                        "rem-r",
                                        "−Row",
                                        KeypadAction::MatrixRemoveRow,
                                        cx,
                                    ))
                                    .child(matrix_chip(
                                        "rem-c",
                                        "−Col",
                                        KeypadAction::MatrixRemoveCol,
                                        cx,
                                    )),
                            )
                        })
                        .when(!in_matrix, |this| {
                            this.child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_size(px(10.0))
                                    .text_color(c(TEXT_MUTED))
                                    .child("/ frac · ^ exp · _ sub · \\ cmd"),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("math-tex-tog-{id_prefix}")))
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(if show_latex {
                                    c(ACCENT_TINT)
                                } else {
                                    c(BG_BUTTON_DARK)
                                })
                                .border_1()
                                .border_color(if show_latex {
                                    c(BORDER_ACCENT)
                                } else {
                                    c(BORDER_DEFAULT)
                                })
                                .cursor_pointer()
                                .hover(|s| s.border_color(c(ACCENT)).bg(c(BG_SURFACE_HOVER)))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.editor.math_show_latex = !this.editor.math_show_latex;
                                    cx.notify();
                                }))
                                .font_family(FONT_MONO)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if show_latex {
                                    c(ACCENT)
                                } else {
                                    c(TEXT_MUTED)
                                })
                                .child("LaTeX"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("math-kbd-tog-{id_prefix}")))
                                .px(px(7.5))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(if keypad_open && is_focused {
                                    c(ACCENT_TINT)
                                } else {
                                    c(BG_BUTTON_DARK)
                                })
                                .border_1()
                                .border_color(if keypad_open && is_focused {
                                    c(ACCENT)
                                } else {
                                    c(BORDER_DEFAULT)
                                })
                                .cursor_pointer()
                                .hover(|s| s.border_color(c(ACCENT)).bg(c(BG_SURFACE_HOVER)))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.editor_toggle_math_keypad(target, window, cx);
                                }))
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .font_family(font_ui())
                                .text_size(px(11.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if keypad_open && is_focused {
                                    c(ACCENT)
                                } else {
                                    c(TEXT_SECONDARY)
                                })
                                .child(icon(
                                    "grid",
                                    11.0,
                                    if keypad_open && is_focused {
                                        c(ACCENT)
                                    } else {
                                        c(TEXT_MUTED)
                                    },
                                ))
                                .child("Keypad"),
                        ),
                ),
        )
        // Main visual math stage
        .child(
            div()
                .w_full()
                .flex_1()
                .px(px(14.0))
                .py(px(12.0))
                .flex()
                .flex_wrap()
                .items_center()
                .cursor_text()
                .child(visual_tree),
        );

    // Optional collapsible raw LaTeX inspector (hidden by default for an uncluttered canvas)
    if show_latex && !raw_latex.is_empty() {
        let copy_tex = raw_latex.clone();
        box_el = box_el.child(
            div()
                .w_full()
                .px(px(12.0))
                .py(px(6.0))
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .bg(c(BG_CANVAS))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(FONT_MONO)
                        .text_size(px(11.0))
                        .text_color(c(TEXT_MUTED))
                        .truncate()
                        .child(raw_latex),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("math-copy-tex-{id_prefix}")))
                        .px(px(6.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .cursor_pointer()
                        .hover(|s| s.border_color(c(ACCENT)).text_color(c(ACCENT)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_tex.clone()));
                            this.set_toast("Copied LaTeX", false, cx);
                        }))
                        .font_family(FONT_MONO)
                        .text_size(px(10.0))
                        .text_color(c(TEXT_SECONDARY))
                        .child("Copy"),
                ),
        );
    }

    box_el.into_any_element()
}

/// Renders an inline "+ Equation" visual builder card below a prose `Aa` text field.
pub fn render_inline_equation_inserter(
    target: MathFieldTarget,
    doc: &MathEditorDoc,
    keypad_open: bool,
    show_latex: bool,
    focus_handle: &FocusHandle,
    cx: &mut Context<EcEngineApp>,
) -> AnyElement {
    let is_empty = doc.is_empty();
    div()
        .w_full()
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(c(BG_SURFACE_ALT))
        .border_1()
        .border_color(c(BORDER_ACCENT))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon("sigma", 14.0, c(ACCENT)))
                        .child(
                            div()
                                .font_family(font_ui())
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(ACCENT))
                                .child(format!("Insert Live Equation into {}", target.label())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(lab_button(
                            "math-ins-cancel",
                            "Cancel",
                            Some("x"),
                            BtnVariant::Ghost,
                            cx.listener(|this, _, _, cx| {
                                this.editor_close_inline_inserter(cx);
                            }),
                        ))
                        .child(lab_button(
                            "math-ins-commit",
                            if is_empty {
                                "Type Equation..."
                            } else {
                                "Insert Equation"
                            },
                            Some("check"),
                            if is_empty {
                                BtnVariant::Secondary
                            } else {
                                BtnVariant::SolidAccent
                            },
                            cx.listener(move |this, _, window, cx| {
                                this.editor_commit_inline_equation(target, window, cx);
                            }),
                        )),
                ),
        )
        .child(render_wysiwyg_math_field(
            "inline-ins",
            target,
            doc,
            true,
            keypad_open,
            show_latex,
            focus_handle,
            64.0,
            "Type equation here — try 3/5, x^2, \\sqrt, \\alpha, or open Keypad...",
            cx,
        ))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_math_row(
    id_prefix: &'static str,
    target: MathFieldTarget,
    row: &MathRow,
    path: &[PathStep],
    doc: &MathEditorDoc,
    is_focused: bool,
    size_px: f32,
    cx: &mut Context<EcEngineApp>,
) -> AnyElement {
    let is_active_row = is_focused && doc.cursor.path == path;
    let caret_off = doc.cursor.offset;
    let path_tag = path_to_tag(path);

    let mut container = div()
        .id(SharedString::from(format!("mrow-{id_prefix}-{path_tag}")))
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_y(px(4.0))
        .on_mouse_down(MouseButton::Left, {
            let click_path = path.to_vec();
            let end_off = row.nodes.len();
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.editor_click_math_slot(target, click_path.clone(), end_off, window, cx);
            })
        });

    if row.nodes.is_empty() {
        // Root empty canvas: sleek modern caret + subtle italic serif placeholder (no box clutter)
        if path.is_empty() {
            let show_hint = doc.cmd_buf.is_none();
            return container
                .min_h(px((size_px * 1.35).max(20.0)))
                .gap(px(4.0))
                .when(is_active_row, |this| {
                    this.child(render_caret_and_cmd(id_prefix, &path_tag, doc, size_px))
                })
                .when(show_hint, |this| {
                    this.child(
                        div()
                            .font_family(FONT_MATH)
                            .italic()
                            .text_size(px((size_px * 0.94).max(13.5)))
                            .text_color(rgba(0x9BA3AE_66))
                            .child(if is_active_row {
                                "Type an equation…"
                            } else {
                                "Click to type an equation…"
                            }),
                    )
                })
                .into_any_element();
        }

        // Nested empty math slot (fraction, exponent, subscript, radicand, matrix cell):
        // quiet hairline frame when idle; soft emerald tint + pulsing caret when active
        let placeholder_box = div()
            .min_w(px((size_px * 0.72).max(10.5)))
            .min_h(px((size_px * 0.98).max(13.5)))
            .px(px(2.5))
            .rounded(px(3.0))
            .bg(if is_active_row {
                rgba(0x00FF41_12)
            } else {
                rgba(0xFFFFFF_08)
            })
            .border_1()
            .border_color(if is_active_row {
                rgba(0x00FF41_55)
            } else {
                rgba(0xFFFFFF_24)
            })
            .flex()
            .items_center()
            .justify_center()
            .when(is_active_row, |this| {
                this.child(render_caret_and_cmd(id_prefix, &path_tag, doc, size_px))
            });
        return container.child(placeholder_box).into_any_element();
    }

    for (idx, node) in row.nodes.iter().enumerate() {
        if is_active_row && caret_off == idx {
            container = container.child(render_caret_and_cmd(id_prefix, &path_tag, doc, size_px));
        }

        let node_el = render_math_node(
            id_prefix, target, node, path, idx, doc, is_focused, size_px, cx,
        );

        let click_path = path.to_vec();
        container = container.child(
            div()
                .id(SharedString::from(format!(
                    "mnode-{id_prefix}-{path_tag}-{idx}"
                )))
                .flex()
                .items_center()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.editor_click_math_slot(
                            target,
                            click_path.clone(),
                            idx + 1,
                            window,
                            cx,
                        );
                    }),
                )
                .child(node_el),
        );
    }

    if is_active_row && caret_off >= row.nodes.len() {
        container = container.child(render_caret_and_cmd(id_prefix, &path_tag, doc, size_px));
    }

    container.into_any_element()
}

fn render_caret_and_cmd(
    id_prefix: &'static str,
    path_tag: &str,
    doc: &MathEditorDoc,
    size_px: f32,
) -> AnyElement {
    let mut wrap = div().flex().items_center().gap(px(2.0));
    if let Some(ref cmd) = doc.cmd_buf {
        wrap = wrap.child(
            div()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(c(ACCENT_TINT_HOVER))
                .border_1()
                .border_color(rgba(0x00FF41_88))
                .font_family(FONT_MONO)
                .text_size(px((size_px * 0.72).max(10.5)))
                .font_weight(FontWeight::BOLD)
                .text_color(c(ACCENT))
                .child(format!("\\{cmd}")),
        );
    }
    let caret_id = SharedString::from(format!("mcaret-{id_prefix}-{path_tag}"));
    let caret = div()
        .w(px(2.0))
        .h(px((size_px * 1.18).max(15.0)))
        .rounded_full()
        .bg(c(ACCENT))
        .shadow(accent_glow_shadow())
        .with_animation(
            caret_id,
            Animation::new(Duration::from_millis(1050)).repeat(),
            |this, delta| {
                // Smooth breathing cursor pulse (0.20..1.0)
                let wave = (delta * std::f32::consts::TAU).cos() * 0.5 + 0.5;
                this.opacity(0.20 + 0.80 * wave)
            },
        );
    wrap.child(caret).into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn render_math_node(
    id_prefix: &'static str,
    target: MathFieldTarget,
    node: &MathNode,
    parent_path: &[PathStep],
    node_idx: usize,
    doc: &MathEditorDoc,
    is_focused: bool,
    size_px: f32,
    cx: &mut Context<EcEngineApp>,
) -> AnyElement {
    let frac_size = (size_px * 0.80).max(11.0);
    let script_size = (size_px * 0.70).max(10.0);

    match node {
        MathNode::Symbol {
            display,
            is_operator,
            ..
        } => {
            if display == " " {
                return div().w(px(size_px * 0.30)).into_any_element();
            }
            let is_single_letter = display.len() == 1
                && display
                    .chars()
                    .next()
                    .is_some_and(|ch| ch.is_ascii_alphabetic());
            let is_ascii_only = display.is_ascii();
            let font = if is_ascii_only {
                FONT_MATH
            } else {
                FONT_MATH_SYM
            };
            div()
                .px(px(if *is_operator { 3.5 } else { 0.0 }))
                .when(display.len() > 1 && is_ascii_only, |d| d.px(px(1.5)))
                .font_family(font)
                .text_size(px(size_px))
                .when(is_single_letter, |this| this.italic())
                .text_color(c(TEXT_PRIMARY))
                .child(display.clone())
                .into_any_element()
        }
        MathNode::Frac { num, den } => {
            let mut num_path = parent_path.to_vec();
            num_path.push(PathStep {
                node_idx,
                slot: SlotKind::FracNum,
            });
            let mut den_path = parent_path.to_vec();
            den_path.push(PathStep {
                node_idx,
                slot: SlotKind::FracDen,
            });
            div()
                .mx(px(3.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(1.5))
                .child(
                    div()
                        .px(px(3.5))
                        .flex()
                        .justify_center()
                        .child(render_math_row(
                            id_prefix, target, num, &num_path, doc, is_focused, frac_size, cx,
                        )),
                )
                .child(div().w_full().min_w(px(16.0)).h(px(1.0)).bg(c(TEXT_PRIMARY)))
                .child(
                    div()
                        .px(px(3.5))
                        .flex()
                        .justify_center()
                        .child(render_math_row(
                            id_prefix, target, den, &den_path, doc, is_focused, frac_size, cx,
                        )),
                )
                .into_any_element()
        }
        MathNode::Sup { base, exp } => {
            let mut exp_path = parent_path.to_vec();
            exp_path.push(PathStep {
                node_idx,
                slot: SlotKind::SupExp,
            });
            let exp_el = div()
                .mb(px(size_px * 0.50))
                .ml(px(0.5))
                .mr(px(1.5))
                .child(render_math_row(
                    id_prefix,
                    target,
                    exp,
                    &exp_path,
                    doc,
                    is_focused,
                    script_size,
                    cx,
                ));
            if let Some(base_row) = base {
                let mut base_path = parent_path.to_vec();
                base_path.push(PathStep {
                    node_idx,
                    slot: SlotKind::SupBase,
                });
                div()
                    .mx(px(1.0))
                    .flex()
                    .items_center()
                    .child(render_math_row(
                        id_prefix, target, base_row, &base_path, doc, is_focused, size_px, cx,
                    ))
                    .child(exp_el)
                    .into_any_element()
            } else {
                exp_el.into_any_element()
            }
        }
        MathNode::Sub { base, sub } => {
            let mut sub_path = parent_path.to_vec();
            sub_path.push(PathStep {
                node_idx,
                slot: SlotKind::SubIdx,
            });
            let sub_el = div()
                .mt(px(size_px * 0.48))
                .ml(px(0.5))
                .mr(px(1.5))
                .child(render_math_row(
                    id_prefix,
                    target,
                    sub,
                    &sub_path,
                    doc,
                    is_focused,
                    script_size,
                    cx,
                ));
            if let Some(base_row) = base {
                let mut base_path = parent_path.to_vec();
                base_path.push(PathStep {
                    node_idx,
                    slot: SlotKind::SubBase,
                });
                div()
                    .mx(px(1.0))
                    .flex()
                    .items_center()
                    .child(render_math_row(
                        id_prefix, target, base_row, &base_path, doc, is_focused, size_px, cx,
                    ))
                    .child(sub_el)
                    .into_any_element()
            } else {
                sub_el.into_any_element()
            }
        }
        MathNode::Sqrt { index, radicand } => {
            let mut rad_path = parent_path.to_vec();
            rad_path.push(PathStep {
                node_idx,
                slot: SlotKind::SqrtRadicand,
            });
            let fg = c(TEXT_PRIMARY);
            let radical_svg = canvas(
                move |_bounds, _, _| {},
                move |bounds, _, window, _| {
                    let x0 = f32::from(bounds.left());
                    let y0 = f32::from(bounds.top());
                    let x1 = f32::from(bounds.right());
                    let y1 = f32::from(bounds.bottom());
                    let h = (y1 - y0).max(12.0);
                    let mut pb = PathBuilder::stroke(px(1.3));
                    pb.move_to(point(px(x0 + 0.5), px(y0 + h * 0.58)));
                    pb.line_to(point(px(x0 + 3.0), px(y0 + h * 0.51)));
                    pb.line_to(point(px(x0 + 5.8), px(y1 - 1.2)));
                    pb.line_to(point(px(x0 + 11.2), px(y0 + 1.2)));
                    pb.line_to(point(px(x1 - 0.5), px(y0 + 1.2)));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, fg);
                    }
                },
            )
            .absolute()
            .inset_0();

            let radical_box = div()
                .relative()
                .flex()
                .items_center()
                .pl(px(13.0))
                .pr(px(3.5))
                .pt(px(4.0))
                .pb(px(1.5))
                .child(radical_svg)
                .child(render_math_row(
                    id_prefix,
                    target,
                    radicand,
                    &rad_path,
                    doc,
                    is_focused,
                    (size_px * 0.94).max(11.5),
                    cx,
                ));

            let mut wrap = div().mx(px(2.5)).flex().items_center();
            if let Some(idx_row) = index {
                let mut idx_path = parent_path.to_vec();
                idx_path.push(PathStep {
                    node_idx,
                    slot: SlotKind::SqrtIndex,
                });
                wrap = wrap.child(
                    div()
                        .mb(px(size_px * 0.52))
                        .mr(px(-4.5))
                        .child(render_math_row(
                            id_prefix,
                            target,
                            idx_row,
                            &idx_path,
                            doc,
                            is_focused,
                            (script_size * 0.92).max(9.5),
                            cx,
                        )),
                );
            }
            wrap.child(radical_box).into_any_element()
        }
        MathNode::Parens {
            open, close, body, ..
        } => {
            let mut body_path = parent_path.to_vec();
            body_path.push(PathStep {
                node_idx,
                slot: SlotKind::ParensBody,
            });
            div()
                .mx(px(1.0))
                .flex()
                .items_center()
                .child(
                    div()
                        .font_family(FONT_MATH)
                        .text_size(px(size_px * 1.12))
                        .text_color(c(TEXT_PRIMARY))
                        .child(open.clone()),
                )
                .child(div().px(px(1.5)).child(render_math_row(
                    id_prefix, target, body, &body_path, doc, is_focused, size_px, cx,
                )))
                .child(
                    div()
                        .font_family(FONT_MATH)
                        .text_size(px(size_px * 1.12))
                        .text_color(c(TEXT_PRIMARY))
                        .child(close.clone()),
                )
                .into_any_element()
        }
        MathNode::BigOp {
            display,
            lower,
            upper,
            ..
        } => {
            let mut col = div()
                .mx(px(2.5))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(0.5));
            if let Some(u) = upper {
                let mut u_path = parent_path.to_vec();
                u_path.push(PathStep {
                    node_idx,
                    slot: SlotKind::BigOpUpper,
                });
                col = col.child(render_math_row(
                    id_prefix,
                    target,
                    u,
                    &u_path,
                    doc,
                    is_focused,
                    script_size,
                    cx,
                ));
            }
            col = col.child(
                div()
                    .font_family(if display.is_ascii() {
                        FONT_MATH
                    } else {
                        FONT_MATH_SYM
                    })
                    .text_size(px(if display.is_ascii() {
                        size_px * 0.96
                    } else {
                        size_px * 1.32
                    }))
                    .text_color(c(TEXT_PRIMARY))
                    .child(display.clone()),
            );
            if let Some(l) = lower {
                let mut l_path = parent_path.to_vec();
                l_path.push(PathStep {
                    node_idx,
                    slot: SlotKind::BigOpLower,
                });
                col = col.child(render_math_row(
                    id_prefix,
                    target,
                    l,
                    &l_path,
                    doc,
                    is_focused,
                    script_size,
                    cx,
                ));
            }
            col.into_any_element()
        }
        MathNode::LogBase { base, arg } => {
            let mut base_path = parent_path.to_vec();
            base_path.push(PathStep {
                node_idx,
                slot: SlotKind::LogBase,
            });
            let mut arg_path = parent_path.to_vec();
            arg_path.push(PathStep {
                node_idx,
                slot: SlotKind::LogArg,
            });
            div()
                .mx(px(1.5))
                .flex()
                .items_center()
                .child(
                    div()
                        .font_family(FONT_MATH)
                        .text_size(px(size_px))
                        .text_color(c(TEXT_PRIMARY))
                        .child("log"),
                )
                .child(
                    div()
                        .mt(px(size_px * 0.48))
                        .ml(px(0.5))
                        .mr(px(1.5))
                        .child(render_math_row(
                            id_prefix,
                            target,
                            base,
                            &base_path,
                            doc,
                            is_focused,
                            script_size,
                            cx,
                        )),
                )
                .child(
                    div()
                        .font_family(FONT_MATH)
                        .text_size(px(size_px * 1.1))
                        .text_color(c(TEXT_PRIMARY))
                        .child("("),
                )
                .child(div().px(px(1.5)).child(render_math_row(
                    id_prefix, target, arg, &arg_path, doc, is_focused, size_px, cx,
                )))
                .child(
                    div()
                        .font_family(FONT_MATH)
                        .text_size(px(size_px * 1.1))
                        .text_color(c(TEXT_PRIMARY))
                        .child(")"),
                )
                .into_any_element()
        }
        MathNode::Matrix { kind, rows } => {
            let mut grid = div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .px(px(6.0))
                .py(px(3.0));
            for (r_idx, r_cells) in rows.iter().enumerate() {
                let mut row_el = div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(10.0));
                for (c_idx, cell) in r_cells.iter().enumerate() {
                    let mut c_path = parent_path.to_vec();
                    c_path.push(PathStep {
                        node_idx,
                        slot: SlotKind::MatrixCell(r_idx, c_idx),
                    });
                    row_el = row_el.child(
                        div()
                            .min_w(px(22.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(render_math_row(
                                id_prefix, target, cell, &c_path, doc, is_focused, frac_size, cx,
                            )),
                    );
                }
                grid = grid.child(row_el);
            }

            // Crisp stretchy vector brackets built via border walls (scales cleanly to any NxM!)
            let (left_wall, right_wall) = match kind {
                MatrixKind::Bracket => (
                    div()
                        .w(px(5.0))
                        .border_l_2()
                        .border_t_2()
                        .border_b_2()
                        .border_color(c(TEXT_PRIMARY)),
                    Some(
                        div()
                            .w(px(5.0))
                            .border_r_2()
                            .border_t_2()
                            .border_b_2()
                            .border_color(c(TEXT_PRIMARY)),
                    ),
                ),
                MatrixKind::Paren => (
                    div()
                        .w(px(6.0))
                        .rounded_l(px(8.0))
                        .border_l_2()
                        .border_color(c(TEXT_PRIMARY)),
                    Some(
                        div()
                            .w(px(6.0))
                            .rounded_r(px(8.0))
                            .border_r_2()
                            .border_color(c(TEXT_PRIMARY)),
                    ),
                ),
                MatrixKind::Det => (
                    div().w(px(2.0)).bg(c(TEXT_PRIMARY)),
                    Some(div().w(px(2.0)).bg(c(TEXT_PRIMARY))),
                ),
                MatrixKind::Cases => (
                    div()
                        .w(px(6.0))
                        .rounded_l(px(6.0))
                        .border_l_2()
                        .border_color(c(TEXT_PRIMARY)),
                    None,
                ),
            };

            div()
                .mx(px(4.0))
                .flex()
                .items_stretch()
                .child(left_wall)
                .child(grid)
                .when_some(right_wall, |this, rw| this.child(rw))
                .into_any_element()
        }
        MathNode::Accent { kind, body } => {
            let mut b_path = parent_path.to_vec();
            b_path.push(PathStep {
                node_idx,
                slot: SlotKind::AccentBody,
            });
            div()
                .mx(px(1.5))
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .mb(px(-4.0))
                        .font_family(FONT_MATH_SYM)
                        .text_size(px(script_size))
                        .text_color(c(TEXT_PRIMARY))
                        .child(kind.mark()),
                )
                .child(render_math_row(
                    id_prefix, target, body, &b_path, doc, is_focused, size_px, cx,
                ))
                .into_any_element()
        }
    }
}

fn path_to_tag(path: &[PathStep]) -> String {
    if path.is_empty() {
        return "root".to_string();
    }
    path.iter()
        .map(|s| match s.slot {
            SlotKind::MatrixCell(r, c) => format!("{}-M{r}x{c}", s.node_idx),
            other => format!("{}-{other:?}", s.node_idx),
        })
        .collect::<Vec<_>>()
        .join("_")
}

// ── Visual Math Keycap Mini-Icons (Mathway Style) ────────────────────────────

#[derive(Clone)]
enum KeyGlyph {
    Math(&'static str, bool), // (text, italic)
    Sym(&'static str),
    Label(&'static str),
    Icon(&'static str),
    SpaceIcon,
    FracIcon,
    SupIcon,
    SubIcon,
    SqrtIcon,
    NthRootIcon,
    DefIntIcon,
    IndefIntIcon,
    LogBaseIcon,
    MatrixIcon(&'static str),
    SciIcon,
    EPowerIcon,
    DerivIcon(&'static str),
}

fn render_key_glyph(glyph: KeyGlyph, fg: gpui::Hsla) -> AnyElement {
    let mini_box = |filled: bool| {
        div()
            .size(px(6.5))
            .rounded(px(1.5))
            .bg(if filled { fg } else { rgba(0x000000_00).into() })
            .border_1()
            .border_color(fg)
    };

    match glyph {
        KeyGlyph::Math(txt, is_italic) => div()
            .font_family(FONT_MATH)
            .text_size(px(if txt.len() > 3 { 12.5 } else { 15.0 }))
            .when(is_italic, |d| d.italic())
            .text_color(fg)
            .child(txt)
            .into_any_element(),
        KeyGlyph::Sym(txt) => div()
            .font_family(FONT_MATH_SYM)
            .text_size(px(15.5))
            .text_color(fg)
            .child(txt)
            .into_any_element(),
        KeyGlyph::Label(txt) => div()
            .font_family(font_ui())
            .text_size(px(12.5))
            .font_weight(FontWeight::BOLD)
            .text_color(fg)
            .child(txt)
            .into_any_element(),
        KeyGlyph::Icon(name) => icon(name, 14.5, fg).into_any_element(),
        KeyGlyph::SpaceIcon => div()
            .w(px(28.0))
            .h(px(6.5))
            .mt(px(3.0))
            .border_l_2()
            .border_r_2()
            .border_b_2()
            .border_color(fg)
            .rounded_b(px(1.5))
            .into_any_element(),
        KeyGlyph::FracIcon => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.0))
            .child(mini_box(true))
            .child(div().w(px(12.0)).h(px(1.2)).bg(fg))
            .child(mini_box(false))
            .into_any_element(),
        KeyGlyph::SupIcon => div()
            .flex()
            .items_center()
            .gap(px(1.5))
            .child(mini_box(true))
            .child(div().mb(px(7.0)).child(mini_box(false)))
            .into_any_element(),
        KeyGlyph::SubIcon => div()
            .flex()
            .items_center()
            .gap(px(1.5))
            .child(mini_box(true))
            .child(div().mt(px(7.0)).child(mini_box(false)))
            .into_any_element(),
        KeyGlyph::SqrtIcon => canvas(
            move |_bounds, _, _| {},
            move |bounds, _, window, _| {
                let x0 = f32::from(bounds.left());
                let y0 = f32::from(bounds.top());
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                let mut pb = PathBuilder::stroke(px(1.45));
                pb.move_to(point(px(x0 + w * 0.12), px(y0 + h * 0.56)));
                pb.line_to(point(px(x0 + w * 0.28), px(y0 + h * 0.48)));
                pb.line_to(point(px(x0 + w * 0.48), px(y0 + h * 0.90)));
                pb.line_to(point(px(x0 + w * 0.84), px(y0 + h * 0.12)));
                pb.line_to(point(px(x0 + w * 0.96), px(y0 + h * 0.12)));
                if let Ok(path) = pb.build() {
                    window.paint_path(path, fg);
                }
            },
        )
        .w(px(14.0))
        .h(px(15.0))
        .into_any_element(),
        KeyGlyph::NthRootIcon => div()
            .relative()
            .w(px(16.0))
            .h(px(16.0))
            .child(
                div()
                    .absolute()
                    .left(px(1.0))
                    .top(px(1.5))
                    .size(px(4.5))
                    .rounded(px(0.8))
                    .bg(fg),
            )
            .child(
                canvas(
                    move |_bounds, _, _| {},
                    move |bounds, _, window, _| {
                        let x0 = f32::from(bounds.left());
                        let y0 = f32::from(bounds.top());
                        let w = f32::from(bounds.size.width);
                        let h = f32::from(bounds.size.height);
                        let mut pb = PathBuilder::stroke(px(1.45));
                        pb.move_to(point(px(x0 + w * 0.18), px(y0 + h * 0.58)));
                        pb.line_to(point(px(x0 + w * 0.32), px(y0 + h * 0.50)));
                        pb.line_to(point(px(x0 + w * 0.50), px(y0 + h * 0.90)));
                        pb.line_to(point(px(x0 + w * 0.84), px(y0 + h * 0.12)));
                        pb.line_to(point(px(x0 + w * 0.96), px(y0 + h * 0.12)));
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, fg);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element(),
        KeyGlyph::IndefIntIcon => div()
            .h(px(18.0))
            .flex()
            .items_center()
            .gap(px(2.5))
            .child(
                div()
                    .font_family(FONT_MATH_SYM)
                    .text_size(px(16.0))
                    .line_height(px(16.0))
                    .text_color(fg)
                    .child("∫"),
            )
            .child(mini_box(false))
            .into_any_element(),
        KeyGlyph::DefIntIcon => div()
            .h(px(18.0))
            .flex()
            .items_center()
            .gap(px(2.0))
            .child(
                div()
                    .font_family(FONT_MATH_SYM)
                    .text_size(px(16.0))
                    .line_height(px(16.0))
                    .text_color(fg)
                    .child("∫"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .h(px(16.0))
                    .child(div().size(px(5.0)).rounded(px(1.0)).border_1().border_color(fg))
                    .child(div().size(px(5.0)).rounded(px(1.0)).border_1().border_color(fg)),
            )
            .into_any_element(),
        KeyGlyph::LogBaseIcon => div()
            .flex()
            .items_center()
            .gap(px(1.0))
            .child(
                div()
                    .font_family(FONT_MATH)
                    .text_size(px(13.0))
                    .text_color(fg)
                    .child("log"),
            )
            .child(div().mt(px(6.0)).child(mini_box(false)))
            .into_any_element(),
        KeyGlyph::MatrixIcon(label) => div()
            .flex()
            .items_center()
            .gap(px(2.5))
            .child(
                div()
                    .px(px(2.0))
                    .py(px(1.0))
                    .border_l_1()
                    .border_r_1()
                    .border_color(fg)
                    .flex()
                    .flex_col()
                    .gap(px(1.5))
                    .child(
                        div()
                            .flex()
                            .gap(px(1.5))
                            .child(div().size(px(3.5)).bg(fg))
                            .child(div().size(px(3.5)).bg(fg)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(1.5))
                            .child(div().size(px(3.5)).bg(fg))
                            .child(div().size(px(3.5)).bg(fg)),
                    ),
            )
            .when(!label.is_empty(), |d| {
                d.child(
                    div()
                        .font_family(font_ui())
                        .text_size(px(10.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(fg)
                        .child(label),
                )
            })
            .into_any_element(),
        KeyGlyph::SciIcon => div()
            .flex()
            .items_center()
            .gap(px(1.0))
            .child(
                div()
                    .font_family(FONT_MATH)
                    .text_size(px(11.5))
                    .text_color(fg)
                    .child("×10"),
            )
            .child(
                div()
                    .mb(px(6.0))
                    .child(div().size(px(5.0)).border_1().border_color(fg)),
            )
            .into_any_element(),
        KeyGlyph::EPowerIcon => div()
            .flex()
            .items_center()
            .gap(px(1.0))
            .child(
                div()
                    .font_family(FONT_MATH)
                    .italic()
                    .text_size(px(14.5))
                    .text_color(fg)
                    .child("e"),
            )
            .child(
                div()
                    .mb(px(7.0))
                    .child(div().size(px(5.5)).border_1().border_color(fg)),
            )
            .into_any_element(),
        KeyGlyph::DerivIcon(sym) => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(1.5))
            .child(
                div()
                    .font_family(FONT_MATH)
                    .text_size(px(10.0))
                    .line_height(px(10.0))
                    .text_color(fg)
                    .child(sym),
            )
            .child(div().w(px(14.0)).h(px(1.0)).bg(fg))
            .child(
                div()
                    .font_family(FONT_MATH)
                    .text_size(px(10.0))
                    .line_height(px(10.0))
                    .text_color(fg)
                    .child(format!("{sym}x")),
            )
            .into_any_element(),
    }
}

// ── Mathway Split-Grid Virtual Math Keyboard ─────────────────────────────────

#[derive(Clone, Copy)]
enum KeyTone {
    Standard,
    Num,
    SolidAccent,
}

pub fn render_virtual_math_keyboard(
    active_mod: MathKeyboardModule,
    abc_mode: bool,
    shift_on: bool,
    target_label: &'static str,
    cx: &mut Context<EcEngineApp>,
) -> AnyElement {
    let mod_tab = |id: &'static str,
                   label: &'static str,
                   m: MathKeyboardModule,
                   cx: &mut Context<EcEngineApp>| {
        let is_active = !abc_mode && active_mod == m;
        div()
            .id(id)
            .px(px(11.0))
            .py(px(4.0))
            .rounded(px(6.0))
            .bg(if is_active {
                c(ACCENT_TINT)
            } else {
                rgba(0x000000_00).into()
            })
            .border_1()
            .border_color(if is_active {
                c(ACCENT)
            } else {
                rgba(0x000000_00).into()
            })
            .font_family(font_ui())
            .text_size(px(12.5))
            .font_weight(FontWeight::BOLD)
            .text_color(if is_active { c(ACCENT) } else { c(TEXT_MUTED) })
            .cursor_pointer()
            .when(!is_active, |this| {
                this.hover(|s| s.bg(c(BG_SURFACE_HOVER)).text_color(c(TEXT_PRIMARY)))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.editor.math_keypad_abc = false;
                this.editor.math_keypad_tab = m;
                cx.notify();
            }))
            .child(label)
    };

    let make_key = |id: String,
                    glyph: KeyGlyph,
                    tone: KeyTone,
                    flex_grow: f32,
                    action: KeypadAction,
                    cx: &mut Context<EcEngineApp>| {
        let (bg, border, fg, hover_bg) = match tone {
            KeyTone::Standard => (
                c(0x191B1E_FF),
                c(0x2D3138_FF),
                c(TEXT_PRIMARY),
                c(0x23272D_FF),
            ),
            KeyTone::Num => (
                c(0x202328_FF),
                c(0x343942_FF),
                c(TEXT_PRIMARY),
                c(0x2A2E35_FF),
            ),
            KeyTone::SolidAccent => (
                c(ACCENT),
                c(ACCENT),
                c(TEXT_ON_LIGHT),
                rgba(0x00FF41_D4).into(),
            ),
        };
        let mut el = div()
            .id(SharedString::from(id))
            .min_w(px(34.0))
            .h(px(35.0))
            .px(px(4.0))
            .rounded(px(6.5))
            .overflow_hidden()
            .bg(bg)
            .border_1()
            .border_color(border)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| {
                s.bg(hover_bg).border_color(if matches!(tone, KeyTone::SolidAccent) {
                    c(ACCENT)
                } else {
                    c(BORDER_ACCENT)
                })
            })
            .active(|s| s.opacity(0.82))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.editor_apply_keypad(action.clone(), window, cx);
            }))
            .child(render_key_glyph(glyph, fg));
        el.style().flex_grow = Some(flex_grow);
        el.style().flex_basis = Some(px(0.0).into());
        el
    };

    // Top quick-insert strip (Mathway-style `f(x)` | `x²` | `e^□`)
    let quick_btn = |id: &'static str,
                     glyph: KeyGlyph,
                     action: KeypadAction,
                     cx: &mut Context<EcEngineApp>| {
        div()
            .id(id)
            .px(px(14.0))
            .py(px(3.5))
            .rounded(px(6.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_SUBTLE))
            .cursor_pointer()
            .hover(|s| s.bg(c(BG_SURFACE_HOVER)).border_color(c(BORDER_ACCENT)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.editor_apply_keypad(action.clone(), window, cx);
            }))
            .child(render_key_glyph(glyph, c(TEXT_PRIMARY)))
    };

    let grid_body: AnyElement = if abc_mode {
        // Full 5-row Mathway-style `abc` QWERTY view with Shift toggle
        let ch_key = |c_lower: char| {
            let actual = if shift_on {
                c_lower.to_ascii_uppercase()
            } else {
                c_lower
            };
            (
                KeyGlyph::Math(
                    match actual {
                        'A' => "A", 'B' => "B", 'C' => "C", 'D' => "D", 'E' => "E", 'F' => "F",
                        'G' => "G", 'H' => "H", 'I' => "I", 'J' => "J", 'K' => "K", 'L' => "L",
                        'M' => "M", 'N' => "N", 'O' => "O", 'P' => "P", 'Q' => "Q", 'R' => "R",
                        'S' => "S", 'T' => "T", 'U' => "U", 'V' => "V", 'W' => "W", 'X' => "X",
                        'Y' => "Y", 'Z' => "Z", 'a' => "a", 'b' => "b", 'c' => "c", 'd' => "d",
                        'e' => "e", 'f' => "f", 'g' => "g", 'h' => "h", 'i' => "i", 'j' => "j",
                        'k' => "k", 'l' => "l", 'm' => "m", 'n' => "n", 'o' => "o", 'p' => "p",
                        'q' => "q", 'r' => "r", 's' => "s", 't' => "t", 'u' => "u", 'v' => "v",
                        'w' => "w", 'x' => "x", 'y' => "y", 'z' => "z",
                        _ => " ",
                    },
                    false,
                ),
                KeyTone::Standard,
                1.0f32,
                KeypadAction::Char(actual),
            )
        };
        let rows: Vec<Vec<(KeyGlyph, KeyTone, f32, KeypadAction)>> = vec![
            vec![
                (KeyGlyph::Math("1", false), KeyTone::Num, 1.0, KeypadAction::Char('1')),
                (KeyGlyph::Math("2", false), KeyTone::Num, 1.0, KeypadAction::Char('2')),
                (KeyGlyph::Math("3", false), KeyTone::Num, 1.0, KeypadAction::Char('3')),
                (KeyGlyph::Math("4", false), KeyTone::Num, 1.0, KeypadAction::Char('4')),
                (KeyGlyph::Math("5", false), KeyTone::Num, 1.0, KeypadAction::Char('5')),
                (KeyGlyph::Math("6", false), KeyTone::Num, 1.0, KeypadAction::Char('6')),
                (KeyGlyph::Math("7", false), KeyTone::Num, 1.0, KeypadAction::Char('7')),
                (KeyGlyph::Math("8", false), KeyTone::Num, 1.0, KeypadAction::Char('8')),
                (KeyGlyph::Math("9", false), KeyTone::Num, 1.0, KeypadAction::Char('9')),
                (KeyGlyph::Math("0", false), KeyTone::Num, 1.0, KeypadAction::Char('0')),
            ],
            "qwertyuiop".chars().map(ch_key).collect(),
            "asdfghjkl".chars().map(ch_key).collect(),
            {
                let mut r = vec![(
                    KeyGlyph::Label(if shift_on { "SHIFT" } else { "Shift" }),
                    if shift_on {
                        KeyTone::SolidAccent
                    } else {
                        KeyTone::Standard
                    },
                    1.3,
                    KeypadAction::ToggleShift,
                )];
                r.extend("zxcvbnm".chars().map(ch_key));
                r.push((KeyGlyph::Math(",", false), KeyTone::Standard, 1.0, KeypadAction::Char(',')));
                r.push((KeyGlyph::Label("⌫"), KeyTone::SolidAccent, 1.3, KeypadAction::Backspace));
                r
            },
            vec![
                (KeyGlyph::Label("123"), KeyTone::SolidAccent, 1.4, KeypadAction::ToggleAbc),
                (KeyGlyph::Label("Tab"), KeyTone::Standard, 1.2, KeypadAction::TabNext),
                (KeyGlyph::SpaceIcon, KeyTone::SolidAccent, 4.6, KeypadAction::Char(' ')),
                (KeyGlyph::Math(".", false), KeyTone::Standard, 1.0, KeypadAction::Char('.')),
                (KeyGlyph::Icon("arrow-left"), KeyTone::SolidAccent, 1.0, KeypadAction::MoveLeft),
                (KeyGlyph::Icon("arrow-right"), KeyTone::SolidAccent, 1.0, KeypadAction::MoveRight),
                (KeyGlyph::Label("↵"), KeyTone::SolidAccent, 1.3, KeypadAction::EnterOrDone),
            ],
        ];
        let mut grid = div().w_full().flex().flex_col().gap(px(5.0));
        for (ri, row) in rows.into_iter().enumerate() {
            let mut r_el = div().w_full().flex().items_center().gap(px(5.0));
            for (ci, (g, tone, grow, act)) in row.into_iter().enumerate() {
                r_el = r_el.child(make_key(format!("vk-abc-{ri}-{ci}"), g, tone, grow, act, cx));
            }
            grid = grid.child(r_el);
        }
        grid.into_any_element()
    } else {
        // Mathway Split-Grid: Left 8-col pinned core + Right 4-col context module
        let right_rows: [Vec<(KeyGlyph, KeyTone, KeypadAction)>; 4] = match active_mod {
            MathKeyboardModule::Basic => [
                vec![
                    (KeyGlyph::MatrixIcon("2×2"), KeyTone::Standard, KeypadAction::Matrix(MatrixKind::Bracket, 2, 2)),
                    (KeyGlyph::MatrixIcon("3×3"), KeyTone::Standard, KeypadAction::Matrix(MatrixKind::Bracket, 3, 3)),
                    (KeyGlyph::Math("f(x)", true), KeyTone::Standard, KeypadAction::Fx),
                    (KeyGlyph::Math("e", true), KeyTone::Standard, KeypadAction::Char('e')),
                ],
                vec![
                    (KeyGlyph::Math("ln", false), KeyTone::Standard, KeypadAction::Func("ln", r"\ln")),
                    (KeyGlyph::SciIcon, KeyTone::Standard, KeypadAction::SciNotation),
                    (KeyGlyph::Math("{ }", false), KeyTone::Standard, KeypadAction::Parens("{", "}", r"\left\{", r"\right\}")),
                    (KeyGlyph::Math("i", true), KeyTone::Standard, KeypadAction::Char('i')),
                ],
                vec![
                    (KeyGlyph::Math("log", false), KeyTone::Standard, KeypadAction::Func("log", r"\log")),
                    (KeyGlyph::LogBaseIcon, KeyTone::Standard, KeypadAction::LogBase),
                    (KeyGlyph::Sym("∩"), KeyTone::Standard, KeypadAction::Symbol("∩", r"\cap ", true)),
                    (KeyGlyph::Sym("∪"), KeyTone::Standard, KeypadAction::Symbol("∪", r"\cup ", true)),
                ],
                vec![
                    (KeyGlyph::Math("!", false), KeyTone::Standard, KeypadAction::Char('!')),
                    (KeyGlyph::Sym("±"), KeyTone::Standard, KeypadAction::Symbol("±", r"\pm ", true)),
                    (KeyGlyph::Sym("π"), KeyTone::Standard, KeypadAction::Symbol("π", r"\pi ", false)),
                    (KeyGlyph::Sym("∞"), KeyTone::Standard, KeypadAction::Symbol("∞", r"\infty ", false)),
                ],
            ],
            MathKeyboardModule::Trig => [
                vec![
                    (KeyGlyph::Math("sin", false), KeyTone::Standard, KeypadAction::Func("sin", r"\sin")),
                    (KeyGlyph::Math("cos", false), KeyTone::Standard, KeypadAction::Func("cos", r"\cos")),
                    (KeyGlyph::Math("tan", false), KeyTone::Standard, KeypadAction::Func("tan", r"\tan")),
                    (KeyGlyph::Sym("°"), KeyTone::Standard, KeypadAction::Symbol("°", r"^{\circ}", false)),
                ],
                vec![
                    (KeyGlyph::Math("csc", false), KeyTone::Standard, KeypadAction::Func("csc", r"\csc")),
                    (KeyGlyph::Math("sec", false), KeyTone::Standard, KeypadAction::Func("sec", r"\sec")),
                    (KeyGlyph::Math("cot", false), KeyTone::Standard, KeypadAction::Func("cot", r"\cot")),
                    (KeyGlyph::Sym("θ"), KeyTone::Standard, KeypadAction::Symbol("θ", r"\theta ", false)),
                ],
                vec![
                    (KeyGlyph::Math("sin⁻¹", false), KeyTone::Standard, KeypadAction::Func("arcsin", r"\arcsin")),
                    (KeyGlyph::Math("cos⁻¹", false), KeyTone::Standard, KeypadAction::Func("arccos", r"\arccos")),
                    (KeyGlyph::Math("tan⁻¹", false), KeyTone::Standard, KeypadAction::Func("arctan", r"\arctan")),
                    (KeyGlyph::Sym("∠"), KeyTone::Standard, KeypadAction::Symbol("∠", r"\angle ", false)),
                ],
                vec![
                    (KeyGlyph::Math("sinh", false), KeyTone::Standard, KeypadAction::Func("sinh", r"\sinh")),
                    (KeyGlyph::Math("cosh", false), KeyTone::Standard, KeypadAction::Func("cosh", r"\cosh")),
                    (KeyGlyph::Math("tanh", false), KeyTone::Standard, KeypadAction::Func("tanh", r"\tanh")),
                    (KeyGlyph::Sym("π"), KeyTone::Standard, KeypadAction::Symbol("π", r"\pi ", false)),
                ],
            ],
            MathKeyboardModule::Calc => [
                vec![
                    (KeyGlyph::IndefIntIcon, KeyTone::Standard, KeypadAction::BigOp("∫", r"\int", false)),
                    (KeyGlyph::DefIntIcon, KeyTone::Standard, KeypadAction::BigOp("∫", r"\int", true)),
                    (KeyGlyph::Sym("∮"), KeyTone::Standard, KeypadAction::BigOp("∮", r"\oint", false)),
                    (KeyGlyph::DerivIcon("d"), KeyTone::Standard, KeypadAction::Derivative(false)),
                ],
                vec![
                    (KeyGlyph::DerivIcon("∂"), KeyTone::Standard, KeypadAction::Derivative(true)),
                    (KeyGlyph::Math("lim", false), KeyTone::Standard, KeypadAction::Limit),
                    (KeyGlyph::Sym("∑"), KeyTone::Standard, KeypadAction::BigOp("∑", r"\sum", true)),
                    (KeyGlyph::Sym("∏"), KeyTone::Standard, KeypadAction::BigOp("∏", r"\prod", true)),
                ],
                vec![
                    (KeyGlyph::EPowerIcon, KeyTone::Standard, KeypadAction::EPower),
                    (KeyGlyph::Math("ln", false), KeyTone::Standard, KeypadAction::Func("ln", r"\ln")),
                    (KeyGlyph::LogBaseIcon, KeyTone::Standard, KeypadAction::LogBase),
                    (KeyGlyph::Sym("∞"), KeyTone::Standard, KeypadAction::Symbol("∞", r"\infty ", false)),
                ],
                vec![
                    (KeyGlyph::Math("dx", true), KeyTone::Standard, KeypadAction::Symbol("dx", r"\,dx", false)),
                    (KeyGlyph::Math("dt", true), KeyTone::Standard, KeypadAction::Symbol("dt", r"\,dt", false)),
                    (KeyGlyph::Sym("∂"), KeyTone::Standard, KeypadAction::Symbol("∂", r"\partial ", false)),
                    (KeyGlyph::Sym("∇"), KeyTone::Standard, KeypadAction::Symbol("∇", r"\nabla ", false)),
                ],
            ],
            MathKeyboardModule::Matrix => [
                vec![
                    (KeyGlyph::MatrixIcon("2×2"), KeyTone::Standard, KeypadAction::Matrix(MatrixKind::Bracket, 2, 2)),
                    (KeyGlyph::MatrixIcon("3×3"), KeyTone::Standard, KeypadAction::Matrix(MatrixKind::Bracket, 3, 3)),
                    (KeyGlyph::MatrixIcon("2×1"), KeyTone::Standard, KeypadAction::Matrix(MatrixKind::Bracket, 2, 1)),
                    (KeyGlyph::MatrixIcon("1×2"), KeyTone::Standard, KeypadAction::Matrix(MatrixKind::Bracket, 1, 2)),
                ],
                vec![
                    (KeyGlyph::Label("(2×2)"), KeyTone::Standard, KeypadAction::Matrix(MatrixKind::Paren, 2, 2)),
                    (KeyGlyph::Label("|A| det"), KeyTone::Standard, KeypadAction::Matrix(MatrixKind::Det, 2, 2)),
                    (KeyGlyph::Label("{ cases"), KeyTone::Standard, KeypadAction::Matrix(MatrixKind::Cases, 2, 2)),
                    (KeyGlyph::MatrixIcon("3×1"), KeyTone::Standard, KeypadAction::Matrix(MatrixKind::Bracket, 3, 1)),
                ],
                vec![
                    (KeyGlyph::Label("+Row"), KeyTone::Standard, KeypadAction::MatrixAddRow),
                    (KeyGlyph::Label("+Col"), KeyTone::Standard, KeypadAction::MatrixAddCol),
                    (KeyGlyph::Label("−Row"), KeyTone::Standard, KeypadAction::MatrixRemoveRow),
                    (KeyGlyph::Label("−Col"), KeyTone::Standard, KeypadAction::MatrixRemoveCol),
                ],
                vec![
                    (KeyGlyph::Math("Aᵀ", false), KeyTone::Standard, KeypadAction::PresetSup("T", "T")),
                    (KeyGlyph::Math("A⁻¹", false), KeyTone::Standard, KeypadAction::PresetSup("-1", "-1")),
                    (KeyGlyph::Math("v⃗", true), KeyTone::Standard, KeypadAction::Accent(AccentKind::Vec)),
                    (KeyGlyph::Math("û", true), KeyTone::Standard, KeypadAction::Accent(AccentKind::Hat)),
                ],
            ],
            MathKeyboardModule::Greek => [
                vec![
                    (KeyGlyph::Sym("α"), KeyTone::Standard, KeypadAction::Symbol("α", r"\alpha ", false)),
                    (KeyGlyph::Sym("β"), KeyTone::Standard, KeypadAction::Symbol("β", r"\beta ", false)),
                    (KeyGlyph::Sym("γ"), KeyTone::Standard, KeypadAction::Symbol("γ", r"\gamma ", false)),
                    (KeyGlyph::Sym("δ"), KeyTone::Standard, KeypadAction::Symbol("δ", r"\delta ", false)),
                ],
                vec![
                    (KeyGlyph::Sym("ε"), KeyTone::Standard, KeypadAction::Symbol("ε", r"\varepsilon ", false)),
                    (KeyGlyph::Sym("θ"), KeyTone::Standard, KeypadAction::Symbol("θ", r"\theta ", false)),
                    (KeyGlyph::Sym("λ"), KeyTone::Standard, KeypadAction::Symbol("λ", r"\lambda ", false)),
                    (KeyGlyph::Sym("μ"), KeyTone::Standard, KeypadAction::Symbol("μ", r"\mu ", false)),
                ],
                vec![
                    (KeyGlyph::Sym("π"), KeyTone::Standard, KeypadAction::Symbol("π", r"\pi ", false)),
                    (KeyGlyph::Sym("ρ"), KeyTone::Standard, KeypadAction::Symbol("ρ", r"\rho ", false)),
                    (KeyGlyph::Sym("σ"), KeyTone::Standard, KeypadAction::Symbol("σ", r"\sigma ", false)),
                    (KeyGlyph::Sym("φ"), KeyTone::Standard, KeypadAction::Symbol("φ", r"\phi ", false)),
                ],
                vec![
                    (KeyGlyph::Sym("ω"), KeyTone::Standard, KeypadAction::Symbol("ω", r"\omega ", false)),
                    (KeyGlyph::Sym("Δ"), KeyTone::Standard, KeypadAction::Symbol("Δ", r"\Delta ", false)),
                    (KeyGlyph::Sym("Σ"), KeyTone::Standard, KeypadAction::Symbol("Σ", r"\Sigma ", false)),
                    (KeyGlyph::Sym("Ω"), KeyTone::Standard, KeypadAction::Symbol("Ω", r"\Omega ", false)),
                ],
            ],
        };

        let left_rows: [Vec<(KeyGlyph, KeyTone, f32, KeypadAction)>; 5] = [
            vec![
                (KeyGlyph::Math("(", false), KeyTone::Standard, 1.0, KeypadAction::Parens("(", ")", r"\left(", r"\right)")),
                (KeyGlyph::Math(")", false), KeyTone::Standard, 1.0, KeypadAction::Char(')')),
                (KeyGlyph::Math("|", false), KeyTone::Standard, 1.0, KeypadAction::Parens("|", "|", r"\left|", r"\right|")),
                (KeyGlyph::Math("[", false), KeyTone::Standard, 1.0, KeypadAction::Parens("[", "]", r"\left[", r"\right]")),
                (KeyGlyph::Math("]", false), KeyTone::Standard, 1.0, KeypadAction::Char(']')),
                (KeyGlyph::SqrtIcon, KeyTone::Standard, 1.0, KeypadAction::Sqrt(false)),
                (KeyGlyph::NthRootIcon, KeyTone::Standard, 1.0, KeypadAction::Sqrt(true)),
                (KeyGlyph::Sym("≥"), KeyTone::Standard, 1.0, KeypadAction::Symbol("≥", r"\geq ", true)),
            ],
            vec![
                (KeyGlyph::Math("x", true), KeyTone::Standard, 1.0, KeypadAction::Char('x')),
                (KeyGlyph::Math("7", false), KeyTone::Num, 1.0, KeypadAction::Char('7')),
                (KeyGlyph::Math("8", false), KeyTone::Num, 1.0, KeypadAction::Char('8')),
                (KeyGlyph::Math("9", false), KeyTone::Num, 1.0, KeypadAction::Char('9')),
                (KeyGlyph::FracIcon, KeyTone::Standard, 1.0, KeypadAction::FracFromPrev),
                (KeyGlyph::SupIcon, KeyTone::Standard, 1.0, KeypadAction::Sup),
                (KeyGlyph::SubIcon, KeyTone::Standard, 1.0, KeypadAction::Sub),
                (KeyGlyph::Sym("≤"), KeyTone::Standard, 1.0, KeypadAction::Symbol("≤", r"\leq ", true)),
            ],
            vec![
                (KeyGlyph::Math("y", true), KeyTone::Standard, 1.0, KeypadAction::Char('y')),
                (KeyGlyph::Math("4", false), KeyTone::Num, 1.0, KeypadAction::Char('4')),
                (KeyGlyph::Math("5", false), KeyTone::Num, 1.0, KeypadAction::Char('5')),
                (KeyGlyph::Math("6", false), KeyTone::Num, 1.0, KeypadAction::Char('6')),
                (KeyGlyph::Math("/", false), KeyTone::Standard, 1.0, KeypadAction::EmptyFrac),
                (KeyGlyph::Math("^", false), KeyTone::Standard, 1.0, KeypadAction::Sup),
                (KeyGlyph::Sym("×"), KeyTone::Standard, 1.0, KeypadAction::Symbol("×", r"\times ", true)),
                (KeyGlyph::Math(">", false), KeyTone::Standard, 1.0, KeypadAction::Char('>')),
            ],
            vec![
                (KeyGlyph::Math("z", true), KeyTone::Standard, 1.0, KeypadAction::Char('z')),
                (KeyGlyph::Math("1", false), KeyTone::Num, 1.0, KeypadAction::Char('1')),
                (KeyGlyph::Math("2", false), KeyTone::Num, 1.0, KeypadAction::Char('2')),
                (KeyGlyph::Math("3", false), KeyTone::Num, 1.0, KeypadAction::Char('3')),
                (KeyGlyph::Sym("−"), KeyTone::Standard, 1.0, KeypadAction::Char('-')),
                (KeyGlyph::Math("+", false), KeyTone::Standard, 1.0, KeypadAction::Char('+')),
                (KeyGlyph::Sym("÷"), KeyTone::Standard, 1.0, KeypadAction::Symbol("÷", r"\div ", true)),
                (KeyGlyph::Math("<", false), KeyTone::Standard, 1.0, KeypadAction::Char('<')),
            ],
            vec![
                (KeyGlyph::Label("abc"), KeyTone::SolidAccent, 1.0, KeypadAction::ToggleAbc),
                (KeyGlyph::Math(",", false), KeyTone::Standard, 1.0, KeypadAction::Char(',')),
                (KeyGlyph::Math("0", false), KeyTone::Num, 1.0, KeypadAction::Char('0')),
                (KeyGlyph::Math(".", false), KeyTone::Standard, 1.0, KeypadAction::Char('.')),
                (KeyGlyph::Math("%", false), KeyTone::Standard, 1.0, KeypadAction::Char('%')),
                (KeyGlyph::SpaceIcon, KeyTone::SolidAccent, 2.0, KeypadAction::Char(' ')),
                (KeyGlyph::Math("=", false), KeyTone::Standard, 1.0, KeypadAction::Char('=')),
            ],
        ];

        let right_action_row: Vec<(KeyGlyph, KeyTone, f32, KeypadAction)> = vec![
            (KeyGlyph::Icon("arrow-left"), KeyTone::SolidAccent, 1.0, KeypadAction::MoveLeft),
            (KeyGlyph::Icon("arrow-right"), KeyTone::SolidAccent, 1.0, KeypadAction::MoveRight),
            (KeyGlyph::Label("⌫"), KeyTone::SolidAccent, 1.0, KeypadAction::Backspace),
            (KeyGlyph::Label("↵"), KeyTone::SolidAccent, 1.0, KeypadAction::EnterOrDone),
        ];

        let mut grid = div().w_full().flex().flex_col().gap(px(5.0));
        for ri in 0..5 {
            let mut left_part = div()
                .flex()
                .items_center()
                .gap(px(4.5));
            left_part.style().flex_grow = Some(8.0);
            left_part.style().flex_basis = Some(px(0.0).into());
            for (ci, (g, tone, grow, act)) in left_rows[ri].iter().cloned().enumerate() {
                left_part = left_part.child(make_key(
                    format!("vk-l-{ri}-{ci}"),
                    g,
                    tone,
                    grow,
                    act,
                    cx,
                ));
            }

            let mut right_part = div()
                .flex()
                .items_center()
                .gap(px(4.5));
            right_part.style().flex_grow = Some(4.0);
            right_part.style().flex_basis = Some(px(0.0).into());
            if ri < 4 {
                for (ci, (g, tone, act)) in right_rows[ri].iter().cloned().enumerate() {
                    right_part = right_part.child(make_key(
                        format!("vk-r-{active_mod:?}-{ri}-{ci}"),
                        g,
                        tone,
                        1.0,
                        act,
                        cx,
                    ));
                }
            } else {
                for (ci, (g, tone, grow, act)) in right_action_row.iter().cloned().enumerate() {
                    right_part = right_part.child(make_key(
                        format!("vk-act-{ci}"),
                        g,
                        tone,
                        grow,
                        act,
                        cx,
                    ));
                }
            }

            grid = grid.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(left_part)
                    .child(right_part),
            );
        }
        grid.into_any_element()
    };

    div()
        .id("virtual-math-keyboard")
        .w_full()
        .bg(c(0x121417_FF))
        .border_t_1()
        .border_color(c(BORDER_ACCENT))
        .shadow(card_shadows())
        .px(px(16.0))
        .py(px(9.0))
        .flex()
        .flex_col()
        .gap(px(8.0))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        // Top bar: Quick-insert slots + Right-module switcher + Field indicator + Hide
        .child(
            div()
                .w_full()
                .max_w(px(960.0))
                .mx_auto()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(quick_btn("vk-q-fx", KeyGlyph::Math("f(x)", true), KeypadAction::Fx, cx))
                        .child(quick_btn("vk-q-sq", KeyGlyph::Math("x²", true), KeypadAction::Squared, cx))
                        .child(quick_btn("vk-q-exp", KeyGlyph::EPowerIcon, KeypadAction::EPower, cx)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(3.0))
                        .p(px(2.5))
                        .rounded(px(8.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .child(mod_tab("vk-m-basic", "Basic", MathKeyboardModule::Basic, cx))
                        .child(mod_tab("vk-m-trig", "Trigo", MathKeyboardModule::Trig, cx))
                        .child(mod_tab("vk-m-calc", "Calculus", MathKeyboardModule::Calc, cx))
                        .child(mod_tab("vk-m-mat", "Matrix", MathKeyboardModule::Matrix, cx))
                        .child(mod_tab("vk-m-grk", "Greek", MathKeyboardModule::Greek, cx)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.5))
                                .rounded(px(5.0))
                                .bg(c(BG_BUTTON_DARK))
                                .border_1()
                                .border_color(c(BORDER_SUBTLE))
                                .font_family(font_ui())
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(INFO))
                                .child(format!("Editing: {target_label}")),
                        )
                        .child(
                            div()
                                .id("vk-hide-btn")
                                .px(px(9.0))
                                .py(px(3.5))
                                .rounded(px(6.0))
                                .bg(c(BG_BUTTON_DARK))
                                .border_1()
                                .border_color(c(BORDER_DEFAULT))
                                .cursor_pointer()
                                .hover(|s| s.border_color(c(ACCENT)).bg(c(BG_SURFACE_HOVER)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.editor.math_keypad_open = false;
                                    cx.notify();
                                }))
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .font_family(font_ui())
                                .text_size(px(11.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_SECONDARY))
                                .child(icon("chevron-down", 12.5, c(TEXT_MUTED)))
                                .child("Hide"),
                        ),
                ),
        )
        .child(
            div()
                .w_full()
                .max_w(px(960.0))
                .mx_auto()
                .child(grid_body),
        )
        .into_any_element()
}

/// Compact per-field `∑ Math` / `Aa Text` + `+ Equation` action strip placed on field labels.
pub fn field_math_controls(
    id_prefix: &'static str,
    target: MathFieldTarget,
    is_math_mode: bool,
    is_inline_inserting: bool,
    allow_inline_insert: bool,
    cx: &mut Context<EcEngineApp>,
) -> AnyElement {
    let mut row = div().flex().items_center().gap(px(5.0));

    if allow_inline_insert && !is_math_mode {
        row = row.child(
            div()
                .id(SharedString::from(format!("ed-ins-eq-{id_prefix}")))
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .bg(if is_inline_inserting {
                    c(ACCENT_TINT)
                } else {
                    c(BG_BUTTON_DARK)
                })
                .border_1()
                .border_color(if is_inline_inserting {
                    c(ACCENT)
                } else {
                    c(BORDER_DEFAULT)
                })
                .cursor_pointer()
                .hover(|s| s.border_color(c(ACCENT)).bg(c(BG_SURFACE_HOVER)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.editor_open_inline_inserter(target, window, cx);
                }))
                .flex()
                .items_center()
                .gap(px(4.0))
                .font_family(font_ui())
                .text_size(px(11.5))
                .font_weight(FontWeight::BOLD)
                .text_color(if is_inline_inserting {
                    c(ACCENT)
                } else {
                    c(TEXT_SECONDARY)
                })
                .child(icon("plus", 11.0, c(ACCENT)))
                .child("Equation"),
        );
    }

    row.child(
        div()
            .id(SharedString::from(format!("ed-math-mode-{id_prefix}")))
            .px(px(7.5))
            .py(px(2.0))
            .rounded(px(5.0))
            .bg(if is_math_mode {
                c(ACCENT)
            } else {
                c(BG_BUTTON_DARK)
            })
            .border_1()
            .border_color(if is_math_mode {
                c(ACCENT)
            } else {
                c(BORDER_DEFAULT)
            })
            .cursor_pointer()
            .hover(|s| {
                if is_math_mode {
                    s.opacity(0.9)
                } else {
                    s.border_color(c(ACCENT)).bg(c(BG_SURFACE_HOVER))
                }
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.editor_toggle_field_math_mode(target, window, cx);
            }))
            .flex()
            .items_center()
            .gap(px(4.0))
            .font_family(font_ui())
            .text_size(px(11.5))
            .font_weight(FontWeight::BOLD)
            .text_color(if is_math_mode {
                c(TEXT_ON_LIGHT)
            } else {
                c(TEXT_SECONDARY)
            })
            .child(if is_math_mode { "Aa Text" } else { "∑ Math" }),
    )
    .into_any_element()
}
