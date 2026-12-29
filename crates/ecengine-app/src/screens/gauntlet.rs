//! Pure-Rust GPUI Gauntlet Mode screen (full Electron parity).
//!
//! Four-phase flow matching Electron (`GauntletHome.tsx` → `GauntletSetup.tsx`):
//! - `Hub`: Centered hero arena with TIMED RUN & SURVIVAL mode cards, compact Elo & Rank
//!   strip, and 4 action pills opening Rank Tiers, Records & History, Weak Areas, and FAQ modals.
//! - `Setup`: Focused run configuration card (mode presets, subject allocation, Weak ToS
//!   topic filter chip, problem-solving toggle, and LAUNCH GAUNTLET CTA).
//! - `Playing`: Live timer loop via `cx.spawn` + monotonic `run_generation` token,
//!   exact Electron `MCQCard.tsx` correct/wrong highlighting, sound cues (`Tick`, `Correct`,
//!   `Wrong`, `PlusOne`, `GameOver`, `Finish`), skip credits, flag question, queue top-up,
//!   and pause modal.
//! - `Summary`: Final metrics, per-subject Elo deltas & rank badges, and filterable
//!   answer review list with response time vs par time and explanations.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use chrono::{Local, TimeZone};
use ecengine_core::gauntlet::{
    flag_question, get_bests, get_pool_sizes, get_ratings, get_runs, get_weak_tos_topics,
    sample_questions, save_run, GauntletAnswerInput, GauntletBestRow, GauntletRatingRow,
    GauntletRunInput, GauntletRunRow, PoolSizesOptions, RatingEntryInput, SampledQuestionRow,
    WeakTopicStat, SUBJECT_CODES,
};
use ecengine_core::gauntlet_engine::{
    estimate_par_ms, next_rank_for_elo, rank_for_elo, score_gauntlet_answer,
    survival_difficulty_multiplier, GauntletMode, GauntletOutcome, GAUNTLET_RANKS,
};
use ecengine_core::math::format_rich_text;
use gpui::{
    div, prelude::FluentBuilder, px, relative, rgba, AnyElement, ClipboardItem, Context,
    FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
};
use gpui_component::scroll::ScrollableElement;
use rand::seq::SliceRandom;
use serde_json::json;
use uuid::Uuid;

use crate::app::{EcEngineApp, NavTab};
use crate::audio::{survival_music_region, timed_music_region, MusicRegion, SoundCue};
use crate::components::{
    accent_left_card, ai_explanation_panel, animate_badge_pop, animate_mcq_correct,
    animate_mcq_wrong_shake, build_text_explanation_prompt, build_visual_breakdown_prompt,
    constrained_image, get_context_split_button, icon, icon_button, kbd_cap, lab_button,
    math_or_text_view, rich_text_block, should_stack_choices, study_progress_bar, subject_badge,
    toggle_switch_row, BtnVariant, ContextPromptData, IsolatedScrollExt,
};
use crate::screens::analytics::AnalyticsTab;
use crate::theme::{
    accent_glow_shadow, c, card_shadows, danger_glow_shadow, font_display, font_ui,
    mcq_correct_glow_shadow, mcq_wrong_glow_shadow, subtle_card_shadows,
    ACCENT, ACCENT_TINT, BG_BUTTON_DARK, BG_SURFACE, BG_SURFACE_ALT, BG_SURFACE_HOVER,
    BORDER_ACCENT, BORDER_DEFAULT, BORDER_STRONG, BORDER_SUBTLE, DANGER, DANGER_BORDER,
    DANGER_TINT, FONT_MONO, INFO, INFO_TINT, MCQ_CORRECT_BG, MCQ_WRONG_BG, TEXT_MUTED,
    TEXT_ON_LIGHT, TEXT_PRIMARY, TEXT_SECONDARY, TEXT_WHITE, WARN,
};

