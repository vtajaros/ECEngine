//! Pure-Rust GPUI EELE Table of Specifications (ToS) Browser & Weighted Study Checklist.
//!
//! Mirrors Electron's `TableOfContents.tsx` and `TOSChecklist.tsx` / `TOSTracker.tsx`
//! using `ecengine_core::tos` (10% Review, 20% Refresher, 70% Self-Review) and persisted
//! directly in `ui_state.json`.

use std::collections::{HashMap, HashSet};

use ecengine_core::tos::{
    checklist_key, overall_weighted_progress, subject_weighted_progress, tos_exam_specs,
    total_subtopic_count, weighted_checklist_progress, TosDifficulty, TosSubject, TosSubjectSpec,
    TosTopic, TosTopicSpec, TOS_DATA,
};
use gpui::{
    div, prelude::FluentBuilder, px, relative, rgba, AppContext, Context, ElementId, Entity,
    FontWeight, HighlightStyle, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledText, Window,
};
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement;

use crate::app::EcEngineApp;
use crate::components::{icon, lab_button, subject_badge, BtnVariant};
use crate::theme::{
    accent_glow_shadow, c, font_display, font_ui, subject_badge_colors, subtle_card_shadows,
    ACCENT, ACCENT_TINT, BG_BUTTON_DARK, BG_SURFACE, BG_SURFACE_ALT, BG_SURFACE_HOVER,
    BORDER_ACCENT, BORDER_DEFAULT, BORDER_STRONG, BORDER_SUBTLE, FONT_MONO, SUBJ_ELECS,
    SUBJ_EST, SUBJ_MATH, TEXT_MUTED, TEXT_ON_LIGHT, TEXT_PRIMARY, TEXT_SECONDARY,
};

const SUBJECT_CODES: &[&str] = &["MATH", "ELECS", "GEAS", "EST"];

const WEIGHT_REVIEW: u8 = 10;
const WEIGHT_REFRESHER: u8 = 20;
const WEIGHT_SELF_REVIEW: u8 = 70;

const DIFF_EASY: u32 = 0x22C55E_FF;
const DIFF_EASY_BG: u32 = 0x22C55E_22;
const DIFF_EASY_BORDER: u32 = 0x22C55E_66;

const DIFF_MOD: u32 = 0xF59E0B_FF;
const DIFF_MOD_BG: u32 = 0xF59E0B_22;
const DIFF_MOD_BORDER: u32 = 0xF59E0B_66;

const DIFF_HARD: u32 = 0xEF4444_FF;
const DIFF_HARD_BG: u32 = 0xEF4444_22;
const DIFF_HARD_BORDER: u32 = 0xEF4444_66;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecklistFilter {
    All,
    Incomplete,
    Completed,
}

pub struct TosState {
    pub search_input: Entity<InputState>,
    pub subject_filter: Option<&'static str>,
    pub checklist_filter: ChecklistFilter,
    pub expanded_topics: HashSet<&'static str>,
    pub expanded_subjects: HashSet<String>,
    pub expanded_tos_topics: HashSet<String>,
    pub reset_armed: bool,
}

impl TosState {
    pub fn new(window: &mut Window, cx: &mut Context<EcEngineApp>) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search subjects, topics, or subtopics...")
        });
        let expanded_topics = all_topic_ids();
        let expanded_subjects = HashSet::new();
        let expanded_tos_topics = HashSet::new();
        Self {
            search_input,
            subject_filter: Some("MATH"),
            checklist_filter: ChecklistFilter::All,
            expanded_topics,
            expanded_subjects,
            expanded_tos_topics,
            reset_armed: false,
        }
    }
}

fn highlight_search_text(text: &str, query_lower: &str) -> StyledText {
    if query_lower.is_empty() {
        return StyledText::new(text.to_string());
    }
    let lower = text.to_lowercase();
    let mut highlights = Vec::new();
    let mut start = 0usize;
    while let Some(pos) = lower[start..].find(query_lower) {
        let abs = start + pos;
        let end = abs + query_lower.len();
        if end <= text.len() && text.is_char_boundary(abs) && text.is_char_boundary(end) {
            highlights.push((
                abs..end,
                HighlightStyle {
                    color: Some(c(ACCENT)),
                    background_color: Some(c(ACCENT_TINT)),
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            ));
        }
        start = abs + query_lower.len().max(1);
    }
    if highlights.is_empty() {
        StyledText::new(text.to_string())
    } else {
        StyledText::new(text.to_string()).with_highlights(highlights)
    }
}

fn all_topic_ids() -> HashSet<&'static str> {
    TOS_DATA
        .iter()
        .flat_map(|s| s.topics.iter())
        .map(|t| t.id)
        .collect()
}

fn all_spec_subject_codes() -> HashSet<String> {
    tos_exam_specs().iter().map(|s| s.code.clone()).collect()
}

fn all_spec_topic_ids() -> HashSet<String> {
    tos_exam_specs()
        .iter()
        .flat_map(|s| s.topics.iter())
        .map(|t| t.id.clone())
        .collect()
}

fn find_tos_topic(topic_id: &str) -> Option<&'static TosTopic> {
    TOS_DATA
        .iter()
        .flat_map(|s| s.topics.iter())
        .find(|t| t.id == topic_id)
}

fn diff_badge(label: String, fg: u32, bg: u32, border: u32) -> impl IntoElement {
    div()
        .px(px(6.0))
        .py(px(1.5))
        .rounded(px(4.0))
        .bg(rgba(bg))
        .border_1()
        .border_color(rgba(border))
        .text_size(px(10.0))
        .font_family(FONT_MONO)
        .font_weight(FontWeight::BOLD)
        .text_color(c(fg))
        .flex_shrink_0()
        .child(label)
}

