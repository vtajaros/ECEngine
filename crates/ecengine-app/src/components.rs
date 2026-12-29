//! Reusable high-craft GPUI UI primitives for ECEngine (exact Electron palette).

use std::f32::consts::TAU;
use std::panic::Location;
use std::path::PathBuf;
use std::time::Duration;

use ecengine_core::images::read_image_dimensions;
use ecengine_core::math::{
    compile_typst_inline_math_svg, format_rich_text, is_pure_math, latex_to_svg_measured,
    latex_to_unicode, needs_structural_math_svg, parse_rich_spans, split_rich_blocks, RichBlock,
    RichSpan,
};
use gpui::{
    canvas, div, ease_out_quint, fill, img, linear_color_stop, linear_gradient, point,
    prelude::FluentBuilder, px, relative, rgba, size, svg, Animation, AnimationExt, AnyElement,
    Bounds, ClickEvent, Div, Element, ElementId, FontStyle, FontWeight, HighlightStyle, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, ObjectFit, Overflow, ParentElement, PathBuilder,
    Pixels, PointRefinement, Refineable, RenderOnce, ScrollHandle, SharedString, Size, Stateful,
    StatefulInteractiveElement, StyleRefinement, Styled, StyledImage, StyledText, UnderlineStyle,
    Window, WindowBounds, WindowKind, WindowOptions,
};
use gpui_component::scroll::ScrollableElement;
use gpui_component::InteractiveElementExt;

