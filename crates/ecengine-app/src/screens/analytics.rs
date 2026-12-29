//! Pure-Rust GPUI Analytics & EDA screen for ECEngine (3-tab Electron parity).
//!
//! Tabs:
//! 1. ToS Matrix — PRC Table of Specifications coverage, accuracy, and inline card inspector.
//! 2. Mastery Analytics — Global KPIs, per-subject Elo & coverage, weak topics spotlight, Elo trajectory & speed vs par.
//! 3. Statistical EDA — Answer position bias (chi-square/uniformity check), question stem length histogram,
//!    response time distribution, and Gauntlet endurance & failure modes.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use ecengine_core::ai::{ExplainFlashcardPayload, ExplainQuestionPayload};
use ecengine_core::analytics::{
    get_answer_position_by_subject, get_answer_position_counts, get_cards_by_tos_topic,
    get_content_coverage, get_question_length_distribution, get_response_time_distribution,
    get_tos_coverage_matrix, AnswerPositionBySubject, AnswerPositionCount, CardByTosTopicItem,
    ContentCoverageItem, GetCardsByTosTopicInput, QuestionLengthItem, ResponseTimeItem,
    TosCoverageMatrixData,
};
use ecengine_core::gauntlet::{
    get_gauntlet_eda_stats, get_tos_topic_performance_stats, get_weak_tos_topics, GauntletEdaStats,
    TosTopicPerformanceStat, WeakTopicStat,
};
use ecengine_core::math::format_rich_text;
use ecengine_core::stats::{
    get_global_stats, get_subject_progress, GlobalStats, SubjectProgressRow,
};
use ecengine_core::tos::{subtopic_id, total_subtopic_count, TosTopic, TOS_DATA};
use gpui::{
    div, prelude::FluentBuilder, px, relative, rgba, AnyElement, AppContext, ClipboardItem,
    Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::scroll::ScrollableElement;

use crate::app::{EcEngineApp, NavTab};
use crate::components::{
    active_ai_badge, ai_explanation_panel, build_text_explanation_prompt,
    build_visual_breakdown_prompt, get_context_split_button, icon, lab_button,
    render_multi_line_chart, rich_text_block, should_stack_choices, subject_badge,
    typst_math_view, BtnVariant, ChartSeries, ContextPromptData, IsolatedScrollExt,
};
use crate::theme::{
    accent_glow_shadow, c, c_rgb, font_ui, subject_badge_colors, subtle_card_shadows, ACCENT,
    ACCENT_TINT, ACCENT_TINT_HOVER, BG_BUTTON_DARK, BG_SURFACE, BG_SURFACE_ALT,
    BG_SURFACE_HOVER, BORDER_ACCENT, BORDER_DEFAULT, BORDER_SUBTLE, DANGER, DANGER_BORDER,
    DANGER_TINT, FONT_MONO, INFO, MCQ_CORRECT_BG, SUBJ_ECT, SUBJ_ELECS, SUBJ_EST, SUBJ_GEAS,
    SUBJ_MATH,
    TEXT_MUTED, TEXT_ON_LIGHT, TEXT_PRIMARY, TEXT_SECONDARY, WARN,
};

const SUBJECTS: [&str; 5] = ["MATH", "GEAS", "ELECS", "EST", "ECT"];
const FILTER_OPTIONS: [&str; 6] = ["ALL", "MATH", "GEAS", "ELECS", "EST", "ECT"];
const INSPECTOR_TYPES: [&str; 5] = ["ALL", "MCQ", "FLASHCARD", "FORMULA", "CONCEPT"];
const CARD_SEARCH_TYPES: [&str; 4] = ["ALL", "MCQ", "FLASHCARD", "FORMULA"];
const CARD_SEARCH_PAGE_SIZE: i64 = 40;
const CHOICE_LETTERS: [&str; 4] = ["A", "B", "C", "D"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalyticsTab {
    TosMatrix,
    Mastery,
    StatisticalEda,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TosViewMode {
    Hierarchy,
    CardSearch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardSearchClassFilter {
    All,
    Classified,
    Untagged,
}

pub struct AnalyticsState {
    pub tab: AnalyticsTab,
    pub tos_view_mode: TosViewMode,
    pub subject_filter: String,
    pub elo_filter: String,
    pub loaded: bool,
    pub matrix: Option<TosCoverageMatrixData>,
    pub content_coverage: HashMap<String, ContentCoverageItem>,
    pub question_lengths: Vec<QuestionLengthItem>,
    pub answer_positions: Vec<AnswerPositionCount>,
    pub answer_positions_by_subject: Vec<AnswerPositionBySubject>,
    pub response_times: Vec<ResponseTimeItem>,
    pub subject_progress: Vec<SubjectProgressRow>,
    pub global_stats: Option<GlobalStats>,
    pub gauntlet_eda: Option<GauntletEdaStats>,
    pub tos_performance: Vec<TosTopicPerformanceStat>,
    pub weak_topics: Vec<WeakTopicStat>,
    pub inspected_topic_id: Option<String>,
    pub inspected_topic_name: String,
    pub inspected_cards: Vec<CardByTosTopicItem>,
    pub inspected_total: i64,
    pub selected_parent_topic_id: Option<String>,
    pub inspector_open: bool,
    pub inspector_subject: String,
    pub inspector_type_filter: String,
    pub tos_search_input: Entity<InputState>,
    pub inspector_search_input: Entity<InputState>,
    // ToS Matrix Card Search state
    pub card_search_input: Entity<InputState>,
    pub _card_search_sub: Subscription,
    pub card_search_subject: String,
    pub card_search_class: CardSearchClassFilter,
    pub card_search_type: String,
    pub card_search_cards: Vec<CardByTosTopicItem>,
    pub card_search_total: i64,
    pub card_search_loading: bool,
    pub card_search_loaded: bool,
    pub card_search_gen: u64,
    // Unified in-session per-card AI Explain cache & toggle state (Topic Viewer + Card Search)
    pub ai_explanations: HashMap<String, String>,
    pub ai_expanded: HashSet<String>,
    pub ai_loading: HashSet<String>,
}

impl AnalyticsState {
    pub fn new(window: &mut Window, cx: &mut Context<EcEngineApp>) -> Self {
        let tos_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search PRC ToS topics or subtopics...")
        });
        let inspector_search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Filter cards in this topic...")
        });
        let card_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search full question text, choices, formulas, tags, or deck name...")
        });
        let _card_search_sub = cx.subscribe_in(
            &card_search_input,
            window,
            |this, _, ev: &InputEvent, _window, cx| match ev {
                InputEvent::PressEnter { .. } => {
                    this.analytics_run_card_search(true, cx);
                }
                InputEvent::Change => {
                    this.analytics_schedule_card_search(cx);
                }
                _ => {}
            },
        );
        Self {
            tab: AnalyticsTab::TosMatrix,
            tos_view_mode: TosViewMode::Hierarchy,
            subject_filter: "ALL".to_string(),
            elo_filter: "ALL".to_string(),
            loaded: false,
            matrix: None,
            content_coverage: HashMap::new(),
            question_lengths: Vec::new(),
            answer_positions: Vec::new(),
            answer_positions_by_subject: Vec::new(),
            response_times: Vec::new(),
            subject_progress: Vec::new(),
            global_stats: None,
            gauntlet_eda: None,
            tos_performance: Vec::new(),
            weak_topics: Vec::new(),
            inspected_topic_id: None,
            inspected_topic_name: String::new(),
            inspected_cards: Vec::new(),
            inspected_total: 0,
            selected_parent_topic_id: Some("MATH-1.0".to_string()),
            inspector_open: false,
            inspector_subject: String::new(),
            inspector_type_filter: "ALL".to_string(),
            tos_search_input,
            inspector_search_input,
            card_search_input,
            _card_search_sub,
            card_search_subject: "ALL".to_string(),
            card_search_class: CardSearchClassFilter::All,
            card_search_type: "ALL".to_string(),
            card_search_cards: Vec::new(),
            card_search_total: 0,
            card_search_loading: false,
            card_search_loaded: false,
            card_search_gen: 0,
            ai_explanations: HashMap::new(),
            ai_expanded: HashSet::new(),
            ai_loading: HashSet::new(),
        }
    }
}

// ── Pure Statistical Helpers ────────────────────────────────────────────────

fn resolve_tos_subtopic_title(id: &str) -> String {
    for subj in TOS_DATA {
        for topic in subj.topics {
            if topic.id == id {
                return topic.name.to_string();
            }
            for sub in topic.subtopics {
                if subtopic_id(subj.code, sub) == id {
                    return (*sub).to_string();
                }
            }
        }
    }
    id.to_string()
}

fn subject_accent(code: &str) -> Hsla {
    subject_badge_colors(code).0
}

fn accuracy_color(pct: f64) -> Hsla {
    if pct >= 75.0 {
        c(ACCENT)
    } else if pct >= 55.0 {
        c(WARN)
    } else {
        c(DANGER)
    }
}

fn elo_rank_label(rating: f64, answers: i64) -> &'static str {
    if answers == 0 {
        "Unranked"
    } else {
        ecengine_core::gauntlet_engine::rank_for_elo(rating).name
    }
}

fn summary_stats(mut vals: Vec<f64>) -> (f64, f64, f64) {
    if vals.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = vals.len();
    let mean = vals.iter().sum::<f64>() / n as f64;
    let median = if n % 2 == 1 {
        vals[n / 2]
    } else {
        (vals[n / 2 - 1] + vals[n / 2]) / 2.0
    };
    let p90_idx = ((n - 1) as f64 * 0.9).round() as usize;
    let p90 = vals[p90_idx.min(n - 1)];
    (mean, median, p90)
}

fn chi_square_uniform(counts: &[i64; 4]) -> f64 {
    let total: i64 = counts.iter().sum();
    if total <= 0 {
        return 0.0;
    }
    let expected = total as f64 / 4.0;
    counts
        .iter()
        .map(|&obs| {
            let diff = obs as f64 - expected;
            (diff * diff) / expected
        })
        .sum()
}

fn parent_topic_card_count(
    counts: &HashMap<String, i64>,
    subject_code: &str,
    topic: &TosTopic,
) -> i64 {
    let mut sum = counts.get(topic.id).copied().unwrap_or(0);
    for &sub in topic.subtopics {
        let sid = subtopic_id(subject_code, sub);
        sum += counts.get(&sid).copied().unwrap_or(0);
    }
    sum
}

fn parse_answer_index(val: Option<&serde_json::Value>) -> Option<usize> {
    match val? {
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                (0..=3).contains(&i).then_some(i as usize)
            } else if let Some(f) = n.as_f64() {
                if f.is_finite() && f.fract() == 0.0 && (0.0..=3.0).contains(&f) {
                    Some(f as usize)
                } else {
                    None
                }
            } else {
                None
            }
        }
        serde_json::Value::String(s) => {
            let t = s.trim();
            if let Ok(i) = t.parse::<usize>() {
                (0..=3).contains(&i).then_some(i)
            } else {
                match t.to_ascii_uppercase().as_str() {
                    "A" => Some(0),
                    "B" => Some(1),
                    "C" => Some(2),
                    "D" => Some(3),
                    _ => None,
                }
            }
        }
        _ => None,
    }
}

fn find_tos_parent_topic(topic_id: &str) -> Option<(&'static str, &'static TosTopic)> {
    for subj in TOS_DATA {
        for topic in subj.topics {
            if topic.id == topic_id {
                return Some((subj.code, topic));
            }
        }
    }
    None
}

/// Resolves either a parent ToS topic ID (`MATH-1.0`) or decimal subtopic ID (`MATH-1.1`)
/// back to its `(subject_code, parent_topic_id)`.
fn resolve_parent_topic_for_any_tos_id(tos_id: &str) -> Option<(&'static str, &'static str)> {
    for subj in TOS_DATA {
        for topic in subj.topics {
            if topic.id == tos_id {
                return Some((subj.code, topic.id));
            }
            for &sub in topic.subtopics {
                if subtopic_id(subj.code, sub) == tos_id {
                    return Some((subj.code, topic.id));
                }
            }
        }
    }
    None
}

fn format_card_variables_text(vars: Option<&serde_json::Value>) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    match vars {
        Some(serde_json::Value::Array(arr)) => {
            for item in arr {
                if let serde_json::Value::Object(map) = item {
                    let sym = map
                        .get("symbol")
                        .or_else(|| map.get("name"))
                        .or_else(|| map.get("key"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let desc = map
                        .get("description")
                        .or_else(|| map.get("meaning"))
                        .or_else(|| map.get("value"))
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if !sym.is_empty() || !desc.is_empty() {
                        rows.push((sym.to_string(), desc.to_string()));
                    }
                } else if let serde_json::Value::String(s) = item {
                    if !s.trim().is_empty() {
                        rows.push((String::new(), s.trim().to_string()));
                    }
                }
            }
        }
        Some(serde_json::Value::Object(map)) => {
            for (k, v) in map {
                let val = v
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| v.to_string());
                rows.push((k.clone(), val));
            }
        }
        Some(serde_json::Value::String(s)) => {
            for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if let Some((lhs, rhs)) = line.split_once('=').or_else(|| line.split_once(':')) {
                    rows.push((lhs.trim().to_string(), rhs.trim().to_string()));
                } else {
                    rows.push((String::new(), line.to_string()));
                }
            }
        }
        _ => {}
    }
    rows
}

fn build_analytics_card_context(card: &CardByTosTopicItem, total_cards: usize) -> ContextPromptData {
    let kind: &'static str = if card.card_type.eq_ignore_ascii_case("mcq") {
        "mcq"
    } else if card.card_type.eq_ignore_ascii_case("formula") {
        "formula"
    } else {
        "flashcard"
    };
    let choices = card.choices.clone().unwrap_or_default();
    let correct_idx = parse_answer_index(card.answer.as_ref());
    let answer_or_back = if kind == "mcq" {
        correct_idx
            .and_then(|idx| choices.get(idx).cloned())
            .unwrap_or_default()
    } else if kind == "formula" {
        let mut parts = Vec::new();
        if let Some(l) = card.latex.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push(l.trim().to_string());
        }
        if let Some(d) = card.description.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push(d.trim().to_string());
        }
        let vars = format_card_variables_text(card.variables.as_ref());
        if !vars.is_empty() {
            let vline = vars
                .into_iter()
                .map(|(k, v)| if k.is_empty() { v } else { format!("{k} = {v}") })
                .collect::<Vec<_>>()
                .join("; ");
            parts.push(format!("Variables: {vline}"));
        }
        if parts.is_empty() {
            card.back.clone().unwrap_or_default()
        } else {
            parts.join("\n")
        }
    } else {
        card.back
            .clone()
            .or_else(|| card.latex.clone())
            .or_else(|| card.description.clone())
            .unwrap_or_default()
    };

    ContextPromptData {
        kind,
        deck_name: card.deck_name.clone(),
        subject: card.subject.clone(),
        tos_topic: card.tos_topic_id.as_deref().map(|tid| {
            let title = resolve_tos_subtopic_title(tid);
            if title == tid {
                tid.to_string()
            } else {
                format!("{tid} — {title}")
            }
        }),
        card_index: card.card_number.saturating_sub(1) as usize,
        total_cards: total_cards.max(1),
        question_or_front: card.preview.clone(),
        choices,
        correct_index: correct_idx,
        answer_or_back,
        explanation: card.explanation.clone().unwrap_or_default(),
        image_note: card
            .has_image
            .then(|| "This card includes an accompanying diagram/image.".to_string()),
    }
}