fn diff_badges(diff: TosDifficulty) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(4.0))
        .flex_shrink_0()
        .when(diff.easy > 0, |this| {
            this.child(diff_badge(
                format!("E{}", diff.easy),
                DIFF_EASY,
                DIFF_EASY_BG,
                DIFF_EASY_BORDER,
            ))
        })
        .when(diff.moderate > 0, |this| {
            this.child(diff_badge(
                format!("M{}", diff.moderate),
                DIFF_MOD,
                DIFF_MOD_BG,
                DIFF_MOD_BORDER,
            ))
        })
        .when(diff.difficult > 0, |this| {
            this.child(diff_badge(
                format!("D{}", diff.difficult),
                DIFF_HARD,
                DIFF_HARD_BG,
                DIFF_HARD_BORDER,
            ))
        })
}

fn diff_bar(diff: TosDifficulty, width_px: f32) -> impl IntoElement {
    let total = diff.total();
    let total_f = total.max(1) as f32;
    let easy_frac = diff.easy as f32 / total_f;
    let mod_frac = diff.moderate as f32 / total_f;
    let hard_frac = diff.difficult as f32 / total_f;

    div()
        .w(px(width_px))
        .h(px(7.0))
        .rounded_full()
        .bg(c(BG_BUTTON_DARK))
        .border_1()
        .border_color(c(BORDER_SUBTLE))
        .overflow_hidden()
        .flex()
        .flex_row()
        .flex_shrink_0()
        .when(total > 0 && diff.easy > 0, |this| {
            this.child(div().h_full().w(relative(easy_frac)).bg(c(DIFF_EASY)))
        })
        .when(total > 0 && diff.moderate > 0, |this| {
            this.child(div().h_full().w(relative(mod_frac)).bg(c(DIFF_MOD)))
        })
        .when(total > 0 && diff.difficult > 0, |this| {
            this.child(div().h_full().w(relative(hard_frac)).bg(c(DIFF_HARD)))
        })
}

fn diff_summary_line(diff: TosDifficulty, leading_items: Option<u16>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .flex_wrap()
        .text_xs()
        .font_family(FONT_MONO)
        .when_some(leading_items, |this, items| {
            this.child(
                div()
                    .text_color(c(TEXT_SECONDARY))
                    .child(format!("{items} items")),
            )
            .child(div().text_color(c(TEXT_MUTED)).child("·"))
        })
        .child(
            div()
                .text_color(c(DIFF_EASY))
                .child(format!("Easy {}", diff.easy)),
        )
        .child(div().text_color(c(TEXT_MUTED)).child("·"))
        .child(
            div()
                .text_color(c(DIFF_MOD))
                .child(format!("Moderate {}", diff.moderate)),
        )
        .child(div().text_color(c(TEXT_MUTED)).child("·"))
        .child(
            div()
                .text_color(c(DIFF_HARD))
                .child(format!("Difficult {}", diff.difficult)),
        )
}

fn spec_subject_matches(spec: &TosSubjectSpec, ql: &str) -> bool {
    spec.code.to_lowercase().contains(ql) || spec.label.to_lowercase().contains(ql)
}

fn spec_topic_header_matches(topic: &TosTopicSpec, ql: &str) -> bool {
    topic.id.to_lowercase().contains(ql) || topic.name.to_lowercase().contains(ql)
}

fn pct_color(pct: f64) -> Hsla {
    if pct >= 80.0 {
        c(ACCENT)
    } else if pct >= 50.0 {
        c(SUBJ_EST)
    } else if pct >= 25.0 {
        c(SUBJ_MATH)
    } else if pct > 0.0 {
        c(SUBJ_ELECS)
    } else {
        c(TEXT_MUTED)
    }
}

fn pct_bg_and_border(pct: f64) -> (Hsla, Hsla) {
    if pct >= 80.0 {
        (rgba(0x00FF41_1A).into(), rgba(0x00FF41_55).into())
    } else if pct >= 50.0 {
        (rgba(0x22C55E_1A).into(), rgba(0x22C55E_55).into())
    } else if pct >= 25.0 {
        (rgba(0xF59E0B_1A).into(), rgba(0xF59E0B_55).into())
    } else if pct > 0.0 {
        (rgba(0xEF4444_1A).into(), rgba(0xEF4444_55).into())
    } else {
        (c(BG_SURFACE_ALT), c(BORDER_SUBTLE))
    }
}

fn is_subtopic_complete(
    key: &str,
    reviewed: &HashMap<String, bool>,
    refresher: &HashMap<String, bool>,
    self_review: &HashMap<String, bool>,
) -> bool {
    reviewed.get(key).copied().unwrap_or(false)
        && refresher.get(key).copied().unwrap_or(false)
        && self_review.get(key).copied().unwrap_or(false)
}

fn subtopic_weighted_pct(
    key: &str,
    reviewed: &HashMap<String, bool>,
    refresher: &HashMap<String, bool>,
    self_review: &HashMap<String, bool>,
) -> u32 {
    let mut pct = 0;
    if reviewed.get(key).copied().unwrap_or(false) {
        pct += WEIGHT_REVIEW as u32;
    }
    if refresher.get(key).copied().unwrap_or(false) {
        pct += WEIGHT_REFRESHER as u32;
    }
    if self_review.get(key).copied().unwrap_or(false) {
        pct += WEIGHT_SELF_REVIEW as u32;
    }
    pct
}

fn count_checked(map: &HashMap<String, bool>) -> usize {
    let mut count = 0;
    for subj in TOS_DATA {
        for topic in subj.topics {
            for sub in topic.subtopics {
                let k = checklist_key(subj.code, sub);
                if map.get(&k).copied().unwrap_or(false) {
                    count += 1;
                }
            }
        }
    }
    count
}

fn matches_query(subj: &TosSubject, topic: &TosTopic, sub: &str, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let ql = q.to_lowercase();
    subj.code.to_lowercase().contains(&ql)
        || subj.label.to_lowercase().contains(&ql)
        || topic.id.to_lowercase().contains(&ql)
        || topic.name.to_lowercase().contains(&ql)
        || sub.to_lowercase().contains(&ql)
}

fn ordered_subjects() -> Vec<&'static TosSubject> {
    let mut list = Vec::with_capacity(TOS_DATA.len());
    for code in SUBJECT_CODES {
        if let Some(s) = TOS_DATA.iter().find(|s| s.code == *code) {
            list.push(s);
        }
    }
    for s in TOS_DATA {
        if !SUBJECT_CODES.contains(&s.code) {
            list.push(s);
        }
    }
    list
}

