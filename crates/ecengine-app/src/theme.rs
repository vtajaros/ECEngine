//! Exact original ECEngine Electron dark color tokens & GPUI theme integration.
//!
//! Ported 1:1 from `tailwind.config.ts`, `src/lib/subjectColors.ts`,
//! `src/pages/LooksFamStudy.tsx`, `FlashCard.tsx`, and `MCQCard.tsx`.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{point, px, rgba, App, BoxShadow, Hsla};
use gpui_component::theme::{Theme, ThemeMode};

// ── Surfaces (Exact Electron Tokens) ─────────────────────────────────────────

pub const BG_CANVAS: u32 = 0x0D0D0D_FF; // #0D0D0D engine-black
pub const BG_SIDEBAR: u32 = 0x0D0D0D_FF; // #0D0D0D
pub const BG_SURFACE: u32 = 0x1A1A1A_FF; // #1A1A1A primary card surface
pub const BG_SURFACE_ALT: u32 = 0x161616_FF; // #161616 secondary/nested surface
pub const BG_BUTTON_DARK: u32 = 0x111111_FF; // #111111 dark button surface
pub const BG_SURFACE_HOVER: u32 = 0x222222_FF; // #222222 hover surface

// ── Borders ──────────────────────────────────────────────────────────────────

pub const BORDER_SUBTLE: u32 = 0x222222_FF; // #222222 border-base
pub const BORDER_DEFAULT: u32 = 0x333333_FF; // #333333 card & button border
pub const BORDER_STRONG: u32 = 0x555555_FF; // #555555 hover neutral border
pub const BORDER_ACCENT: u32 = 0x00FF41_4D; // rgba(0,255,65,0.30) engine-border

// ── Text ─────────────────────────────────────────────────────────────────────

pub const TEXT_PRIMARY: u32 = 0xE8E8E8_FF; // #E8E8E8
pub const TEXT_SECONDARY: u32 = 0xB4B4B4_FF; // #B4B4B4
pub const TEXT_MUTED: u32 = 0x888888_FF; // #888888
pub const TEXT_ON_LIGHT: u32 = 0x0D0D0D_FF; // #0D0D0D on #00FF41 / #F59E0B / #22C55E
pub const TEXT_WHITE: u32 = 0xFFFFFF_FF; // #FFFFFF on #3B82F6 / #EF4444

// ── Primary Accent (#00FF41) ─────────────────────────────────────────────────

pub const ACCENT: u32 = 0x00FF41_FF; // #00FF41 phosphor green
pub const ACCENT_TINT: u32 = 0x00FF41_1A; // rgba(0,255,65,0.10)
pub const ACCENT_TINT_HOVER: u32 = 0x00FF41_29; // rgba(0,255,65,0.16)

// ── Semantic Action Colors ───────────────────────────────────────────────────

/// SM-2 `Again` / Wrong / Delete (`#FF3333`).
pub const DANGER: u32 = 0xFF3333_FF;
pub const DANGER_TINT: u32 = 0xFF3333_1A;
pub const DANGER_TINT_HOVER: u32 = 0xFF3333_2E;
pub const DANGER_BORDER: u32 = 0xFF3333_88;

/// Opaque dark-tinted MCQ feedback surfaces (prevents GPUI BoxShadow bleed-through!).
pub const MCQ_CORRECT_BG: u32 = 0x111C14_FF;
pub const MCQ_WRONG_BG: u32 = 0x1E1112_FF;

/// SM-2 `Hard` / Warning (`#FFB800`).
pub const WARN: u32 = 0xFFB800_FF;

/// SM-2 `Easy` / AI & Solution Explanation left-accent (`#00BFFF`).
pub const INFO: u32 = 0x00BFFF_FF;
pub const INFO_TINT: u32 = 0x00BFFF_1A;
pub const INFO_BORDER: u32 = 0x00BFFF_88;

// ── Exact Subject Colors (`src/lib/subjectColors.ts`) ────────────────────────

pub const SUBJ_MATH: u32 = 0xF59E0B_FF; // #F59E0B amber
pub const SUBJ_MATH_BG: u32 = 0xF59E0B_1A;
pub const SUBJ_MATH_BORDER: u32 = 0xF59E0B_44;