fn section_card(title: &'static str, icon_name: &'static str, right_badge: Option<String>) -> gpui::Div {
    let mut header = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(icon(icon_name, 15.0, c(ACCENT)))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child(title),
                ),
        );
    if let Some(badge) = right_badge {
        header = header.child(
            div()
                .px(px(8.0))
                .py(px(2.0))
                .rounded_full()
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(c(BORDER_SUBTLE))
                .text_xs()
                .font_family(FONT_MONO)
                .text_color(c(TEXT_MUTED))
                .child(badge),
        );
    }
    div()
        .w_full()
        .rounded(px(12.0))
        .bg(c(BG_SURFACE))
        .border_1()
        .border_color(c(BORDER_DEFAULT))
        .shadow(subtle_card_shadows())
        .p(px(18.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(header)
}

fn kpi_tile(label: &'static str, value: String, sub: String, value_color: Hsla) -> gpui::Div {
    div()
        .flex_1()
        .min_w(px(136.0))
        .rounded(px(9.0))
        .bg(c(BG_SURFACE))
        .border_1()
        .border_color(c(BORDER_DEFAULT))
        .px(px(12.0))
        .py(px(8.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(10.0))
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(c(TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .text_xl()
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(value_color)
                .whitespace_nowrap()
                .child(value),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(10.0))
                .font_family(FONT_MONO)
                .text_color(c(TEXT_SECONDARY))
                .truncate()
                .child(sub),
        )
}

fn empty_state_card(title: &'static str, body: &'static str) -> gpui::Div {
    div()
        .w_full()
        .rounded(px(10.0))
        .bg(c(BG_SURFACE_ALT))
        .border_1()
        .border_color(c(BORDER_SUBTLE))
        .px(px(18.0))
        .py(px(24.0))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .child(icon("database", 18.0, c(TEXT_MUTED)))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(TEXT_PRIMARY))
                .child(title),
        )
        .child(
            div()
                .text_xs()
                .text_color(c(TEXT_MUTED))
                .child(body),
        )
}

// ── EcEngineApp Implementation ──────────────────────────────────────────────

impl EcEngineApp {
    pub fn analytics_refresh(&mut self) {
        let fetched = self.services.db.call_blocking(|conn| {
            let matrix = get_tos_coverage_matrix(conn)?;
            let content_coverage = get_content_coverage(conn)?;
            let question_lengths = get_question_length_distribution(conn)?;
            let answer_positions = get_answer_position_counts(conn)?;
            let answer_positions_by_subject = get_answer_position_by_subject(conn)?;
            let response_time_map = get_response_time_distribution(conn)?;
            let subject_progress = get_subject_progress(conn)?;
            let global_stats = get_global_stats(conn)?;
            let gauntlet_eda = get_gauntlet_eda_stats(conn)?;
            let tos_performance = get_tos_topic_performance_stats(conn, None, "all", "code")?;
            let weak_topics = get_weak_tos_topics(conn, None, 12, None, "accuracy", "all")?;
            Ok((
                matrix,
                content_coverage,
                question_lengths,
                answer_positions,
                answer_positions_by_subject,
                response_time_map,
                subject_progress,
                global_stats,
                gauntlet_eda,
                tos_performance,
                weak_topics,
            ))
        });

        match fetched {
            Ok((
                matrix,
                content_coverage,
                question_lengths,
                answer_positions,
                answer_positions_by_subject,
                response_time_map,
                subject_progress,
                global_stats,
                gauntlet_eda,
                tos_performance,
                weak_topics,
            )) => {
                let mut flat_rt = Vec::new();
                for items in response_time_map.into_values() {
                    flat_rt.extend(items);
                }
                self.analytics.matrix = Some(matrix);
                self.analytics.content_coverage = content_coverage;
                self.analytics.question_lengths = question_lengths;
                self.analytics.answer_positions = answer_positions;
                self.analytics.answer_positions_by_subject = answer_positions_by_subject;
                self.analytics.response_times = flat_rt;
                self.analytics.subject_progress = subject_progress;
                self.analytics.global_stats = Some(global_stats);
                self.analytics.gauntlet_eda = Some(gauntlet_eda);
                self.analytics.tos_performance = tos_performance;
                self.analytics.weak_topics = weak_topics;
                self.analytics.loaded = true;
            }
            Err(err) => {
                self.toast = Some((format!("Analytics refresh failed: {err}"), true));
            }
        }
    }

    pub fn analytics_inspect_subtopic(
        &mut self,
        tos_topic_id: String,
        topic_name: String,
        subject: String,
    ) {
        let input = GetCardsByTosTopicInput {
            tos_topic_id: Some(tos_topic_id.clone()),
            subject: Some(subject.clone()),
            is_unclassified: Some(false),
            limit: Some(100),
            offset: Some(0),
            ..Default::default()
        };
        match self
            .services
            .db
            .call_blocking(move |conn| get_cards_by_tos_topic(conn, &input))
        {
            Ok(res) => {
                self.analytics.inspected_topic_id = Some(tos_topic_id);
                self.analytics.inspected_topic_name = topic_name;
                self.analytics.inspector_subject = subject;
                self.analytics.inspector_type_filter = "ALL".to_string();
                self.analytics.inspected_cards = res.cards;
                self.analytics.inspected_total = res.total;
                self.analytics.inspector_open = true;
            }
            Err(err) => {
                self.toast = Some((format!("Failed to load subtopic cards: {err}"), true));
            }
        }
    }

    pub fn analytics_inspect_parent_topic(
        &mut self,
        parent_topic_id: String,
        topic_name: String,
        subject: String,
    ) {
        let mut target_ids: Vec<String> = vec![parent_topic_id.clone()];
        if let Some((subj_code, topic)) = find_tos_parent_topic(&parent_topic_id) {
            for &sub in topic.subtopics {
                target_ids.push(subtopic_id(subj_code, sub));
            }
        }
        let subj_for_query = subject.clone();
        let fetched = self.services.db.call_blocking(move |conn| {
            let mut combined_cards: Vec<CardByTosTopicItem> = Vec::new();
            let mut total = 0i64;
            for tid in target_ids {
                let remaining = (100i64 - combined_cards.len() as i64).max(0);
                let input = GetCardsByTosTopicInput {
                    tos_topic_id: Some(tid),
                    subject: Some(subj_for_query.clone()),
                    is_unclassified: Some(false),
                    limit: Some(remaining),
                    offset: Some(0),
                    ..Default::default()
                };
                let res = get_cards_by_tos_topic(conn, &input)?;
                total += res.total;
                if remaining > 0 {
                    combined_cards.extend(res.cards);
                }
            }
            Ok((combined_cards, total))
        });

        match fetched {
            Ok((cards, total)) => {
                self.analytics.inspected_topic_id = Some(parent_topic_id);
                self.analytics.inspected_topic_name = topic_name;
                self.analytics.inspector_subject = subject;
                self.analytics.inspector_type_filter = "ALL".to_string();
                self.analytics.inspected_cards = cards;
                self.analytics.inspected_total = total;
                self.analytics.inspector_open = true;
            }
            Err(err) => {
                self.toast = Some((format!("Failed to load topic cards: {err}"), true));
            }
        }
    }

    pub fn analytics_close_inspector(&mut self) {
        self.analytics.inspector_open = false;
        self.open_context_menu = None;
    }