use crate::assets::APP_LOGO_PATH;
use crate::services::AppServices;
use crate::theme::{
    accent_glow_shadow, c, font_display, font_ui, mcq_correct_glow_shadow, mcq_wrong_glow_shadow,
    subject_badge_colors, subject_filter_active_colors, subject_filter_active_colors_rgb, ACCENT,
    ACCENT_TINT, ACCENT_TINT_HOVER, BG_BUTTON_DARK, BG_SURFACE, BG_SURFACE_ALT, BG_SURFACE_HOVER,
    BORDER_ACCENT, BORDER_DEFAULT, BORDER_STRONG, BORDER_SUBTLE, DANGER, DANGER_BORDER,
    DANGER_TINT, DANGER_TINT_HOVER, FONT_MONO, TEXT_MUTED, TEXT_ON_LIGHT, TEXT_PRIMARY,
    TEXT_SECONDARY, TEXT_WHITE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtnVariant {
    Primary,
    SolidAccent,
    DeckAction,
    Secondary,
    Ghost,
    Danger,
    ActiveFilter,
}

/// Crisp Lucide SVG icon helper (100% vector, consistent 1.75px stroke).
pub fn icon(name: &'static str, size_px: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size_px))
        .text_color(color)
        .flex_shrink_0()
}

/// Interactive button matching original ECEngine button tokens.
pub fn lab_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon_name: Option<&'static str>,
    variant: BtnVariant,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let (bg, bg_hover, border, border_hover, text_col, text_hover) = match variant {
        BtnVariant::Primary => (
            c(ACCENT_TINT),
            c(ACCENT_TINT_HOVER),
            c(BORDER_ACCENT),
            c(ACCENT),
            c(ACCENT),
            c(ACCENT),
        ),
        BtnVariant::SolidAccent => (
            c(ACCENT),
            rgba(0x00FF41_CC).into(),
            c(ACCENT),
            c(ACCENT),
            c(TEXT_ON_LIGHT),
            c(TEXT_ON_LIGHT),
        ),
        BtnVariant::DeckAction => (
            c(BG_BUTTON_DARK),
            c(BG_BUTTON_DARK),
            c(BORDER_DEFAULT),
            c(ACCENT),
            c(TEXT_PRIMARY),
            c(ACCENT),
        ),
        BtnVariant::Secondary => (
            c(BG_BUTTON_DARK),
            c(BG_SURFACE_HOVER),
            c(BORDER_DEFAULT),
            c(BORDER_STRONG),
            c(TEXT_PRIMARY),
            c(TEXT_PRIMARY),
        ),
        BtnVariant::Ghost => (
            rgba(0x000000_00).into(),
            c(BG_SURFACE),
            rgba(0x000000_00).into(),
            c(BORDER_SUBTLE),
            c(TEXT_MUTED),
            c(TEXT_PRIMARY),
        ),
        BtnVariant::Danger => (
            c(DANGER_TINT),
            c(DANGER_TINT_HOVER),
            c(DANGER_BORDER),
            c(DANGER),
            c(DANGER),
            c(DANGER),
        ),
        BtnVariant::ActiveFilter => (
            c(ACCENT),
            c(ACCENT),
            c(ACCENT),
            c(ACCENT),
            c(TEXT_ON_LIGHT),
            c(TEXT_ON_LIGHT),
        ),
    };

    let label_str: SharedString = label.into();
    let mut el = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .px(px(12.0))
        .py(px(7.0))
        .rounded(px(7.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_sm()
        .font_weight(if matches!(variant, BtnVariant::SolidAccent | BtnVariant::ActiveFilter | BtnVariant::DeckAction) {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(text_col)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |s| s.bg(bg_hover).border_color(border_hover).text_color(text_hover))
        .active(|s| s.opacity(0.84))
        .on_click(on_click);

    if matches!(variant, BtnVariant::SolidAccent | BtnVariant::ActiveFilter) {
        el = el.shadow(accent_glow_shadow());
    }

    if let Some(ic) = icon_name {
        el = el.child(icon(ic, 14.0, text_col));
    }
    if !label_str.is_empty() {
        el = el.child(label_str);
    }
    el
}

/// Exact Electron subject filter pill (`All` `#00FF41`, `MATH` `#F59E0B`,
/// `GEAS` `#3B82F6`, `ELECS` `#EF4444`, `EST` `#22C55E`).
pub fn subject_filter_pill(
    id: impl Into<ElementId>,
    code: &str,
    label: impl Into<String>,
    color_rgb: Option<u32>,
    is_active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let label = label.into();
    if is_active {
        let (bg, fg, border, glow) = match color_rgb {
            Some(rgb) => subject_filter_active_colors_rgb(rgb),
            None => subject_filter_active_colors(code),
        };
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .px(px(14.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .shadow(glow)
            .text_size(px(13.0))
            .font_family(font_ui())
            .font_weight(FontWeight::BOLD)
            .text_color(fg)
            .whitespace_nowrap()
            .cursor_pointer()
            .active(|s| s.opacity(0.88))
            .on_click(on_click)
            .child(label)
    } else {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .px(px(14.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .text_size(px(13.0))
            .font_family(font_ui())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(TEXT_MUTED))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|s| {
                s.bg(c(BG_SURFACE))
                    .border_color(c(TEXT_MUTED))
                    .text_color(c(TEXT_PRIMARY))
            })
            .active(|s| s.opacity(0.82))
            .on_click(on_click)
            .child(label)
    }
}

/// Compact icon-only dark button (`#111111` bg, `#333333` border, hover `#00FF41` or custom).
pub fn icon_button(
    id: impl Into<ElementId>,
    icon_name: &'static str,
    active: bool,
    active_color: Hsla,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let fg = if active { active_color } else { c(TEXT_MUTED) };
    let bg = if active {
        c(ACCENT_TINT)
    } else {
        c(BG_BUTTON_DARK)
    };
    let border = if active {
        c(BORDER_ACCENT)
    } else {
        c(BORDER_DEFAULT)
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(32.0))
        .rounded(px(7.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .cursor_pointer()
        .hover(move |s| {
            s.bg(c(BG_SURFACE_HOVER))
                .border_color(if active { active_color } else { c(BORDER_STRONG) })
        })
        .active(|s| s.opacity(0.82))
        .on_click(on_click)
        .child(icon(icon_name, 15.0, fg))
}

/// Semantic subject badge (`MATH`, `GEAS`, `ELECS`, `EST`) matching `subjectColors.ts`.
pub fn subject_badge(code: &str) -> impl IntoElement {
    let (fg, bg, border) = subject_badge_colors(code);
    div()
        .min_w(px(54.0))
        .flex()
        .items_center()
        .justify_center()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(11.5))
        .font_family(font_ui())
        .font_weight(FontWeight::BOLD)
        .text_color(fg)
        .flex_shrink_0()
        .child(code.to_string())
}

/// Renders a single-line or pure-math MCQ choice / prompt: uses Typst Computer Modern
/// SVG when the entire expression is pure LaTeX math (e.g. `\int\frac{2u²}{u²+1}du`),
/// or falls back to cleanly formatted Unicode rich text for prose.
pub fn math_or_text_view(
    raw: &str,
    font_size_px: f32,
    max_width: f32,
    text_color: Hsla,
    hex_color: &str,
) -> AnyElement {
    if is_pure_math(raw) {
        let rendered = latex_to_svg_measured(raw, (font_size_px * 0.92).max(12.0), hex_color);
        let scale = if rendered.width > max_width && rendered.width > 1.0 {
            max_width / rendered.width
        } else {
            1.0
        };
        let w = (rendered.width * scale).max(18.0);
        let h = (rendered.height * scale).max(16.0);
        return div()
            .flex()
            .items_center()
            .overflow_hidden()
            .child(
                svg()
                    .data(&rendered.svg)
                    .w(px(w))
                    .h(px(h))
                    .text_color(text_color),
            )
            .into_any_element();
    }
    div()
        .w_full()
        .min_w_0()
        .text_size(px(font_size_px))
        .line_height(relative(1.45))
        .text_color(text_color)
        .child(format_rich_text(raw))
        .into_any_element()
}

/// Returns `true` when MCQ choices should stack 1-column instead of 2x2 grid
/// (exact port of `shouldStackChoices` in `src/lib/utils.ts`).
pub fn should_stack_choices(choices: &[String]) -> bool {
    choices.iter().any(|c| c.chars().count() > 44 || c.contains('\n'))
}

/// Card panel with a crisp 4px colored left accent bar and neutral `#222222` borders
/// on the remaining 3 sides (avoids GPUI's single-color border override).
pub fn accent_left_card(accent_color: Hsla, bg_color: Hsla, inner: Div) -> Div {
    div()
        .w_full()
        .min_w_0()
        .rounded(px(9.0))
        .bg(bg_color)
        .border_1()
        .border_color(c(BORDER_SUBTLE))
        .flex()
        .flex_row()
        .items_stretch()
        .child(
            div()
                .w(px(3.5))
                .flex_shrink_0()
                .ml(px(6.0))
                .my(px(8.0))
                .rounded_full()
                .bg(accent_color),
        )
        .child(inner.flex_1().min_w_0().px(px(14.0)).py(px(14.0)))
}

/// Interactive pill toggle row matching Electron's Learn/Test/Flashcard settings modals.
pub fn toggle_switch_row(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    icon_name: &'static str,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .w_full()
        .px(px(12.0))
        .py(px(10.0))
        .rounded(px(8.0))
        .bg(c(BG_SURFACE_ALT))
        .border_1()
        .border_color(if enabled {
            c(BORDER_ACCENT)
        } else {
            c(BORDER_SUBTLE)
        })
        .cursor_pointer()
        .hover(|s| s.border_color(c(BORDER_DEFAULT)))
        .flex()
        .items_center()
        .justify_between()
        .on_click(on_click)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(icon(
                    icon_name,
                    15.0,
                    if enabled { c(ACCENT) } else { c(TEXT_MUTED) },
                ))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_PRIMARY))
                        .child(label.into()),
                ),
        )
        .child(
            div()
                .w(px(38.0))
                .h(px(20.0))
                .rounded_full()
                .bg(if enabled {
                    c(ACCENT_TINT_HOVER)
                } else {
                    c(BORDER_SUBTLE)
                })
                .border_1()
                .border_color(if enabled {
                    c(ACCENT)
                } else {
                    c(BORDER_DEFAULT)
                })
                .px(px(2.5))
                .flex()
                .items_center()
                .justify_end()
                .when(!enabled, |this| this.justify_start())
                .child(
                    div()
                        .size(px(13.0))
                        .rounded_full()
                        .bg(if enabled { c(ACCENT) } else { c(TEXT_MUTED) }),
                ),
        )
}

/// Signature 3-layer stacked card-deck silhouette ported from `LooksFamStudy.tsx`.
///
/// Renders two crisp `#1A1A1A` / `#333333` offset back cards peeking out behind the
/// bottom-right corner (+6px and +12px), with a subtle top-left hover lift on the front
/// card that preserves outer dimensions (zero layout shift).
pub fn stacked_deck_card(id: impl Into<ElementId>, front_body: Div) -> impl IntoElement {
    div()
        .relative()
        .w_full()
        // 4px top/left cushion guarantees hover lift NEVER gets clipped by uniform_list bounds!
        .pt(px(4.0))
        .pl(px(4.0))
        .pb(px(12.0))
        .pr(px(12.0))
        // Back layer 2 (bottom-most card in stack, +12px offset)
        .child(
            div()
                .absolute()
                .top(px(16.0))
                .left(px(16.0))
                .right_0()
                .bottom_0()
                .rounded(px(12.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(c(BORDER_DEFAULT)),
        )
        // Back layer 1 (middle card in stack, +6px offset)
        .child(
            div()
                .absolute()
                .top(px(10.0))
                .left(px(10.0))
                .right(px(6.0))
                .bottom(px(6.0))
                .rounded(px(12.0))
                .bg(c(BG_SURFACE))
                .border_1()
                .border_color(c(BORDER_DEFAULT)),
        )
        // Front card face with crisp hover lift staying safely inside cushion
        .child(
            front_body
                .id(id)
                .relative()
                .w_full()
                .min_h(px(182.0))
                .p(px(18.0))
                .rounded(px(12.0))
                .bg(c(BG_SURFACE))
                .border_1()
                .border_color(c(BORDER_DEFAULT))
                .hover(|s| {
                    s.border_color(c(ACCENT))
                        .bg(c(0x1E1E1E_FF))
                        .mt(px(-2.0))
                        .mb(px(2.0))
                        .ml(px(-2.0))
                        .mr(px(2.0))
                }),
        )
}

/// Monospaced keyboard shortcut hint cap (`Space`, `B`, `1`).
pub fn kbd_cap(key: impl Into<SharedString>, highlighted: bool) -> impl IntoElement {
    div()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(if highlighted {
            c(ACCENT)
        } else {
            c(BG_BUTTON_DARK)
        })
        .border_1()
        .border_color(if highlighted {
            c(ACCENT)
        } else {
            c(BORDER_DEFAULT)
        })
        .text_xs()
        .font_family(FONT_MONO)
        .font_weight(FontWeight::BOLD)
        .text_color(if highlighted {
            c(TEXT_ON_LIGHT)
        } else {
            c(TEXT_MUTED)
        })
        .child(key.into())
}

/// Thin 2px glowing `#00FF41` progress bar pinned beneath study session headers.
pub fn study_progress_bar(fraction: f32) -> impl IntoElement {
    let pct = fraction.clamp(0.0, 1.0);
    div()
        .w_full()
        .h(px(2.5))
        .bg(c(BG_BUTTON_DARK))
        .child(
            div()
                .h_full()
                .w(relative(pct))
                .bg(c(ACCENT))
                .shadow(accent_glow_shadow()),
        )
}

/// Subtle ambient phosphor-green vignette (zero CPU, GPU linear gradient overlay).
pub fn ambient_glow_layer(enabled: bool) -> AnyElement {
    if !enabled {
        return div().into_any_element();
    }
    div()
        .absolute()
        .inset_0()
        .bg(linear_gradient(
            180.0,
            linear_color_stop(rgba(0x00FF41_09), 0.0),
            linear_color_stop(rgba(0x0D0D0D_00), 0.38),
        ))
        .into_any_element()
}

/// Renders an image with **explicit aspect-ratio-preserving pixel dimensions** inside an
/// `overflow_hidden()` frame so it NEVER overflows its card or overlaps sibling buttons.
pub fn constrained_image(
    id: impl Into<ElementId>,
    path: PathBuf,
    max_w: f32,
    max_h: f32,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let (scaled_w, scaled_h) = match read_image_dimensions(&path) {
        Some((nw, nh)) if nw > 0 && nh > 0 => {
            let fw = nw as f32;
            let fh = nh as f32;
            let scale = (max_w / fw).min(max_h / fh).min(1.0);
            ((fw * scale).max(28.0), (fh * scale).max(28.0))
        }
        _ => (max_w.min(420.0), max_h.min(200.0)),
    };

    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(10.0))
        .rounded(px(10.0))
        .bg(c(BG_BUTTON_DARK))
        .border_1()
        .border_color(c(BORDER_DEFAULT))
        .overflow_hidden()
        .cursor_pointer()
        .hover(|s| s.border_color(c(ACCENT)))
        .on_click(on_click)
        .child(
            img(path)
                .w(px(scaled_w))
                .h(px(scaled_h))
                .rounded(px(6.0))
                .object_fit(ObjectFit::Contain),
        )
        .into_any_element()
}

/// Transparent-backdrop diagram image for Test Paper View (no black letterbox bar).
pub fn paper_image(
    id: impl Into<ElementId>,
    path: PathBuf,
    max_w: f32,
    max_h: f32,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let (scaled_w, scaled_h) = match read_image_dimensions(&path) {
        Some((nw, nh)) if nw > 0 && nh > 0 => {
            let fw = nw as f32;
            let fh = nh as f32;
            let scale = (max_w / fw).min(max_h / fh).min(1.0);
            ((fw * scale).max(28.0), (fh * scale).max(28.0))
        }
        _ => (max_w.min(420.0), max_h.min(200.0)),
    };

    div()
        .id(id)
        .w_full()
        .py(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(on_click)
        .child(
            img(path)
                .w(px(scaled_w))
                .h(px(scaled_h))
                .rounded(px(6.0))
                .object_fit(ObjectFit::Contain),
        )
        .into_any_element()
}

/// Renders an image scaled to fit `max_w` at full legible aspect ratio (preserving height for
/// tall step-by-step solution sheets so they can scroll cleanly inside a lightbox viewport).
pub fn lightbox_image_view(path: PathBuf, max_w: f32) -> AnyElement {
    let (scaled_w, scaled_h) = match read_image_dimensions(&path) {
        Some((nw, nh)) if nw > 0 && nh > 0 => {
            let fw = nw as f32;
            let fh = nh as f32;
            let scale = (max_w / fw).min(1.0);
            ((fw * scale).max(64.0), (fh * scale).max(64.0))
        }
        _ => (max_w.min(780.0), 540.0),
    };

    img(path)
        .w(px(scaled_w))
        .h(px(scaled_h))
        .rounded(px(8.0))
        .object_fit(ObjectFit::Contain)
        .into_any_element()
}

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static MATH_SCALE_BITS: AtomicU32 = AtomicU32::new(1.0_f32.to_bits());
static MATH_BOLD: AtomicBool = AtomicBool::new(false);

/// Updates global equation display preferences (`katex_scale` and `katex_bold`).
pub fn set_math_display_prefs(scale: f32, bold: bool) {
    let clamped = scale.clamp(0.8, 2.5);
    MATH_SCALE_BITS.store(clamped.to_bits(), Ordering::Relaxed);
    MATH_BOLD.store(bold, Ordering::Relaxed);
    ecengine_core::math::set_math_bold(bold);
}

pub fn math_display_scale() -> f32 {
    f32::from_bits(MATH_SCALE_BITS.load(Ordering::Relaxed)).clamp(0.8, 2.5)
}

/// Renders a LaTeX formula as a transparent Computer Modern SVG via Typst + MiTeX.
/// Zero black box, zero duplicate plain text, auto-scaled cleanly to fit max width.
pub fn typst_math_view(
    latex: &str,
    font_size_pt: f32,
    max_width: f32,
    hex_color: &str,
) -> AnyElement {
    let eff_size = font_size_pt * math_display_scale();
    let rendered = latex_to_svg_measured(latex, eff_size, hex_color);
    let scale = if rendered.width > max_width && rendered.width > 1.0 {
        max_width / rendered.width
    } else {
        1.0
    };
    let w = (rendered.width * scale).max(20.0);
    let h = (rendered.height * scale).max(18.0);

    let tint = hex_color
        .trim()
        .strip_prefix('#')
        .and_then(|hex| {
            if hex.len() == 6 {
                u32::from_str_radix(hex, 16)
                    .ok()
                    .map(|rgb| c((rgb << 8) | 0xFF))
            } else if hex.len() == 8 {
                u32::from_str_radix(hex, 16).ok().map(c)
            } else {
                None
            }
        })
        .unwrap_or_else(|| c(TEXT_PRIMARY));

    div()
        .flex()
        .items_center()
        .justify_center()
        .py(px(6.0))
        .child(
            svg()
                .data(&rendered.svg)
                .w(px(w))
                .h(px(h))
                .text_color(tint),
        )
        .into_any_element()
}

/// Renders multiline notes, derivations, and explanations using native GPUI `StyledText`
/// plus true Typst/MiTeX SVG math rendering when inline or display LaTeX is present.
pub fn rich_text_block(text: &str, size_px: f32, base_color: Hsla) -> AnyElement {
    render_rich_block_impl(text, size_px, base_color, false, false)
}

/// Renders AI Explanations in `JetBrains Mono` with true Typst/MiTeX rendered formulas
/// (green-highlighted math badges) and left-accent callouts for `Key Formula:` / `Memory Tip:`.
pub fn rich_text_block_ai(text: &str, size_px: f32, base_color: Hsla) -> AnyElement {
    let cleaned = ecengine_core::ai::sanitize_ai_explanation_text(text);
    render_rich_block_impl(&cleaned, size_px, base_color, true, true)
}

fn render_inline_math_pill(tex: &str, size_px: f32, green_highlight: bool) -> AnyElement {
    let hex = if green_highlight { "#00FF41" } else { "#E8E8E8" };
    // Typst renders in points (1pt = 96/72 px = 1.333px), so 0.80 * size_px matches ~1.07x body height.
    let eff_size = (size_px * 0.80 * math_display_scale()).max(9.5);
    if let Some(rendered) = compile_typst_inline_math_svg(tex, eff_size, hex) {
        let max_w = 580.0;
        let scale = if rendered.width > max_w && rendered.width > 1.0 {
            max_w / rendered.width
        } else {
            1.0
        };
        let w = (rendered.width * scale).ceil().max(8.0);
        let h = (rendered.height * scale).ceil().max(14.0);
        return div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .px(px(1.5))
            .py(px(1.0))
            .child(
                svg()
                    .data(&rendered.svg)
                    .w(px(w))
                    .h(px(h))
                    .text_color(if green_highlight {
                        c(ACCENT)
                    } else {
                        c(TEXT_PRIMARY)
                    }),
            )
            .into_any_element();
    }

    // Graceful Unicode fallback if a malformed expression fails Typst compilation
    let fallback = latex_to_unicode(tex);
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .font_family(FONT_MONO)
        .text_size(px(size_px))
        .text_color(if green_highlight {
            c(ACCENT)
        } else {
            c(TEXT_PRIMARY)
        })
        .child(fallback)
        .into_any_element()
}

fn is_ai_callout_line(trimmed: &str) -> bool {
    let clean_prefix = trimmed.trim_start_matches('*').trim_start();
    clean_prefix.starts_with("Key Formula:")
        || clean_prefix.starts_with("Memory Tip:")
        || clean_prefix.starts_with("Mnemonic:")
        || clean_prefix.starts_with("Formula:")
}

fn is_callout_header_only(trimmed: &str) -> bool {
    let clean = trimmed
        .trim_matches('*')
        .trim()
        .trim_end_matches(':')
        .trim();
    matches!(clean, "Key Formula" | "Memory Tip" | "Mnemonic" | "Formula")
}

fn render_rich_line(
    trimmed: &str,
    size_px: f32,
    base_color: Hsla,
    use_mono: bool,
    ai_callouts: bool,
) -> AnyElement {
    let spans = parse_rich_spans(trimmed);
    let has_structural_math = spans.iter().any(|s| match s {
        RichSpan::DisplayMath(_) => true,
        RichSpan::InlineMath(tex) => needs_structural_math_svg(tex),
        _ => false,
    });

    if !has_structural_math {
        let mut full = String::new();
        let mut highlights = Vec::new();
        for span in spans {
            let start = full.len();
            match span {
                RichSpan::Plain(s) => full.push_str(&s),
                RichSpan::Bold(s) => {
                    full.push_str(&s);
                    let end = full.len();
                    if end > start {
                        highlights.push((
                            start..end,
                            HighlightStyle {
                                color: Some(c(TEXT_PRIMARY)),
                                font_weight: Some(FontWeight::BOLD),
                                ..Default::default()
                            },
                        ));
                    }
                }
                RichSpan::Italic(s) => {
                    full.push_str(&s);
                    let end = full.len();
                    if end > start {
                        highlights.push((
                            start..end,
                            HighlightStyle {
                                color: Some(c(TEXT_PRIMARY)),
                                font_style: Some(FontStyle::Italic),
                                ..Default::default()
                            },
                        ));
                    }
                }
                RichSpan::Underline(s) => {
                    full.push_str(&s);
                    let end = full.len();
                    if end > start {
                        highlights.push((
                            start..end,
                            HighlightStyle {
                                color: Some(c(TEXT_PRIMARY)),
                                underline: Some(UnderlineStyle {
                                    thickness: px(1.0),
                                    color: Some(c(ACCENT)),
                                    wavy: false,
                                }),
                                ..Default::default()
                            },
                        ));
                    }
                }
                RichSpan::Code(s) => {
                    full.push_str(&s);
                    let end = full.len();
                    if end > start {
                        highlights.push((
                            start..end,
                            HighlightStyle {
                                color: Some(c(ACCENT)),
                                background_color: Some(c(ACCENT_TINT)),
                                ..Default::default()
                            },
                        ));
                    }
                }
                RichSpan::InlineMath(tex) => {
                    let rendered = latex_to_unicode(&tex);
                    full.push_str(&rendered);
                    let end = full.len();
                    if end > start {
                        highlights.push((
                            start..end,
                            HighlightStyle {
                                color: Some(if ai_callouts {
                                    c(ACCENT)
                                } else {
                                    c(TEXT_PRIMARY)
                                }),
                                font_weight: Some(FontWeight::SEMIBOLD),
                                ..Default::default()
                            },
                        ));
                    }
                }
                RichSpan::DisplayMath(_) => {}
            }
        }
        let styled = if highlights.is_empty() {
            StyledText::new(full)
        } else {
            StyledText::new(full).with_highlights(highlights)
        };
        return div()
            .w_full()
            .min_w_0()
            .when(use_mono, |d| d.font_family(FONT_MONO))
            .text_size(px(size_px))
            .line_height(relative(if use_mono { 1.68 } else { 1.55 }))
            .text_color(base_color)
            .child(styled)
            .into_any_element();
    }

    // Line contains 2D structural inline math (\frac, \sqrt, \int, etc.) or inline DisplayMath
    let mut block = div().w_full().min_w_0().flex().flex_col().gap(px(6.0));
    let new_row = || {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_x(px(3.0))
            .gap_y(px(3.0))
            .when(use_mono, |d| d.font_family(FONT_MONO))
            .text_size(px(size_px))
            .line_height(relative(if use_mono { 1.65 } else { 1.5 }))
            .text_color(base_color)
    };
    let mut row = new_row();
    let mut row_has_items = false;

    for span in spans {
        match span {
            RichSpan::DisplayMath(tex) => {
                if row_has_items {
                    block = block.child(row);
                    row = new_row();
                    row_has_items = false;
                }
                let hex = if ai_callouts { "#00FF41" } else { "#E8E8E8" };
                block = block.child(
                    div()
                        .w_full()
                        .py(px(6.0))
                        .flex()
                        .justify_center()
                        .child(typst_math_view(&tex, size_px + 1.5, 620.0, hex)),
                );
            }
            RichSpan::InlineMath(tex) => {
                if needs_structural_math_svg(&tex) {
                    row = row.child(render_inline_math_pill(&tex, size_px, ai_callouts));
                } else {
                    row = row.child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if ai_callouts {
                                c(ACCENT)
                            } else {
                                c(TEXT_PRIMARY)
                            })
                            .child(latex_to_unicode(&tex)),
                    );
                }
                row_has_items = true;
            }
            RichSpan::Plain(s) => {
                for word in s.split_whitespace() {
                    row = row.child(div().child(word.to_string()));
                    row_has_items = true;
                }
            }
            RichSpan::Bold(s) => {
                for word in s.split_whitespace() {
                    row = row.child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child(word.to_string()),
                    );
                    row_has_items = true;
                }
            }
            RichSpan::Italic(s) => {
                for word in s.split_whitespace() {
                    row = row.child(
                        div()
                            .italic()
                            .text_color(c(TEXT_PRIMARY))
                            .child(word.to_string()),
                    );
                    row_has_items = true;
                }
            }
            RichSpan::Underline(s) => {
                for word in s.split_whitespace() {
                    row = row.child(
                        div()
                            .underline()
                            .text_color(c(TEXT_PRIMARY))
                            .child(word.to_string()),
                    );
                    row_has_items = true;
                }
            }
            RichSpan::Code(s) => {
                if !s.is_empty() {
                    row = row.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(c(ACCENT_TINT))
                            .font_family(FONT_MONO)
                            .text_color(c(ACCENT))
                            .child(s),
                    );
                    row_has_items = true;
                }
            }
        }
    }
    if row_has_items {
        block = block.child(row);
    }
    block.into_any_element()
}