pub const SUBJ_GEAS: u32 = 0x3B82F6_FF; // #3B82F6 blue
pub const SUBJ_GEAS_BG: u32 = 0x3B82F6_1A;
pub const SUBJ_GEAS_BORDER: u32 = 0x3B82F6_44;

pub const SUBJ_ELECS: u32 = 0xEF4444_FF; // #EF4444 red
pub const SUBJ_ELECS_BG: u32 = 0xEF4444_1A;
pub const SUBJ_ELECS_BORDER: u32 = 0xEF4444_44;

pub const SUBJ_EST: u32 = 0x22C55E_FF; // #22C55E green
pub const SUBJ_EST_BG: u32 = 0x22C55E_1A;
pub const SUBJ_EST_BORDER: u32 = 0x22C55E_44;

pub const SUBJ_ECT: u32 = 0x06B6D4_FF; // #06B6D4 cyan

pub const FONT_DISPLAY: &str = "Orbitron";
pub const FONT_UI: &str = "Rajdhani";
pub const FONT_MONO: &str = "JetBrains Mono";
pub const FONT_MATH: &str = "NewComputerModern";
pub const FONT_MATH_SYM: &str = "NewComputerModern Math";
pub const FONT_SYSTEM: &str = "sans-serif";

static USE_ELECTRON_FONTS: AtomicBool = AtomicBool::new(true);

pub fn set_use_electron_fonts(enabled: bool) {
    USE_ELECTRON_FONTS.store(enabled, Ordering::Relaxed);
}

pub fn use_electron_fonts() -> bool {
    USE_ELECTRON_FONTS.load(Ordering::Relaxed)
}

#[inline]
pub fn font_display() -> &'static str {
    if use_electron_fonts() {
        FONT_DISPLAY
    } else {
        FONT_SYSTEM
    }
}

#[inline]
pub fn font_ui() -> &'static str {
    if use_electron_fonts() {
        FONT_UI
    } else {
        FONT_SYSTEM
    }
}

#[inline]
pub fn c(hex_rgba: u32) -> Hsla {
    rgba(hex_rgba).into()
}

/// Converts a 24-bit `0xRRGGBB` color (e.g., from `AppConfig::subject_color_rgb`) to opaque `Hsla`.
#[inline]
pub fn c_rgb(hex_rgb: u32) -> Hsla {
    rgba(((hex_rgb & 0x00FF_FFFF) << 8) | 0xFF).into()
}

/// Subject badge colors `(fg, bg, border)` matching `getSubjectBadgeClasses`.
pub fn subject_badge_colors(code: &str) -> (Hsla, Hsla, Hsla) {
    match code {
        "MATH" => (c(SUBJ_MATH), c(SUBJ_MATH_BG), c(SUBJ_MATH_BORDER)),
        "GEAS" => (c(SUBJ_GEAS), c(SUBJ_GEAS_BG), c(SUBJ_GEAS_BORDER)),
        "ELECS" => (c(SUBJ_ELECS), c(SUBJ_ELECS_BG), c(SUBJ_ELECS_BORDER)),
        "EST" => (c(SUBJ_EST), c(SUBJ_EST_BG), c(SUBJ_EST_BORDER)),
        "ECT" => (c(0x06B6D4_FF), c(0x06B6D4_20), c(0x06B6D4_66)),
        _ => (c(ACCENT), c(ACCENT_TINT), c(BORDER_ACCENT)),
    }
}

/// Active subject filter pill colors `(bg, fg, border, glow_shadow)` matching `getSubjectFilterClasses`.
/// Flat Electron deck-tag style for active subject filter pills (tinted bg, subtle border,
/// crisp colored text, zero glow/shadow) for any 24-bit `0xRRGGBB` accent color.
pub fn subject_filter_active_colors_rgb(rgb: u32) -> (Hsla, Hsla, Hsla, Vec<BoxShadow>) {
    let rgb_shift = (rgb & 0x00FF_FFFF) << 8;
    let bg = rgba(rgb_shift | 0x20).into();
    let fg = rgba(rgb_shift | 0xFF).into();
    let border = rgba(rgb_shift | 0x66).into();
    (bg, fg, border, Vec::new())
}

