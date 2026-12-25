//! Reusable high-craft GPUI UI primitives for ECEngine (exact Electron palette).

use std::f32::consts::TAU;
use std::path::PathBuf;
use std::time::Duration;

use ecengine_core::images::read_image_dimensions;
use ecengine_core::math::{format_rich_text, is_pure_math, latex_to_svg_measured, parse_rich_spans, RichSpan};
use gpui::{
    div, ease_out_quint, img, linear_color_stop, linear_gradient, prelude::FluentBuilder, px,
    relative, rgba, svg, Animation, AnimationExt, AnyElement, ClickEvent, Div, ElementId,
    FontStyle, FontWeight, HighlightStyle, Hsla, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage, StyledText,
    Window,
};

use crate::theme::{
    accent_glow_shadow, c, mcq_correct_glow_shadow, mcq_wrong_glow_shadow, subject_badge_colors,
    subject_filter_active_colors, ACCENT, ACCENT_TINT, ACCENT_TINT_HOVER, BG_BUTTON_DARK,
    BG_SURFACE, BG_SURFACE_ALT, BG_SURFACE_HOVER, BORDER_ACCENT, BORDER_DEFAULT, BORDER_STRONG,
    BORDER_SUBTLE, DANGER, DANGER_BORDER, DANGER_TINT, DANGER_TINT_HOVER, FONT_MONO, TEXT_MUTED,
    TEXT_ON_LIGHT, TEXT_PRIMARY,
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
    is_active: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let label = code.to_string();
    if is_active {
        let (bg, fg, border, glow) = subject_filter_active_colors(code);
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(7.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .shadow(glow)
            .text_xs()
            .font_family(FONT_MONO)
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
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(7.0))
            .bg(rgba(0x000000_00))
            .border_1()
            .border_color(rgba(0x000000_00))
            .text_xs()
            .font_family(FONT_MONO)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(TEXT_MUTED))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|s| s.bg(c(BG_SURFACE)).text_color(c(TEXT_PRIMARY)))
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
        .px(px(7.0))
        .py(px(2.5))
        .rounded(px(5.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(10.5))
        .font_family(FONT_MONO)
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

/// Renders a LaTeX formula as a transparent Computer Modern SVG via Typst + MiTeX.
/// Zero black box, zero duplicate plain text, auto-scaled cleanly to fit max width.
pub fn typst_math_view(
    latex: &str,
    font_size_pt: f32,
    max_width: f32,
    hex_color: &str,
) -> AnyElement {
    let rendered = latex_to_svg_measured(latex, font_size_pt, hex_color);
    let scale = if rendered.width > max_width && rendered.width > 1.0 {
        max_width / rendered.width
    } else {
        1.0
    };
    let w = (rendered.width * scale).max(20.0);
    let h = (rendered.height * scale).max(18.0);

    div()
        .flex()
        .items_center()
        .justify_center()
        .py(px(6.0))
        .overflow_hidden()
        .child(
            svg()
                .data(&rendered.svg)
                .w(px(w))
                .h(px(h))
                .text_color(c(TEXT_PRIMARY)),
        )
        .into_any_element()
}

/// Renders multiline notes, derivations, and AI explanations using native GPUI `StyledText`
/// so paragraphs wrap cleanly inside their container with zero right-edge overflow.
pub fn rich_text_block(text: &str, size_px: f32, base_color: Hsla) -> AnyElement {
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w_full()
        .min_w_0();

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            col = col.child(div().h(px(4.0)));
            continue;
        }
        let spans = parse_rich_spans(trimmed);
        let mut full = String::new();
        let mut highlights = Vec::new();

        for span in spans {
            let start = full.len();
            match span {
                RichSpan::Plain(s) => {
                    full.push_str(&s);
                }
                RichSpan::Bold(s) => {
                    full.push_str(&s);
                    let end = full.len();
                    if end > start {
                        highlights.push((
                            start..end,
                            HighlightStyle {
                                color: Some(c(TEXT_PRIMARY)),
                                font_weight: Some(FontWeight::SEMIBOLD),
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
            }
        }

        let styled = if highlights.is_empty() {
            StyledText::new(full)
        } else {
            StyledText::new(full).with_highlights(highlights)
        };

        col = col.child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(size_px))
                .line_height(relative(1.55))
                .text_color(base_color)
                .child(styled),
        );
    }

    col.into_any_element()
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
pub fn animate_flip_fold_out<T: Styled + AnimationExt + IntoElement + 'static>(
    el: T,
    id: impl Into<ElementId>,
) -> impl IntoElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(110)),
        |this, delta| {
            let ease_in = delta * delta;
            let inset = ease_in * 280.0;
            this.mx(px(inset))
                .opacity(1.0 - 0.72 * ease_in)
                .border_color(c(ACCENT))
        },
    )
}

/// Phase 2 of the physical 2-phase card flip (~130ms ease-out quint):
/// Unfolds the incoming card face smoothly from the folded spine back to full width.
pub fn animate_flip_unfold_in<T: Styled + AnimationExt + IntoElement + 'static>(
    el: T,
    id: impl Into<ElementId>,
) -> impl IntoElement {
    el.with_animation(
        id,
        Animation::new(Duration::from_millis(130)).with_easing(ease_out_quint()),
        |this, delta| {
            let inv = 1.0 - delta;
            let inset = inv * 280.0;
            this.mx(px(inset)).opacity(0.28 + 0.72 * delta)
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