fn render_rich_block_impl(
    text: &str,
    size_px: f32,
    base_color: Hsla,
    use_mono: bool,
    ai_callouts: bool,
) -> AnyElement {
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(if use_mono { 7.0 } else { 6.0 }))
        .w_full()
        .min_w_0();

    let blocks = split_rich_blocks(text);
    let mut i = 0usize;
    while i < blocks.len() {
        match &blocks[i] {
            RichBlock::DisplayMath(tex) => {
                let hex = if ai_callouts { "#00FF41" } else { "#E8E8E8" };
                col = col.child(
                    div()
                        .w_full()
                        .py(px(6.0))
                        .flex()
                        .justify_center()
                        .child(typst_math_view(tex, size_px + 1.5, 620.0, hex)),
                );
                i += 1;
            }
            RichBlock::Line(line) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    col = col.child(div().h(px(4.0)));
                    i += 1;
                    continue;
                }

                if ai_callouts && is_ai_callout_line(trimmed) {
                    // Group callout header + following body lines into ONE callout container
                    // (matching Electron's paragraph-level callout grouping, even when LLM
                    // inserts a newline or single blank line between "Memory Tip:" and its body).
                    let mut callout_col = div()
                        .w_full()
                        .min_w_0()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded_r(px(6.0))
                        .bg(rgba(0x00FF41_10))
                        .border_l_2()
                        .border_color(c(ACCENT))
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(render_rich_line(
                            trimmed,
                            size_px,
                            base_color,
                            use_mono,
                            ai_callouts,
                        ));

                    let header_only = is_callout_header_only(trimmed);
                    i += 1;

                    // If the header line stood alone (e.g. `**Memory Tip:**\n\nBody...`),
                    // skip one blank separator line so the body stays inside the callout box.
                    if header_only {
                        while i < blocks.len() {
                            if let RichBlock::Line(next_l) = &blocks[i] {
                                if next_l.trim().is_empty() {
                                    i += 1;
                                    continue;
                                }
                            }
                            break;
                        }
                    }

                    // Consume consecutive body lines / display math belonging to this callout paragraph
                    while i < blocks.len() {
                        match &blocks[i] {
                            RichBlock::Line(next_l) => {
                                let nt = next_l.trim();
                                if nt.is_empty() || is_ai_callout_line(nt) {
                                    break;
                                }
                                callout_col = callout_col.child(render_rich_line(
                                    nt,
                                    size_px,
                                    base_color,
                                    use_mono,
                                    ai_callouts,
                                ));
                                i += 1;
                            }
                            RichBlock::DisplayMath(tex) if header_only => {
                                callout_col = callout_col.child(
                                    div()
                                        .w_full()
                                        .py(px(4.0))
                                        .flex()
                                        .justify_center()
                                        .child(typst_math_view(
                                            tex,
                                            size_px + 2.0,
                                            560.0,
                                            "#00FF41",
                                        )),
                                );
                                i += 1;
                                break;
                            }
                            RichBlock::DisplayMath(_) => break,
                        }
                    }

                    col = col.child(callout_col);
                } else {
                    col = col.child(render_rich_line(
                        trimmed,
                        size_px,
                        base_color,
                        use_mono,
                        ai_callouts,
                    ));
                    i += 1;
                }
            }
        }
    }

    col.into_any_element()
}