pub fn subject_filter_active_colors(code: &str) -> (Hsla, Hsla, Hsla, Vec<BoxShadow>) {
    let rgb = match code {
        "MATH" => 0xF59E0B,
        "GEAS" => 0x3B82F6,
        "ELECS" => 0xEF4444,
        "EST" => 0x22C55E,
        "ECT" => 0x06B6D4,
        _ => 0x00FF41,
    };
    subject_filter_active_colors_rgb(rgb)
}

/// Elevated study card drop shadow for depth on `#0D0D0D` canvas.
pub fn card_shadows() -> Vec<BoxShadow> {
    vec![
        BoxShadow {
            color: rgba(0x000000_70).into(),
            offset: point(px(0.0), px(12.0)),
            blur_radius: px(28.0),
            spread_radius: px(-4.0),
            inset: false,
        },
        BoxShadow {
            color: rgba(0x00FF41_14).into(),
            offset: point(px(0.0), px(0.0)),
            blur_radius: px(12.0),
            spread_radius: px(0.0),
            inset: false,
        },
    ]
}

/// Signature `#00FF41` glow for active progress bars, indicators, and correct answers.
pub fn accent_glow_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(0x00FF41_55).into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(10.0),
        spread_radius: px(0.0),
        inset: false,
    }]
}

/// Subtle `#FF3333` crimson glow for wrong MCQ selection feedback.
pub fn danger_glow_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(0xFF3333_40).into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(12.0),
        spread_radius: px(0.0),
        inset: false,
    }]
}

/// Crisp outer border glow for revealed correct MCQ choices (paired with opaque `MCQ_CORRECT_BG`).
pub fn mcq_correct_glow_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(0x00FF41_33).into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(14.0),
        spread_radius: px(0.0),
        inset: false,
    }]
}

/// Crisp outer border glow for revealed wrong MCQ choices (paired with opaque `MCQ_WRONG_BG`).
pub fn mcq_wrong_glow_shadow() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(0xFF3333_33).into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(14.0),
        spread_radius: px(0.0),
        inset: false,
    }]
}

pub fn subtle_card_shadows() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(0x000000_55).into(),
        offset: point(px(0.0), px(4.0)),
        blur_radius: px(14.0),
        spread_radius: px(-2.0),
        inset: false,
    }]
}

/// Configures `gpui-component`'s dark theme so native Inputs, Textareas, and
/// scrollbars match ECEngine's exact `#0D0D0D` / `#1A1A1A` / `#00FF41` palette.
pub fn apply_theme(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    let theme = Theme::global_mut(cx);
    theme.colors.background = c(BG_BUTTON_DARK);
    theme.colors.foreground = c(TEXT_PRIMARY);
    theme.colors.title_bar = c(BG_SURFACE);
    theme.colors.title_bar_border = c(BORDER_SUBTLE);
    theme.colors.border = c(BORDER_DEFAULT);
    theme.colors.input = c(BORDER_DEFAULT);
    theme.colors.ring = c(ACCENT);
    theme.colors.primary = c(ACCENT);
    theme.colors.primary_foreground = c(TEXT_ON_LIGHT);
    theme.colors.secondary = c(BG_SURFACE_ALT);
    theme.colors.secondary_foreground = c(TEXT_PRIMARY);
    theme.colors.muted = c(BG_SURFACE_ALT);
    theme.colors.muted_foreground = c(TEXT_MUTED);
    theme.colors.accent = c(ACCENT_TINT);
    theme.colors.accent_foreground = c(ACCENT);
    theme.colors.caret = c(ACCENT);
    theme.colors.selection = rgba(0x00FF41_38).into();
    theme.colors.scrollbar = rgba(0x000000_00).into();
    theme.colors.scrollbar_thumb = rgba(0xFFFFFF_22).into();
    theme.colors.scrollbar_thumb_hover = rgba(0x00FF41_66).into();
    theme.radius = px(8.0);
    theme.radius_lg = px(12.0);
    apply_font_preset(cx, use_electron_fonts());
}

/// Applies the selected font preset (`Electron Stack`: Rajdhani/Orbitron/JetBrains Mono
/// vs `System Default`) to `gpui-component`'s global theme.
pub fn apply_font_preset(cx: &mut App, electron_fonts: bool) {
    set_use_electron_fonts(electron_fonts);
    let theme = Theme::global_mut(cx);
    theme.font_family = if electron_fonts {
        FONT_UI.into()
    } else {
        FONT_SYSTEM.into()
    };
    theme.mono_font_family = FONT_MONO.into();
}