fn pct_pill(pct: f64) -> impl IntoElement {
    let rounded = pct.round() as i32;
    let fg = pct_color(pct);
    let (bg, border) = pct_bg_and_border(pct);
    div()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(10.5))
        .font_family(FONT_MONO)
        .font_weight(FontWeight::BOLD)
        .text_color(fg)
        .flex_shrink_0()
        .child(format!("{rounded}%"))
}

fn render_checkbox(
    id: impl Into<ElementId>,
    checked: bool,
    active_color: u32,
    active_tint: u32,
    active_border: u32,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(28.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
        .on_click(on_click)
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(18.0))
                .rounded(px(4.5))
                .bg(if checked {
                    c(active_tint)
                } else {
                    c(0x1A1E26_FF)
                })
                .border_1()
                .border_color(if checked {
                    c(active_border)
                } else {
                    c(0x525B6C_FF)
                })
                .when(!checked, |this| {
                    this.hover(|s| s.border_color(c(0x8893A7_FF)))
                })
                .when(checked, |this| {
                    this.child(icon("check", 12.0, c(active_color)))
                }),
        )
}

impl EcEngineApp {
    /// Renders the **EELE ToS** reference browser tab (official 2022 PRC EE2022-10 spec).
    pub fn render_tos(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.tos.search_input.read(cx).value().trim().to_string();
        let ql = query.to_lowercase();
        let has_query = !ql.is_empty();
        let specs = tos_exam_specs();

        // Header: Title + inline search + Expand All / Collapse All
        let header = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(14.0))
            .flex_wrap()
            .pb(px(14.0))
            .border_b_1()
            .border_color(c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .size(px(44.0))
                            .rounded(px(11.0))
                            .bg(c(ACCENT_TINT))
                            .border_1()
                            .border_color(c(BORDER_ACCENT))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("folder-tree", 22.0, c(ACCENT))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_baseline()
                                            .font_family(font_display())
                                            .text_size(px(26.0))
                                            .font_weight(FontWeight::BOLD)
                                            .child(div().text_color(c(TEXT_PRIMARY)).child("EELE "))
                                            .child(div().text_color(c(ACCENT)).child("ToS")),
                                    )
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.5))
                                            .rounded(px(5.0))
                                            .bg(c(BG_SURFACE_ALT))
                                            .border_1()
                                            .border_color(c(BORDER_ACCENT))
                                            .text_size(px(10.5))
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(ACCENT))
                                            .child("2022 TOS"),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(font_ui())
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child("PRC ELECTRONICS ENGINEERING TABLE OF SPECIFICATIONS · BLOOM COGNITIVE BLUEPRINT"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .flex_wrap()
                    .child(
                        div()
                            .w(px(280.0))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .px(px(10.0))
                            .py(px(2.0))
                            .rounded(px(8.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .child(icon("search", 14.0, c(TEXT_MUTED)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.tos.search_input)),
                            )
                            .when(has_query, |this| {
                                this.child(
                                    div()
                                        .id("tos-search-clear")
                                        .cursor_pointer()
                                        .p(px(2.0))
                                        .rounded(px(4.0))
                                        .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.tos
                                                .search_input
                                                .update(cx, |s, cx| s.set_value("", window, cx));
                                            cx.notify();
                                        }))
                                        .child(icon("x", 13.0, c(TEXT_MUTED))),
                                )
                            }),
                    )
                    .child(lab_button(
                        "tos-expand-all",
                        "Expand All",
                        Some("chevron-down"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.tos.expanded_subjects = all_spec_subject_codes();
                            this.tos.expanded_tos_topics = all_spec_topic_ids();
                            cx.notify();
                        }),
                    ))
                    .child(lab_button(
                        "tos-collapse-all",
                        "Collapse All",
                        Some("chevron-up"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.tos.expanded_subjects.clear();
                            this.tos.expanded_tos_topics.clear();
                            cx.notify();
                        }),
                    )),
            );

        // Collapsible Subject Cards (MATH, ELECS, GEAS, EST)
        let mut subject_cards = div().w_full().flex().flex_col().gap(px(14.0));
        let mut any_match = false;

        for spec in specs {
            let subj_hit = !has_query || spec_subject_matches(spec, &ql);

            // Filter topics & rows against search query
            type MatchingTopicEntry<'a> = (
                &'a TosTopicSpec,
                Option<&'static TosTopic>,
                Vec<usize>,
                Vec<&'static str>,
            );
            let matching_topics: Vec<MatchingTopicEntry<'_>> =
                spec.topics
                    .iter()
                    .filter_map(|topic| {
                        let tos_topic = find_tos_topic(&topic.id);
                        let topic_hit = subj_hit || spec_topic_header_matches(topic, &ql);

                        let row_indices: Vec<usize> = if topic_hit {
                            (0..topic.rows.len()).collect()
                        } else {
                            topic
                                .rows
                                .iter()
                                .enumerate()
                                .filter(|(_, r)| r.label.to_lowercase().contains(&ql))
                                .map(|(i, _)| i)
                                .collect()
                        };

                        let matching_subs: Vec<&'static str> = match tos_topic {
                            Some(tt) => {
                                if topic_hit {
                                    tt.subtopics.to_vec()
                                } else {
                                    tt.subtopics
                                        .iter()
                                        .copied()
                                        .filter(|s| s.to_lowercase().contains(&ql))
                                        .collect()
                                }
                            }
                            None => Vec::new(),
                        };

                        if has_query
                            && !topic_hit
                            && row_indices.is_empty()
                            && matching_subs.is_empty()
                        {
                            None
                        } else {
                            Some((topic, tos_topic, row_indices, matching_subs))
                        }
                    })
                    .collect();

            if has_query && matching_topics.is_empty() {
                continue;
            }
            any_match = true;

            let (fg, bg, border) = subject_badge_colors(&spec.code);
            let is_subj_expanded =
                has_query || self.tos.expanded_subjects.contains(&spec.code);
            let subj_code_key = spec.code.clone();
            let topic_count = spec.topics.len();

            let mut card = div()
                .w_full()
                .rounded(px(12.0))
                .bg(c(BG_SURFACE))
                .border_1()
                .border_color(if is_subj_expanded { fg } else { border })
                .when(is_subj_expanded, |d| d.border_l_4().border_color(fg))
                .shadow(subtle_card_shadows())
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(SharedString::from(format!("tos-subj-hdr-{}", spec.code)))
                        .w_full()
                        .px(px(22.0))
                        .py(px(18.0))
                        .bg(if is_subj_expanded {
                            c(BG_SURFACE_ALT)
                        } else {
                            c(BG_SURFACE)
                        })
                        .border_b_1()
                        .border_color(if is_subj_expanded {
                            border
                        } else {
                            rgba(0x000000_00).into()
                        })
                        .cursor_pointer()
                        .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.tos.expanded_subjects.remove(&subj_code_key) {
                                this.tos.expanded_subjects.insert(subj_code_key.clone());
                            }
                            cx.notify();
                        }))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(16.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(14.0))
                                .min_w_0()
                                .child(icon(
                                    if is_subj_expanded {
                                        "chevron-down"
                                    } else {
                                        "chevron-right"
                                    },
                                    18.0,
                                    fg,
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(5.0))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .font_family(font_display())
                                                        .text_size(px(23.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(c(TEXT_PRIMARY))
                                                        .child(spec.label.to_uppercase()),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(7.0))
                                                        .py(px(1.5))
                                                        .rounded(px(5.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(border)
                                                        .text_xs()
                                                        .font_family(FONT_MONO)
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(c(TEXT_PRIMARY))
                                                        .child(format!("{}% WEIGHT", spec.weight_pct)),
                                                ),
                                        )
                                        .child(diff_summary_line(
                                            spec.difficulty,
                                            Some(spec.total_items),
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(14.0))
                                .flex_shrink_0()
                                .child(diff_bar(spec.difficulty, 114.0))
                                .child(
                                    div()
                                        .px(px(11.0))
                                        .py(px(4.0))
                                        .rounded(px(6.0))
                                        .bg(bg)
                                        .border_1()
                                        .border_color(border)
                                        .font_family(font_ui())
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(fg)
                                        .child(format!("{topic_count} TOPICS")),
                                ),
                        ),
                );

            if is_subj_expanded {
                let mut topic_list = div()
                    .w_full()
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0));

                for (topic, tos_topic, row_indices, matching_subs) in matching_topics {
                    let is_topic_expanded =
                        has_query || self.tos.expanded_tos_topics.contains(&topic.id);
                    let topic_id_key = topic.id.clone();
                    let subtopics_len = tos_topic
                        .map(|t| t.subtopics.len())
                        .unwrap_or(topic.rows.len());

                    let mut topic_card = div()
                        .w_full()
                        .rounded(px(9.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(if is_topic_expanded {
                            c(BORDER_DEFAULT)
                        } else {
                            c(BORDER_SUBTLE)
                        })
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .id(SharedString::from(format!("tos-topic-{}", topic.id)))
                                .w_full()
                                .px(px(14.0))
                                .py(px(10.0))
                                .border_b_1()
                                .border_color(if is_topic_expanded {
                                    c(BORDER_SUBTLE)
                                } else {
                                    rgba(0x000000_00).into()
                                })
                                .cursor_pointer()
                                .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !this.tos.expanded_tos_topics.remove(&topic_id_key) {
                                        this.tos
                                            .expanded_tos_topics
                                            .insert(topic_id_key.clone());
                                    }
                                    cx.notify();
                                }))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(9.0))
                                        .min_w_0()
                                        .child(icon(
                                            if is_topic_expanded {
                                                "chevron-down"
                                            } else {
                                                "chevron-right"
                                            },
                                            14.0,
                                            c(TEXT_MUTED),
                                        ))
                                        .child(
                                            div()
                                                .font_family(font_ui())
                                                .text_size(px(16.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c(TEXT_PRIMARY))
                                                .overflow_hidden()
                                                .truncate()
                                                .child(highlight_search_text(&topic.name, &ql)),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(12.0))
                                        .flex_shrink_0()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c(TEXT_SECONDARY))
                                                .child(format!("{} items", topic.items)),
                                        )
                                        .child(diff_bar(topic.difficulty, 72.0))
                                        .child(
                                            div()
                                                .w(px(84.0))
                                                .flex()
                                                .justify_end()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .text_color(c(TEXT_MUTED))
                                                .child(format!("{subtopics_len} subtopics")),
                                        ),
                                ),
                        );

                    if is_topic_expanded {
                        let mut body = div()
                            .w_full()
                            .bg(c(BG_SURFACE))
                            .flex()
                            .flex_col()
                            // Top difficulty summary line inside expanded topic
                            .child(
                                div()
                                    .w_full()
                                    .px(px(16.0))
                                    .py(px(8.0))
                                    .border_b_1()
                                    .border_color(c(BORDER_SUBTLE))
                                    .bg(rgba(0x000000_22))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(12.0))
                                    .child(diff_summary_line(topic.difficulty, None))
                                    .child(diff_badges(topic.difficulty)),
                            );

                        // Official PRC item rows
                        let show_rows = !row_indices.is_empty();
                        if show_rows {
                            let last_idx = row_indices.len() - 1;
                            for (pos, &row_idx) in row_indices.iter().enumerate() {
                                let row = &topic.rows[row_idx];
                                let is_last = pos == last_idx;

                                body = body.child(
                                    div()
                                        .w_full()
                                        .px(px(18.0))
                                        .py(px(9.0))
                                        .border_b_1()
                                        .border_color(if is_last {
                                            rgba(0x000000_00).into()
                                        } else {
                                            c(BORDER_SUBTLE)
                                        })
                                        .hover(|s| s.bg(c(BG_SURFACE_ALT)))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(14.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .flex_shrink_0()
                                                        .bg(fg),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(14.5))
                                                        .font_family(font_ui())
                                                        .text_color(c(TEXT_PRIMARY))
                                                        .child(highlight_search_text(&row.label, &ql)),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .flex_shrink_0()
                                                .when(row.items > 0, |this| {
                                                    this.child(
                                                        div()
                                                            .text_xs()
                                                            .font_family(FONT_MONO)
                                                            .text_color(c(TEXT_MUTED))
                                                            .child(format!("{} items", row.items)),
                                                    )
                                                })
                                                .child(diff_badges(row.difficulty)),
                                        ),
                                );
                            }
                        }

                        // Also display individual syllabus subtopics + inline library card coverage
                        if !matching_subs.is_empty() {
                            let prefix_id = topic.id.trim_end_matches(".0");
                            let mut sub_section = div()
                                .w_full()
                                .px(px(18.0))
                                .py(px(10.0))
                                .border_t_1()
                                .border_color(c(BORDER_SUBTLE))
                                .bg(rgba(0x000000_18))
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .child(
                                    div()
                                        .font_family(font_ui())
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_MUTED))
                                        .child("SYLLABUS SUBTOPICS & DECK COVERAGE"),
                                );
                            for (si, sub) in matching_subs.iter().enumerate() {
                                let sub_id = format!("{prefix_id}.{}", si + 1);
                                let stat_opt = self.looksfam.tos_stats.get(&sub_id);
                                sub_section = sub_section.child(
                                    div()
                                        .w_full()
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(6.0))
                                        .hover(|s| s.bg(c(BG_SURFACE_ALT)))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .size(px(5.0))
                                                        .rounded_full()
                                                        .flex_shrink_0()
                                                        .bg(fg),
                                                )
                                                .child(
                                                    div()
                                                        .font_family(FONT_MONO)
                                                        .text_size(px(12.5))
                                                        .text_color(c(TEXT_SECONDARY))
                                                        .child(highlight_search_text(sub, &ql)),
                                                ),
                                        )
                                        .when_some(stat_opt, |el, st| {
                                            let mastery_pct = st.mastery.round() as i64;
                                            el.child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .flex_shrink_0()
                                                    .child(
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(1.5))
                                                            .rounded(px(4.0))
                                                            .bg(c(BG_BUTTON_DARK))
                                                            .border_1()
                                                            .border_color(c(BORDER_DEFAULT))
                                                            .font_family(FONT_MONO)
                                                            .text_size(px(10.0))
                                                            .text_color(c(TEXT_SECONDARY))
                                                            .child(format!("{} cards", st.card_count)),
                                                    )
                                                    .child(
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(1.5))
                                                            .rounded(px(4.0))
                                                            .bg(c(ACCENT_TINT))
                                                            .border_1()
                                                            .border_color(c(BORDER_ACCENT))
                                                            .font_family(FONT_MONO)
                                                            .text_size(px(10.0))
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(c(ACCENT))
                                                            .child(format!("{mastery_pct}%")),
                                                    ),
                                            )
                                        }),
                                );
                            }
                            body = body.child(sub_section);
                        }

                        topic_card = topic_card.child(body);
                    }

                    topic_list = topic_list.child(topic_card);
                }

                card = card.child(topic_list);
            }

            subject_cards = subject_cards.child(card);
        }

        if !any_match {
            subject_cards = subject_cards.child(
                div()
                    .w_full()
                    .py(px(48.0))
                    .rounded(px(12.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .child(icon("search", 26.0, c(TEXT_MUTED)))
                    .child(
                        div()
                            .text_sm()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!("No matching topics found for \"{}\"", query)),
                    ),
            );
        }

        div()
            .size_full()
            .overflow_y_scrollbar()
            .child(
                div()
                    .w_full()
                    .max_w(px(1160.0))
                    .mx_auto()
                    .px(px(28.0))
                    .py(px(24.0))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    .child(header)
                    .child(subject_cards),
            )
    }

    /// Renders the **Checklist** weighted 3-column study tracker tab.
    pub fn render_checklist(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.tos.search_input.read(cx).value().trim().to_string();
        let active_subject_code: &'static str = self
            .tos
            .subject_filter
            .or_else(|| {
                SUBJECT_CODES
                    .iter()
                    .copied()
                    .find(|c| *c == self.ui_state.checklist_subject.as_str())
            })
            .unwrap_or("MATH");
        let active_subject = Some(active_subject_code);
        let completion_filter = self.tos.checklist_filter;
        let reset_armed = self.tos.reset_armed;
        let total_subs = total_subtopic_count();
        let subjects = ordered_subjects();

        let reviewed = &self.ui_state.checklist_reviewed;
        let refresher = &self.ui_state.checklist_refresher;
        let self_review = &self.ui_state.checklist_self_review;

        let overall_pct = overall_weighted_progress(reviewed, refresher, self_review);
        let rev_count = count_checked(reviewed);
        let refr_count = count_checked(refresher);
        let self_count = count_checked(self_review);
        let has_progress = rev_count > 0 || refr_count > 0 || self_count > 0;

        // Top Header
        let header = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.0))
            .flex_wrap()
            .pb(px(14.0))
            .border_b_1()
            .border_color(c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(
                        div()
                            .size(px(42.0))
                            .rounded(px(10.0))
                            .bg(c(ACCENT_TINT))
                            .border_1()
                            .border_color(c(BORDER_ACCENT))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("clipboard", 20.0, c(ACCENT))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_size(px(22.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("REVIEW CHECKLIST"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child(format!(
                                        "Weighted EELE Readiness · {WEIGHT_REVIEW}% Review · {WEIGHT_REFRESHER}% Refresher · {WEIGHT_SELF_REVIEW}% Self-Review"
                                    )),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(lab_button(
                        "chk-expand-all",
                        "Expand All",
                        Some("chevron-down"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.tos.expanded_topics = all_topic_ids();
                            cx.notify();
                        }),
                    ))
                    .child(lab_button(
                        "chk-collapse-all",
                        "Collapse All",
                        Some("chevron-up"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.tos.expanded_topics.clear();
                            cx.notify();
                        }),
                    ))
                    .when(has_progress, |this| {
                        this.child(lab_button(
                            "chk-reset-all",
                            if reset_armed {
                                "Confirm Reset All?"
                            } else {
                                "Reset All"
                            },
                            Some(if reset_armed { "trash" } else { "rotate" }),
                            BtnVariant::Danger,
                            cx.listener(|this, _, _, cx| {
                                if !this.tos.reset_armed {
                                    this.tos.reset_armed = true;
                                    cx.notify();
                                    return;
                                }
                                this.tos.reset_armed = false;
                                if let Ok(u) = this.services.ui_state.update(|s| {
                                    s.checklist_reviewed.clear();
                                    s.checklist_refresher.clear();
                                    s.checklist_self_review.clear();
                                }) {
                                    this.ui_state = u;
                                    this.set_toast("Checklist progress cleared", false, cx);
                                } else {
                                    this.set_toast("Failed to reset checklist", true, cx);
                                }
                                cx.notify();
                            }),
                        ))
                        .when(reset_armed, |this| {
                            this.child(lab_button(
                                "chk-reset-cancel",
                                "Cancel",
                                None,
                                BtnVariant::Ghost,
                                cx.listener(|this, _, _, cx| {
                                    this.tos.reset_armed = false;
                                    cx.notify();
                                }),
                            ))
                        })
                    }),
            );

        // Top Readiness Summary Card
        let overall_frac = (overall_pct / 100.0).clamp(0.0, 1.0) as f32;
        let mut mini_cards = div().w_full().flex().flex_row().gap(px(10.0));
        for (i, subj) in subjects.iter().enumerate() {
            let (fg, bg, _border) = subject_badge_colors(subj.code);
            let pct = subject_weighted_progress(subj, reviewed, refresher, self_review);
            let frac = (pct / 100.0).clamp(0.0, 1.0) as f32;
            let code = subj.code;
            let is_selected = active_subject == Some(code);

            mini_cards = mini_cards.child(
                div()
                    .id(("chk-mini-subj", i))
                    .flex_1()
                    .min_w_0()
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .bg(if is_selected { bg } else { c(BG_SURFACE_ALT) })
                    .border_1()
                    .border_color(if is_selected { fg } else { c(BORDER_SUBTLE) })
                    .cursor_pointer()
                    .hover(move |s| s.border_color(fg))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tos.subject_filter = Some(code);
                        if let Ok(u) = this
                            .services
                            .ui_state
                            .update(|s| s.checklist_subject = code.to_string())
                        {
                            this.ui_state = u;
                        }
                        cx.notify();
                    }))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(fg)
                                            .child(subj.code),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child(format!("{}%", subj.weight)),
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(pct_color(pct))
                                    .child(format!("{}%", pct.round() as i32)),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(5.0))
                            .rounded_full()
                            .bg(c(BG_BUTTON_DARK))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(frac))
                                    .rounded_full()
                                    .bg(fg),
                            ),
                    ),
            );
        }

        // Slim Electron-inspired 1-row global readiness bar + 4 subject cards acting directly as subject filter
        let summary_card = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(11.0))
                    .rounded(px(12.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .shadow(subtle_card_shadows())
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .font_family(font_ui())
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Overall Readiness"),
                            )
                            .child(
                                div()
                                    .w(px(180.0))
                                    .h(px(8.0))
                                    .rounded_full()
                                    .bg(c(BG_BUTTON_DARK))
                                    .border_1()
                                    .border_color(c(BORDER_SUBTLE))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(overall_frac))
                                            .rounded_full()
                                            .bg(c(ACCENT))
                                            .shadow(accent_glow_shadow()),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_base()
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(c(ACCENT))
                                    .child(format!("{:.1}%", overall_pct)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .flex_wrap()
                            .child(
                                div()
                                    .px(px(9.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(c(BG_SURFACE_ALT))
                                    .border_1()
                                    .border_color(c(BORDER_ACCENT))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(ACCENT))
                                    .child(format!("Review (10%): {rev_count}/{total_subs}")),
                            )
                            .child(
                                div()
                                    .px(px(9.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(c(BG_SURFACE_ALT))
                                    .border_1()
                                    .border_color(c(0xF59E0B_44))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(SUBJ_MATH))
                                    .child(format!("Refresher (20%): {refr_count}/{total_subs}")),
                            )
                            .child(
                                div()
                                    .px(px(9.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(c(BG_SURFACE_ALT))
                                    .border_1()
                                    .border_color(c(BORDER_ACCENT))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(ACCENT))
                                    .child(format!("Self-Review (70%): {self_count}/{total_subs}")),
                            ),
                    ),
            )
            .child(mini_cards);

        let status_pills = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .p(px(3.0))
            .rounded(px(9.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(c(BORDER_SUBTLE))
            .child(status_filter_pill(
                "chk-status-all",
                "All",
                completion_filter == ChecklistFilter::All,
                cx.listener(|this, _, _, cx| {
                    this.tos.checklist_filter = ChecklistFilter::All;
                    cx.notify();
                }),
            ))
            .child(status_filter_pill(
                "chk-status-incomplete",
                "Incomplete",
                completion_filter == ChecklistFilter::Incomplete,
                cx.listener(|this, _, _, cx| {
                    this.tos.checklist_filter = ChecklistFilter::Incomplete;
                    cx.notify();
                }),
            ))
            .child(status_filter_pill(
                "chk-status-completed",
                "Completed",
                completion_filter == ChecklistFilter::Completed,
                cx.listener(|this, _, _, cx| {
                    this.tos.checklist_filter = ChecklistFilter::Completed;
                    cx.notify();
                }),
            ));

        let filter_bar = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .flex_wrap()
            .child(
                div()
                    .flex_1()
                    .min_w(px(220.0))
                    .max_w(px(360.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(2.0))
                    .rounded(px(8.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .child(icon("search", 15.0, c(TEXT_MUTED)))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.tos.search_input)))
                    .when(!query.is_empty(), |this| {
                        this.child(
                            div()
                                .id("chk-search-clear")
                                .cursor_pointer()
                                .p(px(2.0))
                                .rounded(px(4.0))
                                .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.tos
                                        .search_input
                                        .update(cx, |s, cx| s.set_value("", window, cx));
                                    cx.notify();
                                }))
                                .child(icon("x", 13.0, c(TEXT_MUTED))),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .flex_wrap()
                    .child(status_pills),
            );

        // Topic & Subtopic Checklist Cards
        let mut sections = div().w_full().flex().flex_col().gap(px(14.0));
        let mut any_match = false;

        for subj in &subjects {
            if let Some(f) = active_subject {
                if subj.code != f {
                    continue;
                }
            }

            let matching_topics: Vec<(&TosTopic, Vec<&'static str>)> = subj
                .topics
                .iter()
                .filter_map(|topic| {
                    let subs: Vec<&'static str> = topic
                        .subtopics
                        .iter()
                        .copied()
                        .filter(|sub| {
                            if !matches_query(subj, topic, sub, &query) {
                                return false;
                            }
                            let key = checklist_key(subj.code, sub);
                            let done = is_subtopic_complete(&key, reviewed, refresher, self_review);
                            match completion_filter {
                                ChecklistFilter::All => true,
                                ChecklistFilter::Incomplete => !done,
                                ChecklistFilter::Completed => done,
                            }
                        })
                        .collect();
                    if subs.is_empty() {
                        None
                    } else {
                        Some((topic, subs))
                    }
                })
                .collect();

            if matching_topics.is_empty() {
                continue;
            }
            any_match = true;

            let (fg, bg, border) = subject_badge_colors(subj.code);
            let subj_pct = subject_weighted_progress(subj, reviewed, refresher, self_review);

            let mut subj_group = div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(4.0))
                        .pt(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(subject_badge(subj.code))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(subj.label),
                                )
                                .child(pct_pill(subj_pct)),
                        )
                        // Column header legend aligned with checkboxes
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .pr(px(16.0))
                                .child(
                                    div()
                                        .w(px(92.0))
                                        .text_center()
                                        .text_size(px(10.0))
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(ACCENT))
                                        .child(format!("REVIEW {WEIGHT_REVIEW}%")),
                                )
                                .child(
                                    div()
                                        .w(px(92.0))
                                        .text_center()
                                        .text_size(px(10.0))
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(SUBJ_MATH))
                                        .child(format!("REFRESHER {WEIGHT_REFRESHER}%")),
                                )
                                .child(
                                    div()
                                        .w(px(96.0))
                                        .text_center()
                                        .text_size(px(10.0))
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(ACCENT))
                                        .child(format!("SELF-REV {WEIGHT_SELF_REVIEW}%")),
                                ),
                        ),
                );

            for (topic, subs) in matching_topics {
                let is_expanded =
                    !query.is_empty() || self.tos.expanded_topics.contains(topic.id);
                let topic_id = topic.id;
                let subj_code = subj.code;

                let pairs: Vec<(&str, &str)> = topic
                    .subtopics
                    .iter()
                    .map(|s| (subj.code, *s))
                    .collect();
                let topic_pct =
                    weighted_checklist_progress(&pairs, reviewed, refresher, self_review);

                let all_checked = topic.subtopics.iter().all(|s| {
                    let k = checklist_key(subj.code, s);
                    is_subtopic_complete(&k, reviewed, refresher, self_review)
                });
                let topic_keys: Vec<String> = topic
                    .subtopics
                    .iter()
                    .map(|s| checklist_key(subj.code, s))
                    .collect();

                let mut topic_card = div()
                    .w_full()
                    .rounded(px(11.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .w_full()
                            .px(px(16.0))
                            .py(px(11.0))
                            .bg(c(BG_SURFACE_ALT))
                            .border_b_1()
                            .border_color(if is_expanded {
                                c(BORDER_SUBTLE)
                            } else {
                                rgba(0x000000_00).into()
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .id(SharedString::from(format!("chk-topic-{topic_id}")))
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if !this.tos.expanded_topics.remove(topic_id) {
                                            this.tos.expanded_topics.insert(topic_id);
                                        }
                                        cx.notify();
                                    }))
                                    .child(icon(
                                        if is_expanded {
                                            "chevron-down"
                                        } else {
                                            "chevron-right"
                                        },
                                        15.0,
                                        c(TEXT_MUTED),
                                    ))
                                    .child(
                                        div()
                                            .px(px(7.0))
                                            .py(px(2.0))
                                            .rounded(px(5.0))
                                            .bg(bg)
                                            .border_1()
                                            .border_color(border)
                                            .text_size(px(10.5))
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(fg)
                                            .flex_shrink_0()
                                            .child(topic.id),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .overflow_hidden()
                                            .truncate()
                                            .child(topic.name),
                                    )
                                    .child(pct_pill(topic_pct)),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("chk-all-{subj_code}-{topic_id}")))
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .px(px(9.0))
                                    .py(px(4.0))
                                    .rounded(px(6.0))
                                    .bg(if all_checked {
                                        c(ACCENT_TINT)
                                    } else {
                                        c(BG_BUTTON_DARK)
                                    })
                                    .border_1()
                                    .border_color(if all_checked {
                                        c(BORDER_ACCENT)
                                    } else {
                                        c(BORDER_DEFAULT)
                                    })
                                    .text_size(px(11.0))
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if all_checked {
                                        c(ACCENT)
                                    } else {
                                        c(TEXT_SECONDARY)
                                    })
                                    .cursor_pointer()
                                    .hover(|s| s.border_color(c(ACCENT)).text_color(c(ACCENT)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let target = !all_checked;
                                        let keys = topic_keys.clone();
                                        if let Ok(u) = this.services.ui_state.update(|s| {
                                            for k in keys {
                                                s.checklist_reviewed.insert(k.clone(), target);
                                                s.checklist_refresher.insert(k.clone(), target);
                                                s.checklist_self_review.insert(k, target);
                                            }
                                        }) {
                                            this.ui_state = u;
                                        }
                                        cx.notify();
                                    }))
                                    .child(icon(
                                        if all_checked { "check-square" } else { "check" },
                                        12.0,
                                        if all_checked {
                                            c(ACCENT)
                                        } else {
                                            c(TEXT_MUTED)
                                        },
                                    ))
                                    .child(if all_checked { "Uncheck All" } else { "Check All" }),
                            ),
                    );

                if is_expanded {
                    let mut rows = div().flex().flex_col();
                    for (idx, sub) in subs.iter().enumerate() {
                        let key = checklist_key(subj.code, sub);
                        let is_rev = reviewed.get(&key).copied().unwrap_or(false);
                        let is_ref = refresher.get(&key).copied().unwrap_or(false);
                        let is_self = self_review.get(&key).copied().unwrap_or(false);
                        let sub_pct = subtopic_weighted_pct(&key, reviewed, refresher, self_review);
                        let is_done = is_rev && is_ref && is_self;
                        let is_last = idx + 1 == subs.len();

                        let k_rev = key.clone();
                        let k_ref = key.clone();
                        let k_self = key;

                        rows = rows.child(
                            div()
                                .w_full()
                                .px(px(16.0))
                                .py(px(8.0))
                                .border_b_1()
                                .border_color(if is_last {
                                    rgba(0x000000_00).into()
                                } else {
                                    c(BORDER_SUBTLE)
                                })
                                .hover(|s| s.bg(c(BG_SURFACE_ALT)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .size(px(7.0))
                                                .rounded_full()
                                                .flex_shrink_0()
                                                .bg(if is_done {
                                                    c(ACCENT)
                                                } else if sub_pct > 0 {
                                                    c(SUBJ_MATH)
                                                } else {
                                                    c(BORDER_STRONG)
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_color(if is_done {
                                                    c(TEXT_MUTED)
                                                } else {
                                                    c(TEXT_PRIMARY)
                                                })
                                                .child(*sub),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .flex_shrink_0()
                                        .child(
                                            div()
                                                .w(px(92.0))
                                                .flex()
                                                .justify_center()
                                                .child(render_checkbox(
                                                    SharedString::from(format!(
                                                        "chk-rev-{subj_code}-{topic_id}-{idx}"
                                                    )),
                                                    is_rev,
                                                    ACCENT,
                                                    0x00FF41_22,
                                                    0x00FF41_AA,
                                                    cx.listener(move |this, _, _, cx| {
                                                        let k = k_rev.clone();
                                                        if let Ok(u) =
                                                            this.services.ui_state.update(|s| {
                                                                let cur = s
                                                                    .checklist_reviewed
                                                                    .get(&k)
                                                                    .copied()
                                                                    .unwrap_or(false);
                                                                s.checklist_reviewed
                                                                    .insert(k, !cur);
                                                            })
                                                        {
                                                            this.ui_state = u;
                                                        }
                                                        cx.notify();
                                                    }),
                                                )),
                                        )
                                        .child(
                                            div()
                                                .w(px(92.0))
                                                .flex()
                                                .justify_center()
                                                .child(render_checkbox(
                                                    SharedString::from(format!(
                                                        "chk-ref-{subj_code}-{topic_id}-{idx}"
                                                    )),
                                                    is_ref,
                                                    SUBJ_MATH,
                                                    0xF59E0B_22,
                                                    0xF59E0B_AA,
                                                    cx.listener(move |this, _, _, cx| {
                                                        let k = k_ref.clone();
                                                        if let Ok(u) =
                                                            this.services.ui_state.update(|s| {
                                                                let cur = s
                                                                    .checklist_refresher
                                                                    .get(&k)
                                                                    .copied()
                                                                    .unwrap_or(false);
                                                                s.checklist_refresher
                                                                    .insert(k, !cur);
                                                            })
                                                        {
                                                            this.ui_state = u;
                                                        }
                                                        cx.notify();
                                                    }),
                                                )),
                                        )
                                        .child(
                                            div()
                                                .w(px(96.0))
                                                .flex()
                                                .justify_center()
                                                .child(render_checkbox(
                                                    SharedString::from(format!(
                                                        "chk-self-{subj_code}-{topic_id}-{idx}"
                                                    )),
                                                    is_self,
                                                    ACCENT,
                                                    0x00FF41_22,
                                                    0x00FF41_AA,
                                                    cx.listener(move |this, _, _, cx| {
                                                        let k = k_self.clone();
                                                        if let Ok(u) =
                                                            this.services.ui_state.update(|s| {
                                                                let cur = s
                                                                    .checklist_self_review
                                                                    .get(&k)
                                                                    .copied()
                                                                    .unwrap_or(false);
                                                                s.checklist_self_review
                                                                    .insert(k, !cur);
                                                            })
                                                        {
                                                            this.ui_state = u;
                                                        }
                                                        cx.notify();
                                                    }),
                                                )),
                                        ),
                                ),
                        );
                    }
                    topic_card = topic_card.child(rows);
                }

                subj_group = subj_group.child(topic_card);
            }

            sections = sections.child(subj_group);
        }

        if !any_match {
            sections = sections.child(
                div()
                    .w_full()
                    .py(px(48.0))
                    .rounded(px(12.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .child(icon("check-square", 26.0, c(TEXT_MUTED)))
                    .child(
                        div()
                            .text_sm()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(if query.is_empty() {
                                "No subtopics match the current filter.".to_string()
                            } else {
                                format!("No matching checklist items for \"{}\"", query)
                            }),
                    ),
            );
        }

        div()
            .size_full()
            .overflow_y_scrollbar()
            .child(
                div()
                    .w_full()
                    .max_w(px(1160.0))
                    .mx_auto()
                    .px(px(28.0))
                    .py(px(24.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .child(header)
                    .child(summary_card)
                    .child(filter_bar)
                    .child(sections),
            )
    }
}

fn status_filter_pill(
    id: impl Into<ElementId>,
    label: &'static str,
    is_active: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .px(px(11.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .bg(if is_active {
            c(ACCENT)
        } else {
            rgba(0x000000_00).into()
        })
        .border_1()
        .border_color(if is_active {
            c(ACCENT)
        } else {
            rgba(0x000000_00).into()
        })
        .text_xs()
        .font_family(FONT_MONO)
        .font_weight(if is_active {
            FontWeight::BOLD
        } else {
            FontWeight::SEMIBOLD
        })
        .text_color(if is_active {
            c(TEXT_ON_LIGHT)
        } else {
            c(TEXT_MUTED)
        })
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |s| {
            if is_active {
                s
            } else {
                s.bg(c(BG_SURFACE)).text_color(c(TEXT_PRIMARY))
            }
        })
        .on_click(on_click)
        .child(label)
}