/// A single data series for `render_multi_line_chart`.
#[derive(Debug, Clone)]
pub struct ChartSeries {
    pub name: String,
    pub color: Hsla,
    pub dashed: bool,
    /// Value per X index (`None` skips that point).
    pub values: Vec<Option<f64>>,
}

/// Reusable GPU-accelerated multi-series line chart used by Dashboard & Analytics.
/// Supports multiple colored lines, optional dashed reference line (e.g. Base 500),
/// area fill for single-series charts, Y-axis ticks, and thinned X-axis labels.
#[allow(clippy::too_many_arguments)]
pub fn render_multi_line_chart(
    x_labels_raw: Vec<String>,
    series: Vec<ChartSeries>,
    y_min: f64,
    y_max: f64,
    y_ticks: Vec<(f64, String)>,
    reference_line: Option<(f64, String)>,
    height_px: f32,
    empty_msg: &'static str,
) -> gpui::Div {
    let has_any = series
        .iter()
        .any(|s| s.values.iter().any(|v| v.is_some()));
    if x_labels_raw.is_empty() || !has_any {
        return div()
            .w_full()
            .h(px(height_px))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(c(BORDER_SUBTLE))
            .text_xs()
            .font_family(FONT_MONO)
            .text_color(c(TEXT_MUTED))
            .child(empty_msg);
    }

    let n_pts = x_labels_raw.len();
    let max_x = 8usize;
    let x_labels: Vec<String> = if n_pts <= max_x {
        x_labels_raw.clone()
    } else {
        let mut keep = vec![false; n_pts];
        keep[0] = true;
        keep[n_pts - 1] = true;
        let step = (n_pts - 1) as f64 / (max_x - 1) as f64;
        for k in 1..(max_x - 1) {
            keep[((k as f64) * step).round() as usize] = true;
        }
        x_labels_raw
            .iter()
            .enumerate()
            .map(|(i, l)| if keep[i] { l.clone() } else { String::new() })
            .collect()
    };

    let tick_values: Vec<f64> = y_ticks.iter().map(|(v, _)| *v).collect();
    let span = (y_max - y_min).max(1.0);
    let ref_val = reference_line.as_ref().map(|(v, _)| *v);
    let draw_series = series.clone();
    let single_series = draw_series.len() == 1;

    let mut y_labels_col = div()
        .w(px(40.0))
        .h_full()
        .py(px(6.0))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .justify_between();
    for (_, tick_label) in &y_ticks {
        y_labels_col = y_labels_col.child(
            div()
                .text_right()
                .text_size(px(9.0))
                .font_family(FONT_MONO)
                .text_color(c(TEXT_MUTED))
                .child(tick_label.clone()),
        );
    }

    let plot_canvas = canvas(
        |bounds, _window, _cx| bounds,
        move |bounds, _, window, _cx| {
            let x0 = bounds.origin.x.as_f32() + 8.0;
            let x1 = (bounds.origin.x + bounds.size.width).as_f32() - 8.0;
            let y0 = bounds.origin.y.as_f32() + 12.0;
            let y1 = (bounds.origin.y + bounds.size.height).as_f32() - 12.0;
            let w = (x1 - x0).max(1.0);
            let h = (y1 - y0).max(1.0);

            let y_for = |val: f64| -> f32 {
                let frac = ((val - y_min) / span).clamp(0.0, 1.0) as f32;
                y1 - frac * h
            };
            let x_for = |idx: usize| -> f32 {
                if n_pts <= 1 {
                    x0 + w * 0.5
                } else {
                    x0 + (idx as f32 / (n_pts - 1) as f32) * w
                }
            };

            // Horizontal dashed Y-axis gridlines
            let grid_color: Hsla = rgba(0xFFFFFF_12).into();
            for &tv in &tick_values {
                let gy = y_for(tv);
                let mut dash_x = x0;
                while dash_x < x1 {
                    let seg_end = (dash_x + 5.0).min(x1);
                    let mut pb = PathBuilder::stroke(px(1.0));
                    pb.move_to(point(px(dash_x), px(gy)));
                    pb.line_to(point(px(seg_end), px(gy)));
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, grid_color);
                    }
                    dash_x += 9.0;
                }
            }

            // Optional reference line (e.g. Base 500)
            if let Some(rv) = ref_val {
                if rv >= y_min && rv <= y_max {
                    let ry = y_for(rv);
                    let ref_col: Hsla = rgba(0xFFFFFF_38).into();
                    let mut dash_x = x0;
                    while dash_x < x1 {
                        let seg_end = (dash_x + 6.0).min(x1);
                        let mut pb = PathBuilder::stroke(px(1.25));
                        pb.move_to(point(px(dash_x), px(ry)));
                        pb.line_to(point(px(seg_end), px(ry)));
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, ref_col);
                        }
                        dash_x += 10.0;
                    }
                }
            }

            // Draw each series
            for s in &draw_series {
                let coords: Vec<(f32, f32)> = s
                    .values
                    .iter()
                    .enumerate()
                    .filter_map(|(i, opt)| opt.map(|v| (x_for(i), y_for(v))))
                    .collect();
                if coords.is_empty() {
                    continue;
                }
                if coords.len() == 1 {
                    let (cx_pt, cy_pt) = coords[0];
                    let r_outer = 4.25;
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(px(cx_pt - r_outer), px(cy_pt - r_outer)),
                                size(px(r_outer * 2.0), px(r_outer * 2.0)),
                            ),
                            s.color,
                        )
                        .corner_radii(px(r_outer)),
                    );
                    continue;
                }

                if single_series {
                    let mut area = PathBuilder::fill();
                    area.move_to(point(px(coords[0].0), px(y1)));
                    for &(px_x, px_y) in &coords {
                        area.line_to(point(px(px_x), px(px_y)));
                    }
                    if let Some(&(last_x, _)) = coords.last() {
                        area.line_to(point(px(last_x), px(y1)));
                    }
                    area.close();
                    if let Ok(path) = area.build() {
                        window.paint_path(path, s.color.alpha(0.12));
                    }
                }

                if s.dashed {
                    for seg in coords.windows(2) {
                        let (ax, ay) = seg[0];
                        let (bx, by) = seg[1];
                        let dx = bx - ax;
                        let dy = by - ay;
                        let dist = (dx * dx + dy * dy).sqrt().max(0.001);
                        let mut t = 0.0f32;
                        while t < dist {
                            let t1 = (t + 6.0).min(dist);
                            let mut pb = PathBuilder::stroke(px(1.75));
                            pb.move_to(point(px(ax + dx * (t / dist)), px(ay + dy * (t / dist))));
                            pb.line_to(point(px(ax + dx * (t1 / dist)), px(ay + dy * (t1 / dist))));
                            if let Ok(path) = pb.build() {
                                window.paint_path(path, s.color);
                            }
                            t += 10.0;
                        }
                    }
                } else {
                    let mut stroke = PathBuilder::stroke(px(if single_series { 2.25 } else { 2.0 }));
                    stroke.move_to(point(px(coords[0].0), px(coords[0].1)));
                    for &(px_x, px_y) in &coords[1..] {
                        stroke.line_to(point(px(px_x), px(px_y)));
                    }
                    if let Ok(path) = stroke.build() {
                        window.paint_path(path, s.color);
                    }
                }

                // Point markers
                let last_idx = coords.len() - 1;
                for (i, &(px_x, px_y)) in coords.iter().enumerate() {
                    let is_last = i == last_idx;
                    if is_last {
                        let r_halo = 6.0;
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(px(px_x - r_halo), px(px_y - r_halo)),
                                    size(px(r_halo * 2.0), px(r_halo * 2.0)),
                                ),
                                s.color.alpha(0.26),
                            )
                            .corner_radii(px(r_halo)),
                        );
                    }
                    let r_outer = if is_last {
                        4.0
                    } else if single_series {
                        3.25
                    } else {
                        2.4
                    };
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(px(px_x - r_outer), px(px_y - r_outer)),
                                size(px(r_outer * 2.0), px(r_outer * 2.0)),
                            ),
                            s.color,
                        )
                        .corner_radii(px(r_outer)),
                    );
                    if is_last || single_series {
                        let r_inner = 1.5;
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(px(px_x - r_inner), px(px_y - r_inner)),
                                    size(px(r_inner * 2.0), px(r_inner * 2.0)),
                                ),
                                c(TEXT_PRIMARY),
                            )
                            .corner_radii(px(r_inner)),
                        );
                    }
                }
            }
        },
    )
    .w_full()
    .h_full();

    let mut x_axis_row = div()
        .w_full()
        .pl(px(46.0))
        .pr(px(8.0))
        .flex()
        .items_center();
    if x_labels.len() == 1 {
        x_axis_row = x_axis_row.justify_center().child(
            div()
                .text_size(px(9.0))
                .font_family(FONT_MONO)
                .text_color(c(TEXT_MUTED))
                .child(x_labels[0].clone()),
        );
    } else {
        x_axis_row = x_axis_row.justify_between();
        for lbl in x_labels {
            if lbl.is_empty() {
                continue;
            }
            x_axis_row = x_axis_row.child(
                div()
                    .text_size(px(9.0))
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .whitespace_nowrap()
                    .child(lbl),
            );
        }
    }

    let mut legend = div().flex().flex_wrap().items_center().gap(px(10.0));
    for s in &series {
        let last_val = s.values.iter().rev().flatten().next().copied();
        legend = legend.child(
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(div().size(px(7.0)).rounded_full().bg(s.color))
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(s.color)
                        .child(match last_val {
                            Some(v) => format!("{} {:.0}", s.name, v),
                            None => s.name.clone(),
                        }),
                ),
        );
    }
    if let Some((_, ref ref_lbl)) = reference_line {
        legend = legend.child(
            div()
                .text_size(px(9.5))
                .font_family(FONT_MONO)
                .text_color(c(TEXT_MUTED))
                .child(format!("--- {ref_lbl}")),
        );
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(legend)
        .child(
            div()
                .w_full()
                .h(px(height_px))
                .flex()
                .items_stretch()
                .gap(px(4.0))
                .child(y_labels_col)
                .child(div().flex_1().min_w_0().h_full().child(plot_canvas)),
        )
        .child(x_axis_row)
}