const DEFAULT_ELO: f64 = 500.0;
const INITIAL_SKIP_CREDITS: i64 = 3;
const LOW_QUEUE_THRESHOLD: usize = 6;
/// Reveal linger after answering/skipping/timeout before advancing to the next question
/// (matches Electron's `LINGER_CORRECT_MS` / `LINGER_WRONG_MS` / `LINGER_SKIP_MS = 1800ms`).
const FEEDBACK_DELAY_MS: u64 = 1800;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GauntletPhase {
    Hub,
    Setup,
    Countdown,
    Playing,
    GameOver,
    Summary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordsModeFilter {
    All,
    Survival,
    Timed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GauntletHubModal {
    Ranks,
    Records,
    #[allow(dead_code)]
    WeakAreas,
    Faq,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GauntletAllocation {
    PrcTos,
    EvenSplit,
    SingleSubject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewFilter {
    All,
    WrongOrTimeout,
    Skipped,
    Correct,
}

#[derive(Debug, Clone)]
pub struct GauntletConfig {
    pub mode: GauntletMode,
    pub allocation: GauntletAllocation,
    pub selected_subjects: Vec<String>,
    pub focus_subject: String, // "MATH" | "GEAS" | "ELECS" | "EST"
    pub lives: i64,            // 0 = unlimited (Survival)
    pub per_question_sec: i64, // 0 = off (Survival)
    pub total_duration_sec: i64, // Timed total duration
    pub timed_target_questions: Option<i64>, // None = Unlimited Sprint, Some(25) = Fixed Target
    pub ranked: bool,          // Counts toward Elo
    pub allow_solutions: bool,
    pub tos_topic_filter: Option<(String, String)>, // (tos_topic_id, subject_code)
    pub tos_topic_ids: Vec<String>,                 // Multi-select ToS topic filter from Setup modal
}

impl Default for GauntletConfig {
    fn default() -> Self {
        Self {
            mode: GauntletMode::Survival,
            allocation: GauntletAllocation::PrcTos,
            selected_subjects: SUBJECT_CODES.iter().map(|s| (*s).to_string()).collect(),
            focus_subject: "MATH".to_string(),
            lives: 3,
            per_question_sec: 30,
            total_duration_sec: 300,
            timed_target_questions: None,
            ranked: true,
            allow_solutions: false,
            tos_topic_filter: None,
            tos_topic_ids: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct GauntletQuestion {
    pub id: String,
    pub subject_code: String,
    pub deck_name: String,
    pub tos_topic_id: Option<String>,
    pub question: String,
    pub choices: Vec<String>,
    pub answer_index: usize,
    pub explanation: String,
    pub image_path: Option<String>,
    pub par_ms: i64,
}

impl GauntletQuestion {
    fn from_row(r: &SampledQuestionRow) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(&r.data).ok()?;
        let obj = v.as_object()?;
        let question = obj
            .get("question")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let choices: Vec<String> = obj
            .get("choices")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|c| match c {
                        serde_json::Value::String(s) => s.clone(),
                        serde_json::Value::Object(m) => m
                            .get("text")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        other => other.to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if question.is_empty() || choices.len() < 2 {
            return None;
        }
        let answer_index = match obj.get("answer").or_else(|| obj.get("answerIndex")) {
            Some(serde_json::Value::Number(n)) => n.as_u64().unwrap_or(0) as usize,
            Some(serde_json::Value::String(s)) => {
                let up = s.trim().to_uppercase();
                match up.as_str() {
                    "A" => 0,
                    "B" => 1,
                    "C" => 2,
                    "D" => 3,
                    "E" => 4,
                    "F" => 5,
                    _ => choices
                        .iter()
                        .position(|c| c.trim() == s.trim())
                        .unwrap_or(0),
                }
            }
            _ => 0,
        }
        .min(choices.len().saturating_sub(1));

        let explanation = obj
            .get("explanation")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let image_path = obj
            .get("imagePath")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let par_ms = estimate_par_ms(&question, &choices, image_path.is_some());
        let subject_code = if !r.subject_code.trim().is_empty() {
            r.subject_code.clone()
        } else {
            "MATH".to_string()
        };

        Some(Self {
            id: r.id.clone(),
            subject_code,
            deck_name: r.deck_name.clone(),
            tos_topic_id: r.tos_topic_id.clone(),
            question,
            choices,
            answer_index,
            explanation,
            image_path,
            par_ms,
        })
    }
}

#[derive(Debug, Clone)]
pub struct GauntletAnswerRecord {
    pub seq: i64,
    pub card_id: String,
    pub subject: String,
    pub question: String,
    pub choices: Vec<String>,
    pub chosen: Option<usize>,
    pub answer_index: usize,
    pub outcome: GauntletOutcome,
    pub time_ms: i64,
    pub par_ms: i64,
    pub points: i64,
    pub streak_after: i64,
    pub elo_delta: f64,
    pub explanation: String,
    pub answered_at: i64,
}

#[derive(Debug, Clone)]
pub struct FeedbackSnapshot {
    pub chosen: Option<usize>,
    pub outcome: GauntletOutcome,
    pub points: i64,
    pub elo_delta: f64,
    pub streak_bonus: i64,
    pub earned_life: bool,
    pub earned_skip: bool,
    pub fast_wrong: bool,
}

#[derive(Debug, Clone)]
pub struct RunSummary {
    pub run_id: String,
    pub mode: GauntletMode,
    pub end_reason: String,
    pub score: i64,
    pub answered: i64,
    pub correct: i64,
    pub wrong: i64,
    pub skipped: i64,
    pub best_streak: i64,
    pub duration_ms: i64,
    pub ratings_before: HashMap<String, RatingEntryInput>,
    pub ratings_after: HashMap<String, RatingEntryInput>,
    pub answers: Vec<GauntletAnswerRecord>,
    pub saved_ok: bool,
}

#[derive(Debug, Clone)]
pub struct ActiveRun {
    pub run_id: String,
    pub started_at_ms: i64,
    pub config: GauntletConfig,
    pub queue: Vec<GauntletQuestion>,
    pub current_index: usize,
    pub seen_ids: HashSet<String>,
    pub choice_order: Vec<usize>,
    pub score: i64,
    pub streak: i64,
    pub best_streak: i64,
    pub lives_left: i64,
    pub skips_left: i64,
    pub total_correct: i64,
    pub total_wrong: i64,
    pub total_skipped: i64,
    pub paused: bool,
    pub feedback: Option<FeedbackSnapshot>,
    pub feedback_nonce: u64,
    pub last_elo_delta: Option<f64>,
    pub question_elapsed_ms: f64,
    pub run_elapsed_ms: f64,
    pub last_tick_instant: Instant,
    pub last_tick_sound_sec: Option<i64>,
    pub ratings_before: HashMap<String, RatingEntryInput>,
    pub ratings_current: HashMap<String, RatingEntryInput>,
    pub answers: Vec<GauntletAnswerRecord>,
    pub flagged_ids: HashSet<String>,
}

pub struct GauntletState {
    pub phase: GauntletPhase,
    pub countdown_step: u8,
    pub hub_modal: Option<GauntletHubModal>,
    pub config: GauntletConfig,
    pub pool_sizes: HashMap<String, i64>,
    pub ratings: Vec<GauntletRatingRow>,
    pub recent_runs: Vec<GauntletRunRow>,
    pub bests: Vec<GauntletBestRow>,
    pub weak_topics: Vec<WeakTopicStat>,
    pub run: Option<ActiveRun>,
    pub summary: Option<RunSummary>,
    pub review_filter: ReviewFilter,
    pub review_subject_filter: Option<&'static str>,
    pub expanded_review_rows: HashSet<usize>,
    pub summary_ai_index: Option<usize>,
    pub summary_ai_loading: bool,
    pub summary_ai_text: Option<String>,
    pub summary_flagged: HashSet<String>,
    pub run_generation: u64,
    pub top_up_in_flight: bool,
    pub show_tos_modal: bool,
    pub tos_modal_subject: String,
    pub records_mode_filter: RecordsModeFilter,
}

impl Default for GauntletState {
    fn default() -> Self {
        Self::new()
    }
}

impl GauntletState {
    pub fn new() -> Self {
        Self {
            phase: GauntletPhase::Hub,
            countdown_step: 3,
            hub_modal: None,
            config: GauntletConfig::default(),
            pool_sizes: HashMap::new(),
            ratings: Vec::new(),
            recent_runs: Vec::new(),
            bests: Vec::new(),
            weak_topics: Vec::new(),
            run: None,
            summary: None,
            review_filter: ReviewFilter::All,
            review_subject_filter: None,
            expanded_review_rows: HashSet::new(),
            summary_ai_index: None,
            summary_ai_loading: false,
            summary_ai_text: None,
            summary_flagged: HashSet::new(),
            run_generation: 0,
            top_up_in_flight: false,
            show_tos_modal: false,
            tos_modal_subject: "MATH".to_string(),
            records_mode_filter: RecordsModeFilter::All,
        }
    }

    fn best_for_mode(&self, mode: &str) -> Option<&GauntletBestRow> {
        self.bests.iter().find(|b| b.mode == mode)
    }

    fn rating_for(&self, subject: &str) -> (f64, f64, i64) {
        self.ratings
            .iter()
            .find(|r| r.subject == subject)
            .map(|r| (r.rating, r.peak.unwrap_or(r.rating), r.answers))
            .unwrap_or((DEFAULT_ELO, DEFAULT_ELO, 0))
    }

    fn overall_elo(&self) -> f64 {
        let played: Vec<f64> = self
            .ratings
            .iter()
            .filter(|r| r.answers > 0)
            .map(|r| r.rating)
            .collect();
        if played.is_empty() {
            DEFAULT_ELO
        } else {
            played.iter().sum::<f64>() / played.len() as f64
        }
    }

    fn total_pool_for_config(&self) -> i64 {
        if let Some((_, ref sub)) = self.config.tos_topic_filter {
            return *self.pool_sizes.get(sub).unwrap_or(&0);
        }
        self.config
            .selected_subjects
            .iter()
            .map(|s| *self.pool_sizes.get(s).unwrap_or(&0))
            .sum()
    }

    fn selected_elo(&self) -> (f64, String) {
        if let Some((_, ref sub)) = self.config.tos_topic_filter {
            return (self.rating_for(sub).0, sub.clone());
        }
        if self.config.selected_subjects.len() == 1 {
            let sub = self.config.selected_subjects[0].clone();
            return (self.rating_for(&sub).0, sub);
        }
        if self.config.selected_subjects.is_empty() {
            return (self.overall_elo(), "OVERALL".to_string());
        }
        let played_sel: Vec<f64> = self
            .config
            .selected_subjects
            .iter()
            .filter_map(|s| {
                let (r, _, ans) = self.rating_for(s);
                if ans > 0 { Some(r) } else { None }
            })
            .collect();
        let avg = if !played_sel.is_empty() {
            played_sel.iter().sum::<f64>() / played_sel.len() as f64
        } else {
            let sum: f64 = self
                .config
                .selected_subjects
                .iter()
                .map(|s| self.rating_for(s).0)
                .sum();
            sum / self.config.selected_subjects.len() as f64
        };
        let label = if self.config.selected_subjects.len() == SUBJECT_CODES.len() {
            "OVERALL".to_string()
        } else {
            format!("{} SUBJ AVG", self.config.selected_subjects.len())
        };
        (avg, label)
    }
}

fn make_choice_order(len: usize) -> Vec<usize> {
    let mut ord: Vec<usize> = (0..len).collect();
    if len > 1 {
        let mut rng = rand::thread_rng();
        ord.shuffle(&mut rng);
    }
    ord
}

fn prc_weight(code: &str) -> f64 {
    match code {
        "MATH" | "GEAS" => 0.20,
        "ELECS" | "EST" => 0.30,
        _ => 0.25,
    }
}

fn subject_counts_for_batch(cfg: &GauntletConfig, total: i64) -> Vec<(String, i64)> {
    if let Some((_, ref sub)) = cfg.tos_topic_filter {
        return vec![(sub.clone(), total)];
    }
    let active: Vec<String> = if cfg.selected_subjects.is_empty() {
        SUBJECT_CODES.iter().map(|s| (*s).to_string()).collect()
    } else {
        cfg.selected_subjects.clone()
    };
    if active.len() == 1 {
        return vec![(active[0].clone(), total)];
    }
    match cfg.allocation {
        GauntletAllocation::SingleSubject => vec![(cfg.focus_subject.clone(), total)],
        GauntletAllocation::EvenSplit => {
            let n = active.len() as i64;
            let base = total / n;
            let rem = total % n;
            active
                .into_iter()
                .enumerate()
                .map(|(i, s)| (s, base + i64::from((i as i64) < rem)))
                .collect()
        }
        GauntletAllocation::PrcTos => {
            // PRC ToS Weights: 20% MATH, 20% GEAS, 30% ELECS, 30% EST (normalized across active subjects)
            let weight_sum: f64 = active.iter().map(|s| prc_weight(s)).sum();
            let mut allocated = 0i64;
            let mut out = Vec::with_capacity(active.len());
            let last_idx = active.len().saturating_sub(1);
            for (i, s) in active.into_iter().enumerate() {
                let cnt = if i == last_idx {
                    (total - allocated).max(0)
                } else {
                    let c = (total as f64 * (prc_weight(&s) / weight_sum.max(0.01))).round() as i64;
                    allocated += c;
                    c
                };
                out.push((s, cnt));
            }
            out
        }
    }
}

fn fetch_question_batch(
    conn: &ecengine_core::DbConnection,
    cfg: &GauntletConfig,
    exclude_ids: &[String],
    batch_size: i64,
) -> Vec<GauntletQuestion> {
    let counts = subject_counts_for_batch(cfg, batch_size);
    let tos_id = cfg.tos_topic_filter.as_ref().map(|(id, _)| id.as_str());
    let tos_ids_slice = if cfg.tos_topic_ids.is_empty() {
        None
    } else {
        Some(cfg.tos_topic_ids.as_slice())
    };
    let mut out = Vec::new();
    for (sub, cnt) in counts {
        if cnt <= 0 {
            continue;
        }
        if let Ok(rows) = sample_questions(
            conn,
            &sub,
            cnt,
            exclude_ids,
            cfg.allow_solutions,
            tos_id,
            tos_ids_slice,
            "gauntlet",
        ) {
            for row in &rows {
                if let Some(q) = GauntletQuestion::from_row(row) {
                    out.push(q);
                }
            }
        }
    }
    let mut rng = rand::thread_rng();
    out.shuffle(&mut rng);
    out
}

fn format_mm_ss(total_sec: i64) -> String {
    let s = total_sec.max(0);
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn format_duration_ms(ms: i64) -> String {
    let secs = (ms / 1000).max(0);
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

fn format_run_timestamp(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%b %-d, %H:%M").to_string())
        .unwrap_or_else(|| "Recent".to_string())
}

fn short_tos_code(tos_topic_id: &str) -> String {
    tos_topic_id
        .split_once('-')
        .map(|(_, rest)| rest.to_string())
        .unwrap_or_else(|| tos_topic_id.to_string())
}

fn choice_letter(idx: usize) -> &'static str {
    match idx {
        0 => "A",
        1 => "B",
        2 => "C",
        3 => "D",
        4 => "E",
        5 => "F",
        _ => "?",
    }
}

fn end_reason_label(reason: &str) -> &'static str {
    match reason {
        "out_of_lives" => "OUT OF LIVES",
        "time_up" => "TIME UP",
        "target_reached" => "TARGET REACHED",
        "pool_exhausted" => "POOL CLEARED",
        "quit" => "ENDED EARLY",
        _ => "COMPLETED",
    }
}

impl EcEngineApp {
    /// Loads pool sizes, ratings, recent runs, personal bests, and weak ToS topics from SQLite.
    pub fn gauntlet_refresh(&mut self) {
        let allow_solutions = self.gauntlet.config.allow_solutions;
        let tos_topic_id = self
            .gauntlet
            .config
            .tos_topic_filter
            .as_ref()
            .map(|(id, _)| id.clone());

        let tos_topic_ids = if self.gauntlet.config.tos_topic_ids.is_empty() {
            None
        } else {
            Some(self.gauntlet.config.tos_topic_ids.clone())
        };
        let extra_subjects = self.config.custom_subjects.clone();
        let result = self.services.db.call_blocking(move |conn| {
            let pool_opts = PoolSizesOptions {
                allow_solutions: Some(allow_solutions),
                tos_topic_id,
                tos_topic_ids,
                extra_subjects: Some(extra_subjects),
            };
            let pool_sizes = get_pool_sizes(conn, &pool_opts).unwrap_or_default();
            let ratings = get_ratings(conn).unwrap_or_default();
            let recent_runs = get_runs(conn, 20, 0).unwrap_or_default();
            let bests = get_bests(conn).unwrap_or_default();
            let weak_topics =
                get_weak_tos_topics(conn, None, 8, None, "accuracy", "gauntlet")
                    .unwrap_or_default();
            Ok((pool_sizes, ratings, recent_runs, bests, weak_topics))
        });

        if let Ok((pool_sizes, ratings, recent_runs, bests, weak_topics)) = result {
            self.gauntlet.pool_sizes = pool_sizes;
            self.gauntlet.ratings = ratings;
            self.gauntlet.recent_runs = recent_runs;
            self.gauntlet.bests = bests;
            self.gauntlet.weak_topics = weak_topics;
        }
    }

    /// Returns `true` while an active Gauntlet countdown or run is in progress.
    pub fn gauntlet_is_active_run(&self) -> bool {
        matches!(
            self.gauntlet.phase,
            GauntletPhase::Countdown | GauntletPhase::Playing
        )
    }

    /// Cleanly cancels any active run timer, clears run state, and returns to the Hub.
    pub fn gauntlet_abort_run(&mut self) {
        self.gauntlet.run_generation = self.gauntlet.run_generation.wrapping_add(1);
        self.gauntlet.top_up_in_flight = false;
        self.gauntlet.run = None;
        self.gauntlet.hub_modal = None;
        self.gauntlet.phase = GauntletPhase::Hub;
        self.sound.music_stop();
    }

    pub fn gauntlet_handle_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let lower = key.to_lowercase();
        if self.gauntlet.phase == GauntletPhase::Hub {
            if lower == "escape" && self.gauntlet.hub_modal.is_some() {
                self.gauntlet.hub_modal = None;
                cx.notify();
            }
            return;
        }
        if self.gauntlet.phase == GauntletPhase::Setup {
            if lower == "escape" {
                if self.gauntlet.show_tos_modal {
                    self.gauntlet.show_tos_modal = false;
                } else {
                    self.gauntlet.phase = GauntletPhase::Hub;
                }
                cx.notify();
            }
            return;
        }
        if self.gauntlet.phase == GauntletPhase::Countdown {
            if lower == "escape" {
                self.gauntlet_abort_run();
                cx.notify();
            }
            return;
        }
        if self.gauntlet.phase == GauntletPhase::GameOver {
            if matches!(lower.as_str(), "enter" | "space" | " " | "escape") {
                self.gauntlet.phase = GauntletPhase::Summary;
                cx.notify();
            }
            return;
        }
        if self.gauntlet.phase != GauntletPhase::Playing {
            return;
        }
        let (is_paused, in_feedback) = match &self.gauntlet.run {
            Some(r) => (r.paused, r.feedback.is_some()),
            None => return,
        };

        if lower == "p" || lower == "escape" {
            self.gauntlet_toggle_pause(cx);
            return;
        }
        if is_paused {
            return;
        }
        if in_feedback {
            if lower == "enter" || lower == "space" || lower == " " {
                self.gauntlet_advance(cx);
            }
            return;
        }
        match lower.as_str() {
            "1" | "a" => self.gauntlet_submit_answer(0, cx),
            "2" | "b" => self.gauntlet_submit_answer(1, cx),
            "3" | "c" => self.gauntlet_submit_answer(2, cx),
            "4" | "d" => self.gauntlet_submit_answer(3, cx),
            "s" => self.gauntlet_skip_current(cx),
            _ => {}
        }
    }

    fn gauntlet_start_run(&mut self, cx: &mut Context<Self>) {
        let cfg = self.gauntlet.config.clone();
        let batch_size = if cfg.mode == GauntletMode::Timed { 30 } else { 20 };

        let fetched = self.services.db.call_blocking(move |conn| {
            let qs = fetch_question_batch(conn, &cfg, &[], batch_size);
            let ratings = get_ratings(conn).unwrap_or_default();
            Ok((qs, ratings))
        });

        let (questions, ratings) = match fetched {
            Ok(pair) => pair,
            Err(e) => {
                self.set_toast(format!("Failed to load Gauntlet questions: {e}"), true, cx);
                return;
            }
        };

        if questions.is_empty() {
            self.set_toast(
                "No eligible MCQ questions found for this configuration.",
                true,
                cx,
            );
            return;
        }

        let mut ratings_before = HashMap::new();
        for r in &ratings {
            ratings_before.insert(
                r.subject.clone(),
                RatingEntryInput {
                    rating: r.rating,
                    answers: r.answers,
                },
            );
        }
        for &code in &SUBJECT_CODES {
            ratings_before
                .entry(code.to_string())
                .or_insert(RatingEntryInput {
                    rating: DEFAULT_ELO,
                    answers: 0,
                });
        }
        for sub in &self.gauntlet.config.selected_subjects {
            ratings_before
                .entry(sub.clone())
                .or_insert(RatingEntryInput {
                    rating: DEFAULT_ELO,
                    answers: 0,
                });
        }

        let seen_ids: HashSet<String> = questions.iter().map(|q| q.id.clone()).collect();
        let first_choice_order = make_choice_order(questions[0].choices.len());

        self.gauntlet.run_generation = self.gauntlet.run_generation.wrapping_add(1);
        let generation = self.gauntlet.run_generation;
        self.gauntlet.top_up_in_flight = false;
        self.gauntlet.summary = None;
        self.gauntlet.review_filter = ReviewFilter::All;
        self.gauntlet.phase = GauntletPhase::Playing;
        self.gauntlet.run = Some(ActiveRun {
            run_id: Uuid::new_v4().to_string(),
            started_at_ms: chrono::Utc::now().timestamp_millis(),
            config: self.gauntlet.config.clone(),
            queue: questions,
            current_index: 0,
            seen_ids,
            choice_order: first_choice_order,
            score: 0,
            streak: 0,
            best_streak: 0,
            lives_left: self.gauntlet.config.lives,
            skips_left: INITIAL_SKIP_CREDITS,
            total_correct: 0,
            total_wrong: 0,
            total_skipped: 0,
            paused: false,
            feedback: None,
            feedback_nonce: 0,
            last_elo_delta: None,
            question_elapsed_ms: 0.0,
            run_elapsed_ms: 0.0,
            last_tick_instant: Instant::now(),
            last_tick_sound_sec: None,
            ratings_current: ratings_before.clone(),
            ratings_before,
            answers: Vec::new(),
            flagged_ids: HashSet::new(),
        });

        self.gauntlet.phase = GauntletPhase::Countdown;
        self.gauntlet.countdown_step = 3;
        self.gauntlet.summary_ai_index = None;
        self.gauntlet.summary_ai_text = None;
        self.gauntlet.summary_ai_loading = false;
        self.gauntlet.summary_flagged.clear();
        self.sound.play(SoundCue::Tick);
        self.sound.music_set_low_health(false);
        self.sound.music_set_region(MusicRegion::EnemiesNearby);

        // Crisp 3 → 2 → 1 → GO! countdown before activating live run timer
        cx.spawn(async move |entity, cx| {
            for step in [2u8, 1, 0] {
                cx.background_executor()
                    .timer(Duration::from_millis(620))
                    .await;
                let keep = entity.update(cx, |app, cx| {
                    if app.gauntlet.phase != GauntletPhase::Countdown
                        || app.gauntlet.run_generation != generation
                    {
                        return false;
                    }
                    app.gauntlet.countdown_step = step;
                    app.sound.play(if step == 0 {
                        SoundCue::Correct
                    } else {
                        SoundCue::Tick
                    });
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    return;
                }
            }
            cx.background_executor()
                .timer(Duration::from_millis(380))
                .await;
            let _ = entity.update(cx, |app, cx| {
                if app.gauntlet.phase == GauntletPhase::Countdown
                    && app.gauntlet.run_generation == generation
                {
                    if let Some(ref mut r) = app.gauntlet.run {
                        r.last_tick_instant = Instant::now();
                    }
                    app.gauntlet.phase = GauntletPhase::Playing;
                    app.spawn_gauntlet_timer_loop(generation, cx);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn gauntlet_request_summary_ai(&mut self, idx: usize, a: GauntletAnswerRecord, cx: &mut Context<Self>) {
        if self.gauntlet.summary_ai_index == Some(idx) && !self.gauntlet.summary_ai_loading {
            self.gauntlet.summary_ai_index = None;
            self.gauntlet.summary_ai_text = None;
            cx.notify();
            return;
        }
        self.gauntlet.summary_ai_index = Some(idx);
        self.gauntlet.summary_ai_loading = true;
        self.gauntlet.summary_ai_text = None;
        cx.notify();

        let groq = self.services.groq.clone();
        let rt = self.rt.clone();
        let req = ecengine_core::ai::ExplainQuestionPayload {
            question: a.question.clone(),
            choices: a.choices.clone(),
            correct_answer_index: a.answer_index,
        };

        cx.spawn(async move |entity, cx| {
            let res = rt.spawn(async move { groq.explain_question(&req).await }).await;
            let _ = entity.update(cx, |app, cx| {
                if app.gauntlet.summary_ai_index == Some(idx) {
                    app.gauntlet.summary_ai_loading = false;
                    app.gauntlet.summary_ai_text = Some(match res {
                        Ok(r) => r
                            .text
                            .or(r.error)
                            .unwrap_or_else(|| "No explanation returned.".into()),
                        Err(e) => format!("AI request failed: {e}"),
                    });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn spawn_gauntlet_timer_loop(&self, generation: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;

                let keep_going = this.update(cx, |app, cx| {
                    if app.gauntlet.phase != GauntletPhase::Playing
                        || app.gauntlet.run_generation != generation
                    {
                        return false;
                    }
                    let mut should_tick_sound = false;
                    let mut timed_out_question = false;
                    let mut timed_out_run = false;
                    let music_update: Option<(MusicRegion, bool)>;

                    if let Some(ref mut run) = app.gauntlet.run {
                        let now = Instant::now();
                        let dt_ms = now
                            .duration_since(run.last_tick_instant)
                            .as_secs_f64()
                            * 1000.0;
                        run.last_tick_instant = now;

                        if run.paused {
                            return true;
                        }

                        // Freeze both run clock (Timed) and question clock (Survival) during the
                        // 1800ms reveal linger so feedback consumes zero run time (Electron parity).
                        if run.feedback.is_none() {
                            run.run_elapsed_ms += dt_ms;
                            run.question_elapsed_ms += dt_ms;
                        }

                        match run.config.mode {
                            GauntletMode::Timed => {
                                let total_sec = run.config.total_duration_sec as f64;
                                let remaining_ms =
                                    (run.config.total_duration_sec * 1000) as f64 - run.run_elapsed_ms;
                                let rem_sec_f = (remaining_ms / 1000.0).max(0.0);
                                let rem_sec = (remaining_ms / 1000.0).ceil() as i64;
                                let region = timed_music_region(rem_sec_f, total_sec);
                                let low_hp = total_sec > 0.0 && rem_sec_f <= (total_sec * 0.15).max(15.0);
                                music_update = Some((region, low_hp));
                                if run.feedback.is_none() {
                                    if rem_sec <= 0 {
                                        timed_out_run = true;
                                    } else if rem_sec <= 5 && run.last_tick_sound_sec != Some(rem_sec) {
                                        run.last_tick_sound_sec = Some(rem_sec);
                                        should_tick_sound = true;
                                    }
                                }
                            }
                            GauntletMode::Survival => {
                                let region = survival_music_region(run.lives_left, run.config.lives);
                                let low_hp = run.config.lives > 0 && run.lives_left <= 1;
                                music_update = Some((region, low_hp));
                                if run.config.per_question_sec > 0 && run.feedback.is_none() {
                                    let remaining_ms = (run.config.per_question_sec * 1000) as f64
                                        - run.question_elapsed_ms;
                                    let rem_sec = (remaining_ms / 1000.0).ceil() as i64;
                                    if rem_sec <= 0 {
                                        timed_out_question = true;
                                    } else if rem_sec <= 5 && run.last_tick_sound_sec != Some(rem_sec)
                                    {
                                        run.last_tick_sound_sec = Some(rem_sec);
                                        should_tick_sound = true;
                                    }
                                }
                            }
                        }
                    } else {
                        return false;
                    }

                    if let Some((region, low_hp)) = music_update {
                        app.sound.music_set_region(region);
                        app.sound.music_set_low_health(low_hp);
                    }
                    if should_tick_sound {
                        app.sound.play(SoundCue::Tick);
                    }
                    if timed_out_run {
                        app.gauntlet_finish_run("time_up", false, cx);
                        return false;
                    }
                    if timed_out_question {
                        app.gauntlet_record_outcome(GauntletOutcome::Timeout, None, cx);
                    }
                    cx.notify();
                    true
                });

                if !matches!(keep_going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn gauntlet_toggle_pause(&mut self, cx: &mut Context<Self>) {
        let mut reschedule_advance: Option<(u64, u64)> = None;
        if let Some(ref mut run) = self.gauntlet.run {
            run.paused = !run.paused;
            run.last_tick_instant = Instant::now();
            // If unpausing while post-answer feedback linger is displayed, reschedule auto-advance
            // so the run never soft-locks after the original timer exited while paused.
            if !run.paused && run.feedback.is_some() {
                run.feedback_nonce = run.feedback_nonce.wrapping_add(1);
                reschedule_advance = Some((self.gauntlet.run_generation, run.feedback_nonce));
            }
        }
        if let Some((generation, nonce)) = reschedule_advance {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(FEEDBACK_DELAY_MS))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    let still_matches = app.gauntlet.phase == GauntletPhase::Playing
                        && app.gauntlet.run_generation == generation
                        && app
                            .gauntlet
                            .run
                            .as_ref()
                            .map(|r| !r.paused && r.feedback.is_some() && r.feedback_nonce == nonce)
                            .unwrap_or(false);
                    if still_matches {
                        app.gauntlet_advance(cx);
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn gauntlet_submit_answer(&mut self, display_idx: usize, cx: &mut Context<Self>) {
        let orig_idx = match &self.gauntlet.run {
            Some(run) if !run.paused && run.feedback.is_none() => {
                let Some(q) = run.queue.get(run.current_index) else {
                    return;
                };
                let orig = run.choice_order.get(display_idx).copied().unwrap_or(display_idx);
                if orig >= q.choices.len() {
                    return;
                }
                orig
            }
            _ => return,
        };

        let is_correct = self
            .gauntlet
            .run
            .as_ref()
            .and_then(|r| r.queue.get(r.current_index))
            .map(|q| orig_idx == q.answer_index)
            .unwrap_or(false);

        let outcome = if is_correct {
            GauntletOutcome::Correct
        } else {
            GauntletOutcome::Wrong
        };
        self.gauntlet_record_outcome(outcome, Some(orig_idx), cx);
    }

    fn gauntlet_skip_current(&mut self, cx: &mut Context<Self>) {
        let can_skip = self
            .gauntlet
            .run
            .as_ref()
            .map(|r| !r.paused && r.feedback.is_none() && r.skips_left > 0)
            .unwrap_or(false);
        if !can_skip {
            return;
        }
        if let Some(ref mut run) = self.gauntlet.run {
            run.skips_left = (run.skips_left - 1).max(0);
        }
        self.gauntlet_record_outcome(GauntletOutcome::Skipped, None, cx);
    }

    fn gauntlet_record_outcome(
        &mut self,
        outcome: GauntletOutcome,
        chosen_orig: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let mut sound_to_play = None;
        let mut plus_one_msg: Option<String> = None;
        let mut is_game_over = false;
        let mut schedule_advance: Option<(u64, u64)> = None;

        if let Some(ref mut run) = self.gauntlet.run {
            if run.feedback.is_some() {
                return;
            }
            let Some(q) = run.queue.get(run.current_index).cloned() else {
                return;
            };

            let time_ms = run.question_elapsed_ms.round() as i64;
            let (score_mult, elo_mult) = match run.config.mode {
                GauntletMode::Survival => {
                    survival_difficulty_multiplier(run.config.per_question_sec, run.config.lives)
                }
                GauntletMode::Timed => (1.0, 1.0),
            };

            let entry = run
                .ratings_current
                .entry(q.subject_code.clone())
                .or_insert(RatingEntryInput {
                    rating: DEFAULT_ELO,
                    answers: 0,
                });
            let total_correct_after = run.total_correct + i64::from(outcome == GauntletOutcome::Correct);
            let delta = score_gauntlet_answer(
                outcome,
                time_ms,
                q.par_ms,
                run.streak,
                total_correct_after,
                entry.rating,
                entry.answers,
                score_mult,
                elo_mult,
            );

            run.score += delta.points;
            run.streak = delta.streak_after;
            if run.streak > run.best_streak {
                run.best_streak = run.streak;
            }

            if run.config.ranked && outcome != GauntletOutcome::Skipped {
                entry.rating = delta.new_elo;
                entry.answers += 1;
            }
            let effective_elo_delta = if run.config.ranked {
                delta.elo_delta
            } else {
                0.0
            };
            run.last_elo_delta = if run.config.ranked {
                Some(delta.elo_delta)
            } else {
                None
            };

            let mut actually_earned_life = false;
            match outcome {
                GauntletOutcome::Correct => {
                    run.total_correct += 1;
                    sound_to_play = Some(SoundCue::Correct);
                    if delta.earned_life && run.config.mode == GauntletMode::Survival && run.config.lives > 0 {
                        run.lives_left += 1;
                        actually_earned_life = true;
                        plus_one_msg = Some("+1 LIFE! Streak milestone reached.".to_string());
                    }
                    if delta.earned_skip {
                        run.skips_left += 1;
                        plus_one_msg = Some(if actually_earned_life {
                            "+1 LIFE & +1 SKIP! Incredible streak!".to_string()
                        } else {
                            "+1 SKIP earned!".to_string()
                        });
                    }
                }
                GauntletOutcome::Wrong | GauntletOutcome::Timeout => {
                    run.total_wrong += 1;
                    sound_to_play = Some(SoundCue::Wrong);
                    if run.config.mode == GauntletMode::Survival && run.config.lives > 0 {
                        run.lives_left = (run.lives_left - 1).max(0);
                        if run.lives_left == 0 {
                            is_game_over = true;
                        }
                    }
                }
                GauntletOutcome::Skipped => {
                    run.total_skipped += 1;
                    sound_to_play = Some(SoundCue::Tick);
                }
            }

            run.answers.push(GauntletAnswerRecord {
                seq: run.answers.len() as i64,
                card_id: q.id.clone(),
                subject: q.subject_code.clone(),
                question: q.question.clone(),
                choices: q.choices.clone(),
                chosen: chosen_orig,
                answer_index: q.answer_index,
                outcome,
                time_ms,
                par_ms: q.par_ms,
                points: delta.points,
                streak_after: delta.streak_after,
                elo_delta: effective_elo_delta,
                explanation: q.explanation.clone(),
                answered_at: chrono::Utc::now().timestamp_millis(),
            });

            run.feedback_nonce = run.feedback_nonce.wrapping_add(1);
            run.feedback = Some(FeedbackSnapshot {
                chosen: chosen_orig,
                outcome,
                points: delta.points,
                elo_delta: effective_elo_delta,
                streak_bonus: delta.streak_bonus,
                earned_life: actually_earned_life,
                earned_skip: delta.earned_skip,
                fast_wrong: delta.fast_wrong,
            });
            run.last_tick_sound_sec = None;

            if !is_game_over {
                schedule_advance = Some((self.gauntlet.run_generation, run.feedback_nonce));
            }
        }

        if let Some(cue) = sound_to_play {
            self.sound.play(cue);
        }
        if let Some(msg) = plus_one_msg {
            self.sound.play(SoundCue::PlusOne);
            self.set_toast(msg, false, cx);
        }

        if is_game_over {
            self.gauntlet_finish_run("out_of_lives", true, cx);
            return;
        }

        if let Some((generation, nonce)) = schedule_advance {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(FEEDBACK_DELAY_MS))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    let still_matches = app.gauntlet.phase == GauntletPhase::Playing
                        && app.gauntlet.run_generation == generation
                        && app
                            .gauntlet
                            .run
                            .as_ref()
                            .map(|r| !r.paused && r.feedback.is_some() && r.feedback_nonce == nonce)
                            .unwrap_or(false);
                    if still_matches {
                        app.gauntlet_advance(cx);
                    }
                });
            })
            .detach();
        }

        self.maybe_top_up_queue(cx);
        cx.notify();
    }

    fn gauntlet_advance(&mut self, cx: &mut Context<Self>) {
        let mut finish_reason: Option<&'static str> = None;
        if let Some(ref mut run) = self.gauntlet.run {
            if run.feedback.is_none() {
                return;
            }
            if run.config.mode == GauntletMode::Timed {
                if let Some(target) = run.config.timed_target_questions {
                    if run.total_correct + run.total_wrong >= target {
                        finish_reason = Some("target_reached");
                    }
                }
            }
            if finish_reason.is_none() {
                if run.current_index + 1 >= run.queue.len() {
                    finish_reason = Some("pool_exhausted");
                } else {
                    run.current_index += 1;
                    run.feedback = None;
                    run.question_elapsed_ms = 0.0;
                    run.last_tick_instant = Instant::now();
                    run.last_tick_sound_sec = None;
                    let len = run.queue[run.current_index].choices.len();
                    run.choice_order = make_choice_order(len);
                }
            }
        }
        if let Some(reason) = finish_reason {
            self.gauntlet_finish_run(reason, false, cx);
            return;
        }
        self.maybe_top_up_queue(cx);
        cx.notify();
    }

    fn maybe_top_up_queue(&mut self, cx: &mut Context<Self>) {
        if self.gauntlet.top_up_in_flight {
            return;
        }
        let (cfg, exclude_ids, generation) = match &self.gauntlet.run {
            Some(r) => {
                let remaining = r.queue.len().saturating_sub(r.current_index + 1);
                if remaining > LOW_QUEUE_THRESHOLD {
                    return;
                }
                (
                    r.config.clone(),
                    r.seen_ids.iter().cloned().collect::<Vec<_>>(),
                    self.gauntlet.run_generation,
                )
            }
            None => return,
        };

        self.gauntlet.top_up_in_flight = true;
        let db = self.services.db.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let extra = rt
                .spawn(async move {
                    db.call(move |conn| Ok(fetch_question_batch(conn, &cfg, &exclude_ids, 16)))
                        .await
                        .unwrap_or_default()
                })
                .await
                .unwrap_or_default();
            let _ = this.update(cx, |app, _cx| {
                if app.gauntlet.run_generation != generation {
                    return;
                }
                app.gauntlet.top_up_in_flight = false;
                if let Some(ref mut run) = app.gauntlet.run {
                    for q in extra {
                        if run.seen_ids.insert(q.id.clone()) {
                            run.queue.push(q);
                        }
                    }
                }
            });
        })
        .detach();
    }

    fn gauntlet_flag_current(&mut self, cx: &mut Context<Self>) {
        let Some(card_id) = self
            .gauntlet
            .run
            .as_ref()
            .and_then(|r| r.queue.get(r.current_index))
            .map(|q| q.id.clone())
        else {
            return;
        };

        let id_for_db = card_id.clone();
        let res = self.services.db.call_blocking(move |conn| {
            flag_question(conn, &id_for_db, Some("Flagged during Gauntlet run"))
        });

        match res {
            Ok(()) => {
                if let Some(ref mut run) = self.gauntlet.run {
                    run.flagged_ids.insert(card_id);
                }
                self.set_toast(
                    "Question flagged & excluded from future Gauntlet pools.",
                    false,
                    cx,
                );
            }
            Err(e) => {
                self.set_toast(format!("Failed to flag question: {e}"), true, cx);
            }
        }
        cx.notify();
    }

    fn gauntlet_abandon_run(&mut self, cx: &mut Context<Self>) {
        self.gauntlet_abort_run();
        self.gauntlet_refresh();
        self.set_toast("Run abandoned (not saved).", false, cx);
        cx.notify();
    }

    fn gauntlet_finish_run(
        &mut self,
        end_reason: &str,
        is_game_over: bool,
        cx: &mut Context<Self>,
    ) {
        self.gauntlet.run_generation = self.gauntlet.run_generation.wrapping_add(1);
        let Some(run) = self.gauntlet.run.take() else {
            return;
        };

        self.sound.music_set_low_health(false);
        self.sound.music_set_region(MusicRegion::CombatOver);
        self.sound.play(if is_game_over {
            SoundCue::GameOver
        } else {
            SoundCue::Finish
        });

        let ended_at_ms = chrono::Utc::now().timestamp_millis();
        let duration_ms = run.run_elapsed_ms.round() as i64;
        let answered = run.total_correct + run.total_wrong;

        let mut breakdown: HashMap<String, serde_json::Value> = HashMap::new();
        let mut breakdown_subjects: Vec<String> =
            SUBJECT_CODES.iter().map(|s| (*s).to_string()).collect();
        for a in &run.answers {
            if !breakdown_subjects.iter().any(|s| s == &a.subject) {
                breakdown_subjects.push(a.subject.clone());
            }
        }
        for code in breakdown_subjects {
            let sub_ans: Vec<&GauntletAnswerRecord> =
                run.answers.iter().filter(|a| a.subject == code).collect();
            let c_cnt = sub_ans
                .iter()
                .filter(|a| a.outcome == GauntletOutcome::Correct)
                .count();
            let w_cnt = sub_ans
                .iter()
                .filter(|a| matches!(a.outcome, GauntletOutcome::Wrong | GauntletOutcome::Timeout))
                .count();
            breakdown.insert(
                code,
                json!({ "correct": c_cnt, "wrong": w_cnt, "total": sub_ans.len() }),
            );
        }

        let db_input = GauntletRunInput {
            id: run.run_id.clone(),
            started_at: run.started_at_ms,
            ended_at: ended_at_ms,
            mode: run.config.mode.as_str().to_string(),
            config: Some(json!({
                "lives": run.config.lives,
                "perQuestionSec": run.config.per_question_sec,
                "totalDurationSec": run.config.total_duration_sec,
                "allowSolutions": run.config.allow_solutions,
                "focusSubject": if run.config.allocation == GauntletAllocation::SingleSubject {
                    Some(run.config.focus_subject.clone())
                } else {
                    None
                },
            })),
            rated: run.config.ranked && answered > 0,
            score: run.score,
            answered,
            correct: run.total_correct,
            wrong: run.total_wrong,
            skipped: run.total_skipped,
            best_streak: run.best_streak,
            duration_ms,
            end_reason: end_reason.to_string(),
            ratings_before: Some(run.ratings_before.clone()),
            ratings_after: Some(run.ratings_current.clone()),
            subject_breakdown: Some(json!(breakdown)),
            answers: run
                .answers
                .iter()
                .map(|a| GauntletAnswerInput {
                    seq: a.seq,
                    card_id: a.card_id.clone(),
                    subject: a.subject.clone(),
                    chosen: a.chosen.map(|c| c as i64),
                    answer_index: a.answer_index as i64,
                    outcome: a.outcome.as_str().to_string(),
                    time_ms: a.time_ms,
                    par_ms: a.par_ms,
                    points: a.points,
                    streak_after: a.streak_after,
                    choices: a.choices.clone(),
                    answered_at: a.answered_at,
                })
                .collect(),
        };

        let saved_ok = if !run.answers.is_empty() {
            match self.services.db.call_blocking(move |conn| save_run(conn, &db_input)) {
                Ok(()) => true,
                Err(e) => {
                    self.set_toast(format!("Failed to save run: {e}"), true, cx);
                    false
                }
            }
        } else {
            false
        };

        self.gauntlet.summary = Some(RunSummary {
            run_id: run.run_id,
            mode: run.config.mode,
            end_reason: end_reason.to_string(),
            score: run.score,
            answered,
            correct: run.total_correct,
            wrong: run.total_wrong,
            skipped: run.total_skipped,
            best_streak: run.best_streak,
            duration_ms,
            ratings_before: run.ratings_before,
            ratings_after: run.ratings_current,
            answers: run.answers,
            saved_ok,
        });
        self.gauntlet.phase = GauntletPhase::GameOver;
        self.gauntlet_refresh();
        self.reload_library();
        cx.notify();

        // Auto-advance from Game Over splash to Review Summary after ~2.4s (skippable via click/Space/Enter)
        let gen = self.gauntlet.run_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2400))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.gauntlet.phase == GauntletPhase::GameOver
                    && app.gauntlet.run_generation == gen
                {
                    app.gauntlet.phase = GauntletPhase::Summary;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn render_gauntlet(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match self.gauntlet.phase {
            GauntletPhase::Hub => self.render_gauntlet_hub(cx).into_any_element(),
            GauntletPhase::Setup => div()
                .relative()
                .size_full()
                .child(self.render_gauntlet_setup(cx))
                .when(self.gauntlet.show_tos_modal, |this| {
                    this.child(self.render_gauntlet_tos_modal(cx))
                })
                .into_any_element(),
            GauntletPhase::Countdown => self.render_gauntlet_countdown().into_any_element(),
            GauntletPhase::Playing => self.render_gauntlet_playing(cx).into_any_element(),
            GauntletPhase::GameOver => self.render_gauntlet_game_over(cx).into_any_element(),
            GauntletPhase::Summary => self.render_gauntlet_summary(cx).into_any_element(),
        }
    }

    fn render_gauntlet_game_over(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(ref sum) = self.gauntlet.summary else {
            return div().into_any_element();
        };

        let is_survival = sum.mode == GauntletMode::Survival;
        let (headline, subtitle, accent_col, glow_shadow) = match sum.end_reason.as_str() {
            "lives_depleted" | "out_of_lives" => (
                "GAME OVER",
                "ALL LIVES DEPLETED · SURVIVAL ARENA",
                DANGER,
                danger_glow_shadow(),
            ),
            "time_up" | "time_expired" => (
                "TIME'S UP",
                "CLOCK EXPIRED · TIME TRIAL",
                WARN,
                card_shadows(),
            ),
            "completed" | "target_reached" | "pool_exhausted" => (
                "RUN COMPLETE",
                if is_survival {
                    "ARENA CLEARED · SURVIVAL"
                } else {
                    "TARGET CLEARED · TIME TRIAL"
                },
                ACCENT,
                accent_glow_shadow(),
            ),
            _ => (
                "GAME OVER",
                if is_survival {
                    "RUN ENDED · SURVIVAL"
                } else {
                    "RUN ENDED · TIME TRIAL"
                },
                if is_survival { DANGER } else { ACCENT },
                card_shadows(),
            ),
        };

        let accuracy = if sum.answered > 0 {
            ((sum.correct as f64 / sum.answered as f64) * 100.0).round() as i64
        } else {
            0
        };

        let mut net_elo_delta = 0.0f64;
        for &code in &SUBJECT_CODES {
            let b = sum
                .ratings_before
                .get(code)
                .map(|r| r.rating)
                .unwrap_or(DEFAULT_ELO);
            let a = sum
                .ratings_after
                .get(code)
                .map(|r| r.rating)
                .unwrap_or(DEFAULT_ELO);
            net_elo_delta += a - b;
        }
        let elo_str = if net_elo_delta.abs() < 0.05 {
            "0.0 Elo".to_string()
        } else if net_elo_delta > 0.0 {
            format!("+{:.1} Elo", net_elo_delta)
        } else {
            format!("{:.1} Elo", net_elo_delta)
        };
        let elo_col = if net_elo_delta > 0.05 {
            ACCENT
        } else if net_elo_delta < -0.05 {
            DANGER
        } else {
            TEXT_MUTED
        };

        let pill = |lbl: &'static str, val: String, col: u32| {
            div()
                .min_w(px(126.0))
                .px(px(16.0))
                .py(px(12.0))
                .rounded(px(10.0))
                .bg(c(BG_SURFACE))
                .border_1()
                .border_color(c(BORDER_DEFAULT))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .font_family(font_display())
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(col))
                        .child(val),
                )
                .child(
                    div()
                        .font_family(font_ui())
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_MUTED))
                        .child(lbl),
                )
        };

        let aura_bg = rgba((accent_col & 0xFFFFFF00) | 0x12);
        div()
            .id("g-gameover-splash")
            .size_full()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.gauntlet.phase = GauntletPhase::Summary;
                cx.notify();
            }))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p(px(32.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(620.0))
                    .p(px(34.0))
                    .rounded(px(18.0))
                    .bg(aura_bg)
                    .border_1()
                    .border_color(c(accent_col))
                    .shadow(glow_shadow)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(20.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_size(px(56.0))
                                    .font_weight(FontWeight::BLACK)
                                    .text_color(c(accent_col))
                                    .child(headline),
                            )
                            .child(
                                div()
                                    .font_family(font_ui())
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(subtitle),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_center()
                            .gap(px(10.0))
                            .child(pill("FINAL SCORE", format!("{}", sum.score), TEXT_WHITE))
                            .child(pill("ACCURACY", format!("{accuracy}%"), ACCENT))
                            .child(pill("BEST STREAK", format!("{}", sum.best_streak), WARN))
                            .child(pill("ELO DELTA", elo_str, elo_col)),
                    )
                    .child(
                        div()
                            .pt(px(6.0))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .font_family(font_ui())
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT_MUTED))
                            .child("Proceeding to debrief…")
                            .child(kbd_cap("Space", true))
                            .child("or click to continue"),
                    ),
            )
            .into_any_element()
    }

    fn render_gauntlet_countdown(&self) -> impl IntoElement {
        let step = self.gauntlet.countdown_step;
        let (label, sub, col) = match step {
            3 => ("3", "CALIBRATING ARENA...", c(TEXT_WHITE)),
            2 => ("2", "LOCKING QUESTION POOL...", c(WARN)),
            1 => ("1", "READY...", c(ACCENT)),
            _ => ("GO!", "BEGIN!", c(ACCENT)),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.0))
            .child(
                div()
                    .font_family(font_display())
                    .text_size(px(108.0))
                    .font_weight(FontWeight::BLACK)
                    .text_color(col)
                    .child(label),
            )
            .child(
                div()
                    .font_family(font_ui())
                    .text_size(px(16.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(TEXT_SECONDARY))
                    .child(sub),
            )
    }

    fn render_gauntlet_hub(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let overall = self.gauntlet.overall_elo();
        let overall_rank = rank_for_elo(overall);
        let total_answers: i64 = self.gauntlet.ratings.iter().map(|r| r.answers).sum();
        let overall_provisional = total_answers < 30;

        let timed_best = self.gauntlet.best_for_mode("timed");
        let survival_best = self.gauntlet.best_for_mode("survival");

        let timed_stat = match timed_best {
            Some(b) => format!("Best: {} pts  •  {} runs", b.best_score, b.runs),
            None => "No timed runs yet".to_string(),
        };
        let survival_stat = match survival_best {
            Some(b) => format!("Best: {} pts  •  Streak {}", b.best_score, b.best_streak),
            None => "No survival runs yet".to_string(),
        };

        // 2 Large Mode Hero Cards side by side (matching Electron Screenshot 3 & Video 1)
        let timed_card = div()
            .id("g-hub-card-timed")
            .flex_1()
            .min_w_0()
            .p(px(28.0))
            .rounded(px(16.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .shadow(subtle_card_shadows())
            .cursor_pointer()
            .hover(|s| {
                s.border_color(c(ACCENT))
                    .bg(c(BG_SURFACE))
                    .shadow(accent_glow_shadow())
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.gauntlet.config.mode = GauntletMode::Timed;
                this.gauntlet.hub_modal = None;
                this.gauntlet.phase = GauntletPhase::Setup;
                this.gauntlet_refresh();
                cx.notify();
            }))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(20.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(14.0))
                    .child(
                        div()
                            .size(px(48.0))
                            .rounded(px(12.0))
                            .bg(c(ACCENT_TINT))
                            .border_1()
                            .border_color(c(BORDER_ACCENT))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("clock", 24.0, c(ACCENT))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_size(px(21.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("TIME TRIAL"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .line_height(relative(1.5))
                                    .text_color(c(TEXT_MUTED))
                                    .child("Race the clock. Speed and accuracy score points."),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .pt(px(12.0))
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_SECONDARY))
                            .child(timed_stat),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(ACCENT))
                            .child("CONFIGURE RUN →"),
                    ),
            );

        let survival_card = div()
            .id("g-hub-card-survival")
            .flex_1()
            .min_w_0()
            .p(px(28.0))
            .rounded(px(16.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .shadow(subtle_card_shadows())
            .cursor_pointer()
            .hover(|s| {
                s.border_color(c(DANGER))
                    .bg(c(BG_SURFACE))
                    .shadow(danger_glow_shadow())
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.gauntlet.config.mode = GauntletMode::Survival;
                this.gauntlet.hub_modal = None;
                this.gauntlet.phase = GauntletPhase::Setup;
                this.gauntlet_refresh();
                cx.notify();
            }))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(20.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(14.0))
                    .child(
                        div()
                            .size(px(48.0))
                            .rounded(px(12.0))
                            .bg(c(DANGER_TINT))
                            .border_1()
                            .border_color(c(DANGER_BORDER))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("flame", 24.0, c(DANGER))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_size(px(21.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("SURVIVAL"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .line_height(relative(1.5))
                                    .text_color(c(TEXT_MUTED))
                                    .child(
                                        "3 or 5 lives. Beat the per-question timer. How far can you go?",
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .pt(px(12.0))
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_SECONDARY))
                            .child(survival_stat),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(DANGER))
                            .child("CONFIGURE RUN →"),
                    ),
            );

        // Sleek Colored Elo Pill Bar matching Electron Screenshot 3
        let mut elo_strip = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(px(8.0));

        for code in self.config.active_subjects() {
            let (elo, _peak, ans_cnt) = self.gauntlet.rating_for(&code);
            let color_rgb = self.config.subject_color_rgb(&code);
            let (bg, fg, border, _) = crate::theme::subject_filter_active_colors_rgb(color_rgb);
            let display_label = self.config.subject_label(&code);
            let is_prov = ans_cnt < 30;
            elo_strip = elo_strip.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(999.0))
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(fg)
                            .child(display_label),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child(format!("{}", elo.round() as i64)),
                    )
                    .when(is_prov, |this| {
                        this.child(
                            div()
                                .text_size(px(9.0))
                                .font_family(FONT_MONO)
                                .text_color(c(WARN))
                                .child("?"),
                        )
                    }),
            );
        }

        // Clickable Overall Elo + colored official rank pill
        elo_strip = elo_strip.child(
            div()
                .id("g-hub-overall-pill")
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(999.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(c(overall_rank.color_hex))
                .cursor_pointer()
                .hover(|s| s.bg(c(BG_SURFACE)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.gauntlet.hub_modal = Some(GauntletHubModal::Ranks);
                    cx.notify();
                }))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(10.0))
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_MUTED))
                        .child("OVERALL"),
                )
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_WHITE))
                        .child(format!("{}", overall.round() as i64)),
                )
                .child(
                    div()
                        .px(px(7.0))
                        .py(px(1.5))
                        .rounded(px(999.0))
                        .bg(c(overall_rank.color_hex))
                        .text_size(px(9.5))
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_ON_LIGHT))
                        .child(overall_rank.name),
                )
                .when(overall_provisional, |this| {
                    this.child(
                        div()
                            .text_size(px(9.0))
                            .font_family(FONT_MONO)
                            .text_color(c(WARN))
                            .child("PROV"),
                    )
                }),
        );

        // Icon-equipped Footer Links: RANKINGS, FAQ, RECORDS, WEAK AREAS & STATS (opens Analytics Mastery!)
        let footer_link = |id: &'static str,
                           label: &'static str,
                           ic: &'static str,
                           modal: GauntletHubModal,
                           cx: &mut Context<Self>| {
            div()
                .id(id)
                .px(px(11.0))
                .py(px(6.0))
                .rounded(px(7.0))
                .bg(rgba(0x161616_CC))
                .border_1()
                .border_color(c(BORDER_SUBTLE))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.gauntlet.hub_modal = Some(modal);
                    cx.notify();
                }))
                .flex()
                .items_center()
                .gap(px(6.0))
                .font_family(font_ui())
                .text_size(px(12.5))
                .font_weight(FontWeight::BOLD)
                .text_color(c(TEXT_SECONDARY))
                .hover(|s| {
                    s.bg(c(BG_SURFACE))
                        .border_color(c(BORDER_ACCENT))
                        .text_color(c(TEXT_PRIMARY))
                })
                .child(icon(ic, 13.0, c(ACCENT)))
                .child(label)
        };

        let music_muted = self.sound.is_music_muted();
        let action_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(footer_link(
                "g-hub-btn-ranks",
                "RANKINGS",
                "award",
                GauntletHubModal::Ranks,
                cx,
            ))
            .child(footer_link(
                "g-hub-btn-faq",
                "FAQ",
                "help-circle",
                GauntletHubModal::Faq,
                cx,
            ))
            .child(footer_link(
                "g-hub-btn-records",
                "RECORDS",
                "trophy",
                GauntletHubModal::Records,
                cx,
            ))
            .child(
                div()
                    .id("g-hub-btn-weak")
                    .px(px(11.0))
                    .py(px(6.0))
                    .rounded(px(7.0))
                    .bg(rgba(0x161616_CC))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.analytics.tab = AnalyticsTab::Mastery;
                        this.switch_nav(NavTab::Analytics, cx);
                    }))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .font_family(font_ui())
                    .text_size(px(12.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(TEXT_SECONDARY))
                    .hover(|s| {
                        s.bg(c(BG_SURFACE))
                            .border_color(c(BORDER_ACCENT))
                            .text_color(c(TEXT_PRIMARY))
                    })
                    .child(icon("target", 13.0, c(DANGER)))
                    .child("WEAK AREAS & STATS"),
            )
            .child({
                let vol_pct = (self.ui_state.bgm_volume * 100.0).round() as i32;
                div()
                    .flex()
                    .items_center()
                    .rounded(px(7.0))
                    .bg(rgba(0x161616_CC))
                    .border_1()
                    .border_color(if music_muted {
                        c(BORDER_SUBTLE)
                    } else {
                        c(BORDER_ACCENT)
                    })
                    .overflow_hidden()
                    .child(
                        div()
                            .id("g-hub-music-toggle")
                            .px(px(10.0))
                            .py(px(6.0))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .cursor_pointer()
                            .font_family(font_ui())
                            .text_size(px(12.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if music_muted { c(TEXT_MUTED) } else { c(ACCENT) })
                            .hover(|s| s.bg(c(BG_SURFACE)).text_color(c(TEXT_PRIMARY)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sound.toggle_music_muted();
                                cx.notify();
                            }))
                            .child(icon(
                                if music_muted { "volume-off" } else { "volume" },
                                13.0,
                                if music_muted { c(TEXT_MUTED) } else { c(ACCENT) },
                            ))
                            .child(if music_muted {
                                "BGM OFF".to_string()
                            } else {
                                format!("BGM {vol_pct}%")
                            }),
                    )
                    .when(!music_muted, |el| {
                        el.child(div().w(px(1.0)).h(px(16.0)).bg(c(BORDER_SUBTLE)))
                            .child(
                                div()
                                    .id("g-hub-vol-down")
                                    .px(px(7.0))
                                    .py(px(6.0))
                                    .cursor_pointer()
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_SECONDARY))
                                    .hover(|s| s.bg(c(BG_SURFACE)).text_color(c(ACCENT)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = (this.ui_state.bgm_volume - 0.1).clamp(0.05, 1.0);
                                        this.sound.music_set_volume(next);
                                        if let Ok(u) = this
                                            .services
                                            .ui_state
                                            .update(|s| s.bgm_volume = next)
                                        {
                                            this.ui_state = u;
                                        }
                                        cx.notify();
                                    }))
                                    .child("−"),
                            )
                            .child(
                                div()
                                    .id("g-hub-vol-up")
                                    .px(px(7.0))
                                    .py(px(6.0))
                                    .cursor_pointer()
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_SECONDARY))
                                    .hover(|s| s.bg(c(BG_SURFACE)).text_color(c(ACCENT)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let next = (this.ui_state.bgm_volume + 0.1).clamp(0.05, 1.0);
                                        this.sound.music_set_volume(next);
                                        if let Ok(u) = this
                                            .services
                                            .ui_state
                                            .update(|s| s.bgm_volume = next)
                                        {
                                            this.ui_state = u;
                                        }
                                        cx.notify();
                                    }))
                                    .child("+"),
                            )
                    })
            });

        let center_stage = div()
            .w_full()
            .max_w(px(760.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(26.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .font_family(font_display())
                            .text_size(px(58.0))
                            .font_weight(FontWeight::BLACK)
                            .child(div().text_color(c(TEXT_WHITE)).child("GAUNT"))
                            .child(div().text_color(c(ACCENT)).child("LET")),
                    )
                    .child(
                        div()
                            .font_family(font_ui())
                            .text_size(px(14.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_SECONDARY))
                            .child("HIGH-STAKES SPEED & ACCURACY ARENA"),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_stretch()
                    .gap(px(20.0))
                    .child(timed_card)
                    .child(survival_card),
            )
            .child(elo_strip)
            .child(action_row);

        let root = div()
            .relative()
            .w_full()
            .h_full()
            .overflow_y_scrollbar()
            .child(
                div()
                    .w_full()
                    .min_h_full()
                    .p(px(28.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(center_stage),
            );

        if let Some(modal) = self.gauntlet.hub_modal {
            root.child(self.render_hub_modal(modal, cx))
                .into_any_element()
        } else {
            root.into_any_element()
        }
    }

    fn render_hub_modal(
        &self,
        modal: GauntletHubModal,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (title, icon_name, icon_col) = match modal {
            GauntletHubModal::Ranks => ("Elo Rank Tiers", "award", ACCENT),
            GauntletHubModal::Records => ("Records & History", "trophy", WARN),
            GauntletHubModal::WeakAreas => ("Weak ToS Areas", "target", DANGER),
            GauntletHubModal::Faq => ("How Gauntlet Works", "help-circle", ACCENT),
        };

        let body: AnyElement = match modal {
            GauntletHubModal::Ranks => self.render_ranks_modal_body().into_any_element(),
            GauntletHubModal::Records => {
                let cur_f = self.gauntlet.records_mode_filter;
                let filter_pill = |id: &'static str,
                                   lbl: &'static str,
                                   target_f: RecordsModeFilter,
                                   accent: u32,
                                   cx: &mut Context<Self>| {
                    let active = cur_f == target_f;
                    let tint = rgba((accent & 0xFFFFFF00) | 0x22);
                    div()
                        .id(id)
                        .px(px(12.0))
                        .py(px(5.0))
                        .rounded(px(7.0))
                        .bg(if active { tint } else { rgba(0x000000_00) })
                        .border_1()
                        .border_color(if active {
                            c(accent)
                        } else {
                            rgba(0x000000_00).into()
                        })
                        .cursor_pointer()
                        .font_family(font_ui())
                        .text_size(px(12.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if active { c(accent) } else { c(TEXT_MUTED) })
                        .when(!active, |d| {
                            d.hover(|s| s.bg(c(BG_SURFACE_HOVER)).text_color(c(TEXT_PRIMARY)))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.gauntlet.records_mode_filter = target_f;
                            cx.notify();
                        }))
                        .child(lbl)
                };

                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .p(px(3.0))
                                    .rounded(px(9.0))
                                    .bg(c(BG_BUTTON_DARK))
                                    .border_1()
                                    .border_color(c(BORDER_SUBTLE))
                                    .flex()
                                    .items_center()
                                    .gap(px(3.0))
                                    .child(filter_pill(
                                        "g-rec-all",
                                        "All Runs",
                                        RecordsModeFilter::All,
                                        ACCENT,
                                        cx,
                                    ))
                                    .child(filter_pill(
                                        "g-rec-surv",
                                        "Survival",
                                        RecordsModeFilter::Survival,
                                        DANGER,
                                        cx,
                                    ))
                                    .child(filter_pill(
                                        "g-rec-timed",
                                        "Time Trial",
                                        RecordsModeFilter::Timed,
                                        INFO,
                                        cx,
                                    )),
                            )
                            .child(
                                div()
                                    .font_family(FONT_MONO)
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child("Click a Personal Best to filter"),
                            ),
                    )
                    .child(self.render_bests_card(cx))
                    .child(self.render_recent_runs_card())
                    .into_any_element()
            }
            GauntletHubModal::WeakAreas => self.render_weak_topics_card(cx).into_any_element(),
            GauntletHubModal::Faq => self.render_faq_modal_body().into_any_element(),
        };

        let modal_max_w = match modal {
            GauntletHubModal::Ranks => 680.0,
            GauntletHubModal::Faq => 740.0,
            GauntletHubModal::Records => 720.0,
            GauntletHubModal::WeakAreas => 640.0,
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x000000_B8))
            .flex()
            .items_center()
            .justify_center()
            .p(px(24.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(modal_max_w))
                    .max_h(px(680.0))
                    .rounded(px(16.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .shadow(card_shadows())
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(
                        div()
                            .px(px(20.0))
                            .py(px(14.0))
                            .border_b_1()
                            .border_color(c(BORDER_SUBTLE))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(icon(icon_name, 18.0, c(icon_col)))
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .child(title),
                                    ),
                            )
                            .child(lab_button(
                                "g-hub-modal-close",
                                "Close",
                                Some("x"),
                                BtnVariant::Ghost,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet.hub_modal = None;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_y_scrollbar_isolated()
                            .p(px(18.0))
                            .child(body),
                    ),
            )
    }

    fn render_ranks_modal_body(&self) -> impl IntoElement {
        let overall = self.gauntlet.overall_elo();
        let current_rank = rank_for_elo(overall);
        let next_rank = next_rank_for_elo(overall);

        let progress_fraction = match next_rank {
            Some(nr) => {
                let span = (nr.min_elo - current_rank.min_elo).max(1) as f64;
                ((overall - current_rank.min_elo as f64) / span).clamp(0.0, 1.0) as f32
            }
            None => 1.0,
        };
        let progress_label = match next_rank {
            Some(nr) => {
                let needed = (nr.min_elo as f64 - overall).max(0.0).ceil() as i64;
                format!("{} Elo to {}", needed, nr.name)
            }
            None => "MAX RANK ACHIEVED".to_string(),
        };

        let pct_to_next = (progress_fraction * 100.0).round() as i64;
        let hero_bg = rgba((current_rank.color_hex & 0xFFFFFF00) | 0x16);
        let hero_banner = div()
            .w_full()
            .p(px(18.0))
            .rounded(px(12.0))
            .bg(hero_bg)
            .border_1()
            .border_color(c(current_rank.color_hex))
            .shadow(card_shadows())
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .size(px(12.0))
                                    .rounded_full()
                                    .bg(c(current_rank.color_hex)),
                            )
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(current_rank.color_hex))
                                    .child(current_rank.name),
                            )
                            .child(
                                div()
                                    .px(px(8.0))
                                    .py(px(2.5))
                                    .rounded(px(5.0))
                                    .bg(c(BG_BUTTON_DARK))
                                    .border_1()
                                    .border_color(c(current_rank.color_hex))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!("{} Elo", overall.round() as i64)),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(ACCENT))
                            .child(format!("{progress_label} ({pct_to_next}%)")),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(px(8.0))
                    .rounded_full()
                    .bg(c(BG_BUTTON_DARK))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(progress_fraction))
                            .rounded_full()
                            .bg(c(current_rank.color_hex)),
                    ),
            );

        // Vertical Ranked Ladder (Apex QUANTUM VII down to INSULATOR I) — balanced hierarchy, no lone orphan card
        let numerals = ["I", "II", "III", "IV", "V", "VI", "VII"];
        let mut ladder = div().w_full().flex().flex_col().gap(px(7.0));
        for (idx_from_bottom, r) in GAUNTLET_RANKS.iter().enumerate().rev() {
            let is_current = r.name == current_rank.name;
            let is_unlocked = overall >= r.min_elo as f64;
            let is_apex = r.next_elo.is_none();
            let range_label = match r.next_elo {
                Some(hi) => format!("{}–{}", r.min_elo, hi - 1),
                None => format!("{}+", r.min_elo),
            };
            let tier_num = numerals.get(idx_from_bottom).copied().unwrap_or("");
            let row_tint = rgba((r.color_hex & 0xFFFFFF00) | if is_current { 0x1C } else { 0x0C });

            ladder = ladder.child(
                div()
                    .w_full()
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(px(10.0))
                    .bg(if is_current || is_apex {
                        row_tint
                    } else {
                        c(BG_SURFACE_ALT).into()
                    })
                    .border_1()
                    .border_color(if is_current {
                        c(r.color_hex)
                    } else if is_apex {
                        rgba((r.color_hex & 0xFFFFFF00) | 0x55).into()
                    } else {
                        c(BORDER_SUBTLE)
                    })
                    .border_l_4()
                    .when(is_current, |d| d.shadow(card_shadows()))
                    .when(!is_unlocked && !is_current && !is_apex, |d| d.opacity(0.65))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    // Left tier numeral badge
                    .child(
                        div()
                            .w(px(30.0))
                            .h(px(30.0))
                            .rounded(px(7.0))
                            .bg(rgba((r.color_hex & 0xFFFFFF00) | 0x20))
                            .border_1()
                            .border_color(rgba((r.color_hex & 0xFFFFFF00) | 0x66))
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_family(font_display())
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(r.color_hex))
                            .child(tier_num),
                    )
                    // Center name + description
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
                                    .gap(px(7.0))
                                    .child(
                                        div()
                                            .font_family(font_display())
                                            .text_sm()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(r.color_hex))
                                            .child(r.name),
                                    )
                                    .when(is_apex, |this| {
                                        this.child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(rgba((r.color_hex & 0xFFFFFF00) | 0x28))
                                                .border_1()
                                                .border_color(rgba((r.color_hex & 0xFFFFFF00) | 0x77))
                                                .font_family(font_ui())
                                                .text_size(px(10.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c(r.color_hex))
                                                .child("APEX"),
                                        )
                                    })
                                    .when(is_current, |this| {
                                        this.child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.0))
                                                .rounded(px(4.0))
                                                .bg(c(r.color_hex))
                                                .font_family(font_ui())
                                                .text_size(px(10.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c(TEXT_ON_LIGHT))
                                                .child("CURRENT"),
                                        )
                                    })
                                    .when(is_unlocked && !is_current, |this| {
                                        this.child(icon("check", 12.0, c(ACCENT)))
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .line_height(relative(1.35))
                                    .text_color(if is_current {
                                        c(TEXT_PRIMARY)
                                    } else {
                                        c(TEXT_MUTED)
                                    })
                                    .child(r.description),
                            ),
                    )
                    // Right Elo range badge
                    .child(
                        div()
                            .px(px(9.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(if is_current {
                                c(r.color_hex)
                            } else {
                                c(BORDER_SUBTLE)
                            })
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(if is_current {
                                c(r.color_hex)
                            } else {
                                c(TEXT_SECONDARY)
                            })
                            .child(range_label),
                    ),
            );
        }

        let list = div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(hero_banner)
            .child(ladder);

        list.child(
            div()
                .mt(px(4.0))
                .p(px(10.0))
                .rounded(px(8.0))
                .bg(c(BG_BUTTON_DARK))
                .border_1()
                .border_color(c(BORDER_SUBTLE))
                .text_xs()
                .line_height(relative(1.45))
                .text_color(c(TEXT_MUTED))
                .child(
                    "PRC ECE Board Exam Weighting: MATH 20% • GEAS 20% • ELECS 30% • EST 30%. Each subject maintains an independent Elo rating starting at 500; ratings under 30 answers are marked provisional (PROV).",
                ),
        )
    }

    fn render_faq_modal_body(&self) -> impl IntoElement {
        let manual_card = |icon_name: &'static str,
                           badge: &'static str,
                           title: &'static str,
                           body: &'static str,
                           color: u32| {
            let tint = rgba((color & 0xFFFFFF00) | 0x1A);
            let border = rgba((color & 0xFFFFFF00) | 0x48);
            div()
                .p(px(14.0))
                .rounded(px(11.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(8.0))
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
                                .gap(px(7.0))
                                .child(
                                    div()
                                        .w(px(26.0))
                                        .h(px(26.0))
                                        .rounded(px(7.0))
                                        .bg(tint)
                                        .border_1()
                                        .border_color(border)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon(icon_name, 13.5, c(color))),
                                )
                                .child(
                                    div()
                                        .font_family(font_ui())
                                        .text_sm()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(title),
                                ),
                        )
                        .child(
                            div()
                                .px(px(6.5))
                                .py(px(2.0))
                                .rounded(px(5.0))
                                .bg(tint)
                                .font_family(FONT_MONO)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(color))
                                .child(badge),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .line_height(relative(1.45))
                        .text_color(c(TEXT_SECONDARY))
                        .child(body),
                )
        };

        let key_hint = |k: &'static str, label: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(kbd_cap(k, false))
                .child(
                    div()
                        .font_family(font_ui())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_SECONDARY))
                        .child(label),
                )
        };

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .w_full()
                    .grid()
                    .grid_cols(2)
                    .gap(px(10.0))
                    .child(manual_card(
                        "zap",
                        "PAR BONUS",
                        "Speed Par Scoring",
                        "Each question estimates a par time from length, choices, and diagrams. Beat par to stack speed bonus points.",
                        ACCENT,
                    ))
                    .child(manual_card(
                        "flame",
                        "STREAK ×",
                        "Streak Multiplier",
                        "Consecutive correct answers amplify your point multiplier. Protecting your streak drives top personal bests.",
                        WARN,
                    ))
                    .child(manual_card(
                        "alert-triangle",
                        "1.5× PENALTY",
                        "Fast-Wrong Penalty",
                        "Guessing recklessly and missing far below par triggers a 1.5× point penalty. Precision under pressure wins.",
                        DANGER,
                    ))
                    .child(manual_card(
                        "heart",
                        "+1 ♥ / 10-STRK",
                        "Bonus Lives & Skips",
                        "In Survival, hit a 10-streak or 20 total correct answers to earn +1 extra life and bonus skip credits.",
                        INFO,
                    ))
                    .child(manual_card(
                        "award",
                        "500 BASE",
                        "Independent Subject Elo",
                        "MATH, GEAS, ELECS, and EST each maintain their own Elo starting at 500. Under 30 answers shows PROV.",
                        ACCENT,
                    ))
                    .child(manual_card(
                        "clock",
                        "2 MODES",
                        "Time Trial vs Survival",
                        "Time Trial races the clock (Unlimited or 25-Q Target). Survival tests endurance with limited lives & shot clock.",
                        WARN,
                    )),
            )
            .child(
                div()
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(px(10.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .font_family(font_ui())
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_MUTED))
                            .child("ARENA CONTROLS"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(12.0))
                            .child(key_hint("1–4 / A–D", "Answer"))
                            .child(key_hint("S", "Skip"))
                            .child(key_hint("P / Esc", "Pause"))
                            .child(key_hint("Space", "Next")),
                    ),
            )
    }

    fn render_gauntlet_setup(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let cfg = &self.gauntlet.config;
        let pool_total = self.gauntlet.total_pool_for_config();
        let is_timed = cfg.mode == GauntletMode::Timed;
        let (sel_elo, sel_elo_label) = self.gauntlet.selected_elo();
        let sel_rank = rank_for_elo(sel_elo);

        let all_four_selected = cfg.selected_subjects.len() == SUBJECT_CODES.len();

        let quick_alloc_chips = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(self.config_chip(
                "g-alloc-prc",
                "All (PRC ToS)",
                all_four_selected
                    && cfg.allocation == GauntletAllocation::PrcTos
                    && cfg.tos_topic_filter.is_none(),
                cx.listener(|this, _, _, cx| {
                    this.gauntlet.config.selected_subjects =
                        SUBJECT_CODES.iter().map(|s| (*s).to_string()).collect();
                    this.gauntlet.config.allocation = GauntletAllocation::PrcTos;
                    this.gauntlet.config.tos_topic_filter = None;
                    this.gauntlet_refresh();
                    cx.notify();
                }),
            ))
            .child(self.config_chip(
                "g-alloc-even",
                "Even Split",
                all_four_selected
                    && cfg.allocation == GauntletAllocation::EvenSplit
                    && cfg.tos_topic_filter.is_none(),
                cx.listener(|this, _, _, cx| {
                    this.gauntlet.config.selected_subjects =
                        SUBJECT_CODES.iter().map(|s| (*s).to_string()).collect();
                    this.gauntlet.config.allocation = GauntletAllocation::EvenSplit;
                    this.gauntlet.config.tos_topic_filter = None;
                    this.gauntlet_refresh();
                    cx.notify();
                }),
            ));

        // Interactive Subject Cards (active ECE + custom subjects) — Click to isolate, Shift+click to combine!
        let active_subjects = self.config.active_subjects();
        let cols = active_subjects.len().clamp(1, 5);
        let mut subject_cards = div().w_full().grid().grid_cols(cols as u16).gap(px(8.0));
        for (code_idx, code) in active_subjects.into_iter().enumerate() {
            let code_owned = code.clone();
            let display_label = self.config.subject_label(&code);
            let is_selected = cfg
                .selected_subjects
                .iter()
                .any(|s| s.eq_ignore_ascii_case(&code))
                && cfg.tos_topic_filter.is_none();
            let rgb_shift = (self.config.subject_color_rgb(&code) & 0x00FF_FFFF) << 8;
            let fg: gpui::Hsla = rgba(rgb_shift | 0xFF).into();
            let bg: gpui::Hsla = rgba(rgb_shift | 0x20).into();
            let border: gpui::Hsla = rgba(rgb_shift | 0x66).into();
            let sub_pool = *self.gauntlet.pool_sizes.get(&code).unwrap_or(&0);
            let (sub_elo, _, _) = self.gauntlet.rating_for(&code);

            subject_cards = subject_cards.child(
                div()
                    .id(("g-subj-card", code_idx))
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .bg(if is_selected { bg } else { c(BG_SURFACE_ALT) })
                    .border_1()
                    .border_color(if is_selected { border } else { c(BORDER_SUBTLE) })
                    .opacity(if is_selected { 1.0 } else { 0.45 })
                    .cursor_pointer()
                    .hover(|s| s.border_color(border).opacity(1.0))
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        this.gauntlet.config.tos_topic_filter = None;
                        if ev.modifiers().shift {
                            // Shift+click combines / toggles multi-select
                            if let Some(pos) = this
                                .gauntlet
                                .config
                                .selected_subjects
                                .iter()
                                .position(|s| s.eq_ignore_ascii_case(&code_owned))
                            {
                                if this.gauntlet.config.selected_subjects.len() > 1 {
                                    this.gauntlet.config.selected_subjects.remove(pos);
                                }
                            } else {
                                this.gauntlet.config.selected_subjects.push(code_owned.clone());
                            }
                        } else {
                            // Plain click isolates ONLY this subject (clicking again when sole restores active subjects)
                            let already_sole = this.gauntlet.config.selected_subjects.len() == 1
                                && this.gauntlet.config.selected_subjects[0]
                                    .eq_ignore_ascii_case(&code_owned);
                            if already_sole {
                                this.gauntlet.config.selected_subjects =
                                    this.config.active_subjects();
                            } else {
                                this.gauntlet.config.selected_subjects = vec![code_owned.clone()];
                            }
                        }
                        if this.gauntlet.config.selected_subjects.len() == 1 {
                            this.gauntlet.config.allocation = GauntletAllocation::SingleSubject;
                            this.gauntlet.config.focus_subject =
                                this.gauntlet.config.selected_subjects[0].clone();
                        } else if this.gauntlet.config.allocation == GauntletAllocation::SingleSubject
                        {
                            this.gauntlet.config.allocation = GauntletAllocation::PrcTos;
                        }
                        this.gauntlet_refresh();
                        cx.notify();
                    }))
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
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_selected { fg } else { c(TEXT_SECONDARY) })
                                    .child(display_label),
                            )
                            .child(if is_selected {
                                icon("check-circle", 14.0, fg).into_any_element()
                            } else {
                                div()
                                    .size(px(12.0))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(c(BORDER_STRONG))
                                    .into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child(format!("{} Elo", sub_elo.round() as i64)),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!("{sub_pool} cards")),
                    ),
            );
        }

        let mode_accent = if is_timed { ACCENT } else { DANGER };
        let mode_tint = rgba((mode_accent & 0xFFFFFF00) | 0x1A);
        let mode_border = rgba((mode_accent & 0xFFFFFF00) | 0x66);

        type ClickCb = Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static>;
        let arcade_tile = |id: (&'static str, usize),
                           primary: String,
                           sub: Option<&'static str>,
                           active: bool,
                           accent: u32,
                           on_click: ClickCb| {
            let tint = rgba((accent & 0xFFFFFF00) | 0x22);
            div()
                .id(id)
                .flex_1()
                .min_w(px(64.0))
                .px(px(12.0))
                .py(px(10.0))
                .rounded(px(9.0))
                .bg(if active { tint } else { c(BG_SURFACE_ALT).into() })
                .border_1()
                .border_color(if active { c(accent) } else { c(BORDER_SUBTLE) })
                .cursor_pointer()
                .hover(move |s| s.border_color(c(accent)))
                .on_click(on_click)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(2.0))
                .child(
                    div()
                        .font_family(font_display())
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if active { c(accent) } else { c(TEXT_PRIMARY) })
                        .child(primary),
                )
                .when_some(sub, |d, s_txt| {
                    d.child(
                        div()
                            .font_family(font_ui())
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if active {
                                c(TEXT_PRIMARY)
                            } else {
                                c(TEXT_MUTED)
                            })
                            .child(s_txt),
                    )
                })
        };

        let mode_specific = if is_timed {
            let format_card = |id: &'static str,
                               title: &'static str,
                               desc: &'static str,
                               active: bool,
                               on_click: ClickCb| {
                div()
                    .id(id)
                    .flex_1()
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .bg(if active { mode_tint } else { c(BG_SURFACE_ALT).into() })
                    .border_1()
                    .border_color(if active { c(ACCENT) } else { c(BORDER_SUBTLE) })
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(ACCENT)))
                    .on_click(on_click)
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .font_family(font_display())
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(if active { c(ACCENT) } else { c(TEXT_PRIMARY) })
                            .child(title),
                    )
                    .child(
                        div()
                            .font_family(font_ui())
                            .text_xs()
                            .text_color(c(TEXT_MUTED))
                            .child(desc),
                    )
            };

            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .child(section_label("TIME LIMIT"))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .gap(px(8.0))
                                .children(
                                    [
                                        (180, "3m", Some("Blitz")),
                                        (300, "5m", Some("Standard")),
                                        (600, "10m", Some("Extended")),
                                        (900, "15m", Some("Endurance")),
                                        (1500, "25m", Some("Marathon")),
                                    ]
                                    .into_iter()
                                    .map(|(val, label, sub)| {
                                        arcade_tile(
                                            ("g-ttimer", val as usize),
                                            label.to_string(),
                                            sub,
                                            cfg.total_duration_sec == val,
                                            ACCENT,
                                            Box::new(cx.listener(move |this, _, _, cx| {
                                                this.gauntlet.config.total_duration_sec = val;
                                                cx.notify();
                                            })),
                                        )
                                    }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .child(section_label("SPRINT FORMAT"))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .gap(px(10.0))
                                .child(format_card(
                                    "g-sprint-unlim",
                                    "UNLIMITED SPRINT",
                                    "Answer as many as possible before the clock hits zero",
                                    cfg.timed_target_questions.is_none(),
                                    Box::new(cx.listener(|this, _, _, cx| {
                                        this.gauntlet.config.timed_target_questions = None;
                                        cx.notify();
                                    })),
                                ))
                                .child(format_card(
                                    "g-sprint-25",
                                    "FIXED TARGET · 25 Qs",
                                    "Race to clear a 25-question sprint before time expires",
                                    cfg.timed_target_questions == Some(25),
                                    Box::new(cx.listener(|this, _, _, cx| {
                                        this.gauntlet.config.timed_target_questions = Some(25);
                                        cx.notify();
                                    })),
                                )),
                        ),
                )
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .child(section_label("STARTING LIVES"))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .gap(px(8.0))
                                .children(
                                    [
                                        (3, "♥♥♥", Some("3 Lives · Hardcore")),
                                        (5, "♥♥♥♥♥", Some("5 Lives · Standard")),
                                        (0, "∞", Some("Endless · Practice")),
                                    ]
                                    .into_iter()
                                    .map(|(val, label, sub)| {
                                        arcade_tile(
                                            ("g-lives", val as usize),
                                            label.to_string(),
                                            sub,
                                            cfg.lives == val,
                                            DANGER,
                                            Box::new(cx.listener(move |this, _, _, cx| {
                                                this.gauntlet.config.lives = val;
                                                cx.notify();
                                            })),
                                        )
                                    }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .child(section_label("PER-QUESTION SHOT CLOCK"))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .children(
                                    [
                                        (15, "15s"),
                                        (20, "20s"),
                                        (30, "30s"),
                                        (45, "45s"),
                                        (60, "60s"),
                                        (120, "120s"),
                                        (0, "Off"),
                                    ]
                                    .into_iter()
                                    .map(|(val, label)| {
                                        arcade_tile(
                                            ("g-qtimer", val as usize),
                                            label.to_string(),
                                            None,
                                            cfg.per_question_sec == val,
                                            DANGER,
                                            Box::new(cx.listener(move |this, _, _, cx| {
                                                this.gauntlet.config.per_question_sec = val;
                                                cx.notify();
                                            })),
                                        )
                                    }),
                                ),
                        ),
                )
        };

        let mode_title = if is_timed {
            "TIME TRIAL"
        } else {
            "SURVIVAL"
        };
        let mode_subtitle = if is_timed {
            "SPEED RUN LOADOUT"
        } else {
            "SUDDEN DEATH LOADOUT"
        };

        let rules_summary = if is_timed {
            let mins = cfg.total_duration_sec / 60;
            match cfg.timed_target_questions {
                Some(q) => format!("{mins} min · {q} Qs Target"),
                None => format!("{mins} min · Unlimited Sprint"),
            }
        } else {
            let lives_txt = if cfg.lives == 0 {
                "∞ Lives".to_string()
            } else {
                format!("{} Lives", cfg.lives)
            };
            let clock_txt = if cfg.per_question_sec == 0 {
                "No Clock".to_string()
            } else {
                format!("{}s / Q", cfg.per_question_sec)
            };
            format!("{lives_txt} · {clock_txt}")
        };
        let alloc_summary = if cfg.tos_topic_filter.is_some() {
            "Weak ToS Focus"
        } else if !cfg.tos_topic_ids.is_empty() {
            "Custom ToS Filter"
        } else {
            match cfg.allocation {
                GauntletAllocation::PrcTos => "PRC ToS Weighted",
                GauntletAllocation::EvenSplit => "Even Split",
                GauntletAllocation::SingleSubject => "Single Subject",
            }
        };

        let briefing_row = |k: &'static str, v: String, col: u32| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .py(px(5.0))
                .border_b_1()
                .border_color(c(BORDER_SUBTLE))
                .child(
                    div()
                        .font_family(font_ui())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c(TEXT_MUTED))
                        .child(k),
                )
                .child(
                    div()
                        .font_family(FONT_MONO)
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(col))
                        .child(v),
                )
        };

        let left_cockpit = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(section_label("SUBJECT LOADOUT"))
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .font_family(font_ui())
                                            .text_color(c(TEXT_MUTED))
                                            .child("Click to isolate · Shift+click to combine"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(lab_button(
                                        "g-open-tos-modal",
                                        if cfg.tos_topic_ids.is_empty() {
                                            "ToS Topics".to_string()
                                        } else {
                                            format!("ToS Topics ({})", cfg.tos_topic_ids.len())
                                        },
                                        Some("book"),
                                        if cfg.tos_topic_ids.is_empty() {
                                            BtnVariant::Secondary
                                        } else {
                                            BtnVariant::ActiveFilter
                                        },
                                        cx.listener(|this, _, _, cx| {
                                            this.gauntlet.show_tos_modal = true;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(quick_alloc_chips),
                            ),
                    )
                    .when(!cfg.tos_topic_ids.is_empty(), |this| {
                        this.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(c(ACCENT_TINT))
                                .border_1()
                                .border_color(c(BORDER_ACCENT))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(ACCENT))
                                        .child(format!(
                                            "ToS Multi-Topic Filter: {} topic(s) selected",
                                            cfg.tos_topic_ids.len()
                                        )),
                                )
                                .child(lab_button(
                                    "g-clear-multi-tos",
                                    "Clear",
                                    Some("x"),
                                    BtnVariant::Ghost,
                                    cx.listener(|this, _, _, cx| {
                                        this.gauntlet.config.tos_topic_ids.clear();
                                        this.gauntlet_refresh();
                                        cx.notify();
                                    }),
                                )),
                        )
                    })
                    .when_some(cfg.tos_topic_filter.clone(), |this, (tid, sub)| {
                        this.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .bg(c(ACCENT_TINT))
                                .border_1()
                                .border_color(c(BORDER_ACCENT))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(ACCENT))
                                        .child(format!(
                                            "Weak ToS Focus: {sub} {}",
                                            short_tos_code(&tid)
                                        )),
                                )
                                .child(lab_button(
                                    "g-clear-topic",
                                    "Clear",
                                    Some("x"),
                                    BtnVariant::Ghost,
                                    cx.listener(|this, _, _, cx| {
                                        this.gauntlet.config.tos_topic_filter = None;
                                        this.gauntlet_refresh();
                                        cx.notify();
                                    }),
                                )),
                        )
                    })
                    .child(subject_cards),
            )
            .child(mode_specific);

        let right_dock = div()
            .w(px(300.0))
            .flex_shrink_0()
            .p(px(18.0))
            .rounded(px(14.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(mode_border)
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(16.0))
            .child(
                div()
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
                                    .font_family(font_display())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(mode_accent))
                                    .child("MISSION BRIEFING"),
                            )
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .bg(rgba((sel_rank.color_hex & 0xFFFFFF00) | 0x20))
                                    .border_1()
                                    .border_color(c(sel_rank.color_hex))
                                    .font_family(FONT_MONO)
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(sel_rank.color_hex))
                                    .child(format!("{} · {}", sel_elo_label, sel_elo.round() as i64)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(briefing_row(
                                "Mode",
                                mode_title.to_string(),
                                mode_accent,
                            ))
                            .child(briefing_row("Rules", rules_summary, TEXT_PRIMARY))
                            .child(briefing_row(
                                "Allocation",
                                alloc_summary.to_string(),
                                TEXT_SECONDARY,
                            ))
                            .child(briefing_row(
                                "Eligible Pool",
                                format!("{pool_total} MCQs"),
                                if pool_total > 0 { ACCENT } else { DANGER },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(toggle_switch_row(
                                "g-ranked-toggle",
                                "RANKED (Elo)",
                                "award",
                                cfg.ranked,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet.config.ranked = !this.gauntlet.config.ranked;
                                    cx.notify();
                                }),
                            ))
                            .child(toggle_switch_row(
                                "g-allow-sol",
                                "Problem-Solving",
                                "zap",
                                cfg.allow_solutions,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet.config.allow_solutions =
                                        !this.gauntlet.config.allow_solutions;
                                    this.gauntlet_refresh();
                                    cx.notify();
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(lab_button(
                        "g-launch-btn",
                        "LAUNCH RUN",
                        Some("play"),
                        BtnVariant::SolidAccent,
                        cx.listener(|this, _, _, cx| {
                            this.gauntlet_start_run(cx);
                        }),
                    ))
                    .child(
                        div()
                            .text_center()
                            .font_family(font_ui())
                            .text_size(px(11.0))
                            .text_color(c(TEXT_MUTED))
                            .child(if cfg.ranked {
                                "Ranked match · Elo updates on completion"
                            } else {
                                "Unranked practice · Elo unaffected"
                            }),
                    ),
            );

        let setup_card = div()
            .w_full()
            .max_w(px(1020.0))
            .p(px(24.0))
            .rounded(px(16.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(mode_border)
            .shadow(card_shadows())
            .flex()
            .flex_col()
            .gap(px(20.0))
            // Mode-accented arcade cockpit header
            .child(
                div()
                    .pb(px(14.0))
                    .border_b_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(lab_button(
                                "g-setup-back",
                                "Back",
                                Some("arrow-left"),
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet.phase = GauntletPhase::Hub;
                                    this.gauntlet_refresh();
                                    cx.notify();
                                }),
                            ))
                            .child(
                                div()
                                    .w(px(36.0))
                                    .h(px(36.0))
                                    .rounded(px(10.0))
                                    .bg(mode_tint)
                                    .border_1()
                                    .border_color(c(mode_accent))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon(
                                        if is_timed { "clock" } else { "flame" },
                                        19.0,
                                        c(mode_accent),
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(
                                        div()
                                            .font_family(font_display())
                                            .text_lg()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .child(mode_title),
                                    )
                                    .child(
                                        div()
                                            .font_family(font_ui())
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(mode_accent))
                                            .child(mode_subtitle),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .px(px(11.0))
                            .py(px(5.0))
                            .rounded(px(999.0))
                            .bg(c(BG_SURFACE_ALT))
                            .border_1()
                            .border_color(c(sel_rank.color_hex))
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .child(div().size(px(8.0)).rounded_full().bg(c(sel_rank.color_hex)))
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(sel_rank.color_hex))
                                    .child(sel_rank.name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!("{} Elo", sel_elo.round() as i64)),
                            ),
                    ),
            )
            // 2-Column Cockpit Body
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_stretch()
                    .gap(px(20.0))
                    .child(left_cockpit)
                    .child(right_dock),
            );

        div()
            .w_full()
            .h_full()
            .overflow_y_scrollbar()
            .child(
                div()
                    .w_full()
                    .min_h_full()
                    .p(px(24.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(setup_card),
            )
    }

    fn render_bests_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let cur_f = self.gauntlet.records_mode_filter;
        let surv = self.gauntlet.best_for_mode("survival");
        let timed = self.gauntlet.best_for_mode("timed");

        let best_tile = |id: &'static str,
                         title: &'static str,
                         icon_name: &'static str,
                         accent: u32,
                         target_f: RecordsModeFilter,
                         row: Option<&GauntletBestRow>,
                         cx: &mut Context<Self>| {
            let active = cur_f == target_f;
            let tint = rgba((accent & 0xFFFFFF00) | if active { 0x1E } else { 0x0C });
            div()
                .id(id)
                .p(px(14.0))
                .rounded(px(11.0))
                .bg(if active { tint } else { c(BG_SURFACE_ALT).into() })
                .border_1()
                .border_color(if active { c(accent) } else { c(BORDER_SUBTLE) })
                .cursor_pointer()
                .hover(move |s| s.border_color(c(accent)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.gauntlet.records_mode_filter = if this.gauntlet.records_mode_filter == target_f {
                        RecordsModeFilter::All
                    } else {
                        target_f
                    };
                    cx.notify();
                }))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(icon(icon_name, 14.0, c(accent)))
                                .child(
                                    div()
                                        .font_family(font_display())
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(accent))
                                        .child(title),
                                ),
                        )
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_size(px(11.0))
                                .text_color(c(TEXT_MUTED))
                                .child(match row {
                                    Some(b) => format!("{} runs · Streak {}", b.runs, b.best_streak),
                                    None => "No runs yet".to_string(),
                                }),
                        ),
                )
                .child(
                    div()
                        .font_family(font_display())
                        .text_xl()
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(if row.is_some() { TEXT_PRIMARY } else { TEXT_MUTED }))
                        .child(match row {
                            Some(b) => format!("{}", b.best_score),
                            None => "—".to_string(),
                        }),
                )
        };

        div()
            .w_full()
            .grid()
            .grid_cols(2)
            .gap(px(10.0))
            .child(best_tile(
                "g-best-surv",
                "SURVIVAL BEST",
                "flame",
                DANGER,
                RecordsModeFilter::Survival,
                surv,
                cx,
            ))
            .child(best_tile(
                "g-best-timed",
                "TIME TRIAL BEST",
                "clock",
                INFO,
                RecordsModeFilter::Timed,
                timed,
                cx,
            ))
    }

    fn render_weak_topics_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap(px(6.0));
        if self.gauntlet.weak_topics.is_empty() {
            list = list.child(
                div()
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child("No weak ToS topics flagged yet (<70% over 3+ attempts)."),
            );
        } else {
            for (idx, wt) in self.gauntlet.weak_topics.iter().enumerate() {
                let tid = wt.tos_topic_id.clone();
                let sub = wt.subject.clone();
                let acc_pct = (wt.accuracy * 100.0).round() as i64;
                list = list.child(
                    div()
                        .id(("g-weak", idx))
                        .p(px(9.0))
                        .rounded(px(8.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .cursor_pointer()
                        .hover(|s| s.bg(c(BG_SURFACE_HOVER)).border_color(c(DANGER_BORDER)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.gauntlet.config.tos_topic_filter =
                                Some((tid.clone(), sub.clone()));
                            this.gauntlet.config.selected_subjects = vec![sub.clone()];
                            this.gauntlet.config.allocation = GauntletAllocation::SingleSubject;
                            this.gauntlet.config.focus_subject = sub.clone();
                            this.gauntlet.hub_modal = None;
                            this.gauntlet.phase = GauntletPhase::Setup;
                            this.gauntlet_refresh();
                            this.set_toast(
                                format!("Targeted {sub} topic {}", short_tos_code(&tid)),
                                false,
                                cx,
                            );
                            cx.notify();
                        }))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .min_w_0()
                                .child(subject_badge(&wt.subject))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(short_tos_code(&wt.tos_topic_id)),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(DANGER))
                                .child(format!("{acc_pct}% ({}/{})", wt.correct_answers, wt.total_answers)),
                        ),
                );
            }
        }

        div()
            .w_full()
            .p(px(16.0))
            .rounded(px(12.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(icon("bar-chart", 15.0, c(DANGER)))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child("Weak ToS Radar"),
                    ),
            )
            .child(list)
    }

    fn render_recent_runs_card(&self) -> impl IntoElement {
        let filter = self.gauntlet.records_mode_filter;
        let filtered_runs: Vec<&GauntletRunRow> = self
            .gauntlet
            .recent_runs
            .iter()
            .filter(|r| match filter {
                RecordsModeFilter::All => true,
                RecordsModeFilter::Survival => r.mode.eq_ignore_ascii_case("survival"),
                RecordsModeFilter::Timed => r.mode.eq_ignore_ascii_case("timed"),
            })
            .collect();
        let filtered_count = filtered_runs.len();

        let mut rows = div().flex().flex_col().gap(px(6.0));
        if filtered_runs.is_empty() {
            let empty_msg = match filter {
                RecordsModeFilter::All => "No Gauntlet runs recorded yet.",
                RecordsModeFilter::Survival => "No Survival runs recorded yet.",
                RecordsModeFilter::Timed => "No Time Trial runs recorded yet.",
            };
            rows = rows.child(
                div()
                    .py(px(14.0))
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child(empty_msg),
            );
        } else {
            for r in filtered_runs.into_iter().take(25) {
                let acc = if r.answered > 0 {
                    ((r.correct as f64 / r.answered as f64) * 100.0).round() as i64
                } else {
                    0
                };
                let is_surv = r.mode.eq_ignore_ascii_case("survival");
                rows = rows.child(
                    div()
                        .px(px(12.0))
                        .py(px(9.0))
                        .rounded(px(8.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .bg(c(if is_surv { DANGER_TINT } else { INFO_TINT }))
                                        .text_size(px(10.5))
                                        .font_family(font_ui())
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(if is_surv { DANGER } else { INFO }))
                                        .child(if is_surv { "SURVIVAL" } else { "TIME TRIAL" }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_SECONDARY))
                                        .child(format_run_timestamp(r.started_at)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(16.0))
                                .font_family(FONT_MONO)
                                .text_xs()
                                .child(
                                    div()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(if r.score >= 0 { ACCENT } else { DANGER }))
                                        .child(format!("{} pts", r.score)),
                                )
                                .child(
                                    div()
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(format!("{acc}% ({}/{})", r.correct, r.answered)),
                                )
                                .child(
                                    div()
                                        .text_color(c(WARN))
                                        .child(format!("Streak {}", r.best_streak)),
                                )
                                .child(
                                    div()
                                        .text_color(c(TEXT_MUTED))
                                        .child(format_duration_ms(r.duration_ms)),
                                ),
                        ),
                );
            }
        }

        div()
            .w_full()
            .p(px(16.0))
            .rounded(px(12.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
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
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(icon("clock", 15.0, c(TEXT_SECONDARY)))
                            .child(
                                div()
                                    .font_family(font_ui())
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!("Recent Runs ({filtered_count})")),
                            ),
                    ),
            )
            .child(rows)
    }

    fn render_gauntlet_playing(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(run) = &self.gauntlet.run else {
            return div().child("No active run").into_any_element();
        };
        let Some(q) = run.queue.get(run.current_index) else {
            return div().child("Loading next question...").into_any_element();
        };

        let (timer_label, timer_urgent, timer_fraction) = match run.config.mode {
            GauntletMode::Timed => {
                let total_ms = (run.config.total_duration_sec.max(1) * 1000) as f64;
                let rem_ms = (total_ms - run.run_elapsed_ms).max(0.0);
                let rem_sec = (rem_ms / 1000.0).ceil() as i64;
                (
                    format_mm_ss(rem_sec),
                    rem_sec <= 5,
                    (rem_ms / total_ms) as f32,
                )
            }
            GauntletMode::Survival => {
                if run.config.per_question_sec <= 0 {
                    ("∞".to_string(), false, 1.0)
                } else {
                    let total_ms = (run.config.per_question_sec * 1000) as f64;
                    let rem_ms = (total_ms - run.question_elapsed_ms).max(0.0);
                    let rem_sec = (rem_ms / 1000.0).ceil() as i64;
                    (
                        format!("{rem_sec}s"),
                        rem_sec <= 5,
                        (rem_ms / total_ms) as f32,
                    )
                }
            }
        };

        let is_flagged = run.flagged_ids.contains(&q.id);
        let in_feedback = run.feedback.is_some();

        // Top HUD
        let mut hearts = div().flex().items_center().gap(px(3.0));
        if run.config.mode == GauntletMode::Survival {
            if run.config.lives == 0 {
                hearts = hearts
                    .child(icon("heart", 14.0, c(DANGER)))
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(DANGER))
                            .child("∞"),
                    );
            } else {
                let display_max = run.lives_left.max(run.config.lives);
                for i in 0..display_max {
                    hearts = hearts.child(icon(
                        "heart",
                        14.0,
                        if i < run.lives_left {
                            c(DANGER)
                        } else {
                            c(BORDER_STRONG)
                        },
                    ));
                }
            }
        }

        let hud_inner = div()
            .w_full()
            .px(px(16.0))
            .py(px(10.0))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(lab_button(
                        "g-hud-pause",
                        "Pause",
                        Some("pause"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.gauntlet_toggle_pause(cx);
                        }),
                    ))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(5.0))
                            .bg(c(ACCENT_TINT))
                            .border_1()
                            .border_color(c(BORDER_ACCENT))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(ACCENT))
                            .child(match run.config.mode {
                                GauntletMode::Survival => "SURVIVAL",
                                GauntletMode::Timed => "TIMED",
                            }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child(format!("{} pts", run.score)),
                    )
                    .when_some(run.last_elo_delta, |this, d| {
                        let sign = if d >= 0.0 { "+" } else { "" };
                        let col = if d >= 0.0 { c(ACCENT) } else { c(DANGER) };
                        this.child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(col)
                                .child(format!("{sign}{:.1} Elo", d)),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(hearts)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .child(icon(
                                "flame",
                                15.0,
                                if run.streak >= 5 {
                                    c(WARN)
                                } else {
                                    c(TEXT_MUTED)
                                },
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if run.streak >= 5 {
                                        c(WARN)
                                    } else {
                                        c(TEXT_SECONDARY)
                                    })
                                    .child(format!("{}", run.streak)),
                            ),
                    )
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(c(if timer_urgent {
                                DANGER_TINT
                            } else {
                                BG_BUTTON_DARK
                            }))
                            .border_1()
                            .border_color(c(if timer_urgent {
                                DANGER
                            } else {
                                BORDER_DEFAULT
                            }))
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .child(icon(
                                "clock",
                                14.0,
                                if timer_urgent { c(DANGER) } else { c(ACCENT) },
                            ))
                            .child(
                                div()
                                    .text_sm()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if timer_urgent {
                                        c(DANGER)
                                    } else {
                                        c(TEXT_PRIMARY)
                                    })
                                    .child(timer_label),
                            ),
                    )
                    .child(icon_button(
                        "g-hud-music",
                        if self.sound.is_music_muted() {
                            "volume-off"
                        } else {
                            "volume"
                        },
                        !self.sound.is_music_muted(),
                        c(ACCENT),
                        cx.listener(|this, _, _, cx| {
                            this.sound.toggle_music_muted();
                            cx.notify();
                        }),
                    ))
                    .child(lab_button(
                        "g-hud-flag",
                        if is_flagged { "Flagged" } else { "Flag" },
                        Some("flag"),
                        if is_flagged {
                            BtnVariant::Danger
                        } else {
                            BtnVariant::Ghost
                        },
                        cx.listener(|this, _, _, cx| {
                            this.gauntlet_flag_current(cx);
                        }),
                    )),
            );

        let hud_card = div()
            .w_full()
            .max_w(px(880.0))
            .rounded(px(12.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(if timer_urgent {
                c(DANGER)
            } else {
                c(BORDER_DEFAULT)
            })
            .shadow(card_shadows())
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(hud_inner)
            .child(study_progress_bar(timer_fraction));

        // Question Arena
        let stack_choices = should_stack_choices(&q.choices);
        let mut choices_container = if stack_choices {
            div().w_full().flex().flex_col().gap(px(10.0))
        } else {
            div().w_full().grid().grid_cols(2).gap(px(10.0))
        };

        for (disp_idx, &orig_idx) in run.choice_order.iter().enumerate() {
            let Some(choice_text) = q.choices.get(orig_idx) else {
                continue;
            };
            let is_correct_choice = orig_idx == q.answer_index;
            let is_chosen = run
                .feedback
                .as_ref()
                .and_then(|f| f.chosen)
                .map(|ch| ch == orig_idx)
                .unwrap_or(false);

            let (
                bg,
                border,
                text_hex,
                text_col,
                badge_bg,
                badge_border,
                badge_fg,
                dim_unselected,
                glow_kind,
            ) = if run.feedback.is_some() {
                if is_correct_choice {
                    (
                        c(MCQ_CORRECT_BG),
                        c(ACCENT),
                        "#E8E8E8",
                        c(TEXT_PRIMARY),
                        c(ACCENT),
                        c(ACCENT),
                        c(TEXT_ON_LIGHT),
                        false,
                        1u8,
                    )
                } else if is_chosen {
                    (
                        c(MCQ_WRONG_BG),
                        c(DANGER),
                        "#E8E8E8",
                        c(TEXT_PRIMARY),
                        c(DANGER),
                        c(DANGER),
                        c(TEXT_WHITE),
                        false,
                        2u8,
                    )
                } else {
                    (
                        c(0x0E0E0E_FF),
                        c(BORDER_SUBTLE),
                        "#444444",
                        c(0x444444_FF),
                        c(BG_SURFACE_ALT),
                        c(0x444444_FF),
                        c(0x444444_FF),
                        true,
                        0u8,
                    )
                }
            } else {
                (
                    c(0x121212_FF),
                    c(0x2C2C2C_FF),
                    "#B4B4B4",
                    c(TEXT_SECONDARY),
                    c(BG_SURFACE_ALT),
                    c(0x444444_FF),
                    c(TEXT_MUTED),
                    false,
                    0u8,
                )
            };

            let mut btn = div()
                .id(("g-choice", run.current_index * 16 + disp_idx))
                .w_full()
                .min_w_0()
                .px(px(14.0))
                .py(px(14.0))
                .rounded(px(9.0))
                .bg(bg)
                .border_1()
                .border_color(border)
                .when(glow_kind == 1, |this| this.shadow(mcq_correct_glow_shadow()))
                .when(glow_kind == 2, |this| this.shadow(mcq_wrong_glow_shadow()))
                .when(dim_unselected, |this| this.opacity(0.50))
                .flex()
                .items_center()
                .gap(px(12.0))
                .when(!in_feedback, |this| {
                    this.cursor_pointer()
                        .hover(|s| {
                            s.bg(c(0x1C1C1C_FF))
                                .border_color(c(BORDER_ACCENT))
                                .text_color(c(TEXT_PRIMARY))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.gauntlet_submit_answer(disp_idx, cx);
                        }))
                })
                .child(
                    div()
                        .size(px(26.0))
                        .rounded(px(6.0))
                        .bg(badge_bg)
                        .border_1()
                        .border_color(badge_border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_shrink_0()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(badge_fg)
                        .child(choice_letter(disp_idx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(math_or_text_view(
                            choice_text,
                            14.0,
                            380.0,
                            text_col,
                            text_hex,
                        )),
                );

            if let Some(ref fb) = run.feedback {
                if is_correct_choice {
                    btn = btn.child(animate_badge_pop(
                        div().child(icon("check-circle", 18.0, c(ACCENT))),
                        ("g-ok", run.feedback_nonce),
                    ));
                    let wrapped = animate_mcq_correct(
                        btn,
                        ("g-anim-ok", run.feedback_nonce * 16 + disp_idx as u64),
                    );
                    choices_container = choices_container.child(wrapped);
                    continue;
                } else if is_chosen && fb.outcome == GauntletOutcome::Wrong {
                    btn = btn.child(animate_badge_pop(
                        div().child(icon("x-circle", 18.0, c(DANGER))),
                        ("g-err", run.feedback_nonce),
                    ));
                    let wrapped = animate_mcq_wrong_shake(
                        btn,
                        ("g-anim-err", run.feedback_nonce * 16 + disp_idx as u64),
                    );
                    choices_container = choices_container.child(wrapped);
                    continue;
                }
            }

            choices_container = choices_container.child(btn);
        }

        let image_el: Option<AnyElement> = q
            .image_path
            .as_deref()
            .and_then(|p| self.services.resolve_image(p))
            .map(|resolved| {
                let path_for_lb = resolved.clone();
                constrained_image(
                    ("g-qimg", run.current_index),
                    resolved,
                    680.0,
                    280.0,
                    cx.listener(move |this, _, _, cx| {
                        this.lightbox_image = Some(path_for_lb.clone());
                        cx.notify();
                    }),
                )
            });

        let feedback_banner = run.feedback.as_ref().map(|fb| {
            let (col, label) = match fb.outcome {
                GauntletOutcome::Correct => (ACCENT, "CORRECT"),
                GauntletOutcome::Wrong => {
                    if fb.fast_wrong {
                        (DANGER, "FAST WRONG (1.5x PENALTY)")
                    } else {
                        (DANGER, "WRONG")
                    }
                }
                GauntletOutcome::Timeout => (DANGER, "TIME OUT"),
                GauntletOutcome::Skipped => (WARN, "SKIPPED"),
            };
            let pts_str = if fb.points >= 0 {
                format!("+{} pts", fb.points)
            } else {
                format!("{} pts", fb.points)
            };
            accent_left_card(
                c(col),
                c(BG_SURFACE_ALT),
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(col))
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(pts_str),
                            )
                            .when(fb.elo_delta.abs() >= 0.5, |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(if fb.elo_delta >= 0.0 {
                                            c(ACCENT)
                                        } else {
                                            c(DANGER)
                                        })
                                        .child(format!("{:+.0} Elo", fb.elo_delta)),
                                )
                            })
                            .when(fb.streak_bonus > 0, |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(WARN))
                                        .child(format!("+{} Streak Bonus", fb.streak_bonus)),
                                )
                            })
                            .when(fb.earned_life, |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(ACCENT))
                                        .child("+1 LIFE"),
                                )
                            })
                            .when(fb.earned_skip, |this| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(ACCENT))
                                        .child("+1 SKIP"),
                                )
                            }),
                    )
                    .child(lab_button(
                        "g-next-btn",
                        "Next (Enter)",
                        Some("arrow-right"),
                        BtnVariant::Primary,
                        cx.listener(|this, _, _, cx| {
                            this.gauntlet_advance(cx);
                        }),
                    )),
            )
        });

        let question_card = div()
            .w_full()
            .max_w(px(880.0))
            .p(px(24.0))
            .rounded(px(14.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .shadow(card_shadows())
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(subject_badge(&q.subject_code))
                            .when_some(q.tos_topic_id.as_deref(), |this, tid| {
                                this.child(
                                    div()
                                        .px(px(7.0))
                                        .py(px(2.5))
                                        .rounded(px(5.0))
                                        .bg(c(BG_BUTTON_DARK))
                                        .border_1()
                                        .border_color(c(BORDER_DEFAULT))
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(icon("tag", 11.0, c(TEXT_MUTED)))
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .font_family(FONT_MONO)
                                                .text_color(c(TEXT_SECONDARY))
                                                .child(short_tos_code(tid)),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_MUTED))
                                    .child(q.deck_name.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!(
                                "Q#{}  •  Par {}s",
                                run.answers.len() + usize::from(run.feedback.is_none()),
                                (q.par_ms as f64 / 1000.0).round() as i64
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .text_size(px(17.0))
                    .line_height(relative(1.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(TEXT_PRIMARY))
                    .child(format_rich_text(&q.question)),
            )
            .when_some(image_el, |this, img| this.child(img))
            .child(choices_container)
            .when_some(feedback_banner, |this, b| this.child(b))
            .child({
                let can_skip = run.skips_left > 0 && !in_feedback;
                div()
                    .w_full()
                    .pt(px(14.0))
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_end()
                    .child(
                        div()
                            .id("g-card-skip")
                            .px(px(12.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(c(if can_skip {
                                BORDER_DEFAULT
                            } else {
                                BORDER_SUBTLE
                            }))
                            .when(!can_skip, |this| this.opacity(0.45))
                            .when(can_skip, |this| {
                                this.cursor_pointer()
                                    .hover(|s| {
                                        s.bg(c(BG_SURFACE_HOVER)).border_color(c(BORDER_STRONG))
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.gauntlet_skip_current(cx);
                                    }))
                            })
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if can_skip {
                                        c(TEXT_SECONDARY)
                                    } else {
                                        c(TEXT_MUTED)
                                    })
                                    .child(format!("SKIP ({})", run.skips_left)),
                            )
                            .child(icon(
                                "arrow-right",
                                13.0,
                                if can_skip {
                                    c(TEXT_SECONDARY)
                                } else {
                                    c(TEXT_MUTED)
                                },
                            )),
                    )
            });

        let arena = div()
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(
                div()
                    .w_full()
                    .min_h_full()
                    .px(px(28.0))
                    .py(px(24.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(12.0))
                    .child(hud_card)
                    .child(question_card)
                    .child(
                        div()
                            .text_size(px(11.0))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(
                                "Keys: [1-4 / A-D] Answer  •  [S] Skip  •  [P / Esc] Pause  •  [Enter] Next",
                            ),
                    ),
            );

        let root = div()
            .relative()
            .w_full()
            .h_full()
            .flex()
            .flex_col()
            .child(arena);

        if run.paused {
            root.child(self.render_pause_modal(cx)).into_any_element()
        } else {
            root.into_any_element()
        }
    }

    fn render_pause_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x000000_B8))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(380.0))
                    .p(px(24.0))
                    .rounded(px(14.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(c(BORDER_ACCENT))
                    .shadow(card_shadows())
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(icon("pause", 18.0, c(ACCENT)))
                            .child(
                                div()
                                    .font_family(crate::theme::font_display())
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("RUN PAUSED"),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(c(TEXT_MUTED))
                            .child("Timers are frozen. Resume when ready, or save and end this run now."),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(lab_button(
                                "g-pause-resume",
                                "Resume Run",
                                Some("play"),
                                BtnVariant::SolidAccent,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet_toggle_pause(cx);
                                }),
                            ))
                            .child(lab_button(
                                "g-pause-finish",
                                "Finish & Save Run",
                                Some("save"),
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet_finish_run("quit", false, cx);
                                }),
                            ))
                            .child(lab_button(
                                "g-pause-abandon",
                                "Abandon Run",
                                Some("x"),
                                BtnVariant::Danger,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet_abandon_run(cx);
                                }),
                            )),
                    ),
            )
    }

    fn render_gauntlet_summary(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(ref sum) = self.gauntlet.summary else {
            return div().child("No summary available").into_any_element();
        };
        let accuracy = if sum.answered > 0 {
            ((sum.correct as f64 / sum.answered as f64) * 100.0).round() as i64
        } else {
            0
        };

        let to_parsed_mcq = |a: &GauntletAnswerRecord| crate::models::ParsedMcq {
            id: a.card_id.clone(),
            subject: a.subject.clone(),
            tos_topic_id: None,
            question: a.question.clone(),
            choices: a.choices.clone(),
            answer_index: a.answer_index,
            explanation: a.explanation.clone(),
            image_path: None,
            solution_image_path: None,
        };
        let missed_mcqs: Vec<crate::models::ParsedMcq> = sum
            .answers
            .iter()
            .filter(|a| a.outcome != GauntletOutcome::Correct)
            .map(to_parsed_mcq)
            .collect();
        let all_mcqs: Vec<crate::models::ParsedMcq> =
            sum.answers.iter().map(to_parsed_mcq).collect();
        let missed_count = missed_mcqs.len();
        let all_count = all_mcqs.len();

        let acc_frac = (accuracy as f32 / 100.0).clamp(0.0, 1.0);
        let is_surv_sum = sum.mode == GauntletMode::Survival;
        let sum_accent = if sum.end_reason == "completed" || sum.end_reason == "target_reached" {
            ACCENT
        } else if is_surv_sum {
            DANGER
        } else {
            WARN
        };
        let sum_tint = rgba((sum_accent & 0xFFFFFF00) | 0x16);

        let stat_box = |label: &'static str, value: String, color: u32| {
            div()
                .flex_1()
                .p(px(9.0))
                .rounded(px(8.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.0))
                .child(
                    div()
                        .font_family(font_display())
                        .text_size(px(16.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(color))
                        .child(value),
                )
                .child(
                    div()
                        .font_family(font_ui())
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_MUTED))
                        .child(label),
                )
        };

        let stats_grid = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            // Hero Score + Accuracy Progress Bar Card
            .child(
                div()
                    .w_full()
                    .p(px(14.0))
                    .rounded(px(11.0))
                    .bg(sum_tint)
                    .border_1()
                    .border_color(rgba((sum_accent & 0xFFFFFF00) | 0x55))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .justify_between()
                            .child(
                                div()
                                    .font_family(font_ui())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child("FINAL SCORE"),
                            )
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_2xl()
                                    .font_weight(FontWeight::BLACK)
                                    .text_color(c(if sum.score >= 0 { ACCENT } else { DANGER }))
                                    .child(format!("{}", sum.score)),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(6.0))
                            .rounded_full()
                            .bg(c(BG_BUTTON_DARK))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(acc_frac))
                                    .rounded_full()
                                    .bg(c(ACCENT)),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(11.0))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .child(
                                div()
                                    .text_color(c(ACCENT))
                                    .child(format!("✓ {} right", sum.correct)),
                            )
                            .child(
                                div()
                                    .text_color(c(DANGER))
                                    .child(format!("✗ {} wrong", sum.wrong)),
                            )
                            .child(
                                div()
                                    .text_color(c(WARN))
                                    .child(format!("↷ {} skip", sum.skipped)),
                            ),
                    ),
            )
            // Compact 3-pill Telemetry Strip
            .child(
                div()
                    .w_full()
                    .flex()
                    .gap(px(7.0))
                    .child(stat_box("ACCURACY", format!("{accuracy}%"), TEXT_PRIMARY))
                    .child(stat_box("STREAK", format!("{}", sum.best_streak), WARN))
                    .child(stat_box(
                        "TIME",
                        format_duration_ms(sum.duration_ms),
                        INFO,
                    )),
            );

        // Compact vertical Rating Changes list (Electron 2-col sidebar style)
        let mut elo_list = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(section_label("RATING CHANGES"));
        for &code in &SUBJECT_CODES {
            let before = sum
                .ratings_before
                .get(code)
                .map(|r| r.rating)
                .unwrap_or(DEFAULT_ELO);
            let after = sum
                .ratings_after
                .get(code)
                .map(|r| r.rating)
                .unwrap_or(DEFAULT_ELO);
            let delta = after - before;
            let rank = rank_for_elo(after);
            let sign = if delta >= 0.0 { "+" } else { "" };
            let delta_col = if delta > 0.05 {
                c(ACCENT)
            } else if delta < -0.05 {
                c(DANGER)
            } else {
                c(TEXT_MUTED)
            };

            elo_list = elo_list.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(7.0))
                    .rounded(px(7.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .child(subject_badge(code))
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(rank.color_hex))
                                    .child(rank.name),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .font_family(FONT_MONO)
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!("{}", after.round() as i64)),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(delta_col)
                                    .child(format!("{sign}{:.1}", delta)),
                            ),
                    ),
            );
        }

        // Outcome + Subject filter bars for Right Review Pane
        let total_ans_records = sum.answers.len();
        let wrong_timeout_cnt = sum.wrong;
        let skipped_cnt = sum.skipped;
        let correct_cnt = sum.correct;
        let outcome_filter_row = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(6.0))
            .children(
                [
                    (ReviewFilter::All, format!("All ({total_ans_records})")),
                    (
                        ReviewFilter::WrongOrTimeout,
                        format!("Wrong ({wrong_timeout_cnt})"),
                    ),
                    (ReviewFilter::Skipped, format!("Skipped ({skipped_cnt})")),
                    (ReviewFilter::Correct, format!("Correct ({correct_cnt})")),
                ]
                .into_iter()
                .enumerate()
                .map(|(f_idx, (f, label))| {
                    self.config_chip(
                        ("g-rev-filter", f_idx),
                        label,
                        self.gauntlet.review_filter == f,
                        cx.listener(move |this, _, _, cx| {
                            this.gauntlet.review_filter = f;
                            cx.notify();
                        }),
                    )
                }),
            );

        let mut subj_filter_row = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .child(self.config_chip(
                "g-rev-subj-all",
                "All Subj",
                self.gauntlet.review_subject_filter.is_none(),
                cx.listener(|this, _, _, cx| {
                    this.gauntlet.review_subject_filter = None;
                    cx.notify();
                }),
            ));
        for (s_idx, &code) in SUBJECT_CODES.iter().enumerate() {
            subj_filter_row = subj_filter_row.child(self.config_chip(
                ("g-rev-subj", s_idx),
                code,
                self.gauntlet.review_subject_filter == Some(code),
                cx.listener(move |this, _, _, cx| {
                    this.gauntlet.review_subject_filter =
                        if this.gauntlet.review_subject_filter == Some(code) {
                            None
                        } else {
                            Some(code)
                        };
                    cx.notify();
                }),
            ));
        }

        let mut review_list = div().flex().flex_col().gap(px(8.0));
        let filtered: Vec<(usize, &GauntletAnswerRecord)> = sum
            .answers
            .iter()
            .enumerate()
            .filter(|(_, a)| match self.gauntlet.review_filter {
                ReviewFilter::All => true,
                ReviewFilter::WrongOrTimeout => {
                    matches!(a.outcome, GauntletOutcome::Wrong | GauntletOutcome::Timeout)
                }
                ReviewFilter::Skipped => a.outcome == GauntletOutcome::Skipped,
                ReviewFilter::Correct => a.outcome == GauntletOutcome::Correct,
            })
            .filter(|(_, a)| {
                self.gauntlet
                    .review_subject_filter
                    .is_none_or(|s| a.subject.eq_ignore_ascii_case(s))
            })
            .collect();

        if filtered.is_empty() {
            review_list = review_list.child(
                div()
                    .p(px(16.0))
                    .text_sm()
                    .text_color(c(TEXT_MUTED))
                    .child("No answers match this filter."),
            );
        } else {
            for (row_i, a) in filtered {
                let (badge_col, badge_txt) = match a.outcome {
                    GauntletOutcome::Correct => (ACCENT, "CORRECT"),
                    GauntletOutcome::Wrong => (DANGER, "WRONG"),
                    GauntletOutcome::Timeout => (DANGER, "TIMEOUT"),
                    GauntletOutcome::Skipped => (WARN, "SKIPPED"),
                };
                let is_expanded = self.gauntlet.expanded_review_rows.contains(&row_i)
                    || self.gauntlet.summary_ai_index == Some(row_i);
                let chosen_txt = a
                    .chosen
                    .and_then(|idx| a.choices.get(idx))
                    .map(|s| format_rich_text(s))
                    .unwrap_or_else(|| "—".to_string());
                let correct_txt = a
                    .choices
                    .get(a.answer_index)
                    .map(|s| format_rich_text(s))
                    .unwrap_or_else(|| "—".to_string());

                let g_ctx = ContextPromptData {
                    kind: "mcq",
                    deck_name: "Gauntlet Arena".into(),
                    subject: a.subject.clone(),
                    tos_topic: None,
                    card_index: row_i,
                    total_cards: total_ans_records,
                    question_or_front: a.question.clone(),
                    choices: a.choices.clone(),
                    correct_index: Some(a.answer_index),
                    answer_or_back: a
                        .choices
                        .get(a.answer_index)
                        .cloned()
                        .unwrap_or_default(),
                    explanation: a.explanation.clone(),
                    image_note: None,
                };
                let g_text = build_text_explanation_prompt(&g_ctx);
                let g_visual = build_visual_breakdown_prompt(&g_ctx);
                let g_menu_id = format!("g-sum-ctx-{row_i}");
                let g_menu_open = self.open_context_menu.as_deref() == Some(g_menu_id.as_str());
                let g_menu_toggle = g_menu_id.clone();

                let ai_open = self.gauntlet.summary_ai_index == Some(row_i);
                let a_for_ai = a.clone();
                let flag_cid = a.card_id.clone();
                let is_flagged = self.gauntlet.summary_flagged.contains(&a.card_id);

                // Clickable accordion header row
                let header_row = div()
                    .id(("g-rev-toggle", row_i))
                    .w_full()
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.gauntlet.expanded_review_rows.remove(&row_i) {
                            this.gauntlet.expanded_review_rows.insert(row_i);
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .flex_1()
                            .min_w_0()
                            .child(icon(
                                if is_expanded {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                13.0,
                                c(TEXT_MUTED),
                            ))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child(format!("Q{}", row_i + 1)),
                            )
                            .child(subject_badge(&a.subject))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(badge_col))
                                    .child(badge_txt),
                            )
                            .when(!is_expanded, |this| {
                                this.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_xs()
                                        .text_color(c(TEXT_SECONDARY))
                                        .child(format_rich_text(&a.question)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(10.5))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!(
                                "{:.1}s / par {:.1}s · {:+.0} Elo",
                                a.time_ms as f64 / 1000.0,
                                a.par_ms as f64 / 1000.0,
                                a.elo_delta
                            )),
                    );

                let mut row_body = div().flex().flex_col().gap(px(8.0)).child(header_row);

                if is_expanded {
                    row_body = row_body
                        .child(
                            div()
                                .pt(px(4.0))
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(c(TEXT_PRIMARY))
                                .child(format_rich_text(&a.question)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(16.0))
                                .text_xs()
                                .child(
                                    div()
                                        .text_color(c(TEXT_MUTED))
                                        .child(format!("Your answer: {chosen_txt}")),
                                )
                                .child(
                                    div()
                                        .text_color(c(ACCENT))
                                        .child(format!("Correct: {correct_txt}")),
                                ),
                        )
                        .when(!a.explanation.trim().is_empty(), |this| {
                            this.child(
                                div()
                                    .p(px(10.0))
                                    .rounded(px(7.0))
                                    .bg(c(BG_SURFACE_ALT))
                                    .child(rich_text_block(
                                        &a.explanation,
                                        12.5,
                                        c(TEXT_SECONDARY),
                                    )),
                            )
                        })
                        .child(
                            div()
                                .pt(px(4.0))
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.0))
                                .child(get_context_split_button(
                                    g_menu_id,
                                    g_menu_open,
                                    false,
                                    cx.listener(move |this, _, _, cx| {
                                        this.open_context_menu = None;
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            g_text.clone(),
                                        ));
                                        this.set_toast(
                                            "Copied Text Explanation context",
                                            false,
                                            cx,
                                        );
                                    }),
                                    cx.listener(move |this, _, _, cx| {
                                        this.open_context_menu = None;
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            g_visual.clone(),
                                        ));
                                        this.set_toast(
                                            "Copied Visual Breakdown (Image) context",
                                            false,
                                            cx,
                                        );
                                    }),
                                    cx.listener(move |this, _, _, cx| {
                                        if this.open_context_menu.as_deref()
                                            == Some(g_menu_toggle.as_str())
                                        {
                                            this.open_context_menu = None;
                                        } else {
                                            this.open_context_menu = Some(g_menu_toggle.clone());
                                        }
                                        cx.notify();
                                    }),
                                ))
                                .child(lab_button(
                                    ("g-sum-ai", row_i),
                                    if ai_open { "Hide Explain" } else { "AI Explain" },
                                    Some("sparkles"),
                                    if ai_open {
                                        BtnVariant::Primary
                                    } else {
                                        BtnVariant::DeckAction
                                    },
                                    cx.listener(move |this, _, _, cx| {
                                        this.gauntlet_request_summary_ai(
                                            row_i,
                                            a_for_ai.clone(),
                                            cx,
                                        );
                                    }),
                                ))
                                .child(lab_button(
                                    ("g-sum-flag", row_i),
                                    if is_flagged { "Flagged" } else { "Flag Question" },
                                    Some("flag"),
                                    if is_flagged {
                                        BtnVariant::Danger
                                    } else {
                                        BtnVariant::Ghost
                                    },
                                    cx.listener(move |this, _, _, cx| {
                                        let cid = flag_cid.clone();
                                        let _ = this.services.db.call_blocking(move |conn| {
                                            flag_question(
                                                conn,
                                                &cid,
                                                Some("flagged_from_summary"),
                                            )
                                        });
                                        this.gauntlet.summary_flagged.insert(flag_cid.clone());
                                        this.set_toast(
                                            "Flagged question from Gauntlet pool",
                                            false,
                                            cx,
                                        );
                                    }),
                                )),
                        );

                    if ai_open {
                        let g_ai_copy = self.gauntlet.summary_ai_text.clone().unwrap_or_default();
                        let ai_badge = crate::components::active_ai_badge(&self.services.config);
                        row_body = row_body.child(ai_explanation_panel(
                            format!("g-sum-ai-panel-{row_i}"),
                            ai_badge,
                            self.gauntlet.summary_ai_loading,
                            self.gauntlet.summary_ai_text.as_deref(),
                            cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    g_ai_copy.clone(),
                                ));
                                this.set_toast("Copied AI explanation", false, cx);
                            }),
                            cx.listener(|this, _, _, cx| {
                                this.switch_nav(NavTab::Settings, cx);
                            }),
                        ));
                    }
                }

                review_list = review_list.child(accent_left_card(
                    c(badge_col),
                    c(BG_SURFACE),
                    row_body,
                ));
            }
        }

        // Detect Elo Rank-Up Promotion across this run
        let avg_elo = |map: &HashMap<String, RatingEntryInput>| -> f64 {
            let mut total = 0.0;
            let mut n = 0;
            for &code in &SUBJECT_CODES {
                if let Some(r) = map.get(code) {
                    total += r.rating;
                    n += 1;
                }
            }
            if n > 0 { total / n as f64 } else { DEFAULT_ELO }
        };
        let rank_before = rank_for_elo(avg_elo(&sum.ratings_before));
        let rank_after = rank_for_elo(avg_elo(&sum.ratings_after));
        let rank_up_banner = if rank_after.min_elo > rank_before.min_elo {
            Some(
                div()
                    .w_full()
                    .p(px(10.0))
                    .rounded(px(9.0))
                    .bg(c(ACCENT_TINT))
                    .border_1()
                    .border_color(c(ACCENT))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(icon("trophy", 18.0, c(ACCENT)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(ACCENT))
                                    .child("RANK UP!"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!("{} → {}", rank_before.name, rank_after.name)),
                            ),
                    ),
            )
        } else {
            None
        };

        // Left 320px Sidebar: Header + Stats + Elo + Stacked Actions
        let left_sidebar = div()
            .id("g-sum-left-scroll")
            .w(px(320.0))
            .flex_shrink_0()
            .h_full()
            .overflow_y_scrollbar()
            .p(px(16.0))
            .rounded(px(14.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .when_some(rank_up_banner, |d, b| d.child(b))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(end_reason_label(&sum.end_reason)),
                            )
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(c(ACCENT_TINT))
                                    .border_1()
                                    .border_color(c(BORDER_ACCENT))
                                    .text_size(px(10.0))
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(ACCENT))
                                    .child(sum.mode.as_str().to_uppercase()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!(
                                "Run {} · {}",
                                sum.run_id.chars().take(8).collect::<String>(),
                                if sum.saved_ok { "Saved" } else { "Unrated" }
                            )),
                    ),
            )
            .child(stats_grid)
            .child(elo_list)
            .child(
                div()
                    .pt(px(4.0))
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(7.0))
                    .when(missed_count > 0, |this| {
                        this.child(lab_button(
                            "g-sum-learn-missed",
                            format!("Learn Missed ({missed_count})"),
                            Some("book-open"),
                            BtnVariant::SolidAccent,
                            cx.listener(move |this, _, _, cx| {
                                this.gauntlet.phase = GauntletPhase::Hub;
                                this.sound.music_stop();
                                this.looksfam_start_learn_cards(
                                    "gauntlet-missed".into(),
                                    "Gauntlet Missed".into(),
                                    missed_mcqs.clone(),
                                    true,
                                    cx,
                                );
                            }),
                        ))
                    })
                    .when(all_count > 0, |this| {
                        this.child(lab_button(
                            "g-sum-learn-all",
                            format!("Learn All ({all_count})"),
                            Some("layers"),
                            BtnVariant::Primary,
                            cx.listener(move |this, _, _, cx| {
                                this.gauntlet.phase = GauntletPhase::Hub;
                                this.sound.music_stop();
                                this.looksfam_start_learn_cards(
                                    "gauntlet-all".into(),
                                    "Gauntlet Review".into(),
                                    all_mcqs.clone(),
                                    true,
                                    cx,
                                );
                            }),
                        ))
                    })
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .gap(px(8.0))
                            .child(div().flex_1().child(lab_button(
                                "g-sum-again",
                                "Run It Back",
                                Some("refresh"),
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet_start_run(cx);
                                }),
                            )))
                            .child(div().flex_1().child(lab_button(
                                "g-sum-hub",
                                "Hub",
                                Some("arrow-left"),
                                BtnVariant::Ghost,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet.hub_modal = None;
                                    this.gauntlet.phase = GauntletPhase::Hub;
                                    this.sound.music_set_region(MusicRegion::Stealth);
                                    this.gauntlet_refresh();
                                    cx.notify();
                                }),
                            ))),
                    ),
            );

        // Right Review Pane: Pinned Filter Header + Scrollable Collapsible Review Rows
        let right_pane = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(14.0))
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
                    .py(px(12.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_b_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(outcome_filter_row)
                    .child(subj_filter_row),
            )
            .child(
                div()
                    .id("g-sum-right-scroll")
                    .flex_1()
                    .w_full()
                    .overflow_y_scrollbar()
                    .p(px(14.0))
                    .child(review_list),
            );

        div()
            .w_full()
            .h_full()
            .p(px(18.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(1220.0))
                    .h_full()
                    .flex()
                    .flex_row()
                    .gap(px(14.0))
                    .child(left_sidebar)
                    .child(right_pane),
            )
            .into_any_element()
    }

    fn config_chip(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        active: bool,
        on_click: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .px(px(11.0))
            .py(px(6.0))
            .rounded(px(7.0))
            .bg(if active { c(ACCENT) } else { c(BG_BUTTON_DARK) })
            .border_1()
            .border_color(if active {
                c(ACCENT)
            } else {
                c(BORDER_DEFAULT)
            })
            .when(active, |this| this.shadow(accent_glow_shadow()))
            .text_xs()
            .font_family(FONT_MONO)
            .font_weight(if active {
                FontWeight::BOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(if active {
                c(TEXT_ON_LIGHT)
            } else {
                c(TEXT_SECONDARY)
            })
            .cursor_pointer()
            .hover(move |s| {
                if active {
                    s.opacity(0.92)
                } else {
                    s.bg(c(BG_SURFACE_HOVER)).border_color(c(BORDER_STRONG))
                }
            })
            .on_click(on_click)
            .child(label.into())
    }

    fn render_gauntlet_tos_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let active_subj = self.gauntlet.tos_modal_subject.clone();
        let selected_set: HashSet<&str> = self
            .gauntlet
            .config
            .tos_topic_ids
            .iter()
            .map(String::as_str)
            .collect();
        let all_topics = ecengine_core::tos::all_tos_subtopics();

        let mut subj_tabs = div().flex().items_center().gap(px(6.0)).flex_wrap();
        for &sub in &["MATH", "GEAS", "ELECS", "EST"] {
            let is_active = active_subj.eq_ignore_ascii_case(sub);
            let sub_count = self
                .gauntlet
                .config
                .tos_topic_ids
                .iter()
                .filter(|id| id.starts_with(&format!("{sub}-")))
                .count();
            let sub_owned = sub.to_string();
            subj_tabs = subj_tabs.child(lab_button(
                format!("g-tos-tab-{sub}"),
                if sub_count > 0 {
                    format!("{sub} ({sub_count})")
                } else {
                    sub.to_string()
                },
                None,
                if is_active {
                    BtnVariant::Primary
                } else {
                    BtnVariant::Secondary
                },
                cx.listener(move |this, _, _, cx| {
                    this.gauntlet.tos_modal_subject = sub_owned.clone();
                    cx.notify();
                }),
            ));
        }

        let matching: Vec<_> = all_topics
            .into_iter()
            .filter(|t| t.subject.eq_ignore_ascii_case(&active_subj))
            .collect();

        let mut list = div()
            .w_full()
            .max_h(px(360.0))
            .overflow_y_scrollbar_isolated()
            .flex()
            .flex_col()
            .gap(px(5.0));

        for (idx, item) in matching.iter().enumerate() {
            let is_sel = selected_set.contains(item.id.as_str());
            let tid = item.id.clone();
            list = list.child(
                div()
                    .id(("g-tos-row", idx))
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
                        if let Some(pos) = this
                            .gauntlet
                            .config
                            .tos_topic_ids
                            .iter()
                            .position(|x| x == &tid)
                        {
                            this.gauntlet.config.tos_topic_ids.remove(pos);
                        } else {
                            this.gauntlet.config.tos_topic_ids.push(tid.clone());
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
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_sel { c(ACCENT) } else { c(TEXT_SECONDARY) })
                                    .flex_shrink_0()
                                    .child(item.code.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(c(TEXT_PRIMARY))
                                    .truncate()
                                    .child(item.name),
                            ),
                    ),
            );
        }

        let total_sel = self.gauntlet.config.tos_topic_ids.len();
        div()
            .id("g-tos-modal-backdrop")
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x000000_B8))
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
                    .shadow(card_shadows())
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
                                    .child("Select ToS Topics for Gauntlet Run"),
                            )
                            .child(lab_button(
                                "g-tos-close",
                                "Done",
                                Some("check"),
                                BtnVariant::Primary,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet.show_tos_modal = false;
                                    this.gauntlet_refresh();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap(px(8.0))
                            .child(subj_tabs)
                            .child(lab_button(
                                "g-tos-clear-all",
                                "Clear All",
                                Some("x"),
                                BtnVariant::Ghost,
                                cx.listener(|this, _, _, cx| {
                                    this.gauntlet.config.tos_topic_ids.clear();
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
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_SECONDARY))
                            .child(format!(
                                "{total_sel} ToS topic(s) selected · Click Done to update question pool"
                            )),
                    ),
            )
            .into_any_element()
    }
}

fn section_label(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(10.5))
        .font_family(FONT_MONO)
        .font_weight(FontWeight::BOLD)
        .text_color(c(TEXT_MUTED))
        .child(text)
}