    pub fn analytics_schedule_card_search(&mut self, cx: &mut Context<Self>) {
        self.analytics.card_search_gen = self.analytics.card_search_gen.wrapping_add(1);
        let target_gen = self.analytics.card_search_gen;
        cx.spawn(async move |entity, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let _ = entity.update(cx, |app, cx| {
                if app.analytics.card_search_gen == target_gen
                    && app.analytics.tos_view_mode == TosViewMode::CardSearch
                {
                    app.analytics_run_card_search(true, cx);
                }
            });
        })
        .detach();
    }

    pub fn analytics_run_card_search(&mut self, reset: bool, cx: &mut Context<Self>) {
        self.analytics.card_search_gen = self.analytics.card_search_gen.wrapping_add(1);
        let gen = self.analytics.card_search_gen;
        let query = self
            .analytics
            .card_search_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let subject = if self.analytics.card_search_subject == "ALL" {
            None
        } else {
            Some(self.analytics.card_search_subject.clone())
        };
        let (is_unclassified, is_classified) = match self.analytics.card_search_class {
            CardSearchClassFilter::All => (None, None),
            CardSearchClassFilter::Classified => (None, Some(true)),
            CardSearchClassFilter::Untagged => (Some(true), None),
        };
        let card_type = if self.analytics.card_search_type == "ALL" {
            None
        } else {
            Some(self.analytics.card_search_type.clone())
        };
        let offset = if reset {
            0
        } else {
            self.analytics.card_search_cards.len() as i64
        };

        let input = GetCardsByTosTopicInput {
            tos_topic_id: None,
            subject,
            is_unclassified,
            is_classified,
            card_type,
            search: (!query.is_empty()).then_some(query),
            limit: Some(CARD_SEARCH_PAGE_SIZE),
            offset: Some(offset),
        };

        self.analytics.card_search_loading = true;
        cx.notify();

        let db = self.services.db.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |entity, cx| {
            let res = rt
                .spawn_blocking(move || db.call_blocking(move |conn| get_cards_by_tos_topic(conn, &input)))
                .await;
            let _ = entity.update(cx, |app, cx| {
                if app.analytics.card_search_gen != gen {
                    return;
                }
                app.analytics.card_search_loading = false;
                app.analytics.card_search_loaded = true;
                match res {
                    Ok(Ok(data)) => {
                        app.analytics.card_search_total = data.total;
                        if reset {
                            app.analytics.card_search_cards = data.cards;
                        } else {
                            app.analytics.card_search_cards.extend(data.cards);
                        }
                    }
                    Ok(Err(err)) => {
                        app.set_toast(format!("Card search failed: {err}"), true, cx);
                    }
                    Err(err) => {
                        app.set_toast(format!("Card search task failed: {err}"), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn analytics_jump_to_tos_topic(&mut self, subject: String, tos_topic_id: String) {
        self.analytics.tos_view_mode = TosViewMode::Hierarchy;
        if let Some((subj_code, parent_id)) = resolve_parent_topic_for_any_tos_id(&tos_topic_id) {
            if self.analytics.subject_filter != "ALL" && self.analytics.subject_filter != subj_code {
                self.analytics.subject_filter = subj_code.to_string();
            }
            self.analytics.selected_parent_topic_id = Some(parent_id.to_string());
        } else {
            self.analytics.subject_filter = subject;
        }
    }

    pub fn analytics_request_card_ai(&mut self, card: CardByTosTopicItem, cx: &mut Context<Self>) {
        let card_id = card.id.clone();

        // Toggle closed if already expanded
        if self.analytics.ai_expanded.contains(&card_id) {
            self.analytics.ai_expanded.remove(&card_id);
            cx.notify();
            return;
        }

        // Open immediately if cached in-session (zero redundant API calls)
        if self.analytics.ai_explanations.contains_key(&card_id) {
            self.analytics.ai_expanded.insert(card_id);
            cx.notify();
            return;
        }

        self.analytics.ai_expanded.insert(card_id.clone());
        if self.analytics.ai_loading.contains(&card_id) {
            cx.notify();
            return;
        }
        self.analytics.ai_loading.insert(card_id.clone());
        cx.notify();

        let groq = self.services.groq.clone();
        let rt = self.rt.clone();
        let is_mcq = card.card_type.eq_ignore_ascii_case("mcq")
            && card.choices.as_ref().is_some_and(|c| !c.is_empty());

        cx.spawn(async move |entity, cx| {
            let resp = rt
                .spawn(async move {
                    if is_mcq {
                        let req = ExplainQuestionPayload {
                            question: card.preview.clone(),
                            choices: card.choices.clone().unwrap_or_default(),
                            correct_answer_index: parse_answer_index(card.answer.as_ref())
                                .unwrap_or(0),
                        };
                        groq.explain_question(&req).await
                    } else {
                        let term = if card.card_type.eq_ignore_ascii_case("formula") {
                            let formula_expr = card
                                .latex
                                .as_deref()
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or(&card.preview);
                            if card.preview.trim().is_empty() || card.preview.trim() == formula_expr.trim() {
                                formula_expr.to_string()
                            } else {
                                format!("{} — ${}$", card.preview.trim(), formula_expr.trim())
                            }
                        } else {
                            card.preview.clone()
                        };
                        let mut def_parts = Vec::new();
                        if let Some(d) = card.description.as_deref().filter(|s| !s.trim().is_empty()) {
                            def_parts.push(d.trim().to_string());
                        }
                        if let Some(b) = card.back.as_deref().filter(|s| !s.trim().is_empty()) {
                            def_parts.push(b.trim().to_string());
                        }
                        let vars = format_card_variables_text(card.variables.as_ref());
                        if !vars.is_empty() {
                            let joined = vars
                                .into_iter()
                                .map(|(k, v)| if k.is_empty() { v } else { format!("{k} = {v}") })
                                .collect::<Vec<_>>()
                                .join("; ");
                            def_parts.push(format!("Variables: {joined}"));
                        }
                        if let Some(e) = card.explanation.as_deref().filter(|s| !s.trim().is_empty()) {
                            def_parts.push(e.trim().to_string());
                        }
                        let definition = if def_parts.is_empty() {
                            "(No definition provided)".to_string()
                        } else {
                            def_parts.join("\n")
                        };
                        let req = ExplainFlashcardPayload { term, definition };
                        groq.explain_flashcard(&req).await
                    }
                })
                .await;

            let _ = entity.update(cx, |app, cx| {
                app.analytics.ai_loading.remove(&card_id);
                match resp {
                    Ok(r) => {
                        if let Some(t) = r.text {
                            app.analytics.ai_explanations.insert(card_id, t);
                        } else if r.error.as_deref() == Some("NO_KEY") {
                            app.set_toast(
                                "No API key configured — open Settings → AI Provider to add your key.",
                                true,
                                cx,
                            );
                        } else {
                            app.set_toast(
                                format!(
                                    "AI error: {} {}",
                                    r.error.unwrap_or_default(),
                                    r.detail.unwrap_or_default()
                                ),
                                true,
                                cx,
                            );
                        }
                    }
                    Err(e) => {
                        app.set_toast(format!("AI request failed: {e}"), true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn render_analytics(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active_tab = self.analytics.tab;

        let tab_pill = |id: &'static str,
                        label: &'static str,
                        icon_name: &'static str,
                        target: AnalyticsTab,
                        cx: &mut Context<Self>| {
            let is_active = active_tab == target;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(14.0))
                .py(px(7.0))
                .rounded(px(8.0))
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
                .when(is_active, |this| this.shadow(accent_glow_shadow()))
                .text_xs()
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(if is_active {
                    c(TEXT_ON_LIGHT)
                } else {
                    c(TEXT_MUTED)
                })
                .whitespace_nowrap()
                .cursor_pointer()
                .when(!is_active, |this| {
                    this.hover(|s| s.bg(c(BG_SURFACE)).text_color(c(TEXT_PRIMARY)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.analytics.tab = target;
                    cx.notify();
                }))
                .child(icon(
                    icon_name,
                    13.0,
                    if is_active {
                        c(TEXT_ON_LIGHT)
                    } else {
                        c(TEXT_MUTED)
                    },
                ))
                .child(label)
        };

        let header = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.0))
            .pb(px(14.0))
            .border_b_1()
            .border_color(c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .size(px(34.0))
                            .rounded(px(9.0))
                            .bg(c(ACCENT_TINT))
                            .border_1()
                            .border_color(c(BORDER_ACCENT))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("bar-chart", 17.0, c(ACCENT))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(
                                div()
                                    .font_family(crate::theme::font_display())
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("ANALYTICS & EDA"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c(TEXT_MUTED))
                                    .child("PRC ToS matrix, mastery telemetry, and statistical diagnostics"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .p(px(4.0))
                            .rounded(px(10.0))
                            .bg(c(BG_SURFACE_ALT))
                            .border_1()
                            .border_color(c(BORDER_SUBTLE))
                            .child(tab_pill(
                                "analytics-tab-tos",
                                "ToS Matrix",
                                "layers",
                                AnalyticsTab::TosMatrix,
                                cx,
                            ))
                            .child(tab_pill(
                                "analytics-tab-mastery",
                                "Mastery Analytics",
                                "trophy",
                                AnalyticsTab::Mastery,
                                cx,
                            ))
                            .child(tab_pill(
                                "analytics-tab-eda",
                                "Statistical EDA",
                                "sliders",
                                AnalyticsTab::StatisticalEda,
                                cx,
                            )),
                    )
                    .child(lab_button(
                        "analytics-refresh-btn",
                        "Refresh",
                        Some("refresh"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.analytics_refresh();
                            cx.notify();
                        }),
                    )),
            );

        let body: AnyElement = if !self.analytics.loaded {
            section_card("Ready to Analyze", "bar-chart", None)
                .child(empty_state_card(
                    "Analytics data not loaded yet",
                    "Click Refresh to query your ToS coverage, mastery stats, and statistical distributions.",
                ))
                .child(
                    div().flex().justify_center().child(lab_button(
                        "analytics-load-now",
                        "Load Analytics",
                        Some("refresh"),
                        BtnVariant::SolidAccent,
                        cx.listener(|this, _, _, cx| {
                            this.analytics_refresh();
                            cx.notify();
                        }),
                    )),
                )
                .into_any_element()
        } else {
            match active_tab {
                AnalyticsTab::TosMatrix => self.render_analytics_tos_tab(cx).into_any_element(),
                AnalyticsTab::Mastery => self.render_analytics_mastery_tab(cx).into_any_element(),
                AnalyticsTab::StatisticalEda => self.render_analytics_eda_tab().into_any_element(),
            }
        };

        let inspector_overlay = if self.analytics.inspector_open {
            Some(self.render_tos_inspector_modal(cx).into_any_element())
        } else {
            None
        };

        div()
            .relative()
            .size_full()
            .child(
                div()
                    .size_full()
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(1380.0))
                            .mx_auto()
                            .px(px(28.0))
                            .py(px(24.0))
                            .flex()
                            .flex_col()
                            .gap(px(20.0))
                            .child(header)
                            .child(body),
                    ),
            )
            .when_some(inspector_overlay, |this, overlay| this.child(overlay))
    }

    // ── Tab 1: ToS Matrix (2-Column Master-Detail + Card Inspector Modal) ──

    fn render_analytics_tos_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (total_cards, total_classified, total_unclassified) = match &self.analytics.matrix {
            Some(m) => (m.total_cards, m.total_classified, m.total_unclassified),
            None => (0, 0, 0),
        };
        let classified_pct = if total_cards > 0 {
            (total_classified as f64 / total_cards as f64) * 100.0
        } else {
            0.0
        };
        let total_subtopics = total_subtopic_count();
        let mut covered_subtopics = 0usize;
        if let Some(matrix) = &self.analytics.matrix {
            for subj in TOS_DATA {
                if let Some(s) = matrix.by_subject.get(subj.code) {
                    for topic in subj.topics {
                        for &sub in topic.subtopics {
                            let sid = subtopic_id(subj.code, sub);
                            if s.counts_by_tos_id.get(&sid).copied().unwrap_or(0) > 0 {
                                covered_subtopics += 1;
                            }
                        }
                    }
                }
            }
        }

        // 1. Compact Top KPI Strip
        let kpi_strip = div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(px(10.0))
            .child(kpi_tile(
                "TOTAL CARDS",
                format!("{total_cards}"),
                "Across all study decks".to_string(),
                c(TEXT_PRIMARY),
            ))
            .child(kpi_tile(
                "CLASSIFIED",
                if (classified_pct - 100.0).abs() < 0.05 {
                    "100%".to_string()
                } else {
                    format!("{classified_pct:.1}%")
                },
                format!("{total_classified} mapped to PRC ToS"),
                c(ACCENT),
            ))
            .child(kpi_tile(
                "UNCLASSIFIED",
                format!("{total_unclassified}"),
                "Pending ToS tag assignment".to_string(),
                if total_unclassified > 0 {
                    c(WARN)
                } else {
                    c(TEXT_MUTED)
                },
            ))
            .child(kpi_tile(
                "SUBTOPICS COVERED",
                format!("{covered_subtopics} / {total_subtopics}"),
                "Decimal ToS IDs with ≥1 card".to_string(),
                c(INFO),
            ));

        // Sub-mode switcher inside ToS Matrix (Hierarchy | Card Search)
        let tos_mode = self.analytics.tos_view_mode;
        let mode_pill = |id: &'static str,
                         label: &'static str,
                         icon_name: &'static str,
                         target: TosViewMode,
                         cx: &mut Context<Self>| {
            let active = tos_mode == target;
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .bg(if active {
                    c(ACCENT_TINT)
                } else {
                    rgba(0x000000_00).into()
                })
                .border_1()
                .border_color(if active {
                    c(ACCENT)
                } else {
                    rgba(0x000000_00).into()
                })
                .text_xs()
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(if active { c(ACCENT) } else { c(TEXT_MUTED) })
                .cursor_pointer()
                .when(!active, |this| {
                    this.hover(|s| s.bg(c(BG_SURFACE_HOVER)).text_color(c(TEXT_PRIMARY)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.analytics.tos_view_mode = target;
                    this.open_context_menu = None;
                    if target == TosViewMode::CardSearch && !this.analytics.card_search_loaded {
                        this.analytics_run_card_search(true, cx);
                    } else {
                        cx.notify();
                    }
                }))
                .child(icon(
                    icon_name,
                    12.5,
                    if active { c(ACCENT) } else { c(TEXT_MUTED) },
                ))
                .child(label)
        };

        let mode_bar = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .px(px(14.0))
            .py(px(10.0))
            .rounded(px(11.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(icon("layers", 15.0, c(ACCENT)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("TOS MATRIX"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(c(TEXT_MUTED))
                                    .child(if tos_mode == TosViewMode::CardSearch {
                                        "Full-text keyword search across questions, choices, formulas, tags, and decks"
                                    } else {
                                        "PRC Table of Specifications topic hierarchy and subtopic inspection"
                                    }),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .p(px(3.0))
                    .rounded(px(9.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .child(mode_pill(
                        "tos-mode-hierarchy",
                        "HIERARCHY",
                        "layers",
                        TosViewMode::Hierarchy,
                        cx,
                    ))
                    .child(mode_pill(
                        "tos-mode-card-search",
                        "CARD SEARCH",
                        "search",
                        TosViewMode::CardSearch,
                        cx,
                    )),
            );

        if tos_mode == TosViewMode::CardSearch {
            return div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(kpi_strip)
                .child(mode_bar)
                .child(self.render_analytics_card_search(cx));
        }

        // 2. Subject Filter Pills with per-subject card counts
        let mut filter_row = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.0));

        let mut pills = div().flex().flex_wrap().items_center().gap(px(6.0));
        for opt in FILTER_OPTIONS {
            let active = self.analytics.subject_filter == opt;
            let opt_count = if opt == "ALL" {
                total_cards
            } else {
                self.analytics
                    .matrix
                    .as_ref()
                    .and_then(|m| m.by_subject.get(opt))
                    .map(|s| s.total_cards)
                    .unwrap_or(0)
            };
            let accent = if opt == "ALL" {
                c(ACCENT)
            } else {
                subject_accent(opt)
            };
            let opt_str = opt.to_string();
            pills = pills.child(
                div()
                    .id(SharedString::from(format!("tos-filter-{opt}")))
                    .px(px(11.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
                    .bg(if active {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_SURFACE_ALT)
                    })
                    .border_1()
                    .border_color(if active {
                        accent
                    } else {
                        c(BORDER_DEFAULT)
                    })
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .cursor_pointer()
                    .when(!active, |this| {
                        this.hover(|s| s.bg(c(BG_SURFACE_HOVER)).border_color(c(BORDER_ACCENT)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.analytics.subject_filter = opt_str.clone();
                        if opt_str != "ALL" {
                            if let Some(subj) = TOS_DATA.iter().find(|s| s.code == opt_str) {
                                let still_visible = this
                                    .analytics
                                    .selected_parent_topic_id
                                    .as_deref()
                                    .is_some_and(|sel| subj.topics.iter().any(|t| t.id == sel));
                                if !still_visible {
                                    this.analytics.selected_parent_topic_id =
                                        subj.topics.first().map(|t| t.id.to_string());
                                }
                            }
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_family(font_ui())
                            .font_weight(FontWeight::BOLD)
                            .text_color(if active { accent } else { c(TEXT_SECONDARY) })
                            .child(opt),
                    )
                    .child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(4.0))
                            .bg(c(BG_BUTTON_DARK))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!("{opt_count}")),
                    ),
            );
        }

        // Compact per-subject coverage mini-summary on right side of pill bar
        let mut mini_cov = div().flex().flex_wrap().items_center().gap(px(10.0));
        for code in SUBJECTS {
            let (s_total, s_class) = self
                .analytics
                .matrix
                .as_ref()
                .and_then(|m| m.by_subject.get(code))
                .map(|s| (s.total_cards, s.classified_cards))
                .unwrap_or((0, 0));
            let pct = if s_total > 0 {
                (s_class as f64 / s_total as f64) * 100.0
            } else {
                0.0
            };
            mini_cov = mini_cov.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(
                        div()
                            .size(px(7.0))
                            .rounded_full()
                            .bg(subject_accent(code)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!("{code} {pct:.0}%")),
                    ),
            );
        }
        filter_row = filter_row
            .child(pills)
            .child(
                div()
                    .w(px(240.0))
                    .child(Input::new(&self.analytics.tos_search_input).appearance(true)),
            )
            .child(mini_cov);

        // Collect visible parent topics according to subject filter + search query
        let active_filter = self.analytics.subject_filter.as_str();
        let tos_query = self
            .analytics
            .tos_search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let visible_topics: Vec<(&'static str, &'static str, &'static TosTopic, i64)> = TOS_DATA
            .iter()
            .filter(|subj| active_filter == "ALL" || subj.code == active_filter)
            .flat_map(|subj| {
                let counts = self
                    .analytics
                    .matrix
                    .as_ref()
                    .and_then(|m| m.by_subject.get(subj.code))
                    .map(|s| &s.counts_by_tos_id);
                let q = tos_query.clone();
                subj.topics
                    .iter()
                    .filter(move |topic| {
                        if q.is_empty() {
                            return true;
                        }
                        topic.name.to_lowercase().contains(&q)
                            || topic.id.to_lowercase().contains(&q)
                            || topic
                                .subtopics
                                .iter()
                                .any(|st| st.to_lowercase().contains(&q))
                    })
                    .map(move |topic| {
                        let cnt = counts
                            .map(|c| parent_topic_card_count(c, subj.code, topic))
                            .unwrap_or(0);
                        (subj.code, subj.label, topic, cnt)
                    })
            })
            .collect();

        // Resolve active selected parent topic (default to first visible)
        let selected_entry = self
            .analytics
            .selected_parent_topic_id
            .as_deref()
            .and_then(|sel| visible_topics.iter().find(|(_, _, t, _)| t.id == sel))
            .or_else(|| visible_topics.first())
            .copied();

        let selected_id = selected_entry.map(|(_, _, t, _)| t.id);

        // Lookup map for topic performance stats
        let perf_map: HashMap<&str, &TosTopicPerformanceStat> = self
            .analytics
            .tos_performance
            .iter()
            .map(|p| (p.tos_topic_id.as_str(), p))
            .collect();

        // 3. Left Column: PRC TOPICS master list
        let mut left_list = div().w_full().flex().flex_col().gap(px(4.0));
        for &(subj_code, _subj_label, topic, cnt) in &visible_topics {
            let is_selected = selected_id == Some(topic.id);
            let tid = topic.id.to_string();
            let accent = subject_accent(subj_code);
            left_list = left_list.child(
                div()
                    .id(SharedString::from(format!("tos-master-{}", topic.id)))
                    .w_full()
                    .px(px(12.0))
                    .py(px(10.0))
                    .rounded(px(8.0))
                    .bg(if is_selected {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_SURFACE_ALT)
                    })
                    .border_1()
                    .border_color(if is_selected {
                        c(BORDER_ACCENT)
                    } else {
                        c(BORDER_SUBTLE)
                    })
                    .when(is_selected, |this| {
                        this.border_l_2().border_color(c(ACCENT))
                    })
                    .cursor_pointer()
                    .when(!is_selected, |this| {
                        this.hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.analytics.selected_parent_topic_id = Some(tid.clone());
                        cx.notify();
                    }))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(subject_badge(subj_code))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .text_color(if is_selected {
                                                c(ACCENT)
                                            } else {
                                                c(TEXT_MUTED)
                                            })
                                            .child(topic.id),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(if is_selected {
                                        FontWeight::BOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(if is_selected {
                                        c(TEXT_PRIMARY)
                                    } else {
                                        c(TEXT_SECONDARY)
                                    })
                                    .truncate()
                                    .child(topic.name),
                            ),
                    )
                    .child(
                        div()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(if cnt > 0 && is_selected {
                                c(BORDER_ACCENT)
                            } else {
                                c(BORDER_SUBTLE)
                            })
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(if cnt > 0 {
                                if is_selected {
                                    c(ACCENT)
                                } else {
                                    accent
                                }
                            } else {
                                c(TEXT_MUTED)
                            })
                            .flex_shrink_0()
                            .child(format!("{cnt}")),
                    ),
            );
        }

        let left_column = div()
            .w(px(330.0))
            .flex_shrink_0()
            .h_full()
            .rounded(px(12.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .shadow(subtle_card_shadows())
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .w_full()
                    .px(px(14.0))
                    .py(px(11.0))
                    .border_b_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_MUTED))
                            .child(format!("PRC TOPICS ({} TOPICS)", visible_topics.len())),
                    )
                    .child(icon("layers", 13.0, c(ACCENT))),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar_isolated()
                    .p(px(8.0))
                    .child(left_list),
            );

        // 4. Right Column: Selected Topic Detail + Subtopic Cards
        let right_column = if let Some((subj_code, subj_label, topic, topic_total)) = selected_entry
        {
            let counts = self
                .analytics
                .matrix
                .as_ref()
                .and_then(|m| m.by_subject.get(subj_code))
                .map(|s| &s.counts_by_tos_id);
            let accent = subject_accent(subj_code);
            let parent_tid = topic.id.to_string();
            let parent_name = topic.name.to_string();
            let parent_subj = subj_code.to_string();

            let mut subtopic_list = div().w_full().flex().flex_col().gap(px(8.0));

            for &sub_name in topic.subtopics {
                let sid = subtopic_id(subj_code, sub_name);
                let sub_count = counts
                    .and_then(|c| c.get(&sid).copied())
                    .unwrap_or(0);
                let perf = perf_map.get(sid.as_str()).copied();
                let perf_pill = match perf {
                    Some(p) if p.total_answers > 0 => {
                        let pct = p.accuracy.unwrap_or(0.0) * 100.0;
                        Some((
                            format!("{pct:.0}% · {} ans", p.total_answers),
                            accuracy_color(pct),
                        ))
                    }
                    _ => None,
                };

                let sid_click = sid.clone();
                let sname_click = sub_name.to_string();
                let scode_click = subj_code.to_string();
                let sid_btn = sid.clone();
                let sname_btn = sub_name.to_string();
                let scode_btn = subj_code.to_string();

                subtopic_list = subtopic_list.child(
                    div()
                        .id(SharedString::from(format!("tos-sub-row-{sid}")))
                        .w_full()
                        .px(px(14.0))
                        .py(px(12.0))
                        .rounded(px(10.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .cursor_pointer()
                        .hover(|s| {
                            s.bg(c(BG_SURFACE_HOVER))
                                .border_color(c(BORDER_ACCENT))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.analytics_inspect_subtopic(
                                sid_click.clone(),
                                sname_click.clone(),
                                scode_click.clone(),
                            );
                            cx.notify();
                        }))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.5))
                                                .rounded(px(4.0))
                                                .bg(c(BG_BUTTON_DARK))
                                                .border_1()
                                                .border_color(c(BORDER_DEFAULT))
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(accent)
                                                .child(sid.clone()),
                                        )
                                        .when_some(perf_pill, |this, (label, col)| {
                                            this.child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.5))
                                                    .rounded_full()
                                                    .bg(c(BG_BUTTON_DARK))
                                                    .border_1()
                                                    .border_color(c(BORDER_SUBTLE))
                                                    .text_xs()
                                                    .font_family(FONT_MONO)
                                                    .text_color(col)
                                                    .child(label),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(14.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(sub_name),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("tos-sub-btn-{sid}")))
                                .flex_shrink_0()
                                .px(px(11.0))
                                .py(px(6.0))
                                .rounded(px(7.0))
                                .bg(if sub_count > 0 {
                                    c(ACCENT_TINT)
                                } else {
                                    c(BG_BUTTON_DARK)
                                })
                                .border_1()
                                .border_color(if sub_count > 0 {
                                    c(BORDER_ACCENT)
                                } else {
                                    c(BORDER_SUBTLE)
                                })
                                .when(sub_count > 0, |this| {
                                    this.hover(|s| s.bg(c(ACCENT_TINT_HOVER)).border_color(c(ACCENT)))
                                })
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.analytics_inspect_subtopic(
                                        sid_btn.clone(),
                                        sname_btn.clone(),
                                        scode_btn.clone(),
                                    );
                                    cx.notify();
                                }))
                                .child(icon(
                                    "eye",
                                    12.0,
                                    if sub_count > 0 {
                                        c(ACCENT)
                                    } else {
                                        c(TEXT_MUTED)
                                    },
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if sub_count > 0 {
                                            c(ACCENT)
                                        } else {
                                            c(TEXT_MUTED)
                                        })
                                        .whitespace_nowrap()
                                        .child(format!("{sub_count} cards")),
                                ),
                        ),
                );
            }

            // Show any cards tagged directly to the parent `.0` ID so none are hidden
            let direct_parent_count = counts
                .and_then(|c| c.get(topic.id).copied())
                .unwrap_or(0);
            if direct_parent_count > 0 {
                let ptid = topic.id.to_string();
                let pname = format!("{} (direct parent tag)", topic.name);
                let psubj = subj_code.to_string();
                subtopic_list = subtopic_list.child(
                    div()
                        .id(SharedString::from(format!("tos-direct-{}", topic.id)))
                        .w_full()
                        .px(px(14.0))
                        .py(px(10.0))
                        .rounded(px(10.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .cursor_pointer()
                        .hover(|s| s.border_color(c(BORDER_ACCENT)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.analytics_inspect_subtopic(
                                ptid.clone(),
                                pname.clone(),
                                psubj.clone(),
                            );
                            cx.notify();
                        }))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_MUTED))
                                .child(format!("{} (Tagged directly to parent)", topic.id)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(ACCENT))
                                .child(format!("{direct_parent_count} cards")),
                        ),
                );
            }

            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(12.0))
                .bg(c(BG_SURFACE))
                .border_1()
                .border_color(c(BORDER_DEFAULT))
                .shadow(subtle_card_shadows())
                .flex()
                .flex_col()
                .overflow_hidden()
                .child(
                    div()
                        .w_full()
                        .px(px(20.0))
                        .py(px(16.0))
                        .border_b_1()
                        .border_color(c(BORDER_SUBTLE))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(14.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(subject_badge(subj_code))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .text_color(c(TEXT_MUTED))
                                                .child(format!(
                                                    "{subj_code}: {subj_label} · {topic_total} cards"
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(topic.name),
                                ),
                        )
                        .child(lab_button(
                            SharedString::from(format!("tos-inspect-all-{}", topic.id)),
                            "INSPECT ALL",
                            Some("eye"),
                            BtnVariant::SolidAccent,
                            cx.listener(move |this, _, _, cx| {
                                this.analytics_inspect_parent_topic(
                                    parent_tid.clone(),
                                    parent_name.clone(),
                                    parent_subj.clone(),
                                );
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar_isolated()
                        .p(px(16.0))
                        .child(subtopic_list),
                )
        } else {
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(px(12.0))
                .bg(c(BG_SURFACE))
                .border_1()
                .border_color(c(BORDER_DEFAULT))
                .p(px(24.0))
                .child(empty_state_card(
                    "No ToS topics match this filter",
                    "Select a different subject filter pill above to browse PRC topics.",
                ))
        };

        let master_detail = div()
            .w_full()
            .h(px(620.0))
            .min_h_0()
            .flex()
            .gap(px(14.0))
            .child(left_column)
            .child(right_column);

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(kpi_strip)
            .child(mode_bar)
            .child(filter_row)
            .child(master_detail)
    }

    // ── Shared Analytics Card Renderer (ToS Topic Viewer + ToS Card Search) ──

    fn render_analytics_card_item(
        &self,
        card: &CardByTosTopicItem,
        id_prefix: &str,
        fallback_tid: Option<&str>,
        total_cards: usize,
        show_jump: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let card_id = card.id.clone();
        let question_text = if card.preview.is_empty() {
            "(No text preview)".to_string()
        } else {
            card.preview.clone()
        };
        let resolved_tid = card
            .tos_topic_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or(fallback_tid);
        let is_mcq = card.card_type.eq_ignore_ascii_case("mcq");
        let is_formula = card.card_type.eq_ignore_ascii_case("formula");
        let correct_idx = parse_answer_index(card.answer.as_ref());

        // Left metadata pills (subject badge in search mode, deck name, #num, ToS tag)
        let mut meta_left = div().flex().flex_wrap().items_center().gap(px(6.0));
        if show_jump {
            meta_left = meta_left.child(subject_badge(&card.subject));
        }
        meta_left = meta_left
            .child(
                div()
                    .px(px(7.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .text_xs()
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(TEXT_PRIMARY))
                    .child(card.deck_name.to_uppercase()),
            )
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(c(BG_BUTTON_DARK))
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child(format!("#{}", card.card_number)),
            )
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(INFO))
                    .child(card.card_type.to_uppercase()),
            );

        // Right metadata pills (Jump button + ToS topic chip)
        let mut meta_right = div().flex().flex_wrap().items_center().gap(px(6.0));
        if show_jump {
            if let Some(tid) = card.tos_topic_id.as_deref().filter(|s| !s.trim().is_empty()) {
                let jump_subj = card.subject.clone();
                let jump_tid = tid.to_string();
                meta_right = meta_right.child(
                    div()
                        .id(SharedString::from(format!("{id_prefix}-jump-{card_id}")))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(5.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .cursor_pointer()
                        .hover(|s| {
                            s.bg(c(BG_SURFACE_HOVER))
                                .border_color(c(BORDER_ACCENT))
                                .text_color(c(ACCENT))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.analytics_jump_to_tos_topic(jump_subj.clone(), jump_tid.clone());
                            cx.notify();
                        }))
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .text_size(px(10.5))
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_SECONDARY))
                        .child(icon("layers", 11.0, c(TEXT_MUTED)))
                        .child("JUMP →"),
                );
            }
        }
        if let Some(tid) = resolved_tid {
            let label = if show_jump {
                let title = resolve_tos_subtopic_title(tid);
                if title == tid {
                    tid.to_string()
                } else {
                    let short: String = title.chars().take(38).collect();
                    if title.chars().count() > 38 {
                        format!("{short}…")
                    } else {
                        short
                    }
                }
            } else {
                tid.to_string()
            };
            meta_right = meta_right.child(
                div()
                    .px(px(7.0))
                    .py(px(2.5))
                    .rounded(px(5.0))
                    .bg(c(ACCENT_TINT))
                    .border_1()
                    .border_color(c(BORDER_ACCENT))
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(ACCENT))
                    .child(label),
            );
        } else if show_jump {
            meta_right = meta_right.child(
                div()
                    .px(px(7.0))
                    .py(px(2.5))
                    .rounded(px(5.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(WARN))
                    .child("Untagged"),
            );
        }

        let mut item = div()
            .w_full()
            .rounded(px(10.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .p(px(14.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(meta_left)
                    .child(meta_right),
            )
            .child(rich_text_block(&question_text, 13.5, c(TEXT_PRIMARY)));

        // MCQ choices grid (2-col or stacked if long) with green Correct highlight
        if is_mcq {
            if let Some(choices) = card.choices.as_ref().filter(|c| !c.is_empty()) {
                let stacked = should_stack_choices(choices);
                let mut grid = div().w_full().flex().flex_col().gap(px(6.0));
                let step = if stacked { 1 } else { 2 };
                for pair_start in (0..choices.len()).step_by(step) {
                    let mut row = div().w_full().flex().gap(px(8.0));
                    for (offset, choice) in choices[pair_start..(pair_start + step).min(choices.len())]
                        .iter()
                        .enumerate()
                    {
                        let idx = pair_start + offset;
                        let is_correct = correct_idx == Some(idx);
                        let letter = CHOICE_LETTERS.get(idx).copied().unwrap_or("?");
                        let choice_text = format_rich_text(choice);
                        row = row.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(10.0))
                                .py(px(8.0))
                                .rounded(px(7.0))
                                .bg(if is_correct {
                                    c(MCQ_CORRECT_BG)
                                } else {
                                    c(BG_BUTTON_DARK)
                                })
                                .border_1()
                                .border_color(if is_correct {
                                    c(ACCENT)
                                } else {
                                    c(BORDER_SUBTLE)
                                })
                                .flex()
                                .items_start()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_start()
                                        .gap(px(7.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if is_correct {
                                                    c(ACCENT)
                                                } else {
                                                    c(TEXT_MUTED)
                                                })
                                                .flex_shrink_0()
                                                .child(format!("[{letter}]")),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_xs()
                                                .text_color(if is_correct {
                                                    c(TEXT_PRIMARY)
                                                } else {
                                                    c(TEXT_SECONDARY)
                                                })
                                                .child(choice_text),
                                        ),
                                )
                                .when(is_correct, |this| {
                                    this.child(
                                        div()
                                            .px(px(6.0))
                                            .py(px(1.5))
                                            .rounded(px(4.0))
                                            .bg(c(ACCENT_TINT))
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(ACCENT))
                                            .flex_shrink_0()
                                            .child("✓ Correct"),
                                    )
                                }),
                        );
                    }
                    if !stacked && pair_start + 1 >= choices.len() {
                        row = row.child(div().flex_1());
                    }
                    grid = grid.child(row);
                }
                item = item.child(grid);
            }
        } else if is_formula {
            if let Some(tex) = card.latex.as_deref().filter(|s| !s.trim().is_empty()) {
                item = item.child(
                    div()
                        .w_full()
                        .px(px(12.0))
                        .py(px(10.0))
                        .rounded(px(7.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_ACCENT))
                        .flex()
                        .justify_center()
                        .child(typst_math_view(tex, 16.0, 620.0, "#00FF41")),
                );
            }
            if let Some(desc) = card.description.as_deref().filter(|s| !s.trim().is_empty()) {
                item = item.child(rich_text_block(desc, 12.5, c(TEXT_SECONDARY)));
            }
            let vars = format_card_variables_text(card.variables.as_ref());
            if !vars.is_empty() {
                let mut var_box = div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(7.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_wrap()
                    .gap_x(px(14.0))
                    .gap_y(px(4.0));
                for (sym, desc) in vars {
                    var_box = var_box.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .when(!sym.is_empty(), |this| {
                                this.child(
                                    div()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(ACCENT))
                                        .child(format_rich_text(&sym)),
                                )
                                .child(div().text_color(c(TEXT_MUTED)).child("="))
                            })
                            .child(
                                div()
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(format_rich_text(&desc)),
                            ),
                    );
                }
                item = item.child(var_box);
            }
        } else if let Some(back_or_latex) = card
            .back
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| card.latex.as_deref().filter(|s| !s.trim().is_empty()))
            .or_else(|| card.description.as_deref().filter(|s| !s.trim().is_empty()))
        {
            item = item.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(7.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .child(rich_text_block(back_or_latex, 12.5, c(TEXT_SECONDARY))),
            );
        }

        if let Some(expl) = card.explanation.as_deref().filter(|s| !s.trim().is_empty()) {
            item = item.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .child(rich_text_block(&format!("Note: {expl}"), 12.0, c(TEXT_MUTED))),
            );
        }

        if !card.tags.is_empty() {
            let mut tags_row = div().w_full().flex().flex_wrap().items_center().gap(px(5.0));
            for tag in card.tags.iter().take(8) {
                tags_row = tags_row.child(
                    div()
                        .px(px(6.0))
                        .py(px(1.5))
                        .rounded(px(4.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .text_size(px(10.0))
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child(format!("#{tag}")),
                );
            }
            item = item.child(tags_row);
        }

        // Unified Action Bar: Get Context split button + AI Explain toggle
        let ctx_data = build_analytics_card_context(card, total_cards);
        let ctx_text = build_text_explanation_prompt(&ctx_data);
        let ctx_visual = build_visual_breakdown_prompt(&ctx_data);
        let menu_key = format!("{id_prefix}-ctx-{card_id}");
        let menu_open = self.open_context_menu.as_deref() == Some(menu_key.as_str());
        let menu_toggle = menu_key.clone();

        let ai_open = self.analytics.ai_expanded.contains(&card_id);
        let ai_loading = self.analytics.ai_loading.contains(&card_id);
        let ai_cached = self.analytics.ai_explanations.get(&card_id).cloned();
        let card_for_ai = card.clone();

        item = item.child(
            div()
                .w_full()
                .pt(px(4.0))
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(get_context_split_button(
                    menu_key,
                    menu_open,
                    false,
                    cx.listener(move |this, _, _, cx| {
                        this.open_context_menu = None;
                        cx.write_to_clipboard(ClipboardItem::new_string(ctx_text.clone()));
                        this.set_toast("Copied Text Explanation context", false, cx);
                    }),
                    cx.listener(move |this, _, _, cx| {
                        this.open_context_menu = None;
                        cx.write_to_clipboard(ClipboardItem::new_string(ctx_visual.clone()));
                        this.set_toast("Copied Visual Breakdown (Image) context", false, cx);
                    }),
                    cx.listener(move |this, _, _, cx| {
                        if this.open_context_menu.as_deref() == Some(menu_toggle.as_str()) {
                            this.open_context_menu = None;
                        } else {
                            this.open_context_menu = Some(menu_toggle.clone());
                        }
                        cx.notify();
                    }),
                ))
                .child(lab_button(
                    SharedString::from(format!("{id_prefix}-ai-btn-{card_id}")),
                    if ai_open {
                        "Hide Explain"
                    } else if ai_cached.is_some() {
                        "Show Explain"
                    } else {
                        "AI Explain"
                    },
                    Some("sparkles"),
                    if ai_open {
                        BtnVariant::Primary
                    } else {
                        BtnVariant::DeckAction
                    },
                    cx.listener(move |this, _, _, cx| {
                        this.analytics_request_card_ai(card_for_ai.clone(), cx);
                    }),
                )),
        );

        if ai_open {
            let ai_copy = ai_cached.clone().unwrap_or_default();
            let ai_badge = active_ai_badge(&self.services.config);
            item = item.child(ai_explanation_panel(
                format!("{id_prefix}-ai-panel-{card_id}"),
                ai_badge,
                ai_loading,
                ai_cached.as_deref(),
                cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(ai_copy.clone()));
                    this.set_toast("Copied AI explanation", false, cx);
                }),
                cx.listener(|this, _, _, cx| {
                    this.analytics_close_inspector();
                    this.nav = NavTab::Settings;
                    cx.notify();
                }),
            ));
        }

        item
    }

    // ── ToS Matrix: Card Search Sub-View ────────────────────────────────────

    fn render_analytics_card_search(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let query_val = self.analytics.card_search_input.read(cx).value().to_string();
        let has_query = !query_val.trim().is_empty();
        let active_subj = self.analytics.card_search_subject.as_str();
        let active_class = self.analytics.card_search_class;
        let active_type = self.analytics.card_search_type.as_str();
        let total = self.analytics.card_search_total;
        let loaded_len = self.analytics.card_search_cards.len();
        let loading = self.analytics.card_search_loading;

        // Subject filter pills
        let mut subj_pills = div().flex().flex_wrap().items_center().gap(px(6.0));
        for opt in FILTER_OPTIONS {
            let is_active = active_subj == opt;
            let accent = if opt == "ALL" {
                c(ACCENT)
            } else {
                subject_accent(opt)
            };
            let opt_str = opt.to_string();
            subj_pills = subj_pills.child(
                div()
                    .id(SharedString::from(format!("cs-subj-{opt}")))
                    .px(px(11.0))
                    .py(px(5.5))
                    .rounded(px(7.0))
                    .bg(if is_active {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_BUTTON_DARK)
                    })
                    .border_1()
                    .border_color(if is_active {
                        accent
                    } else {
                        c(BORDER_DEFAULT)
                    })
                    .text_size(px(13.0))
                    .font_family(font_ui())
                    .font_weight(FontWeight::BOLD)
                    .text_color(if is_active { accent } else { c(TEXT_MUTED) })
                    .cursor_pointer()
                    .when(!is_active, |this| {
                        this.hover(|s| s.bg(c(BG_SURFACE_HOVER)).text_color(c(TEXT_PRIMARY)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.analytics.card_search_subject = opt_str.clone();
                        this.analytics_run_card_search(true, cx);
                    }))
                    .child(opt),
            );
        }

        // Classification segmented pills (All Cards | Classified | Untagged)
        let class_pill = |id: &'static str,
                          label: &'static str,
                          target: CardSearchClassFilter,
                          cx: &mut Context<Self>| {
            let is_active = active_class == target;
            div()
                .id(id)
                .px(px(10.0))
                .py(px(5.0))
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
                .text_xs()
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(if is_active {
                    c(ACCENT)
                } else {
                    c(TEXT_MUTED)
                })
                .cursor_pointer()
                .when(!is_active, |this| {
                    this.hover(|s| s.bg(c(BG_SURFACE_HOVER)).text_color(c(TEXT_PRIMARY)))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.analytics.card_search_class = target;
                    this.analytics_run_card_search(true, cx);
                }))
                .child(label)
        };

        let class_group = div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .p(px(3.0))
            .rounded(px(8.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_SUBTLE))
            .child(class_pill(
                "cs-class-all",
                "ALL CARDS",
                CardSearchClassFilter::All,
                cx,
            ))
            .child(class_pill(
                "cs-class-classified",
                "CLASSIFIED",
                CardSearchClassFilter::Classified,
                cx,
            ))
            .child(class_pill(
                "cs-class-untagged",
                "UNTAGGED",
                CardSearchClassFilter::Untagged,
                cx,
            ));

        // Card type filter pills (ALL | MCQ | FLASHCARD | FORMULA)
        let mut type_pills = div()
            .flex()
            .items_center()
            .gap(px(3.0))
            .p(px(3.0))
            .rounded(px(8.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_SUBTLE));
        for ct in CARD_SEARCH_TYPES {
            let is_active = active_type == ct;
            let ct_str = ct.to_string();
            type_pills = type_pills.child(
                div()
                    .id(SharedString::from(format!("cs-type-{ct}")))
                    .px(px(9.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .bg(if is_active {
                        c(0x00BFFF_1A)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .border_1()
                    .border_color(if is_active {
                        c(INFO)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .text_xs()
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_color(if is_active { c(INFO) } else { c(TEXT_MUTED) })
                    .cursor_pointer()
                    .when(!is_active, |this| {
                        this.hover(|s| s.bg(c(BG_SURFACE_HOVER)).text_color(c(TEXT_PRIMARY)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.analytics.card_search_type = ct_str.clone();
                        this.analytics_run_card_search(true, cx);
                    }))
                    .child(ct),
            );
        }

        // Search input box + Search / Clear buttons
        let search_bar = div()
            .w_full()
            .p(px(14.0))
            .rounded(px(12.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .shadow(subtle_card_shadows())
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.analytics.card_search_input).appearance(true)),
                    )
                    .when(has_query, |this| {
                        this.child(lab_button(
                            "cs-clear-btn",
                            "Clear",
                            Some("x"),
                            BtnVariant::Secondary,
                            cx.listener(|this, _, window, cx| {
                                this.analytics
                                    .card_search_input
                                    .update(cx, |st, cx| st.set_value("", window, cx));
                                this.analytics_run_card_search(true, cx);
                            }),
                        ))
                    })
                    .child(lab_button(
                        "cs-search-btn",
                        if loading { "Searching..." } else { "Search" },
                        Some("search"),
                        BtnVariant::Primary,
                        cx.listener(|this, _, _, cx| {
                            this.analytics_run_card_search(true, cx);
                        }),
                    )),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(subj_pills)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.0))
                            .child(type_pills)
                            .child(class_group),
                    ),
            );

        // Status strip
        let status_bar = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .px(px(2.0))
            .child(
                div()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child(if loading && loaded_len == 0 {
                        "Searching library...".to_string()
                    } else if total as usize > loaded_len {
                        format!("Found {total} cards (showing {loaded_len})")
                    } else {
                        format!("Found {total} cards")
                    }),
            )
            .child(lab_button(
                "cs-return-hierarchy",
                "Return to ToS Hierarchy",
                Some("layers"),
                BtnVariant::Ghost,
                cx.listener(|this, _, _, cx| {
                    this.analytics.tos_view_mode = TosViewMode::Hierarchy;
                    this.open_context_menu = None;
                    cx.notify();
                }),
            ));

        // Card results list
        let mut results_col = div().w_full().flex().flex_col().gap(px(12.0));
        if self.analytics.card_search_cards.is_empty() && !loading {
            results_col = results_col.child(empty_state_card(
                "No matching cards found",
                "Try a broader keyword or relax the subject, type, or classification filters above.",
            ));
        } else {
            for card in &self.analytics.card_search_cards {
                results_col = results_col.child(self.render_analytics_card_item(
                    card,
                    "cs",
                    None,
                    total.max(1) as usize,
                    true,
                    cx,
                ));
            }
        }

        let load_more_row = if (loaded_len as i64) < total {
            let remaining = total - loaded_len as i64;
            Some(
                div()
                    .w_full()
                    .pt(px(6.0))
                    .flex()
                    .justify_center()
                    .child(lab_button(
                        "cs-load-more",
                        if loading {
                            "Loading more...".to_string()
                        } else {
                            format!("Load More Cards ({loaded_len} of {total} · {remaining} remaining)")
                        },
                        Some("chevron-down"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            if !this.analytics.card_search_loading {
                                this.analytics_run_card_search(false, cx);
                            }
                        }),
                    )),
            )
        } else {
            None
        };

        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(search_bar)
            .child(status_bar)
            .child(results_col)
            .when_some(load_more_row, |this, btn| this.child(btn))
    }

    // ── ToS Card Inspector Modal ────────────────────────────────────────────

    fn render_tos_inspector_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let tid = self
            .analytics
            .inspected_topic_id
            .as_deref()
            .unwrap_or("—")
            .to_string();
        let tname = self.analytics.inspected_topic_name.clone();
        let subj = self.analytics.inspector_subject.clone();
        let total = self.analytics.inspected_total;
        let loaded_len = self.analytics.inspected_cards.len();
        let active_type = self.analytics.inspector_type_filter.as_str();
        let inspector_query = self
            .analytics
            .inspector_search_input
            .read(cx)
            .value()
            .trim()
            .to_lowercase();

        let filtered_cards: Vec<&CardByTosTopicItem> = self
            .analytics
            .inspected_cards
            .iter()
            .filter(|card| {
                let matches_type =
                    active_type == "ALL" || card.card_type.eq_ignore_ascii_case(active_type);
                let matches_q = inspector_query.is_empty()
                    || card.preview.to_lowercase().contains(&inspector_query)
                    || card.deck_name.to_lowercase().contains(&inspector_query)
                    || card
                        .tags
                        .iter()
                        .any(|t| t.to_lowercase().contains(&inspector_query));
                matches_type && matches_q
            })
            .collect();

        // Compact type filter chips
        let mut type_chips = div().flex().flex_wrap().items_center().gap(px(6.0));
        for t in INSPECTOR_TYPES {
            let is_active = active_type == t;
            let count = if t == "ALL" {
                loaded_len
            } else {
                self.analytics
                    .inspected_cards
                    .iter()
                    .filter(|c| c.card_type.eq_ignore_ascii_case(t))
                    .count()
            };
            if t != "ALL" && count == 0 {
                continue;
            }
            let t_str = t.to_string();
            type_chips = type_chips.child(
                div()
                    .id(SharedString::from(format!("tos-modal-type-{t}")))
                    .px(px(9.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .bg(if is_active {
                        c(ACCENT_TINT)
                    } else {
                        c(BG_BUTTON_DARK)
                    })
                    .border_1()
                    .border_color(if is_active {
                        c(ACCENT)
                    } else {
                        c(BORDER_SUBTLE)
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.analytics.inspector_type_filter = t_str.clone();
                        cx.notify();
                    }))
                    .text_xs()
                    .font_family(FONT_MONO)
                    .font_weight(if is_active {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if is_active {
                        c(ACCENT)
                    } else {
                        c(TEXT_SECONDARY)
                    })
                    .child(format!("{t} ({count})")),
            );
        }

        // Scrollable card items (unified renderer with AI Explain + Get Context)
        let mut card_list = div().w_full().flex().flex_col().gap(px(12.0));
        if filtered_cards.is_empty() {
            card_list = card_list.child(empty_state_card(
                "No cards found for this selection",
                "Try switching the type filter or inspecting another subtopic.",
            ));
        } else {
            for card in filtered_cards {
                card_list = card_list.child(self.render_analytics_card_item(
                    card,
                    "insp",
                    Some(&tid),
                    total.max(1) as usize,
                    false,
                    cx,
                ));
            }
        }

        div()
            .id("tos-inspector-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x000000_CC))
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.analytics_close_inspector();
                cx.notify();
            }))
            .child(
                div()
                    .id("tos-inspector-modal")
                    .w_full()
                    .max_w(px(860.0))
                    .h(px(640.0))
                    .rounded(px(14.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_ACCENT))
                    .shadow(subtle_card_shadows())
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    // Modal Header
                    .child(
                        div()
                            .w_full()
                            .px(px(20.0))
                            .py(px(14.0))
                            .border_b_1()
                            .border_color(c(BORDER_SUBTLE))
                            .bg(c(BG_SURFACE_ALT))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_wrap()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(subject_badge(&subj))
                                            .child(
                                                div()
                                                    .px(px(7.0))
                                                    .py(px(1.5))
                                                    .rounded(px(4.0))
                                                    .bg(c(ACCENT_TINT))
                                                    .border_1()
                                                    .border_color(c(BORDER_ACCENT))
                                                    .text_xs()
                                                    .font_family(FONT_MONO)
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(ACCENT))
                                                    .child(tid),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_family(FONT_MONO)
                                                    .text_color(c(TEXT_MUTED))
                                                    .child(if total as usize > loaded_len {
                                                        format!(
                                                            "{total} total cards (showing {loaded_len})"
                                                        )
                                                    } else {
                                                        format!("{total} total cards")
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .truncate()
                                            .child(tname),
                                    ),
                            )
                            .child(
                                div()
                                    .id("tos-inspector-close-x")
                                    .size(px(32.0))
                                    .rounded(px(7.0))
                                    .bg(c(BG_BUTTON_DARK))
                                    .border_1()
                                    .border_color(c(BORDER_DEFAULT))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| {
                                        s.bg(c(BG_SURFACE_HOVER))
                                            .border_color(c(BORDER_ACCENT))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.analytics_close_inspector();
                                        cx.notify();
                                    }))
                                    .child(icon("x", 15.0, c(TEXT_PRIMARY))),
                            ),
                    )
                    // Type filter strip
                    .when(loaded_len > 0, |this| {
                        this.child(
                            div()
                                .w_full()
                                .px(px(20.0))
                                .py(px(10.0))
                                .border_b_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(type_chips)
                                .child(
                                    div()
                                        .w(px(220.0))
                                        .child(
                                            Input::new(&self.analytics.inspector_search_input)
                                                .appearance(true),
                                        ),
                                )
                                .child(lab_button(
                                    "tos-inspector-close-btn",
                                    "Close",
                                    Some("x"),
                                    BtnVariant::Secondary,
                                    cx.listener(|this, _, _, cx| {
                                        this.analytics_close_inspector();
                                        cx.notify();
                                    }),
                                )),
                        )
                    })
                    // Scrollable Card List Body
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar_isolated()
                            .p(px(18.0))
                            .child(card_list),
                    ),
            )
    }

    // ── Tab 2: Mastery Analytics ────────────────────────────────────────────

    fn render_analytics_mastery_tab(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let g = self.analytics.global_stats.as_ref();
        let (total_decks, total_cards, mcq_answered, internalized, flashcard_count) = match g {
            Some(s) => (
                s.total_decks,
                s.total_cards,
                s.mcq_answered,
                s.internalized,
                s.flashcard_count,
            ),
            None => (0, 0, 0, 0, 0),
        };
        let intern_pct = if total_cards > 0 {
            (internalized as f64 / total_cards as f64) * 100.0
        } else {
            0.0
        };

        let kpis = div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(px(12.0))
            .child(kpi_tile(
                "TOTAL DECKS",
                format!("{total_decks}"),
                "Topics in library".to_string(),
                c(TEXT_PRIMARY),
            ))
            .child(kpi_tile(
                "TOTAL CARDS",
                format!("{total_cards}"),
                "All card types".to_string(),
                c(TEXT_PRIMARY),
            ))
            .child(kpi_tile(
                "MCQ ANSWERED",
                format!("{mcq_answered}"),
                "Unique MCQs attempted".to_string(),
                c(INFO),
            ))
            .child(kpi_tile(
                "INTERNALIZED",
                format!("{internalized}"),
                format!("{intern_pct:.1}% of library"),
                c(ACCENT),
            ))
            .child(kpi_tile(
                "FLASHCARDS",
                format!("{flashcard_count}"),
                "Flash, formula & concept".to_string(),
                c(WARN),
            ));

        // Per-subject Mastery & Content Coverage cards
        let progress_map: HashMap<&str, Option<f64>> = self
            .analytics
            .subject_progress
            .iter()
            .map(|r| (r.subject.as_str(), r.accuracy))
            .collect();

        let active_subjects = self.config.active_subjects();
        let mastery_cols = active_subjects.len().clamp(1, 5) as u16;
        let mut subj_cards = div()
            .w_full()
            .grid()
            .grid_cols(mastery_cols)
            .gap(px(10.0));
        for code in &active_subjects {
            let cov = self.analytics.content_coverage.get(code.as_str());
            let (topics, cards) = cov.map(|c| (c.topics, c.cards)).unwrap_or((0, 0));
            let acc_pct = progress_map
                .get(code.as_str())
                .copied()
                .flatten()
                .map(|a| a * 100.0);
            let rating_summary = self
                .analytics
                .gauntlet_eda
                .as_ref()
                .and_then(|e| e.current_ratings.get(code.as_str()));
            let (elo, peak, answers) = rating_summary
                .map(|r| (r.rating, r.peak, r.answers))
                .unwrap_or((500.0, 500.0, 0));
            let rank = elo_rank_label(elo, answers);
            let color_rgb = self.config.subject_color_rgb(code);
            let accent = c_rgb(color_rgb);
            let (badge_bg, badge_fg, badge_border, _) =
                crate::theme::subject_filter_active_colors_rgb(color_rgb);
            let display_label = self.config.subject_label(code);

            subj_cards = subj_cards.child(
                div()
                    .min_w_0()
                    .rounded(px(10.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(badge_bg)
                                    .border_1()
                                    .border_color(badge_border)
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(badge_fg)
                                    .child(display_label),
                            )
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(c(BG_BUTTON_DARK))
                                    .border_1()
                                    .border_color(c(BORDER_DEFAULT))
                                    .text_size(px(9.5))
                                    .font_family(FONT_MONO)
                                    .text_color(accent)
                                    .truncate()
                                    .child(rank),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child("ELO RATING"),
                                    )
                                    .child(
                                        div()
                                            .text_xl()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .child(format!("{elo:.0}")),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_end()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child("MASTERY"),
                                    )
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(
                                                acc_pct.map(accuracy_color).unwrap_or(c(TEXT_MUTED)),
                                            )
                                            .child(
                                                acc_pct
                                                    .map(|p| format!("{p:.1}%"))
                                                    .unwrap_or_else(|| "—".to_string()),
                                            ),
                                    ),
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
                                    .w(relative((acc_pct.unwrap_or(0.0) as f32 / 100.0).clamp(0.0, 1.0)))
                                    .bg(accent)
                                    .rounded_full(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!("{topics} decks · {cards} cards"))
                            .child(format!("Peak {peak:.0}")),
                    ),
            );
        }

        // Weak ToS Topics Spotlight
        let weak_section = if self.analytics.weak_topics.is_empty() {
            section_card("Weak ToS Topics Spotlight", "flame", Some("0 flagged".to_string())).child(
                empty_state_card(
                    "No weak topics detected",
                    "Topics appear here once they have at least 3 attempts and accuracy below 70%.",
                ),
            )
        } else {
            let mut list = div().w_full().flex().flex_col().gap(px(8.0));
            for w in &self.analytics.weak_topics {
                let pct = (w.accuracy * 100.0).clamp(0.0, 100.0);
                let col = if pct < 45.0 { c(DANGER) } else { c(WARN) };
                let bg = if pct < 45.0 {
                    c(DANGER_TINT)
                } else {
                    c(BG_SURFACE_ALT)
                };
                let border = if pct < 45.0 {
                    c(DANGER_BORDER)
                } else {
                    c(BORDER_SUBTLE)
                };
                list = list.child(
                    div()
                        .w_full()
                        .px(px(12.0))
                        .py(px(10.0))
                        .rounded(px(8.0))
                        .bg(bg)
                        .border_1()
                        .border_color(border)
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
                                .child(subject_badge(&w.subject))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .font_family(font_ui())
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(c(TEXT_PRIMARY))
                                                .truncate()
                                                .child(resolve_tos_subtopic_title(&w.tos_topic_id)),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .font_family(FONT_MONO)
                                                .text_color(c(TEXT_MUTED))
                                                .child(w.tos_topic_id.clone()),
                                        ),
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
                                        .w(px(100.0))
                                        .h(px(6.0))
                                        .rounded_full()
                                        .bg(c(BG_BUTTON_DARK))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative((pct as f32 / 100.0).clamp(0.0, 1.0)))
                                                .bg(col)
                                                .rounded_full(),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(44.0))
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(col)
                                        .child(format!("{pct:.0}%")),
                                )
                                .child(
                                    div()
                                        .w(px(76.0))
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_SECONDARY))
                                        .child(format!("{}W / {}A", w.wrong_answers, w.total_answers)),
                                )
                                .child({
                                    let drill_tid = w.tos_topic_id.clone();
                                    let drill_name = resolve_tos_subtopic_title(&w.tos_topic_id);
                                    lab_button(
                                        SharedString::from(format!("an-drill-{}", w.tos_topic_id)),
                                        "Drill",
                                        Some("zap"),
                                        BtnVariant::DeckAction,
                                        cx.listener(move |this, _, _, cx| {
                                            this.switch_nav(NavTab::LooksFam, cx);
                                            this.looksfam_open_learn_modal(
                                                format!("tos:{drill_tid}"),
                                                drill_name.clone(),
                                                0,
                                                cx,
                                            );
                                        }),
                                    )
                                }),
                        ),
                );
            }
            section_card(
                "Weak ToS Topics Diagnostic Matrix",
                "flame",
                Some(format!("{} weak topics · Click Drill to practice", self.analytics.weak_topics.len())),
            )
            .child(
                div()
                    .id("an-weak-scroll")
                    .w_full()
                    .max_h(px(290.0))
                    .overflow_y_scrollbar_isolated()
                    .pr(px(4.0))
                    .child(list),
            )
        };

        // Gauntlet Elo Trajectory — True Multi-Series Line Graph (replaces bar chart!)
        let trajectory_points = self
            .analytics
            .gauntlet_eda
            .as_ref()
            .map(|e| e.elo_trajectory.as_slice())
            .unwrap_or(&[]);

        let elo_filter = self.analytics.elo_filter.as_str();
        let mut elo_filter_bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.0))
            .p(px(3.0))
            .rounded(px(7.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_SUBTLE));
        for opt in ["ALL", "OVERALL", "MATH", "GEAS", "ELECS", "EST", "ECT"] {
            let active = elo_filter == opt;
            let opt_s = opt.to_string();
            elo_filter_bar = elo_filter_bar.child(
                div()
                    .id(SharedString::from(format!("an-elo-f-{opt}")))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(5.0))
                    .bg(if active {
                        c(ACCENT)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .font_family(font_ui())
                    .text_size(px(12.0))
                    .font_weight(if active {
                        FontWeight::BOLD
                    } else {
                        FontWeight::SEMIBOLD
                    })
                    .text_color(if active {
                        c(TEXT_ON_LIGHT)
                    } else {
                        c(TEXT_MUTED)
                    })
                    .cursor_pointer()
                    .hover(|s| if !active { s.text_color(c(TEXT_PRIMARY)) } else { s })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.analytics.elo_filter = opt_s.clone();
                        cx.notify();
                    }))
                    .child(opt),
            );
        }

        let trajectory_section = if trajectory_points.is_empty() {
            section_card("Gauntlet Elo Trajectory", "trophy", None).child(empty_state_card(
                "No Gauntlet runs recorded yet",
                "Complete a Gauntlet session to track your Elo progression over time.",
            ))
        } else {
            let skip = trajectory_points.len().saturating_sub(30);
            let recent: Vec<_> = trajectory_points.iter().skip(skip).collect();
            let x_labels: Vec<String> = recent
                .iter()
                .enumerate()
                .map(|(i, pt)| {
                    if pt.date.is_empty() {
                        format!("#{}", skip + i + 1)
                    } else {
                        pt.date.clone()
                    }
                })
                .collect();

            let series: Vec<ChartSeries> = match elo_filter {
                "OVERALL" => vec![ChartSeries {
                    name: "OVERALL".into(),
                    color: c(0xA855F7_FF),
                    dashed: false,
                    values: recent.iter().map(|p| p.overall).collect(),
                }],
                "MATH" => vec![ChartSeries {
                    name: "MATH".into(),
                    color: c(SUBJ_MATH),
                    dashed: false,
                    values: recent.iter().map(|p| p.math).collect(),
                }],
                "GEAS" => vec![ChartSeries {
                    name: "GEAS".into(),
                    color: c(SUBJ_GEAS),
                    dashed: false,
                    values: recent.iter().map(|p| p.geas).collect(),
                }],
                "ELECS" => vec![ChartSeries {
                    name: "ELECS".into(),
                    color: c(SUBJ_ELECS),
                    dashed: false,
                    values: recent.iter().map(|p| p.elecs).collect(),
                }],
                "EST" => vec![ChartSeries {
                    name: "EST".into(),
                    color: c(SUBJ_EST),
                    dashed: false,
                    values: recent.iter().map(|p| p.est).collect(),
                }],
                "ECT" => vec![ChartSeries {
                    name: "ECT".into(),
                    color: c(SUBJ_ECT),
                    dashed: false,
                    values: recent.iter().map(|p| p.ect).collect(),
                }],
                _ => vec![
                    ChartSeries {
                        name: "OVERALL".into(),
                        color: c(0xA855F7_FF),
                        dashed: true,
                        values: recent.iter().map(|p| p.overall).collect(),
                    },
                    ChartSeries {
                        name: "MATH".into(),
                        color: c(SUBJ_MATH),
                        dashed: false,
                        values: recent.iter().map(|p| p.math).collect(),
                    },
                    ChartSeries {
                        name: "GEAS".into(),
                        color: c(SUBJ_GEAS),
                        dashed: false,
                        values: recent.iter().map(|p| p.geas).collect(),
                    },
                    ChartSeries {
                        name: "ELECS".into(),
                        color: c(SUBJ_ELECS),
                        dashed: false,
                        values: recent.iter().map(|p| p.elecs).collect(),
                    },
                    ChartSeries {
                        name: "EST".into(),
                        color: c(SUBJ_EST),
                        dashed: false,
                        values: recent.iter().map(|p| p.est).collect(),
                    },
                    ChartSeries {
                        name: "ECT".into(),
                        color: c(SUBJ_ECT),
                        dashed: false,
                        values: recent.iter().map(|p| p.ect).collect(),
                    },
                ],
            };

            let all_vals: Vec<f64> = series
                .iter()
                .flat_map(|s| s.values.iter().flatten().copied())
                .collect();
            let raw_min = all_vals.iter().copied().fold(f64::INFINITY, f64::min).min(500.0);
            let raw_max = all_vals.iter().copied().fold(f64::NEG_INFINITY, f64::max).max(600.0);
            let mut y_min = (((raw_min - 40.0) / 100.0).floor() * 100.0).max(0.0);
            let mut y_max = ((raw_max + 40.0) / 100.0).ceil() * 100.0;
            if y_max - y_min < 200.0 {
                y_min = (y_min - 50.0).max(0.0);
                y_max = y_min + 200.0;
            }
            let step = (((y_max - y_min) / 4.0) / 50.0).ceil() * 50.0;
            y_max = y_min + step * 4.0;
            let y_ticks: Vec<(f64, String)> = (0..=4)
                .rev()
                .map(|i| {
                    let v = y_min + step * i as f64;
                    (v, format!("{v:.0}"))
                })
                .collect();

            section_card(
                "Gauntlet Elo Trajectory",
                "trophy",
                Some(format!("Last {} runs · Line Graph", recent.len())),
            )
            .child(elo_filter_bar)
            .child(render_multi_line_chart(
                x_labels,
                series,
                y_min,
                y_max,
                y_ticks,
                Some((500.0, "Base 500".into())),
                186.0,
                "No Elo points for this subject yet.",
            ))
        };

        // Speed vs Par Performance — Par Benchmark Track + 3 KPI Summary Strip
        let speed_items = self
            .analytics
            .gauntlet_eda
            .as_ref()
            .map(|e| e.speed_par.as_slice())
            .unwrap_or(&[]);

        let speed_section = if speed_items.is_empty() {
            section_card("Speed vs Par Performance", "clock", None).child(empty_state_card(
                "No timing telemetry yet",
                "Answer questions in Gauntlet to compare your pace against target par times.",
            ))
        } else {
            let mut weighted_ratio_sum = 0.0f64;
            let mut total_ans_sum = 0i64;
            let mut fast_wrong_est = 0i64;
            for item in speed_items {
                weighted_ratio_sum += item.speed_ratio * (item.total_answers as f64);
                total_ans_sum += item.total_answers;
                fast_wrong_est += (item.fast_wrong_rate * item.total_answers as f64).round() as i64;
            }
            let overall_pace = if total_ans_sum > 0 {
                weighted_ratio_sum / total_ans_sum as f64
            } else {
                1.0
            };
            let rushed_rate = if total_ans_sum > 0 {
                (fast_wrong_est as f64 / total_ans_sum as f64) * 100.0
            } else {
                0.0
            };

            let mut rows = div().w_full().flex().flex_col().gap(px(10.0));
            // Scale header showing 0% | 100% PAR | 200%
            rows = rows.child(
                div()
                    .w_full()
                    .px(px(14.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(9.5))
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child("SUBJECT & ACTUAL VS PAR")
                    .child(
                        div()
                            .w(px(260.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child("0% (Fast)")
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(INFO))
                                    .child("100% PAR"),
                            )
                            .child("200% (Slow)"),
                    )
                    .child("DELTA & FAST-WRONG"),
            );

            for item in speed_items {
                let ratio_pct = (item.speed_ratio * 100.0).clamp(0.0, 220.0);
                // Map 0..200% onto 0.0..1.0 so 100% PAR sits dead-center at 0.50!
                let fill = (item.speed_ratio as f32 / 2.0).clamp(0.02, 1.0);
                let delta_s = (item.avg_time_ms - item.avg_par_ms) / 1000.0;
                let (pace_color, delta_str) = if item.speed_ratio <= 1.0 {
                    (c(ACCENT), format!("{delta_s:+.1}s"))
                } else if item.speed_ratio <= 1.25 {
                    (c(WARN), format!("{delta_s:+.1}s"))
                } else {
                    (c(DANGER), format!("{delta_s:+.1}s"))
                };
                let fw_pct = item.fast_wrong_rate * 100.0;
                let fw_col = if fw_pct > 15.0 { c(DANGER) } else { c(TEXT_MUTED) };

                rows = rows.child(
                    div()
                        .w_full()
                        .px(px(14.0))
                        .py(px(11.0))
                        .rounded(px(9.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(14.0))
                        .child(
                            div()
                                .w(px(220.0))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(subject_badge(&item.subject))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(1.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c(TEXT_PRIMARY))
                                                .child(format!(
                                                    "{:.1}s / {:.1}s par",
                                                    item.avg_time_ms / 1000.0,
                                                    item.avg_par_ms / 1000.0
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .font_family(FONT_MONO)
                                                .text_color(c(TEXT_MUTED))
                                                .child(format!("{} answers", item.total_answers)),
                                        ),
                                ),
                        )
                        // Par Benchmark Bullet Track with vertical 100% PAR marker at 50%
                        .child(
                            div()
                                .relative()
                                .w(px(260.0))
                                .h(px(18.0))
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(10.0))
                                        .rounded_full()
                                        .bg(c(BG_BUTTON_DARK))
                                        .border_1()
                                        .border_color(c(BORDER_DEFAULT))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative(fill))
                                                .bg(pace_color)
                                                .rounded_full(),
                                        ),
                                )
                                // Crisp vertical 100% PAR target line
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(129.0))
                                        .top_0()
                                        .bottom_0()
                                        .w(px(2.0))
                                        .rounded_full()
                                        .bg(c(INFO)),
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
                                        .px(px(7.0))
                                        .py(px(2.5))
                                        .rounded(px(5.0))
                                        .bg(c(BG_BUTTON_DARK))
                                        .border_1()
                                        .border_color(pace_color)
                                        .font_family(FONT_MONO)
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(pace_color)
                                        .child(format!("{delta_str} ({ratio_pct:.0}%)")),
                                )
                                .child(
                                    div()
                                        .px(px(7.0))
                                        .py(px(2.5))
                                        .rounded(px(5.0))
                                        .bg(if fw_pct > 15.0 {
                                            c(DANGER_TINT)
                                        } else {
                                            c(BG_BUTTON_DARK)
                                        })
                                        .border_1()
                                        .border_color(if fw_pct > 15.0 {
                                            c(DANGER_BORDER)
                                        } else {
                                            c(BORDER_SUBTLE)
                                        })
                                        .font_family(FONT_MONO)
                                        .text_size(px(10.5))
                                        .text_color(fw_col)
                                        .child(format!("Fast-wrong {fw_pct:.0}%")),
                                ),
                        ),
                );
            }

            let kpi_strip = div()
                .w_full()
                .pt(px(4.0))
                .flex()
                .flex_wrap()
                .gap(px(10.0))
                .child(kpi_tile(
                    "PACE FACTOR",
                    format!("{overall_pace:.2}x"),
                    if overall_pace <= 1.0 {
                        "Ahead of Par".into()
                    } else {
                        "Deliberate Pacing".into()
                    },
                    if overall_pace <= 1.0 { c(ACCENT) } else { c(WARN) },
                ))
                .child(kpi_tile(
                    "IMPULSIVE ERRORS",
                    format!("{fast_wrong_est}"),
                    "< 25% Par Time mistakes".into(),
                    if fast_wrong_est > 10 { c(WARN) } else { c(INFO) },
                ))
                .child(kpi_tile(
                    "RUSHED MISTAKE RATE",
                    format!("{rushed_rate:.1}%"),
                    "Share of fast-wrong answers".into(),
                    if rushed_rate > 15.0 { c(DANGER) } else { c(ACCENT) },
                ));

            section_card(
                "Speed vs Par Performance",
                "clock",
                Some("Blue line = 100% Target Par".into()),
            )
            .child(rows)
            .child(kpi_strip)
        };

        // Endurance & Streak Vertical Histogram on Mastery tab (matching Electron)
        let endurance_mastery = match self.analytics.gauntlet_eda.as_ref().map(|e| &e.endurance) {
            Some(end) if end.total_runs > 0 => {
                let max_bucket = end
                    .streak_buckets
                    .iter()
                    .map(|b| b.count)
                    .max()
                    .unwrap_or(1)
                    .max(1);
                let mut hist = div()
                    .w_full()
                    .flex_1()
                    .min_h(px(180.0))
                    .px(px(14.0))
                    .pt(px(14.0))
                    .pb(px(10.0))
                    .rounded(px(9.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .items_end()
                    .gap(px(12.0));
                for (bi, b) in end.streak_buckets.iter().enumerate() {
                    let h = ((b.count as f32 / max_bucket as f32) * 130.0).max(8.0);
                    let col = match bi {
                        0 => c(TEXT_MUTED),
                        1 => c(INFO),
                        2 => c(SUBJ_MATH),
                        _ => c(ACCENT),
                    };
                    hist = hist.child(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .flex_col()
                            .justify_end()
                            .items_center()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(col)
                                    .child(format!("{}", b.count)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(64.0))
                                    .h(px(h))
                                    .rounded_t(px(5.0))
                                    .bg(col),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child(format!("{} streak", b.bucket)),
                            ),
                    );
                }
                let end_kpis = div()
                    .w_full()
                    .pt(px(4.0))
                    .flex()
                    .flex_wrap()
                    .gap(px(10.0))
                    .child(kpi_tile(
                        "AVG DURATION",
                        format!("{:.0}s", end.avg_run_duration_sec),
                        "Per Gauntlet run".into(),
                        c(TEXT_PRIMARY),
                    ))
                    .child(kpi_tile(
                        "AVG SCORE",
                        format!("{:.1}", end.avg_run_score),
                        format!("{:.1} Qs / run", end.avg_questions_per_run),
                        c(ACCENT),
                    ))
                    .child(kpi_tile(
                        "TOTAL ANSWERS",
                        format!("{}", end.total_answers),
                        format!("Best streak {}", end.best_streak_overall),
                        c(ACCENT),
                    ));
                Some(
                    section_card(
                        "Gauntlet Endurance & Streak Distribution",
                        "flame",
                        Some(format!("{} runs · Best streak {}", end.total_runs, end.best_streak_overall)),
                    )
                    .h_full()
                    .child(hist)
                    .child(end_kpis),
                )
            }
            _ => None,
        };

        let mut root = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(kpis)
            .child(section_card("Per-Subject Mastery & Elo", "trophy", None).child(subj_cards))
            .child(
                div()
                    .w_full()
                    .grid()
                    .grid_cols(2)
                    .gap(px(14.0))
                    .child(weak_section)
                    .child(trajectory_section),
            );

        if let Some(end_sec) = endurance_mastery {
            root = root.child(
                div()
                    .w_full()
                    .grid()
                    .grid_cols(2)
                    .gap(px(14.0))
                    .child(speed_section)
                    .child(end_sec),
            );
        } else {
            root = root.child(speed_section);
        }

        root
    }

    // ── Tab 3: Statistical EDA ──────────────────────────────────────────────

    fn render_analytics_eda_tab(&self) -> impl IntoElement {
        // 1. Answer Position Bias Analysis (A / B / C / D)
        let mut overall_counts = [0i64; 4];
        for item in &self.analytics.answer_positions {
            if let Some(pos) = item.position {
                if (0..=3).contains(&pos) {
                    overall_counts[pos as usize] += item.count;
                }
            }
        }
        let overall_total: i64 = overall_counts.iter().sum();
        let overall_chi = chi_square_uniform(&overall_counts);
        let overall_skewed = overall_total > 0
            && overall_counts
                .iter()
                .any(|&cnt| (cnt as f64 / overall_total as f64) > 0.30);

        let mut bias_bars = div().w_full().flex().flex_wrap().gap(px(10.0));
        for idx in 0..4 {
            let cnt = overall_counts[idx];
            let pct = if overall_total > 0 {
                (cnt as f64 / overall_total as f64) * 100.0
            } else {
                0.0
            };
            let skewed = overall_total > 0 && pct > 30.0;
            let bar_col = if skewed { c(WARN) } else { c(ACCENT) };
            bias_bars = bias_bars.child(
                div()
                    .flex_1()
                    .min_w(px(130.0))
                    .rounded(px(9.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_1()
                    .border_color(if skewed { c(WARN) } else { c(BORDER_SUBTLE) })
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(bar_col)
                                    .child(format!("Option {}", CHOICE_LETTERS[idx])),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!("{pct:.1}%")),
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
                                    .w(relative((pct as f32 / 50.0).clamp(0.0, 1.0)))
                                    .bg(bar_col)
                                    .rounded_full(),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!("{cnt} MCQs")),
                    ),
            );
        }

        // Per-subject Answer Position matrix
        let mut by_subj_counts: HashMap<&str, [i64; 4]> = HashMap::new();
        for row in &self.analytics.answer_positions_by_subject {
            if let Some(pos) = row.position {
                if (0..=3).contains(&pos) {
                    let entry = by_subj_counts.entry(row.subject.as_str()).or_insert([0; 4]);
                    entry[pos as usize] += row.count;
                }
            }
        }
        let mut subj_bias_rows = div().w_full().flex().flex_col().gap(px(6.0));
        for code in SUBJECTS {
            let counts = by_subj_counts.get(code).copied().unwrap_or([0; 4]);
            let tot: i64 = counts.iter().sum();
            let chi = chi_square_uniform(&counts);
            let skewed = tot > 0 && counts.iter().any(|&cnt| (cnt as f64 / tot as f64) > 0.30);
            let mut row = div()
                .w_full()
                .px(px(12.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(if skewed { c(WARN) } else { c(BORDER_SUBTLE) })
                .overflow_hidden()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().w(px(54.0)).flex_shrink_0().child(subject_badge(code)));
            for idx in 0..4 {
                let pct = if tot > 0 {
                    (counts[idx] as f64 / tot as f64) * 100.0
                } else {
                    0.0
                };
                let (cell_bg, cell_fg) = if tot == 0 {
                    (c(BG_BUTTON_DARK), c(TEXT_MUTED))
                } else if pct > 30.0 {
                    (c(0xFFB800_26), c(WARN))
                } else if pct >= 26.0 {
                    (c(0x00FF41_22), c(ACCENT))
                } else if pct >= 22.0 {
                    (c(0x00FF41_12), c(TEXT_PRIMARY))
                } else {
                    (c(BG_BUTTON_DARK), c(TEXT_SECONDARY))
                };
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(px(6.0))
                        .py(px(4.0))
                        .rounded(px(5.0))
                        .bg(cell_bg)
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(if pct > 26.0 { FontWeight::BOLD } else { FontWeight::NORMAL })
                        .text_color(cell_fg)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(format!("{}: {pct:.1}%", CHOICE_LETTERS[idx])),
                );
            }
            row = row.child(
                div()
                    .w(px(82.0))
                    .flex_shrink_0()
                    .text_right()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(if skewed { c(WARN) } else { c(TEXT_MUTED) })
                    .whitespace_nowrap()
                    .child(if skewed {
                        format!("χ²={chi:.1} !")
                    } else {
                        format!("χ²={chi:.1} OK")
                    }),
            );
            subj_bias_rows = subj_bias_rows.child(row);
        }

        let bias_section = section_card(
            "Answer Position Bias Analysis (A / B / C / D)",
            "shield",
            Some(if overall_skewed {
                format!("χ² = {overall_chi:.1} · Skew >30%")
            } else {
                format!("χ² = {overall_chi:.1} · Balanced")
            }),
        )
        .child(bias_bars)
        .child(subj_bias_rows);

        // 2. Question Stem Length Distribution
        let len_labels = ["<60", "60-120", "120-200", "200-320", "320+"];
        let mut len_buckets = [0i64; 5];
        let mut len_by_subj: HashMap<&str, Vec<f64>> = HashMap::new();
        for item in &self.analytics.question_lengths {
            let l = item.qlen.max(0);
            let idx = if l < 60 {
                0
            } else if l < 120 {
                1
            } else if l < 200 {
                2
            } else if l < 320 {
                3
            } else {
                4
            };
            len_buckets[idx] += 1;
            len_by_subj
                .entry(item.subject.as_str())
                .or_default()
                .push(l as f64);
        }
        let len_max = (*len_buckets.iter().max().unwrap_or(&1)).max(1);
        let len_section = if self.analytics.question_lengths.is_empty() {
            section_card("Question Stem Length Distribution", "layers", None).child(empty_state_card(
                "No MCQ stems found",
                "Import MCQ decks to inspect character length distributions.",
            ))
        } else {
            let mut hist = div()
                .w_full()
                .h(px(140.0))
                .px(px(14.0))
                .pt(px(14.0))
                .pb(px(8.0))
                .rounded(px(9.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .items_end()
                .gap(px(12.0));
            for i in 0..5 {
                let cnt = len_buckets[i];
                let h = ((cnt as f32 / len_max as f32) * 86.0).max(if cnt > 0 { 6.0 } else { 2.0 });
                hist = hist.child(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_SECONDARY))
                                .child(format!("{cnt}")),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(h))
                                .rounded_t(px(4.0))
                                .bg(c(ACCENT)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_MUTED))
                                .child(len_labels[i]),
                        ),
                );
            }
            let mut stats_row = div().w_full().flex().flex_col().gap(px(5.0));
            for code in self.config.active_subjects() {
                let vals = len_by_subj.remove(code.as_str()).unwrap_or_default();
                let (mean, med, p90) = summary_stats(vals);
                let col = c_rgb(self.config.subject_color_rgb(&code));
                stats_row = stats_row.child(
                    div()
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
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
                                .child(div().size(px(7.0)).rounded_full().bg(col))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(col)
                                        .child(self.config.subject_label(&code)),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_SECONDARY))
                                .child(format!("μ {mean:.0} · med {med:.0} · p90 {p90:.0} ch")),
                        ),
                );
            }
            section_card(
                "Question Stem Length Distribution",
                "layers",
                Some(format!("{} MCQs", self.analytics.question_lengths.len())),
            )
            .child(hist)
            .child(stats_row)
        };

        // 3. Response Time Distribution
        let rt_labels = ["<3s", "3-6s", "6-12s", "12-25s", "25s+"];
        let mut rt_buckets = [0i64; 5];
        let mut rt_by_subj: HashMap<&str, Vec<f64>> = HashMap::new();
        for item in &self.analytics.response_times {
            let sec = (item.response_ms.max(0) as f64) / 1000.0;
            let idx = if sec < 3.0 {
                0
            } else if sec < 6.0 {
                1
            } else if sec < 12.0 {
                2
            } else if sec < 25.0 {
                3
            } else {
                4
            };
            rt_buckets[idx] += 1;
            rt_by_subj
                .entry(item.subject.as_str())
                .or_default()
                .push(sec);
        }
        let rt_max = (*rt_buckets.iter().max().unwrap_or(&1)).max(1);
        let rt_section = if self.analytics.response_times.is_empty() {
            section_card("Response Time Distribution", "clock", None).child(empty_state_card(
                "No response times logged yet",
                "Study in Learn or Flashcard mode to record response time telemetry.",
            ))
        } else {
            let mut hist = div()
                .w_full()
                .h(px(140.0))
                .px(px(14.0))
                .pt(px(14.0))
                .pb(px(8.0))
                .rounded(px(9.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .items_end()
                .gap(px(12.0));
            for i in 0..5 {
                let cnt = rt_buckets[i];
                let h = ((cnt as f32 / rt_max as f32) * 86.0).max(if cnt > 0 { 6.0 } else { 2.0 });
                hist = hist.child(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_SECONDARY))
                                .child(format!("{cnt}")),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(h))
                                .rounded_t(px(4.0))
                                .bg(c(ACCENT)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_MUTED))
                                .child(rt_labels[i]),
                        ),
                );
            }
            let mut stats_row = div().w_full().flex().flex_col().gap(px(5.0));
            for code in self.config.active_subjects() {
                let vals = rt_by_subj.remove(code.as_str()).unwrap_or_default();
                let (mean, med, _p90) = summary_stats(vals);
                let col = c_rgb(self.config.subject_color_rgb(&code));
                stats_row = stats_row.child(
                    div()
                        .w_full()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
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
                                .child(div().size(px(7.0)).rounded_full().bg(col))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(col)
                                        .child(self.config.subject_label(&code)),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_SECONDARY))
                                .child(format!("μ {mean:.1}s · med {med:.1}s")),
                        ),
                );
            }
            section_card(
                "Response Time Distribution",
                "clock",
                Some(format!("{} samples", self.analytics.response_times.len())),
            )
            .child(hist)
            .child(stats_row)
        };

        // 4. Gauntlet Endurance & Failure Modes
        let endurance_section = match self.analytics.gauntlet_eda.as_ref().map(|e| &e.endurance) {
            Some(end) if end.total_runs > 0 => {
                let mut streak_col = div()
                    .flex_1()
                    .min_w(px(260.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_MUTED))
                            .child("STREAK BUCKETS"),
                    );
                for b in &end.streak_buckets {
                    streak_col = streak_col.child(
                        div()
                            .w_full()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(c(BG_SURFACE_ALT))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .w(px(68.0))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(b.bucket.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(c(BG_BUTTON_DARK))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative((b.pct as f32 / 100.0).clamp(0.0, 1.0)))
                                            .bg(c(ACCENT))
                                            .rounded_full(),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(74.0))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(format!("{} ({:.0}%)", b.count, b.pct)),
                            ),
                    );
                }

                let mut fail_col = div()
                    .flex_1()
                    .min_w(px(260.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_MUTED))
                            .child("FAILURE MODES"),
                    );
                for f in &end.failure_modes {
                    let col = if f.mode.to_lowercase().contains("timeout") {
                        c(WARN)
                    } else {
                        c(DANGER)
                    };
                    fail_col = fail_col.child(
                        div()
                            .w_full()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(c(BG_SURFACE_ALT))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .w(px(110.0))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(f.mode.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(6.0))
                                    .rounded_full()
                                    .bg(c(BG_BUTTON_DARK))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative((f.pct as f32 / 100.0).clamp(0.0, 1.0)))
                                            .bg(col)
                                            .rounded_full(),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(74.0))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(format!("{} ({:.0}%)", f.count, f.pct)),
                            ),
                    );
                }

                let _ = streak_col;
                section_card(
                    "Gauntlet Failure Modes & Run Summary",
                    "flame",
                    Some(format!(
                        "{} runs · best streak {}",
                        end.total_runs, end.best_streak_overall
                    )),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .gap(px(10.0))
                        .child(kpi_tile(
                            "AVG DURATION",
                            format!("{:.0}s", end.avg_run_duration_sec),
                            "Per Gauntlet run".to_string(),
                            c(TEXT_PRIMARY),
                        ))
                        .child(kpi_tile(
                            "AVG SCORE",
                            format!("{:.1}", end.avg_run_score),
                            format!("{:.1} Qs / run", end.avg_questions_per_run),
                            c(ACCENT),
                        ))
                        .child(kpi_tile(
                            "BEST STREAK",
                            format!("{}", end.best_streak_overall),
                            format!("{} total answers", end.total_answers),
                            c(ACCENT),
                        )),
                )
                .child(fail_col)
            }
            _ => section_card("Gauntlet Failure Modes & Run Summary", "flame", None).child(
                empty_state_card(
                    "No Gauntlet run data yet",
                    "Complete Gauntlet runs to populate failure mode analysis.",
                ),
            ),
        };

        // ── 5. One-Way ANOVA — Question Length Across Subjects ──────────────────
        let anova_section = {
            let mut groups: HashMap<String, Vec<f64>> = HashMap::new();
            for item in &self.analytics.question_lengths {
                if item.qlen > 0 {
                    groups
                        .entry(item.subject.clone())
                        .or_default()
                        .push(item.qlen as f64);
                }
            }
            let active_subjects = self.config.active_subjects();
            let mut group_stats: Vec<(String, usize, f64)> = Vec::new();
            let mut grand_sum = 0.0f64;
            let mut grand_n = 0usize;
            for sub in &active_subjects {
                let vals = groups.get(sub).map(Vec::as_slice).unwrap_or(&[]);
                let n = vals.len();
                let mean = if n > 0 {
                    vals.iter().sum::<f64>() / n as f64
                } else {
                    0.0
                };
                grand_sum += vals.iter().sum::<f64>();
                grand_n += n;
                group_stats.push((sub.clone(), n, mean));
            }
            let non_empty: Vec<&(String, usize, f64)> =
                group_stats.iter().filter(|(_, n, _)| *n > 0).collect();
            let k = non_empty.len();
            let grand_mean = if grand_n > 0 {
                grand_sum / grand_n as f64
            } else {
                0.0
            };
            let mut ss_between = 0.0f64;
            let mut ss_within = 0.0f64;
            for (sub, n, mean) in &non_empty {
                ss_between += (*n as f64) * (*mean - grand_mean).powi(2);
                if let Some(vals) = groups.get(sub) {
                    for &v in vals {
                        ss_within += (v - *mean).powi(2);
                    }
                }
            }
            let df_between = k.saturating_sub(1);
            let df_within = grand_n.saturating_sub(k);
            let f_stat = if df_between > 0 && df_within > 0 && ss_within > 0.0 {
                (ss_between / df_between as f64) / (ss_within / df_within as f64)
            } else {
                0.0
            };
            let eta_sq = if (ss_between + ss_within) > 0.0 {
                ss_between / (ss_between + ss_within)
            } else {
                0.0
            };
            let max_mean = group_stats
                .iter()
                .map(|(_, _, m)| *m)
                .fold(1.0f64, f64::max);

            let mut bars = div().w_full().flex().flex_col().gap(px(6.0));
            for (sub, n, mean) in &group_stats {
                let col = c_rgb(self.config.subject_color_rgb(sub));
                let frac = (*mean / max_mean).clamp(0.0, 1.0) as f32;
                bars = bars.child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .w(px(56.0))
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(col)
                                .truncate()
                                .child(self.config.subject_label(sub)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h(px(7.0))
                                .rounded_full()
                                .bg(c(BG_BUTTON_DARK))
                                .overflow_hidden()
                                .child(div().h_full().w(relative(frac)).bg(col).rounded_full()),
                        )
                        .child(
                            div()
                                .w(px(110.0))
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_SECONDARY))
                                .child(if *n > 0 {
                                    format!("{mean:.0} ch (n={n})")
                                } else {
                                    "0 cards".to_string()
                                }),
                        ),
                );
            }

            section_card(
                "One-Way ANOVA — Question Length by Subject",
                "bar-chart",
                Some(format!("F({df_between},{df_within}) = {f_stat:.2} · η² = {eta_sq:.3}")),
            )
            .child(
                div()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child(format!(
                        "Grand mean: {grand_mean:.1} chars across {grand_n} MCQs ({k} active subject groups)"
                    )),
            )
            .child(bars)
        };

        // ── 6. Subject × Answer Position Chi-Square Contingency Table ───────────
        let contingency_section = {
            let active_subjects = self.config.active_subjects();
            let mut mat: HashMap<String, [i64; 4]> = HashMap::new();
            for item in &self.analytics.answer_positions_by_subject {
                if let Some(pos) = item.position {
                    if (0..=3).contains(&pos) {
                        mat.entry(item.subject.clone()).or_insert([0; 4])[pos as usize] +=
                            item.count;
                    }
                }
            }
            let mut col_totals = [0i64; 4];
            let mut row_totals: Vec<(String, [i64; 4], i64)> = Vec::new();
            let mut grand_total = 0i64;
            for sub in &active_subjects {
                let counts = mat.get(sub).copied().unwrap_or([0; 4]);
                let rtot: i64 = counts.iter().sum();
                for (i, &cnt) in counts.iter().enumerate() {
                    col_totals[i] += cnt;
                }
                grand_total += rtot;
                row_totals.push((sub.clone(), counts, rtot));
            }
            let mut chi2 = 0.0f64;
            let mut non_empty_rows = 0usize;
            if grand_total > 0 {
                for (_, counts, rtot) in &row_totals {
                    if *rtot == 0 {
                        continue;
                    }
                    non_empty_rows += 1;
                    for (j, &obs) in counts.iter().enumerate() {
                        let exp = (*rtot as f64) * (col_totals[j] as f64) / (grand_total as f64);
                        if exp > 0.0 {
                            chi2 += (obs as f64 - exp).powi(2) / exp;
                        }
                    }
                }
            }
            let df = non_empty_rows.saturating_sub(1) * 3;
            let min_dim = non_empty_rows.min(4).saturating_sub(1);
            let cramers_v = if grand_total > 0 && min_dim > 0 {
                (chi2 / (grand_total as f64 * min_dim as f64)).sqrt()
            } else {
                0.0
            };

            let mut table = div().w_full().flex().flex_col().gap(px(5.0)).child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .text_size(px(10.0))
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(TEXT_MUTED))
                    .child(div().w(px(64.0)).child("SUBJ"))
                    .child(div().flex_1().text_center().child("A"))
                    .child(div().flex_1().text_center().child("B"))
                    .child(div().flex_1().text_center().child("C"))
                    .child(div().flex_1().text_center().child("D"))
                    .child(div().w(px(48.0)).text_right().child("TOTAL")),
            );
            for (sub, counts, rtot) in &row_totals {
                let col = c_rgb(self.config.subject_color_rgb(sub));
                let mut row = div()
                    .w_full()
                    .px(px(6.0))
                    .py(px(4.0))
                    .rounded(px(5.0))
                    .bg(c(BG_BUTTON_DARK))
                    .flex()
                    .items_center()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .child(
                        div()
                            .w(px(58.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(col)
                            .truncate()
                            .child(self.config.subject_label(sub)),
                    );
                for &cnt in counts {
                    let pct = if *rtot > 0 {
                        (cnt as f64 / *rtot as f64) * 100.0
                    } else {
                        0.0
                    };
                    row = row.child(
                        div()
                            .flex_1()
                            .text_center()
                            .text_color(if *rtot > 0 && (pct - 25.0).abs() > 8.0 {
                                c(WARN)
                            } else {
                                c(TEXT_SECONDARY)
                            })
                            .child(if *rtot > 0 {
                                format!("{pct:.0}%")
                            } else {
                                "—".to_string()
                            }),
                    );
                }
                row = row.child(
                    div()
                        .w(px(48.0))
                        .text_right()
                        .text_color(c(TEXT_MUTED))
                        .child(format!("{rtot}")),
                );
                table = table.child(row);
            }

            section_card(
                "Subject × Answer Position Chi-Square Test",
                "target",
                Some(format!("χ²({df}) = {chi2:.2} · Cramér's V = {cramers_v:.3}")),
            )
            .child(
                div()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child("Tests whether correct-choice distribution (A/B/C/D) is independent of subject."),
            )
            .child(table)
        };

        div()
            .w_full()
            .grid()
            .grid_cols(2)
            .gap(px(14.0))
            .child(bias_section)
            .child(len_section)
            .child(rt_section)
            .child(endurance_section)
            .child(anova_section)
            .child(contingency_section)
    }
}