/// Structured context payload for Electron-parity `Get Context` (Text Explanation + Visual Breakdown).
#[derive(Debug, Clone)]
pub struct ContextPromptData {
    pub kind: &'static str, // "mcq" | "flashcard" | "formula"
    pub deck_name: String,
    pub subject: String,
    pub tos_topic: Option<String>,
    pub card_index: usize,
    pub total_cards: usize,
    pub question_or_front: String,
    pub choices: Vec<String>,
    pub correct_index: Option<usize>,
    pub answer_or_back: String,
    pub explanation: String,
    pub image_note: Option<String>,
}

/// Builds the 4-point structured ECE board exam Text Explanation prompt (matching Electron `contextPrompts.ts`).
pub fn build_text_explanation_prompt(data: &ContextPromptData) -> String {
    let mut s = String::new();
    s.push_str(&format!(
        "SUBJECT: {}\nDECK: {} (Card #{} of {})\n",
        if data.subject.trim().is_empty() {
            "ECE"
        } else {
            data.subject.trim()
        },
        data.deck_name,
        data.card_index + 1,
        data.total_cards.max(1),
    ));
    if let Some(ref topic) = data.tos_topic {
        if !topic.trim().is_empty() {
            s.push_str(&format!("PRC ToS TOPIC: {}\n", topic.trim()));
        }
    }
    if let Some(ref img) = data.image_note {
        if !img.trim().is_empty() {
            s.push_str(&format!("IMAGE NOTE: {}\n", img.trim()));
        }
    }
    s.push('\n');

    if data.kind == "mcq" {
        s.push_str(&format!("QUESTION:\n{}\n\nCHOICES:\n", data.question_or_front));
        let letters = ["A", "B", "C", "D", "E", "F"];
        for (i, ch) in data.choices.iter().enumerate() {
            let l = letters.get(i).copied().unwrap_or("?");
            s.push_str(&format!("{l}. {ch}\n"));
        }
        let ans_letter = data
            .correct_index
            .and_then(|idx| letters.get(idx).copied())
            .unwrap_or("A");
        s.push_str(&format!(
            "\nCORRECT ANSWER: {ans_letter}. {}\n",
            data.answer_or_back
        ));
        if !data.explanation.trim().is_empty() {
            s.push_str(&format!("\nEXISTING NOTES:\n{}\n", data.explanation.trim()));
        }
        s.push_str(
            "\nPlease explain this for a Filipino PRC ECE Board Exam student covering:\n\
             1. Why the correct answer is right (step-by-step reasoning & derivation)\n\
             2. Why each of the other choices is wrong or a distractor\n\
             3. The key ECE formula, law, or standard involved (use LaTeX)\n\
             4. A quick memory tip or exam shortcut to recall it fast.",
        );
    } else {
        s.push_str(&format!(
            "CONCEPT / FRONT:\n{}\n\nFORMULA / DEFINITION:\n{}\n",
            data.question_or_front, data.answer_or_back
        ));
        if !data.explanation.trim().is_empty() {
            s.push_str(&format!("\nNOTES:\n{}\n", data.explanation.trim()));
        }
        s.push_str(
            "\nPlease explain this for a Filipino PRC ECE Board Exam student covering:\n\
             1. Physical intuition & core meaning\n\
             2. Relevant equations, units, and boundary conditions (use LaTeX)\n\
             3. Practical Electronics/Communications engineering applications\n\
             4. Common board exam pitfalls & a quick mnemonic.",
        );
    }
    s
}

/// Builds the Electron-parity Visual Breakdown prompt (Mental Model + Mermaid/SVG Diagram + Image Gen Prompt).
pub fn build_visual_breakdown_prompt(data: &ContextPromptData) -> String {
    let mut s = String::new();
    s.push_str("PRC ECE BOARD EXAM — VISUAL BREAKDOWN REQUEST\n");
    s.push_str(&format!(
        "SUBJECT: {}\nDECK: {} (Card #{} of {})\n",
        if data.subject.trim().is_empty() {
            "ECE"
        } else {
            data.subject.trim()
        },
        data.deck_name,
        data.card_index + 1,
        data.total_cards.max(1),
    ));
    if let Some(ref topic) = data.tos_topic {
        if !topic.trim().is_empty() {
            s.push_str(&format!("PRC ToS TOPIC: {}\n", topic.trim()));
        }
    }
    if let Some(ref img) = data.image_note {
        if !img.trim().is_empty() {
            s.push_str(&format!("IMAGE NOTE: {}\n", img.trim()));
        }
    }
    s.push('\n');

    if data.kind == "mcq" {
        s.push_str(&format!("QUESTION:\n{}\n", data.question_or_front));
        let letters = ["A", "B", "C", "D", "E", "F"];
        for (i, ch) in data.choices.iter().enumerate() {
            let l = letters.get(i).copied().unwrap_or("?");
            s.push_str(&format!("{l}. {ch}\n"));
        }
        let ans_letter = data
            .correct_index
            .and_then(|idx| letters.get(idx).copied())
            .unwrap_or("A");
        s.push_str(&format!(
            "CORRECT ANSWER: {ans_letter}. {}\n",
            data.answer_or_back
        ));
    } else {
        s.push_str(&format!(
            "CONCEPT: {}\nANSWER / FORMULA: {}\n",
            data.question_or_front, data.answer_or_back
        ));
    }

    s.push_str(
        "\nGenerate a complete visual study breakdown with these 4 sections:\n\
         1. 🧠 MENTAL MODEL & VISUAL INTUITION — concrete analogy & visual cues.\n\
         2. 📐 TECHNICAL DIAGRAM / SCHEMATIC CODE — clean renderable Mermaid.js, SVG, or labeled ASCII schematic.\n\
         3. 🎨 IMAGE GENERATION PROMPT — detailed prompt for DALL-E 3 / Midjourney / Imagen to generate a clean, high-contrast dark-background ECE textbook infographic (labeled axes, waveforms, or circuit blocks, zero gibberish text).\n\
         4. ⚡ EXAM QUICK-IDENTIFICATION TIP — 1-line visual trigger to recognize the answer in under 5 seconds.",
    );
    s
}

/// Electron-parity split `Get Context` button with 1-click Text Explanation and dropdown
/// for `Visual Breakdown` (Image/Diagram prompt).
pub fn get_context_split_button(
    id_prefix: impl Into<SharedString>,
    is_open: bool,
    open_up: bool,
    on_copy_text: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_copy_visual: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_toggle: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let prefix: SharedString = id_prefix.into();
    let on_text_rc = std::rc::Rc::new(on_copy_text);
    let on_text_main = {
        let f = on_text_rc.clone();
        move |ev: &ClickEvent, w: &mut Window, cx: &mut gpui::App| f(ev, w, cx)
    };
    let on_text_menu = move |ev: &ClickEvent, w: &mut Window, cx: &mut gpui::App| {
        on_text_rc(ev, w, cx)
    };

    let mut wrapper = div().relative().flex().items_center();

    // Split pill: [Copy | GET CONTEXT] | [▾]
    let split = div()
        .flex()
        .items_center()
        .rounded(px(8.0))
        .bg(c(BG_BUTTON_DARK))
        .border_1()
        .border_color(if is_open {
            c(ACCENT)
        } else {
            c(BORDER_DEFAULT)
        })
        .overflow_hidden()
        .child(
            div()
                .id(SharedString::from(format!("{prefix}-main")))
                .px(px(11.0))
                .py(px(7.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .cursor_pointer()
                .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                .on_click(on_text_main)
                .child(icon("copy", 13.5, c(TEXT_SECONDARY)))
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child("GET CONTEXT"),
                ),
        )
        .child(div().w(px(1.0)).h(px(18.0)).bg(c(BORDER_DEFAULT)))
        .child(
            div()
                .id(SharedString::from(format!("{prefix}-chev")))
                .px(px(8.0))
                .py(px(7.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                .on_click(on_toggle)
                .child(icon(
                    if is_open { "chevron-up" } else { "chevron-down" },
                    13.0,
                    if is_open { c(ACCENT) } else { c(TEXT_MUTED) },
                )),
        );

    wrapper = wrapper.child(split);

    if is_open {
        let mut popover = div()
            .absolute()
            .left_0()
            .w(px(292.0))
            .p(px(6.0))
            .rounded(px(9.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(BORDER_ACCENT))
            .shadow(crate::theme::card_shadows())
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .id(SharedString::from(format!("{prefix}-opt-text")))
                    .w_full()
                    .p(px(9.0))
                    .rounded(px(6.0))
                    .bg(c(BG_SURFACE_ALT))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                    .on_click(on_text_menu)
                    .flex()
                    .items_start()
                    .gap(px(9.0))
                    .child(icon("file-text", 15.0, c(ACCENT)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .child("Text Explanation"),
                                    )
                                    .child(
                                        div()
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(c(ACCENT_TINT))
                                            .font_family(FONT_MONO)
                                            .text_size(px(9.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(ACCENT))
                                            .child("1-CLICK"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(c(TEXT_MUTED))
                                    .child("Step-by-step reasoning, formula derivation & choice breakdown"),
                            ),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{prefix}-opt-visual")))
                    .w_full()
                    .p(px(9.0))
                    .rounded(px(6.0))
                    .bg(c(BG_SURFACE_ALT))
                    .cursor_pointer()
                    .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                    .on_click(on_copy_visual)
                    .flex()
                    .items_start()
                    .gap(px(9.0))
                    .child(icon("image", 15.0, c(0x00BFFF_FF)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .child("Visual Breakdown (Image)"),
                                    )
                                    .child(
                                        div()
                                            .px(px(5.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(c(0x00BFFF_1A))
                                            .font_family(FONT_MONO)
                                            .text_size(px(9.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(0x00BFFF_FF))
                                            .child("VISUAL"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .text_color(c(TEXT_MUTED))
                                    .child("Mental model, Mermaid/SVG diagram code & image gen prompt"),
                            ),
                    ),
            );

        if open_up {
            popover = popover.bottom(px(38.0));
        } else {
            popover = popover.top(px(38.0));
        }
        wrapper = wrapper.child(popover);
    }

    wrapper.into_any_element()
}

/// Returns the active AI provider badge label (e.g. `"GEMINI · gemini-3.5-flash-lite"`).
pub fn active_ai_badge(config: &ecengine_core::config::ConfigStore) -> String {
    if let Some((prov, _)) = config.resolve_tutor_provider() {
        format!("{} · {}", prov.label().to_uppercase(), prov.default_tutor_model())
    } else {
        "AI TUTOR".to_string()
    }
}

/// Hybrid AI Explanation Panel: clean green left-accent bar, compact header with
/// active provider/model badge & Copy button, JetBrains Mono body, true Typst/MiTeX formulas,
/// constrained scroll height so the question stays visible, and direct Settings link when key is missing.
pub fn ai_explanation_panel(
    id_prefix: impl Into<SharedString>,
    model_badge: impl Into<SharedString>,
    loading: bool,
    text: Option<&str>,
    on_copy: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_open_settings: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let prefix: SharedString = id_prefix.into();
    let badge: SharedString = model_badge.into();
    let raw_text = text.unwrap_or("");
    let missing_key = !loading
        && (raw_text.contains("API key") || raw_text.contains("NO_KEY") || raw_text.contains("Groq key"));

    let header = div()
        .w_full()
        .pb(px(6.0))
        .border_b_1()
        .border_color(c(BORDER_SUBTLE))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .child(icon("sparkles", 14.0, c(ACCENT)))
                .child(
                    div()
                        .font_family(crate::theme::font_display())
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(ACCENT))
                        .child("AI EXPLANATION"),
                )
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(1.5))
                        .rounded(px(4.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .font_family(FONT_MONO)
                        .text_size(px(9.5))
                        .text_color(c(TEXT_MUTED))
                        .child(badge.clone()),
                ),
        )
        .when(!loading && !raw_text.is_empty(), |this| {
            this.child(
                div()
                    .id(SharedString::from(format!("{prefix}-copy")))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(5.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(BORDER_ACCENT)).bg(c(BG_SURFACE_HOVER)))
                    .on_click(on_copy)
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(icon("copy", 11.5, c(TEXT_SECONDARY)))
                    .child(
                        div()
                            .font_family(FONT_MONO)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_SECONDARY))
                            .child("COPY"),
                    ),
            )
        });

    let mut inner = div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(header)
        .child(if loading {
            div()
                .font_family(FONT_MONO)
                .text_size(px(13.0))
                .text_color(c(TEXT_MUTED))
                .child(format!("Analyzing with {badge}..."))
                .into_any_element()
        } else {
            div()
                .w_full()
                .min_w_0()
                .child(rich_text_block_ai(raw_text, 13.5, c(TEXT_PRIMARY)))
                .into_any_element()
        });

    if missing_key {
        inner = inner.child(
            div().pt(px(2.0)).child(lab_button(
                SharedString::from(format!("{prefix}-open-settings")),
                "Go to Settings",
                Some("settings"),
                BtnVariant::Primary,
                on_open_settings,
            )),
        );
    }

    accent_left_card(c(ACCENT), c(BG_BUTTON_DARK), inner).into_any_element()
}

/// Isolated GPUI view entity for the animated cyber-oscilloscope backdrop.
/// Running its own ~24fps tick loop means ONLY this lightweight canvas repaints
/// while `EcEngineApp` stays at ~0% idle CPU.
pub struct BackdropView {
    phase: f32,
    full_intensity: bool,
    reduced: bool,
}

impl BackdropView {
    pub fn new(reduced: bool, cx: &mut gpui::Context<Self>) -> Self {
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(42))
                    .await;
                let alive = entity.update(cx, |this, cx| {
                    if !this.reduced {
                        this.phase = (this.phase + 0.042) % 1000.0;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            phase: 0.0,
            full_intensity: false,
            reduced,
        }
    }

    pub fn sync_mode(&mut self, full_intensity: bool, reduced: bool, cx: &mut gpui::Context<Self>) {
        if self.full_intensity != full_intensity || self.reduced != reduced {
            self.full_intensity = full_intensity;
            self.reduced = reduced;
            cx.notify();
        }
    }
}

impl gpui::Render for BackdropView {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        gauntlet_backdrop_layer(self.phase, self.full_intensity, self.reduced)
    }
}

/// GPU-rendered animated cyber-oscilloscope backdrop matching Electron's `GauntletBackdrop.tsx`.
/// Renders a 3D perspective scrolling neon-green grid floor, glowing phosphor horizon line,
/// symmetric circuit-board pulse traces, drifting particles, and sweeping scanline.
pub fn gauntlet_backdrop_layer(phase: f32, full_intensity: bool, reduced: bool) -> AnyElement {
    if reduced {
        return div().into_any_element();
    }
    let alpha_scale = if full_intensity { 1.0f32 } else { 0.32f32 };
    let t = phase;

    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .child(
            canvas(
                |bounds, _window, _cx| bounds,
                move |bounds, _, window, _cx| {
                    let x0 = bounds.origin.x.as_f32();
                    let y0 = bounds.origin.y.as_f32();
                    let w = bounds.size.width.as_f32().max(1.0);
                    let h = bounds.size.height.as_f32().max(1.0);
                    let cx_pt = x0 + w * 0.5;
                    let horizon_y = y0 + h * 0.56;
                    let floor_h = (y0 + h - horizon_y).max(1.0);

                    // 1. Glowing horizon band + crisp 1px phosphor horizon line
                    window.paint_quad(fill(
                        Bounds::new(
                            point(px(x0), px(horizon_y - 26.0)),
                            size(px(w), px(52.0)),
                        ),
                        c(ACCENT).alpha(0.06 * alpha_scale),
                    ));
                    window.paint_quad(fill(
                        Bounds::new(point(px(x0), px(horizon_y)), size(px(w), px(1.2))),
                        c(ACCENT).alpha(0.28 * alpha_scale),
                    ));

                    // 2. 3D perspective converging vertical grid rays (bottom 44%)
                    let ray_count = 14i32;
                    for i in -ray_count..=ray_count {
                        let norm = i as f32 / ray_count as f32;
                        let top_x = cx_pt + norm * (w * 0.34);
                        let bot_x = cx_pt + norm * (w * 1.45);
                        let edge_fade = (1.0 - norm.abs() * 0.65).clamp(0.15, 1.0);
                        let mut pb = PathBuilder::stroke(px(1.0));
                        pb.move_to(point(px(top_x), px(horizon_y)));
                        pb.line_to(point(px(bot_x), px(y0 + h)));
                        if let Ok(path) = pb.build() {
                            window.paint_path(
                                path,
                                c(ACCENT).alpha(0.15 * edge_fade * alpha_scale),
                            );
                        }
                    }

                    // 3. Scrolling horizontal depth lines (exponential perspective spacing)
                    let h_lines = 10usize;
                    let scroll = (t * 0.35).fract();
                    for i in 0..h_lines {
                        let u = (i as f32 + scroll) / h_lines as f32;
                        let depth = u * u; // perspective acceleration toward viewer
                        let gy = horizon_y + depth * floor_h;
                        let line_alpha = (0.04 + 0.22 * depth) * alpha_scale;
                        let mut pb = PathBuilder::stroke(px(1.0 + depth * 0.6));
                        pb.move_to(point(px(x0), px(gy)));
                        pb.line_to(point(px(x0 + w), px(gy)));
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, c(ACCENT).alpha(line_alpha));
                        }
                    }

                    // 4. Symmetric left & right circuit traces with travelling neon pulses
                    let trace_alpha = 0.14 * alpha_scale;
                    for side in [-1.0f32, 1.0f32] {
                        let base_x = if side < 0.0 { x0 + 28.0 } else { x0 + w - 28.0 };
                        let dir = -side;
                        for lane in 0..3 {
                            let ly = y0 + h * (0.18 + lane as f32 * 0.13);
                            let mid_x = base_x + dir * (64.0 + lane as f32 * 24.0);
                            let end_x = mid_x + dir * 42.0;
                            let end_y = ly + 28.0;

                            let mut pb = PathBuilder::stroke(px(1.2));
                            pb.move_to(point(px(base_x), px(ly)));
                            pb.line_to(point(px(mid_x), px(ly)));
                            pb.line_to(point(px(end_x), px(end_y)));
                            if let Ok(path) = pb.build() {
                                window.paint_path(path, c(ACCENT).alpha(trace_alpha));
                            }

                            // Travelling pulse dot along the circuit trace
                            let p = (t * (0.28 + lane as f32 * 0.09) + lane as f32 * 0.33).fract();
                            let (px_pt, py_pt) = if p < 0.65 {
                                let k = p / 0.65;
                                (base_x + (mid_x - base_x) * k, ly)
                            } else {
                                let k = (p - 0.65) / 0.35;
                                (mid_x + (end_x - mid_x) * k, ly + (end_y - ly) * k)
                            };
                            let r = 2.6;
                            window.paint_quad(
                                fill(
                                    Bounds::new(
                                        point(px(px_pt - r), px(py_pt - r)),
                                        size(px(r * 2.0), px(r * 2.0)),
                                    ),
                                    c(ACCENT).alpha(0.65 * alpha_scale),
                                )
                                .corner_radii(px(r)),
                            );
                        }
                    }

                    // 5. Drifting glowing phosphor particles
                    for idx in 0..18usize {
                        let fi = idx as f32;
                        let px_norm = ((fi * 0.618034) + (t * 0.015 * ((idx % 3) as f32 + 0.5))).fract();
                        let py_norm = (1.0 - ((fi * 0.381966) + t * (0.04 + (idx % 4) as f32 * 0.015)).fract()).clamp(0.04, 0.94);
                        let p_x = x0 + px_norm * w;
                        let p_y = y0 + py_norm * h;
                        let r = 1.5 + (idx % 3) as f32 * 0.8;
                        let pulse = 0.45 + 0.55 * (t * 2.0 + fi).sin().abs();
                        window.paint_quad(
                            fill(
                                Bounds::new(
                                    point(px(p_x - r), px(p_y - r)),
                                    size(px(r * 2.0), px(r * 2.0)),
                                ),
                                c(ACCENT).alpha(0.32 * pulse * alpha_scale),
                            )
                            .corner_radii(px(r)),
                        );
                    }

                    // 6. Subtle sweeping horizontal scanline
                    let scan_y = y0 + ((t * 0.14).fract()) * h;
                    window.paint_quad(fill(
                        Bounds::new(point(px(x0), px(scan_y)), size(px(w), px(1.5))),
                        c(ACCENT).alpha(0.08 * alpha_scale),
                    ));
                },
            )
            .size_full(),
        )
        .into_any_element()
}

/// Snappy interruptible slide + fade entrance animation (185ms quint ease-out)
/// keyed by `id` so next/prev feels responsive and continuous.
pub fn animate_slide_in<T: Styled + AnimationExt + IntoElement + 'static>(
    el: T,
    id: impl Into<ElementId>,
    direction: i8, // 1 = from right, -1 = from left, 0 = vertical lift
) -> impl IntoElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(185)).with_easing(ease_out_quint()),
        move |this, delta| {
            let inv = 1.0 - delta;
            let opacity = 0.25 + 0.75 * delta;
            match direction {
                d if d > 0 => this.opacity(opacity).ml(px(inv * 22.0)),
                d if d < 0 => this.opacity(opacity).mr(px(inv * 22.0)),
                _ => this.opacity(opacity).mt(px(inv * 10.0)),
            }
        },
    )
}

/// Phase 1 of the physical 2-phase card flip (~110ms ease-in):
/// Folds the outgoing card face inward horizontally toward the spine without reflowing text
/// (the inner card content maintains fixed width inside the `overflow_hidden` shell).
/// Phase 1 of the physical 2-phase vertical card flip (~190ms smooth ease-in):
/// Folds the outgoing card face vertically toward the horizontal spine with subtle perspective pinch.
pub fn animate_flip_fold_out<T: Styled + AnimationExt + IntoElement + 'static>(
    el: T,
    id: impl Into<ElementId>,
) -> impl IntoElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(190)),
        |this, delta| {
            let ease_in = delta * delta;
            let v_inset = ease_in * 115.0;
            let h_pinch = ease_in * 18.0;
            this.my(px(v_inset))
                .mx(px(h_pinch))
                .opacity(1.0 - 0.85 * ease_in)
                .border_color(c(ACCENT))
        },
    )
}

/// Phase 2 of the physical 2-phase vertical card flip (~240ms ease-out quint):
/// Unfolds the incoming card face smoothly from the horizontal spine back to full height.
pub fn animate_flip_unfold_in<T: Styled + AnimationExt + IntoElement + 'static>(
    el: T,
    id: impl Into<ElementId>,
) -> impl IntoElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(240)).with_easing(ease_out_quint()),
        |this, delta| {
            let inv = 1.0 - delta;
            let v_inset = inv * 115.0;
            let h_pinch = inv * 18.0;
            this.my(px(v_inset))
                .mx(px(h_pinch))
                .opacity(0.15 + 0.85 * delta)
        },
    )
}

/// Tactile MCQ correct answer feedback (~200ms): emerald border glow + subtle lift settle.
pub fn animate_mcq_correct<T: Styled + AnimationExt + IntoElement + 'static>(
    el: T,
    id: impl Into<ElementId>,
) -> impl IntoElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(200)).with_easing(ease_out_quint()),
        |this, delta| {
            let pulse = (1.0 - delta) * 2.5;
            this.shadow(mcq_correct_glow_shadow())
                .mt(px(-pulse))
                .mb(px(pulse))
        },
    )
}

/// Tactile MCQ wrong answer feedback (~220ms): damped horizontal shake + crimson glow flash.
/// Uses balanced `ml`/`mr` so card width and siblings stay rock-steady.
pub fn animate_mcq_wrong_shake<T: Styled + AnimationExt + IntoElement + 'static>(
    el: T,
    id: impl Into<ElementId>,
) -> impl IntoElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(220)),
        |this, delta| {
            let damping = 1.0 - delta;
            let offset = (delta * TAU * 2.5).sin() * damping * 7.5;
            this.ml(px(offset))
                .mr(px(-offset))
                .shadow(mcq_wrong_glow_shadow())
        },
    )
}

/// Crisp pop-in animation for check / X feedback badges (~180ms).
pub fn animate_badge_pop<T: Styled + AnimationExt + IntoElement + 'static>(
    el: T,
    id: impl Into<ElementId>,
) -> impl IntoElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
        |this, delta| {
            let inv = 1.0 - delta;
            this.opacity(0.2 + 0.8 * delta).mr(px(inv * 6.0))
        },
    )
}

/// Shared `WindowOptions` for ECEngine windows (main app & floating Test Paper View).
///
/// Uses `gpui_component::TitleBar::window_options()` so Windows/macOS/Linux render a
/// draggable client-side titlebar with native min/max/close controls and Snap Layouts.
/// On Linux we request `WindowDecorations::Client` so floating DEs (GNOME/KDE/XFCE)
/// don't stack a duplicate server-side titlebar while Hyprland/tiling WMs stay borderless.
pub fn app_window_options(
    title: impl Into<SharedString>,
    bounds: Bounds<Pixels>,
    min_size: Size<Pixels>,
    kind: WindowKind,
) -> WindowOptions {
    let mut opts = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        kind,
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(title.into()),
            ..gpui_component::TitleBar::title_bar_options()
        }),
        window_min_size: Some(min_size),
        app_id: Some("ecengine".into()),
        ..gpui_component::TitleBar::window_options()
    };
    #[cfg(target_os = "linux")]
    {
        opts.window_decorations = Some(gpui::WindowDecorations::Client);
    }
    opts
}

/// Returns whether the custom app titlebar should be shown right now.
///
/// Always hidden in fullscreen (`F11`), and respects `window_controls_mode`:
/// - `"show"` → always show
/// - `"hide"` → always hide
/// - `"auto"` (default) → hide on Hyprland & other tiling WMs, show on Windows/macOS/DEs
pub fn should_show_titlebar(services: &AppServices, window: &Window) -> bool {
    if window.is_fullscreen() {
        return false;
    }
    let pub_cfg = services.config.get_public_settings();
    match pub_cfg.window_controls_mode.as_str() {
        "show" => true,
        "hide" => false,
        _ => !pub_cfg.window_controls_auto_hide,
    }
}

/// Cross-platform window keyboard shortcuts:
/// - `F11` → toggle fullscreen (auto-hides custom titlebar)
/// - `Alt+Enter` → toggle maximize / restore
pub fn handle_window_shortcuts(event: &KeyDownEvent, window: &mut Window) -> bool {
    let key = event.keystroke.key.as_str();
    let mods = event.keystroke.modifiers;
    if !mods.control && !mods.alt && !mods.platform && key.eq_ignore_ascii_case("f11") {
        window.toggle_fullscreen();
        return true;
    }
    if mods.alt && !mods.control && !mods.platform && key.eq_ignore_ascii_case("enter") {
        window.zoom_window();
        return true;
    }
    false
}

/// Renders ECEngine's custom dark titlebar with centered logo + `ECEngine · <subtitle>`,
/// drag-to-move, double-click maximize, Windows 11 Snap Layouts, and min/max/close buttons.
pub fn render_app_titlebar(subtitle: Option<&str>) -> gpui_component::TitleBar {
    let mut title_row = div()
        .flex_1()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .child(
            img(APP_LOGO_PATH)
                .size(px(16.0))
                .object_fit(ObjectFit::Contain),
        )
        .child(
            div()
                .flex()
                .items_center()
                .font_family(font_display())
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .child(div().text_color(c(ACCENT)).child("ECE"))
                .child(div().text_color(c(TEXT_WHITE)).child("ngine")),
        );

    if let Some(sub) = subtitle.filter(|s| !s.trim().is_empty()) {
        title_row = title_row
            .child(div().text_size(px(12.0)).text_color(c(TEXT_MUTED)).child("·"))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(TEXT_PRIMARY))
                    .child(SharedString::from(sub.to_string())),
            );
    }

    gpui_component::TitleBar::new()
        .bg(c(BG_SURFACE))
        .border_b_1()
        .border_color(c(BORDER_SUBTLE))
        .text_color(c(TEXT_SECONDARY))
        .child(title_row)
}

/// Extension trait providing isolated vertical scrolling for nested cards, panels, and lists.
///
/// Mirrors `gpui-component`'s `.overflow_y_scrollbar()` layout and themed scrollbar while
/// stopping `ScrollEvent` propagation on the outer wrapper whenever the inner content actually
/// overflows (`max_offset().y.abs() > 0.5px`). Hovering inside a scrollable card or pill locks
/// mouse-wheel scrolling strictly to that area — even at the top/bottom boundary — and lets the
/// outer page scroll normally once the pointer leaves (or when the panel doesn't overflow).
pub trait IsolatedScrollExt: InteractiveElement + Styled + ParentElement + Element + Sized {
    #[track_caller]
    fn overflow_y_scrollbar_isolated(self) -> IsolatedScrollY<Self> {
        IsolatedScrollY {
            id: ElementId::CodeLocation(*Location::caller()),
            element: self,
        }
    }
}

impl IsolatedScrollExt for Div {}
impl<E> IsolatedScrollExt for Stateful<E>
where
    E: ParentElement + Styled + Element,
    Self: InteractiveElement,
{
}

/// Drop-in isolated vertical scroll wrapper returned by [`IsolatedScrollExt::overflow_y_scrollbar_isolated`].
#[derive(IntoElement)]
pub struct IsolatedScrollY<E: InteractiveElement + Styled + ParentElement + Element> {
    id: ElementId,
    element: E,
}

impl<E> IsolatedScrollY<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    #[allow(dead_code)]
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

impl<E> Styled for IsolatedScrollY<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn style(&mut self) -> &mut StyleRefinement {
        self.element.style()
    }
}

impl<E> ParentElement for IsolatedScrollY<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.element.extend(elements)
    }
}

impl<E> InteractiveElement for IsolatedScrollY<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn interactivity(&mut self) -> &mut gpui::Interactivity {
        self.element.interactivity()
    }

    fn track_focus(mut self, focus: &gpui::FocusHandle) -> Self {
        self.element = self.element.track_focus(focus);
        self
    }
}

impl<E> RenderOnce for IsolatedScrollY<E>
where
    E: InteractiveElement + Styled + ParentElement + Element + 'static,
{
    fn render(mut self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let scroll_handle = window
            .use_keyed_state(self.id.clone(), cx, |_, _| ScrollHandle::default())
            .read(cx)
            .clone();

        let root_style = {
            let style = self.element.style();
            StyleRefinement {
                size: style.size.clone(),
                min_size: style.min_size.clone(),
                max_size: style.max_size.clone(),
                flex_grow: style.flex_grow,
                flex_shrink: style.flex_shrink,
                flex_basis: style.flex_basis,
                align_self: style.align_self,
                overflow: PointRefinement {
                    x: None,
                    y: Some(Overflow::Hidden),
                },
                ..Default::default()
            }
        };

        // Keep max_height on the outer wrapper so inner content can actually overflow & scroll.
        self.element.style().max_size.height = None;

        let root_id = self.id.clone();
        let area_id = (self.id.clone(), "isolated-area");
        let content_id = (self.id.clone(), "isolated-content");

        let content = self
            .element
            .id(content_id)
            .flex_none()
            .h_auto()
            .min_h_full();

        let scroll_area = div()
            .id(area_id)
            .size_full()
            .flex()
            .flex_col()
            .track_scroll(&scroll_handle)
            .overflow_y_scroll()
            .lock_scroll_axis()
            .child(content);

        let handle_for_lock = scroll_handle.clone();
        let mut wrapper = div()
            .id(root_id)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .on_scroll(move |_, _, cx| {
                if handle_for_lock.max_offset().y.abs() > px(0.5) {
                    cx.stop_propagation();
                }
            })
            .child(scroll_area)
            .vertical_scrollbar(&scroll_handle);
        wrapper.style().refine(&root_style);
        wrapper
    }
}
