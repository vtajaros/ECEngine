use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::time::Instant;

use ecengine_core::ai::{ExplainQuestionPayload, GroqClient};
use ecengine_core::db::today_local_day;
use ecengine_core::decks::{
    delete_topic, get_cards_by_topic, get_cards_by_tos_id, toggle_favorite, TosSubtopicDeckStat,
};
use ecengine_core::math::format_rich_text;
use ecengine_core::progress::{
    record_card_results_batch, save_exam_session, RecordCardResultInput, SaveExamSessionInput,
};
use ecengine_core::tos::{all_tos_subtopics, TOS_DATA};
use gpui::{
    div, prelude::FluentBuilder, px, relative, rgba, uniform_list, AnyElement, AppContext,
    ClipboardItem, Context, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    UniformListScrollHandle, Window,
};
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement;
use rand::seq::SliceRandom;
use uuid::Uuid;

use crate::app::{EcEngineApp, NavTab};
use crate::audio::SoundCue;
use crate::components::{
    accent_left_card, ai_explanation_panel, animate_badge_pop, animate_mcq_correct,
    animate_mcq_wrong_shake, animate_slide_in, build_text_explanation_prompt,
    build_visual_breakdown_prompt, constrained_image, get_context_split_button, icon, icon_button,
    lab_button, math_or_text_view, rich_text_block, should_stack_choices, stacked_deck_card,
    study_progress_bar, subject_badge, subject_filter_pill, toggle_switch_row, BtnVariant,
    ContextPromptData,
};
use crate::folder_panel::{deck_matches_folder, DragDeck};
use crate::models::{DeckItem, ParsedMcq};
use crate::theme::{
    accent_glow_shadow, c, card_shadows, font_display, mcq_correct_glow_shadow,
    mcq_wrong_glow_shadow, ACCENT,
    ACCENT_TINT, BG_BUTTON_DARK, BG_SIDEBAR, BG_SURFACE, BG_SURFACE_ALT, BORDER_ACCENT,
    BORDER_DEFAULT, BORDER_STRONG, BORDER_SUBTLE, DANGER, DANGER_BORDER, DANGER_TINT, FONT_MONO,
    MCQ_CORRECT_BG, MCQ_WRONG_BG, TEXT_MUTED, TEXT_ON_LIGHT, TEXT_PRIMARY, TEXT_SECONDARY, WARN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckSortBy {
    Date,
    Title,
    Mastery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeckTypeFilter {
    All,
    Mcq,
    Mixed,
}

#[derive(Debug, Clone)]
pub struct LearnModalSettings {
    pub shuffle_questions: bool,
    pub shuffle_choices: bool,
    pub bookmarked_only: bool,
    pub random_sample: bool,
    pub tts_enabled: bool,
    pub item_count: Option<usize>, // None = All
}

impl Default for LearnModalSettings {
    fn default() -> Self {
        Self {
            shuffle_questions: true,
            shuffle_choices: true,
            bookmarked_only: false,
            random_sample: false,
            tts_enabled: false,
            item_count: None,
        }
    }
}

#[derive(Debug, Clone)]
#[derive(Default)]
pub struct TestModalSettings {
    pub instant_checking: bool,
    pub shuffle_questions: bool,
    pub shuffle_choices: bool,
    pub bookmarked_only: bool,
    pub random_sample: bool,
    pub item_count: Option<usize>, // None = All
}


#[derive(Debug, Clone)]
pub struct LearnCardStat {
    pub was_correct_first_try: bool,
    pub used_idk: bool,
    pub attempt_count: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LearnViewState {
    Question,
    Feedback,
    RetryIntro,
    RoundComplete,
}

#[derive(Debug, Clone)]
pub struct LearnSession {
    pub deck_id: String,
    pub deck_name: String,
    pub all_cards: Vec<ParsedMcq>,
    pub partitions: Vec<Vec<ParsedMcq>>,
    pub partition_index: usize,
    pub active_queue: Vec<ParsedMcq>,
    pub queue_index: usize,
    pub in_retry_pass: bool,
    pub choice_order: Vec<usize>,
    pub shuffle_choices: bool,
    pub tts_enabled: bool,
    pub view_state: LearnViewState,
    pub selected: Option<usize>, // Some(disp_idx) or None if unanswered/IDK
    pub used_idk: bool,
    pub last_correct: bool,
    pub partition_wrong_ids: HashSet<String>,
    pub partition_correct_ids: HashSet<String>,
    pub card_stats: HashMap<String, LearnCardStat>,
    pub card_started_at: Instant,
    pub ai_text: Option<String>,
    pub ai_loading: bool,
    pub confirm_exit_open: bool,
    pub review_ai_idx: Option<usize>,
    pub review_ai_text: Option<String>,
    pub review_ai_loading: bool,
    pub slide_nonce: usize,
    pub slide_dir: i8,
    pub answer_anim_nonce: usize,
}

#[derive(Debug, Clone)]
pub struct TestSession {
    pub deck_id: String,
    pub deck_name: String,
    pub cards: Vec<ParsedMcq>,
    pub choice_orders: Vec<Vec<usize>>,
    pub answers: HashMap<usize, usize>, // card_idx -> display_choice_idx
    pub instant_checking: bool,
    pub submitted: bool,
    pub review_mode: bool,
    pub confirm_submit_open: bool,
    pub confirm_exit_open: bool,
    pub elapsed_secs_final: Option<u64>,
    pub started_at: Instant,
    pub nav_rail_open: bool,
    pub active_nav_idx: usize,
    pub scroll_handle: ScrollHandle,
    pub review_ai_idx: Option<usize>,
    pub review_ai_text: Option<String>,
    pub review_ai_loading: bool,
}

pub struct BookmarkModalState {
    pub deck_id: String,
    pub deck_name: String,
    pub cards: Vec<ParsedMcq>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LooksFamViewMode {
    CustomDecks,
    TosTopics,
}

pub enum LooksFamMode {
    Browser,
    Learn(LearnSession),
    Test(TestSession),
}

pub struct LooksFamState {
    pub view_mode: LooksFamViewMode,
    pub tos_stats: HashMap<String, TosSubtopicDeckStat>,
    pub tos_filter: Option<String>, // "SUBJ:MATH" or "TOPIC:MATH-1.0"
    pub collapsed_tos_subjects: HashSet<String>,
    pub search_input: Entity<InputState>,
    pub subject_filter: Option<String>,
    pub folder_filter: Option<String>,
    pub favorites_only: bool,
    pub show_advanced_filters: bool,
    pub sort_by: DeckSortBy,
    pub sort_desc: bool,
    pub filter_type: DeckTypeFilter,
    pub filter_tags: HashSet<String>,
    pub armed_delete_deck_id: Option<String>,
    pub list_scroll_handle: UniformListScrollHandle,

    // Modals
    pub learn_modal_deck: Option<(String, String, i64)>, // (id, name, card_count)
    pub learn_settings: LearnModalSettings,
    pub learn_custom_count_input: Entity<InputState>,

    pub test_modal_deck: Option<(String, String, i64)>,
    pub test_settings: TestModalSettings,
    pub test_custom_count_input: Entity<InputState>,

    pub bookmark_modal: Option<BookmarkModalState>,

    pub mode: LooksFamMode,
}

impl LooksFamState {
    pub fn new(window: &mut Window, cx: &mut Context<EcEngineApp>) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search decks, subjects, or tags...")
        });
        let learn_custom_count_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Custom"));
        let test_custom_count_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Custom"));
        Self {
            view_mode: LooksFamViewMode::CustomDecks,
            tos_stats: HashMap::new(),
            tos_filter: None,
            collapsed_tos_subjects: HashSet::new(),
            search_input,
            subject_filter: None,
            folder_filter: None,
            favorites_only: false,
            show_advanced_filters: false,
            sort_by: DeckSortBy::Date,
            sort_desc: true,
            filter_type: DeckTypeFilter::All,
            filter_tags: HashSet::new(),
            armed_delete_deck_id: None,
            list_scroll_handle: UniformListScrollHandle::new(),
            learn_modal_deck: None,
            learn_settings: LearnModalSettings::default(),
            learn_custom_count_input,
            test_modal_deck: None,
            test_settings: TestModalSettings::default(),
            test_custom_count_input,
            bookmark_modal: None,
            mode: LooksFamMode::Browser,
        }
    }
}

/// Exact port of Electron's `partitionCards(cards, 5, 3)`: splits into chunks of 5,
/// merging 1–2 trailing leftovers into the preceding chunk (6–7 items).
fn partition_cards(cards: &[ParsedMcq], size: usize, min_trailing: usize) -> Vec<Vec<ParsedMcq>> {
    if cards.is_empty() {
        return Vec::new();
    }
    let mut parts: Vec<Vec<ParsedMcq>> = cards.chunks(size).map(|c| c.to_vec()).collect();
    if parts.len() > 1 && parts.last().map(|v| v.len()).unwrap_or(0) < min_trailing {
        if let Some(last) = parts.pop() {
            if let Some(prev) = parts.last_mut() {
                prev.extend(last);
            }
        }
    }
    parts
}

fn make_choice_order(len: usize, shuffle: bool) -> Vec<usize> {
    let mut ord: Vec<usize> = (0..len).collect();
    if shuffle && len > 1 {
        let mut rng = rand::thread_rng();
        ord.shuffle(&mut rng);
    }
    ord
}

fn format_created_date(ts: Option<i64>) -> String {
    let Some(secs) = ts else {
        return String::new();
    };
    chrono::DateTime::from_timestamp(secs, 0)
        .map(|dt| dt.format("%b %d, %Y").to_string().to_uppercase())
        .unwrap_or_default()
}

fn build_mcq_context_string(card: &ParsedMcq, deck_name: &str) -> String {
    let letters = ["A", "B", "C", "D", "E", "F"];
    let choices_lines: Vec<String> = card
        .choices
        .iter()
        .enumerate()
        .map(|(i, ch)| format!("{}. {}", letters.get(i).copied().unwrap_or("?"), ch))
        .collect();
    let ans_letter = letters.get(card.answer_index).copied().unwrap_or("A");
    let ans_text = card
        .choices
        .get(card.answer_index)
        .map(String::as_str)
        .unwrap_or("");
    format!(
        "Deck: {deck_name}\nQuestion: {}\n\nChoices:\n{}\n\nCorrect Answer: {ans_letter}. {ans_text}\n\nPlease explain why this is the correct answer for an ECE board exam student.",
        card.question,
        choices_lines.join("\n")
    )
}

impl EcEngineApp {
    pub fn looksfam_open_learn_modal(
        &mut self,
        deck_id: String,
        deck_name: String,
        card_count: i64,
        cx: &mut Context<Self>,
    ) {
        self.looksfam.learn_settings.tts_enabled = self.ui_state.tts_enabled;
        self.looksfam.learn_settings.shuffle_questions = self.ui_state.learn_shuffle_questions;
        self.looksfam.learn_settings.shuffle_choices = self.ui_state.learn_shuffle_choices;
        self.looksfam.learn_settings.bookmarked_only = false;
        self.looksfam.learn_settings.item_count = None;
        self.looksfam.learn_modal_deck = Some((deck_id, deck_name, card_count));
        cx.notify();
    }

    pub fn looksfam_open_test_modal(
        &mut self,
        deck_id: String,
        deck_name: String,
        card_count: i64,
        cx: &mut Context<Self>,
    ) {
        self.looksfam.test_settings.bookmarked_only = false;
        self.looksfam.test_settings.item_count = None;
        self.looksfam.test_modal_deck = Some((deck_id, deck_name, card_count));
        cx.notify();
    }

    pub fn looksfam_open_bookmark_modal(
        &mut self,
        deck_id: String,
        deck_name: String,
        cx: &mut Context<Self>,
    ) {
        let id = deck_id.clone();
        let rows = self
            .services
            .db
            .call_blocking(move |conn| {
                if let Some(tos_id) = id.strip_prefix("tos:") {
                    get_cards_by_tos_id(conn, tos_id)
                } else {
                    get_cards_by_topic(conn, &id)
                }
            })
            .unwrap_or_default();
        let bm = &self.ui_state.bookmarked_ids;
        let cards: Vec<ParsedMcq> = rows
            .iter()
            .filter(|r| bm.contains(&r.id))
            .filter_map(ParsedMcq::from_card_row)
            .collect();
        self.looksfam.bookmark_modal = Some(BookmarkModalState {
            deck_id,
            deck_name,
            cards,
        });
        cx.notify();
    }

    pub fn looksfam_start_learn_with_settings(
        &mut self,
        deck_id: &str,
        deck_name: String,
        settings: LearnModalSettings,
        cx: &mut Context<Self>,
    ) {
        let id = deck_id.to_string();
        let rows = self
            .services
            .db
            .call_blocking(move |conn| {
                if let Some(tos_id) = id.strip_prefix("tos:") {
                    get_cards_by_tos_id(conn, tos_id)
                } else {
                    get_cards_by_topic(conn, &id)
                }
            })
            .unwrap_or_default();

        let mut cards: Vec<ParsedMcq> = rows.iter().filter_map(ParsedMcq::from_card_row).collect();
        if settings.bookmarked_only {
            cards.retain(|c| self.ui_state.bookmarked_ids.contains(&c.id));
        }
        if cards.is_empty() {
            self.set_toast(
                if settings.bookmarked_only {
                    "No bookmarked MCQ questions in this deck."
                } else {
                    "This deck has no MCQ questions yet."
                },
                true,
                cx,
            );
            return;
        }

        let mut rng = rand::thread_rng();
        if settings.random_sample || settings.shuffle_questions {
            cards.shuffle(&mut rng);
        }
        if let Some(limit) = settings.item_count {
            if limit > 0 && limit < cards.len() {
                cards.truncate(limit);
            }
        }

        // Persist shuffle + TTS preferences
        let sq = settings.shuffle_questions;
        let sc = settings.shuffle_choices;
        let tts = settings.tts_enabled;
        if let Ok(updated) = self.services.ui_state.update(|s| {
            s.learn_shuffle_questions = sq;
            s.learn_shuffle_choices = sc;
            s.tts_enabled = tts;
        }) {
            self.ui_state = updated;
        }

        let partitions = partition_cards(&cards, 5, 3);
        let active_queue = partitions.first().cloned().unwrap_or_default();
        let first_choice_len = active_queue.first().map(|c| c.choices.len()).unwrap_or(0);
        let choice_order = make_choice_order(first_choice_len, settings.shuffle_choices);
        let first_q = active_queue.first().map(|c| format_rich_text(&c.question));

        self.looksfam.learn_modal_deck = None;
        self.looksfam.bookmark_modal = None;
        self.looksfam.armed_delete_deck_id = None;
        self.looksfam.mode = LooksFamMode::Learn(LearnSession {
            deck_id: deck_id.to_string(),
            deck_name,
            all_cards: cards,
            partitions,
            partition_index: 0,
            active_queue,
            queue_index: 0,
            in_retry_pass: false,
            choice_order,
            shuffle_choices: settings.shuffle_choices,
            tts_enabled: settings.tts_enabled,
            view_state: LearnViewState::Question,
            selected: None,
            used_idk: false,
            last_correct: false,
            partition_wrong_ids: HashSet::new(),
            partition_correct_ids: HashSet::new(),
            card_stats: HashMap::new(),
            card_started_at: Instant::now(),
            ai_text: None,
            ai_loading: false,
            confirm_exit_open: false,
            review_ai_idx: None,
            review_ai_text: None,
            review_ai_loading: false,
            slide_nonce: 1,
            slide_dir: 0,
            answer_anim_nonce: 0,
        });
        if settings.tts_enabled {
            if let Some(q) = first_q {
                self.speak_text(q, cx);
            }
        }
        cx.notify();
    }

    /// Launches Learn Mode directly on a supplied list of MCQ cards (used by Test Mode
    /// "Retry Wrong Items" and Gauntlet Summary "Learn Missed" / "Learn All").
    pub fn looksfam_start_learn_cards(
        &mut self,
        deck_id: String,
        deck_name: String,
        cards: Vec<ParsedMcq>,
        shuffle_choices: bool,
        cx: &mut Context<Self>,
    ) {
        if cards.is_empty() {
            self.set_toast("No questions available to study.", true, cx);
            return;
        }
        let partitions = partition_cards(&cards, 5, 3);
        let active_queue = partitions.first().cloned().unwrap_or_default();
        let first_choice_len = active_queue.first().map(|c| c.choices.len()).unwrap_or(0);
        let choice_order = make_choice_order(first_choice_len, shuffle_choices);
        self.nav = NavTab::LooksFam;
        self.looksfam.learn_modal_deck = None;
        self.looksfam.test_modal_deck = None;
        self.looksfam.bookmark_modal = None;
        self.looksfam.mode = LooksFamMode::Learn(LearnSession {
            deck_id,
            deck_name,
            all_cards: cards,
            partitions,
            partition_index: 0,
            active_queue,
            queue_index: 0,
            in_retry_pass: false,
            choice_order,
            shuffle_choices,
            tts_enabled: false,
            view_state: LearnViewState::Question,
            selected: None,
            used_idk: false,
            last_correct: false,
            partition_wrong_ids: HashSet::new(),
            partition_correct_ids: HashSet::new(),
            card_stats: HashMap::new(),
            card_started_at: Instant::now(),
            ai_text: None,
            ai_loading: false,
            confirm_exit_open: false,
            review_ai_idx: None,
            review_ai_text: None,
            review_ai_loading: false,
            slide_nonce: 1,
            slide_dir: 0,
            answer_anim_nonce: 0,
        });
        cx.notify();
    }

    pub fn looksfam_start_test_with_settings(
        &mut self,
        deck_id: &str,
        deck_name: String,
        settings: TestModalSettings,
        cx: &mut Context<Self>,
    ) {
        let id = deck_id.to_string();
        let rows = self
            .services
            .db
            .call_blocking(move |conn| {
                if let Some(tos_id) = id.strip_prefix("tos:") {
                    get_cards_by_tos_id(conn, tos_id)
                } else {
                    get_cards_by_topic(conn, &id)
                }
            })
            .unwrap_or_default();

        let mut cards: Vec<ParsedMcq> = rows.iter().filter_map(ParsedMcq::from_card_row).collect();
        if settings.bookmarked_only {
            cards.retain(|c| self.ui_state.bookmarked_ids.contains(&c.id));
        }
        if cards.is_empty() {
            self.set_toast(
                if settings.bookmarked_only {
                    "No bookmarked MCQ questions in this deck."
                } else {
                    "This deck has no MCQ questions yet."
                },
                true,
                cx,
            );
            return;
        }

        let mut rng = rand::thread_rng();
        if settings.random_sample || settings.shuffle_questions {
            cards.shuffle(&mut rng);
        }
        if let Some(limit) = settings.item_count {
            if limit > 0 && limit < cards.len() {
                cards.truncate(limit);
            }
        }

        let choice_orders = cards
            .iter()
            .map(|c| make_choice_order(c.choices.len(), settings.shuffle_choices))
            .collect();

        self.looksfam.test_modal_deck = None;
        self.looksfam.armed_delete_deck_id = None;
        self.looksfam.mode = LooksFamMode::Test(TestSession {
            deck_id: deck_id.to_string(),
            deck_name,
            cards,
            choice_orders,
            answers: HashMap::new(),
            instant_checking: settings.instant_checking,
            submitted: false,
            review_mode: false,
            confirm_submit_open: false,
            confirm_exit_open: false,
            elapsed_secs_final: None,
            started_at: Instant::now(),
            nav_rail_open: true,
            active_nav_idx: 0,
            scroll_handle: ScrollHandle::new(),
            review_ai_idx: None,
            review_ai_text: None,
            review_ai_loading: false,
        });
        // Lightweight 1-second timer tick for the live Test Mode elapsed clock
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                let keep_going = entity
                    .update(cx, |app, cx| match &app.looksfam.mode {
                        LooksFamMode::Test(s) if !s.submitted => {
                            cx.notify();
                            true
                        }
                        _ => false,
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// Submits a choice (Some(display_idx)) or "I Don't Know" (None) in LearnMode.
    pub fn looksfam_submit_learn(&mut self, display_idx: Option<usize>, cx: &mut Context<Self>) {
        // Stop Piper TTS immediately the instant the user picks an answer!
        self.services.tts.kill_all();
        let mut record_payload = None;
        let mut is_correct_hit = None;

        if let LooksFamMode::Learn(ref mut sess) = self.looksfam.mode {
            if sess.view_state != LearnViewState::Question {
                return;
            }
            let Some(card) = sess.active_queue.get(sess.queue_index).cloned() else {
                return;
            };

            let (is_correct, used_idk) = match display_idx {
                Some(di) => {
                    let orig_idx = sess.choice_order.get(di).copied().unwrap_or(di);
                    if orig_idx >= card.choices.len() {
                        return;
                    }
                    (orig_idx == card.answer_index, false)
                }
                None => (false, true),
            };

            sess.selected = display_idx;
            sess.used_idk = used_idk;
            sess.last_correct = is_correct;
            sess.view_state = LearnViewState::Feedback;
            sess.answer_anim_nonce += 1;

            let stat = sess
                .card_stats
                .entry(card.id.clone())
                .or_insert(LearnCardStat {
                    was_correct_first_try: is_correct,
                    used_idk,
                    attempt_count: 0,
                });
            stat.attempt_count += 1;
            if used_idk {
                stat.used_idk = true;
            }

            if is_correct {
                sess.partition_correct_ids.insert(card.id.clone());
                sess.partition_wrong_ids.remove(&card.id);
            } else {
                sess.partition_wrong_ids.insert(card.id.clone());
            }

            is_correct_hit = Some(is_correct);
            let elapsed_ms = sess.card_started_at.elapsed().as_secs_f64() * 1000.0;
            let now_ms = chrono::Utc::now().timestamp_millis() as f64;
            record_payload = Some(RecordCardResultInput {
                card_id: card.id.clone(),
                is_correct,
                last_reviewed: today_local_day(),
                mode: "learn".into(),
                response_ms: Some(elapsed_ms),
                answered_at: Some(now_ms),
            });
        }

        if let Some(ok) = is_correct_hit {
            self.sound.play(if ok {
                SoundCue::Correct
            } else {
                SoundCue::Wrong
            });
        }
        if let Some(item) = record_payload {
            let _ = self
                .services
                .db
                .call_blocking(move |conn| record_card_results_batch(conn, &[item]));
        }
        cx.notify();
    }

    pub fn looksfam_learn_next(&mut self, cx: &mut Context<Self>) {
        self.services.tts.kill_all();
        let mut speak_next = None;
        let mut sound_cue = None;
        let mut finished_learn: Option<(String, i64, i64)> = None;

        if let LooksFamMode::Learn(ref mut sess) = self.looksfam.mode {
            if sess.view_state != LearnViewState::Feedback {
                return;
            }
            if sess.queue_index + 1 < sess.active_queue.len() {
                sess.queue_index += 1;
                sess.view_state = LearnViewState::Question;
                sess.selected = None;
                sess.used_idk = false;
                sess.ai_text = None;
                sess.ai_loading = false;
                sess.card_started_at = Instant::now();
                sess.slide_nonce += 1;
                sess.slide_dir = 1;
                if let Some(card) = sess.active_queue.get(sess.queue_index) {
                    sess.choice_order =
                        make_choice_order(card.choices.len(), sess.shuffle_choices);
                    if sess.tts_enabled {
                        speak_next = Some(format_rich_text(&card.question));
                    }
                }
            } else if !sess.partition_wrong_ids.is_empty() {
                sess.view_state = LearnViewState::RetryIntro;
                sess.selected = None;
                sess.used_idk = false;
                sess.ai_text = None;
                sess.ai_loading = false;
                sound_cue = Some(SoundCue::Tick);
            } else {
                sess.view_state = LearnViewState::RoundComplete;
                sess.review_ai_idx = None;
                sess.review_ai_text = None;
                sess.review_ai_loading = false;
                let is_last = sess.partition_index + 1 >= sess.partitions.len();
                if is_last {
                    let correct_cnt = sess
                        .card_stats
                        .values()
                        .filter(|s| s.was_correct_first_try)
                        .count() as i64;
                    finished_learn = Some((
                        sess.deck_id.clone(),
                        correct_cnt,
                        sess.all_cards.len() as i64,
                    ));
                }
                sound_cue = Some(if is_last {
                    SoundCue::Finish
                } else {
                    SoundCue::RoundComplete
                });
            }
        }

        if let Some((topic_id, score, total)) = finished_learn {
            let now_iso = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let payload = SaveExamSessionInput {
                id: None,
                topic_id: Some(topic_id),
                mode: "learn".into(),
                started_at: Some(serde_json::Value::String(now_iso.clone())),
                finished_at: Some(serde_json::Value::String(now_iso)),
                score,
                total,
                answers: None,
            };
            let _ = self
                .services
                .db
                .call_blocking(move |conn| save_exam_session(conn, &payload));
        }

        if let Some(cue) = sound_cue {
            self.sound.play(cue);
        }
        if let Some(q) = speak_next {
            self.speak_text(q, cx);
        }
        cx.notify();
    }

    pub fn looksfam_learn_start_retry(&mut self, cx: &mut Context<Self>) {
        self.services.tts.kill_all();
        let mut speak_next = None;

        if let LooksFamMode::Learn(ref mut sess) = self.looksfam.mode {
            let retry_cards: Vec<ParsedMcq> = sess
                .partitions
                .get(sess.partition_index)
                .map(|part| {
                    part.iter()
                        .filter(|c| sess.partition_wrong_ids.contains(&c.id))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            if retry_cards.is_empty() {
                sess.view_state = LearnViewState::RoundComplete;
            } else {
                sess.active_queue = retry_cards;
                sess.queue_index = 0;
                sess.in_retry_pass = true;
                sess.view_state = LearnViewState::Question;
                sess.selected = None;
                sess.used_idk = false;
                sess.ai_text = None;
                sess.ai_loading = false;
                sess.card_started_at = Instant::now();
                sess.slide_nonce += 1;
                sess.slide_dir = 1;
                if let Some(card) = sess.active_queue.first() {
                    sess.choice_order =
                        make_choice_order(card.choices.len(), sess.shuffle_choices);
                    if sess.tts_enabled {
                        speak_next = Some(format_rich_text(&card.question));
                    }
                }
            }
        }
        if let Some(q) = speak_next {
            self.speak_text(q, cx);
        }
        cx.notify();
    }

    pub fn looksfam_learn_continue_round(&mut self, restart_current: bool, cx: &mut Context<Self>) {
        self.services.tts.kill_all();
        let mut speak_next = None;

        if let LooksFamMode::Learn(ref mut sess) = self.looksfam.mode {
            let target_idx = if restart_current {
                sess.partition_index
            } else {
                sess.partition_index + 1
            };
            if target_idx >= sess.partitions.len() {
                // Study Again from partition 0
                sess.partition_index = 0;
                sess.card_stats.clear();
            } else {
                sess.partition_index = target_idx;
            }
            sess.active_queue = sess
                .partitions
                .get(sess.partition_index)
                .cloned()
                .unwrap_or_default();
            sess.queue_index = 0;
            sess.in_retry_pass = false;
            sess.view_state = LearnViewState::Question;
            sess.selected = None;
            sess.used_idk = false;
            sess.ai_text = None;
            sess.ai_loading = false;
            sess.partition_wrong_ids.clear();
            sess.partition_correct_ids.clear();
            sess.card_started_at = Instant::now();
            sess.slide_nonce += 1;
            sess.slide_dir = 1;
            if let Some(card) = sess.active_queue.first() {
                sess.choice_order = make_choice_order(card.choices.len(), sess.shuffle_choices);
                if sess.tts_enabled {
                    speak_next = Some(format_rich_text(&card.question));
                }
            }
        }
        if let Some(q) = speak_next {
            self.speak_text(q, cx);
        }
        cx.notify();
    }

    /// Requests AI explanation for the active feedback card in LearnMode (ONLY allowed post-answer!).
    pub fn looksfam_request_ai(&mut self, cx: &mut Context<Self>) {
        let req = match &mut self.looksfam.mode {
            LooksFamMode::Learn(sess) => {
                if sess.view_state != LearnViewState::Feedback || sess.ai_loading {
                    return;
                }
                let Some(card) = sess.active_queue.get(sess.queue_index) else {
                    return;
                };
                sess.ai_loading = true;
                sess.ai_text = None;
                ExplainQuestionPayload {
                    question: card.question.clone(),
                    choices: card.choices.clone(),
                    correct_answer_index: card.answer_index,
                }
            }
            _ => return,
        };
        cx.notify();

        let groq: GroqClient = self.services.groq.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let result = rt
                .spawn(async move { groq.explain_question(&req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let LooksFamMode::Learn(ref mut sess) = app.looksfam.mode {
                    sess.ai_loading = false;
                    match result {
                        Ok(resp) => {
                            if let Some(txt) = resp.text {
                                sess.ai_text = Some(txt);
                            } else {
                                let err = resp
                                    .detail
                                    .or(resp.error)
                                    .unwrap_or_else(|| "Unknown Groq error".into());
                                app.set_toast(format!("AI tutor: {err}"), true, cx);
                            }
                        }
                        Err(e) => app.set_toast(format!("AI tutor failed: {e}"), true, cx),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn looksfam_request_review_ai(&mut self, idx: usize, card: ParsedMcq, is_test: bool, cx: &mut Context<Self>) {
        if is_test {
            if let LooksFamMode::Test(ref mut sess) = self.looksfam.mode {
                if sess.review_ai_idx == Some(idx) && !sess.review_ai_loading {
                    sess.review_ai_idx = None;
                    sess.review_ai_text = None;
                    cx.notify();
                    return;
                }
                sess.review_ai_idx = Some(idx);
                sess.review_ai_text = None;
                sess.review_ai_loading = true;
            }
        } else if let LooksFamMode::Learn(ref mut sess) = self.looksfam.mode {
            if sess.review_ai_idx == Some(idx) && !sess.review_ai_loading {
                sess.review_ai_idx = None;
                sess.review_ai_text = None;
                cx.notify();
                return;
            }
            sess.review_ai_idx = Some(idx);
            sess.review_ai_text = None;
            sess.review_ai_loading = true;
        }
        cx.notify();

        let req = ExplainQuestionPayload {
            question: card.question,
            choices: card.choices,
            correct_answer_index: card.answer_index,
        };
        let groq: GroqClient = self.services.groq.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let result = rt
                .spawn(async move { groq.explain_question(&req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                let txt_res = match result {
                    Ok(resp) => resp.text.ok_or_else(|| {
                        resp.detail
                            .or(resp.error)
                            .unwrap_or_else(|| "Unknown Groq error".into())
                    }),
                    Err(e) => Err(format!("{e}")),
                };
                if is_test {
                    if let LooksFamMode::Test(ref mut sess) = app.looksfam.mode {
                        sess.review_ai_loading = false;
                        match txt_res {
                            Ok(t) => sess.review_ai_text = Some(t),
                            Err(e) => app.set_toast(format!("AI tutor: {e}"), true, cx),
                        }
                    }
                } else if let LooksFamMode::Learn(ref mut sess) = app.looksfam.mode {
                    sess.review_ai_loading = false;
                    match txt_res {
                        Ok(t) => sess.review_ai_text = Some(t),
                        Err(e) => app.set_toast(format!("AI tutor: {e}"), true, cx),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn looksfam_test_select(&mut self, q_idx: usize, disp_choice: usize, cx: &mut Context<Self>) {
        let mut cue = SoundCue::Flip;
        if let LooksFamMode::Test(ref mut sess) = self.looksfam.mode {
            if sess.submitted {
                return;
            }
            if sess.instant_checking && sess.answers.contains_key(&q_idx) {
                return;
            }
            let Some(card) = sess.cards.get(q_idx) else {
                return;
            };
            if disp_choice >= card.choices.len() {
                return;
            }
            sess.answers.insert(q_idx, disp_choice);
            sess.active_nav_idx = q_idx;
            if sess.instant_checking {
                let orig = sess
                    .choice_orders
                    .get(q_idx)
                    .and_then(|o| o.get(disp_choice))
                    .copied()
                    .unwrap_or(disp_choice);
                cue = if orig == card.answer_index {
                    SoundCue::Correct
                } else {
                    SoundCue::Wrong
                };
            }
        }
        self.sound.play(cue);
        cx.notify();
    }

    pub fn looksfam_test_submit(&mut self, cx: &mut Context<Self>) {
        let mut session_payload = None;
        let mut batch = Vec::new();
        let now_ms = chrono::Utc::now().timestamp_millis() as f64;
        let today = today_local_day();

        if let LooksFamMode::Test(ref mut sess) = self.looksfam.mode {
            if sess.submitted {
                return;
            }
            sess.submitted = true;
            sess.confirm_submit_open = false;
            sess.review_mode = false;
            sess.elapsed_secs_final = Some(sess.started_at.elapsed().as_secs());
            let mut correct = 0i64;
            for (i, card) in sess.cards.iter().enumerate() {
                if let Some(&disp_picked) = sess.answers.get(&i) {
                    let orig_picked = sess
                        .choice_orders
                        .get(i)
                        .and_then(|o| o.get(disp_picked))
                        .copied()
                        .unwrap_or(disp_picked);
                    let is_ok = orig_picked == card.answer_index;
                    if is_ok {
                        correct += 1;
                    }
                    batch.push(RecordCardResultInput {
                        card_id: card.id.clone(),
                        is_correct: is_ok,
                        last_reviewed: today.clone(),
                        mode: "test".into(),
                        response_ms: None,
                        answered_at: Some(now_ms),
                    });
                }
            }
            let total = sess.cards.len() as i64;
            let finished_ms_i64 = now_ms.round() as i64;
            let started_ms_i64 = finished_ms_i64
                .saturating_sub(sess.started_at.elapsed().as_millis() as i64);
            session_payload = Some(SaveExamSessionInput {
                id: Some(Uuid::new_v4().to_string()),
                topic_id: Some(sess.deck_id.clone()),
                mode: "test".into(),
                started_at: Some(serde_json::json!(started_ms_i64)),
                finished_at: Some(serde_json::json!(finished_ms_i64)),
                score: correct,
                total,
                answers: None,
            });
        }

        self.sound.play(SoundCue::Finish);
        let _ = self.services.db.call_blocking(move |conn| {
            if !batch.is_empty() {
                let _ = record_card_results_batch(conn, &batch);
            }
            if let Some(p) = session_payload {
                let _ = save_exam_session(conn, &p);
            }
            Ok(())
        });
        self.reload_library();
        cx.notify();
    }

    pub fn looksfam_handle_key(&mut self, key: &str, cx: &mut Context<Self>) {
        if key == "escape"
            && (self.looksfam.learn_modal_deck.is_some()
                || self.looksfam.test_modal_deck.is_some()
                || self.looksfam.bookmark_modal.is_some())
            {
                self.looksfam.learn_modal_deck = None;
                self.looksfam.test_modal_deck = None;
                self.looksfam.bookmark_modal = None;
                cx.notify();
                return;
            }
        match &self.looksfam.mode {
            LooksFamMode::Browser => {}
            LooksFamMode::Learn(sess) => {
                if sess.confirm_exit_open {
                    if key == "escape" {
                        if let LooksFamMode::Learn(ref mut s) = self.looksfam.mode {
                            s.confirm_exit_open = false;
                        }
                        cx.notify();
                    }
                    return;
                }
                match sess.view_state {
                    LearnViewState::Question => match key {
                        "1" | "a" => self.looksfam_submit_learn(Some(0), cx),
                        "2" | "b" => self.looksfam_submit_learn(Some(1), cx),
                        "3" | "c" => self.looksfam_submit_learn(Some(2), cx),
                        "4" | "d" => self.looksfam_submit_learn(Some(3), cx),
                        "escape" => {
                            if let LooksFamMode::Learn(ref mut s) = self.looksfam.mode {
                                s.confirm_exit_open = true;
                            }
                            cx.notify();
                        }
                        _ => {}
                    },
                    LearnViewState::RetryIntro => match key {
                        "space" | "enter" | "right" => self.looksfam_learn_start_retry(cx),
                        "escape" => {
                            if let LooksFamMode::Learn(ref mut s) = self.looksfam.mode {
                                s.confirm_exit_open = true;
                            }
                            cx.notify();
                        }
                        _ => {}
                    },
                    LearnViewState::Feedback => match key {
                        "space" | "enter" | "right" => self.looksfam_learn_next(cx),
                        "e" => self.looksfam_request_ai(cx),
                        "b" => {
                            if let Some(card) = sess.active_queue.get(sess.queue_index).cloned() {
                                self.toggle_bookmark(&card.id, cx);
                            }
                        }
                        "escape" => {
                            if let LooksFamMode::Learn(ref mut s) = self.looksfam.mode {
                                s.confirm_exit_open = true;
                            }
                            cx.notify();
                        }
                        _ => {}
                    },
                    LearnViewState::RoundComplete => match key {
                        "space" | "enter" => self.looksfam_learn_continue_round(false, cx),
                        "escape" => {
                            self.looksfam.mode = LooksFamMode::Browser;
                            self.reload_library();
                            cx.notify();
                        }
                        _ => {}
                    },
                }
            }
            LooksFamMode::Test(sess) => {
                if sess.confirm_submit_open {
                    if key == "escape" {
                        if let LooksFamMode::Test(ref mut s) = self.looksfam.mode {
                            s.confirm_submit_open = false;
                        }
                        cx.notify();
                    }
                    return;
                }
                if sess.confirm_exit_open {
                    if key == "escape" {
                        if let LooksFamMode::Test(ref mut s) = self.looksfam.mode {
                            s.confirm_exit_open = false;
                        }
                        cx.notify();
                    }
                    return;
                }
                if key == "escape" {
                    if sess.submitted {
                        self.looksfam.mode = LooksFamMode::Browser;
                        cx.notify();
                    } else if let LooksFamMode::Test(ref mut s) = self.looksfam.mode {
                        s.confirm_exit_open = true;
                        cx.notify();
                    }
                } else if !sess.submitted {
                    let cur = sess.active_nav_idx;
                    match key {
                        "1" => self.looksfam_test_select(cur, 0, cx),
                        "2" => self.looksfam_test_select(cur, 1, cx),
                        "3" => self.looksfam_test_select(cur, 2, cx),
                        "4" => self.looksfam_test_select(cur, 3, cx),
                        _ => {}
                    }
                }
            }
        }
    }

    pub fn render_looksfam(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match &self.looksfam.mode {
            LooksFamMode::Browser => self.render_looksfam_browser(window, cx),
            LooksFamMode::Learn(_) => self.render_looksfam_learn(cx),
            LooksFamMode::Test(_) => self.render_looksfam_test(cx),
        }
    }

    fn render_looksfam_deck_card(
        &self,
        deck: &DeckItem,
        idx: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let d_id_learn = deck.id.clone();
        let d_name_learn = deck.name.clone();
        let d_count_learn = deck.card_count;
        let d_id_test = deck.id.clone();
        let d_name_test = deck.name.clone();
        let d_count_test = deck.card_count;
        let d_id_edit = deck.id.clone();
        let d_id_fav = deck.id.clone();
        let d_id_del = deck.id.clone();
        let d_name_del = deck.name.clone();
        let d_id_pdf = deck.id.clone();
        let d_name_pdf = deck.name.clone();
        let d_id_bm = deck.id.clone();
        let d_name_bm = deck.name.clone();

        let is_tos_virtual = deck.id.starts_with("tos:");
        let is_delete_armed =
            !is_tos_virtual && self.looksfam.armed_delete_deck_id.as_deref() == Some(deck.id.as_str());
        let mastery_pct = (deck.mastery.clamp(0.0, 1.0) * 100.0).round() as u32;
        let deck_type_tag = if deck.types.len() > 1 {
            "MIX"
        } else if deck.has_mcq() {
            "MCQ"
        } else {
            "FC"
        };
        let created_label = format_created_date(deck.created_at);

        let mut tags_row = div().flex().flex_wrap().items_center().gap(px(6.0)).child(
            div()
                .px(px(7.0))
                .py(px(1.5))
                .rounded(px(4.0))
                .border_1()
                .border_color(c(BORDER_DEFAULT))
                .text_size(px(10.0))
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(c(TEXT_MUTED))
                .child(deck_type_tag),
        );
        for tag in deck.tags.iter().take(4) {
            tags_row = tags_row.child(
                div()
                    .px(px(7.0))
                    .py(px(1.5))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(c(BORDER_DEFAULT))
                    .text_size(px(10.0))
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(TEXT_MUTED))
                    .child(tag.to_uppercase()),
            );
        }
        tags_row = tags_row.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .text_size(px(11.0))
                .text_color(c(TEXT_MUTED))
                .child(icon("folder", 11.0, c(TEXT_MUTED)))
                .child(deck.folder_name.clone()),
        );

        let top_row = div()
            .flex()
            .items_start()
            .justify_between()
            .gap(px(14.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .min_w_0()
                            .child(subject_badge(&deck.subject_code))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xl()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(deck.name.to_uppercase()),
                            ),
                    )
                    .child(tags_row),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(5.0))
                    .flex_shrink_0()
                    .when(!is_tos_virtual, |d| {
                        d.child(icon_button(
                            ("lf-fav-btn", idx),
                            if deck.is_favorite {
                                "star-filled"
                            } else {
                                "star"
                            },
                            deck.is_favorite,
                            c(ACCENT),
                            cx.listener(move |this, _, _, cx| {
                                let id = d_id_fav.clone();
                                let _ = this
                                    .services
                                    .db
                                    .call_blocking(move |conn| toggle_favorite(conn, &id));
                                this.reload_library();
                                cx.notify();
                            }),
                        ))
                    })
                    .child(
                        div()
                            .px(px(7.0))
                            .py(px(1.5))
                            .rounded(px(4.0))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .text_size(px(10.0))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_SECONDARY))
                            .whitespace_nowrap()
                            .child(format!("{} ITEMS", deck.card_count)),
                    )
                    .when(is_tos_virtual, |d| {
                        d.child(
                            div()
                                .text_size(px(10.0))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(ACCENT))
                                .child("PRC TOS"),
                        )
                    })
                    .when(!is_tos_virtual && !created_label.is_empty(), |this| {
                        this.child(
                            div()
                                .text_size(px(10.0))
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_MUTED))
                                .child(created_label),
                        )
                    }),
            );

        // Full Electron bottom bar: Mastery + wide green track + % | divider | Learn, Test, Bookmarks, Print/PDF, Edit, Delete
        let mut actions = div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .flex_shrink_0()
            .child(lab_button(
                ("lf-learn", idx),
                "Learn",
                Some("play"),
                BtnVariant::DeckAction,
                cx.listener(move |this, _, _, cx| {
                    this.looksfam_open_learn_modal(
                        d_id_learn.clone(),
                        d_name_learn.clone(),
                        d_count_learn,
                        cx,
                    );
                }),
            ))
            .child(lab_button(
                ("lf-test", idx),
                "Test",
                Some("trophy"),
                BtnVariant::DeckAction,
                cx.listener(move |this, _, _, cx| {
                    this.looksfam_open_test_modal(
                        d_id_test.clone(),
                        d_name_test.clone(),
                        d_count_test,
                        cx,
                    );
                }),
            ));

        if deck.bookmark_count > 0 {
            let bm_label = if deck.bookmark_count > 9 {
                "9+".to_string()
            } else {
                deck.bookmark_count.to_string()
            };
            actions = actions.child(
                div()
                    .id(("lf-bm-badge", idx))
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(32.0))
                    .rounded(px(7.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(c(BORDER_ACCENT))
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(ACCENT)).bg(c(ACCENT_TINT)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.looksfam_open_bookmark_modal(
                            d_id_bm.clone(),
                            d_name_bm.clone(),
                            cx,
                        );
                    }))
                    .child(icon("bookmark-filled", 14.0, c(ACCENT)))
                    .child(
                        div()
                            .absolute()
                            .top(px(-5.0))
                            .right(px(-5.0))
                            .min_w(px(16.0))
                            .h(px(16.0))
                            .px(px(3.0))
                            .rounded_full()
                            .bg(c(ACCENT))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(9.0))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_ON_LIGHT))
                            .child(bm_label),
                    ),
            );
        }

        actions = actions.child(icon_button(
            ("lf-print", idx),
            "scroll-text",
            false,
            c(ACCENT),
            cx.listener(move |this, _, _, cx| {
                this.export_deck_pdf(&d_id_pdf, &d_name_pdf, cx);
            }),
        ));

        if !is_tos_virtual {
            actions = actions
                .child(icon_button(
                    ("lf-edit", idx),
                    "edit",
                    false,
                    c(ACCENT),
                    cx.listener(move |this, _, window, cx| {
                        this.looksfam.armed_delete_deck_id = None;
                        this.editor_load_deck(&d_id_edit, window, cx);
                        this.switch_nav(NavTab::Editor, cx);
                    }),
                ))
                .child(if is_delete_armed {
                    lab_button(
                        ("lf-del-confirm", idx),
                        "Confirm",
                        Some("trash"),
                        BtnVariant::Danger,
                        cx.listener(move |this, _, _, cx| {
                            let id = d_id_del.clone();
                            let res = this
                                .services
                                .db
                                .call_blocking(move |conn| delete_topic(conn, &id));
                            this.looksfam.armed_delete_deck_id = None;
                            match res {
                                Ok(()) => {
                                    this.reload_library();
                                    this.set_toast(
                                        format!("Deleted deck \"{d_name_del}\""),
                                        false,
                                        cx,
                                    );
                                }
                                Err(e) => {
                                    this.set_toast(format!("Delete failed: {e}"), true, cx);
                                }
                            }
                        }),
                    )
                    .into_any_element()
                } else {
                    div()
                        .id(("lf-del-arm", idx))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(32.0))
                        .rounded(px(7.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .cursor_pointer()
                        .hover(|s| s.border_color(c(DANGER_BORDER)).bg(c(DANGER_TINT)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.looksfam.armed_delete_deck_id = Some(d_id_del.clone());
                            cx.notify();
                        }))
                        .child(icon("trash", 14.0, c(TEXT_MUTED)))
                        .into_any_element()
                });
        }

        let bottom_row = div()
            .w_full()
            .pt(px(8.0))
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(
                div()
                    .text_size(px(10.5))
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(TEXT_MUTED))
                    .flex_shrink_0()
                    .child("MASTERY"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(60.0))
                    .h(px(4.5))
                    .rounded_full()
                    .bg(c(BG_BUTTON_DARK))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(relative(deck.mastery.clamp(0.0, 1.0) as f32))
                            .rounded_full()
                            .bg(c(ACCENT)),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(ACCENT))
                    .flex_shrink_0()
                    .child(format!("{mastery_pct}%")),
            )
            .child(div().w(px(1.0)).h(px(18.0)).bg(c(BORDER_DEFAULT)).flex_shrink_0())
            .child(actions);

        let desc_line = if deck.description.trim().is_empty() {
            div().h(px(14.0))
        } else {
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_xs()
                .font_family(FONT_MONO)
                .text_color(c(TEXT_MUTED))
                .child(deck.description.trim().to_uppercase())
        };

        let body = div()
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(10.0))
            .child(top_row)
            .child(desc_line)
            .child(bottom_row);

        // Uniform row wrapper for GPUI uniform_list virtualization (224px with 4px top hover cushion!)
        let drag_deck = DragDeck {
            topic_id: deck.id.clone(),
            name: deck.name.clone(),
        };
        div()
            .id(("lf-deck-drag", idx))
            .w_full()
            .h(px(224.0))
            .px(px(28.0))
            .pb(px(18.0))
            .when(!deck.id.starts_with("tos:"), |el| {
                el.on_drag(drag_deck, |drag, _, _, cx| {
                    let lbl = drag.name.clone();
                    cx.new(|_| crate::folder_panel::DragDeckPreview { label: lbl })
                })
            })
            .child(stacked_deck_card(("lf-deck-card", idx), body))
            .into_any_element()
    }

    fn build_virtual_tos_decks(&self) -> Vec<DeckItem> {
        let mut out = Vec::with_capacity(200);
        for sub in all_tos_subtopics() {
            let stat = self.looksfam.tos_stats.get(&sub.id);
            let card_count = stat.map(|s| s.card_count).unwrap_or(0);
            let mastery = stat.map(|s| s.mastery / 100.0).unwrap_or(0.0);
            let bookmark_count = stat.map(|s| s.bookmark_count).unwrap_or(0);
            let parent_code = sub
                .parent_topic_name
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string();
            out.push(DeckItem {
                id: format!("tos:{}", sub.id),
                name: sub.name.to_uppercase(),
                subject: sub.subject.to_string(),
                subject_code: sub.subject.to_string(),
                description: format!("{} · PRC BOARD EXAM SYLLABUS", sub.parent_topic_name),
                folder_id: Some(sub.parent_topic_id.to_string()),
                folder_name: sub.parent_topic_id.to_string(),
                tags: vec!["SYLLABUS".into(), sub.code.clone(), parent_code],
                card_count,
                types: vec!["mcq".into()],
                is_favorite: false,
                mastery,
                bookmark_count,
                created_at: None,
            });
        }
        out
    }

    fn render_looksfam_tos_sidebar(
        &self,
        total_tos_count: usize,
        visible_count: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        if self.folder_panel_collapsed {
            return div()
                .w(px(44.0))
                .h_full()
                .flex_shrink_0()
                .bg(c(BG_SIDEBAR))
                .border_l_1()
                .border_color(c(BORDER_SUBTLE))
                .py(px(14.0))
                .flex()
                .flex_col()
                .items_center()
                .child(icon_button(
                    "tos-sidebar-expand",
                    "panel-right",
                    false,
                    c(ACCENT),
                    cx.listener(|this, _, _, cx| {
                        this.folder_panel_collapsed = false;
                        cx.notify();
                    }),
                ));
        }

        let active_filter = self.looksfam.tos_filter.as_deref();
        let mut tree = div()
            .flex_1()
            .w_full()
            .min_h_0()
            .overflow_y_scrollbar()
            .px(px(10.0))
            .py(px(8.0))
            .flex()
            .flex_col()
            .gap(px(3.0));

        // All node
        let all_active = active_filter.is_none();
        tree = tree.child(
            div()
                .id("tos-tree-all")
                .relative()
                .w_full()
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(7.0))
                .bg(if all_active {
                    c(ACCENT_TINT)
                } else {
                    rgba(0x000000_00).into()
                })
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .hover(|s| s.bg(c(BG_SURFACE_ALT)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.looksfam.tos_filter = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(icon(
                            "layout-grid",
                            14.0,
                            if all_active { c(ACCENT) } else { c(TEXT_MUTED) },
                        ))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if all_active { c(ACCENT) } else { c(TEXT_PRIMARY) })
                                .child("All"),
                        ),
                )
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(c(BG_BUTTON_DARK))
                        .text_size(px(10.5))
                        .font_family(FONT_MONO)
                        .text_color(if all_active { c(ACCENT) } else { c(TEXT_MUTED) })
                        .child(total_tos_count.to_string()),
                ),
        );

        for subj in TOS_DATA {
            let subj_key = format!("SUBJ:{}", subj.code);
            let subj_sub_count: usize = subj.topics.iter().map(|t| t.subtopics.len()).sum();
            let is_collapsed = self.looksfam.collapsed_tos_subjects.contains(subj.code);
            let is_subj_active = active_filter == Some(subj_key.as_str());
            let sc_toggle = subj.code.to_string();
            let sk_click = subj_key.clone();

            tree = tree.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        div()
                            .id(SharedString::from(format!("tos-subj-chev-{}", subj.code)))
                            .size(px(22.0))
                            .rounded(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(c(BG_SURFACE_ALT)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.looksfam.collapsed_tos_subjects.remove(&sc_toggle) {
                                    this.looksfam.collapsed_tos_subjects.insert(sc_toggle.clone());
                                }
                                cx.notify();
                            }))
                            .child(icon(
                                if is_collapsed {
                                    "chevron-right"
                                } else {
                                    "chevron-down"
                                },
                                13.0,
                                c(TEXT_MUTED),
                            )),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("tos-subj-row-{}", subj.code)))
                            .flex_1()
                            .min_w_0()
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(7.0))
                            .bg(if is_subj_active {
                                c(ACCENT_TINT)
                            } else {
                                rgba(0x000000_00).into()
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(BG_SURFACE_ALT)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.looksfam.tos_filter = Some(sk_click.clone());
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(7.0))
                                    .min_w_0()
                                    .child(icon(
                                        "folder",
                                        13.0,
                                        if is_subj_active {
                                            c(ACCENT)
                                        } else {
                                            c(TEXT_MUTED)
                                        },
                                    ))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if is_subj_active {
                                                c(ACCENT)
                                            } else {
                                                c(TEXT_PRIMARY)
                                            })
                                            .child(subj.code),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child(subj_sub_count.to_string()),
                            ),
                    ),
            );

            if !is_collapsed {
                for topic in subj.topics {
                    let topic_key = format!("TOPIC:{}", topic.id);
                    let is_t_active = active_filter == Some(topic_key.as_str());
                    let tk_click = topic_key.clone();
                    tree = tree.child(
                        div()
                            .id(SharedString::from(format!("tos-topic-row-{}", topic.id)))
                            .w_full()
                            .pl(px(26.0))
                            .pr(px(8.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(if is_t_active {
                                c(ACCENT_TINT)
                            } else {
                                rgba(0x000000_00).into()
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(c(BG_SURFACE_ALT)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.looksfam.tos_filter = Some(tk_click.clone());
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .min_w_0()
                                    .child(icon(
                                        "book-open",
                                        12.0,
                                        if is_t_active { c(ACCENT) } else { c(TEXT_MUTED) },
                                    ))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_xs()
                                            .text_color(if is_t_active {
                                                c(ACCENT)
                                            } else {
                                                c(TEXT_SECONDARY)
                                            })
                                            .child(topic.name),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child(topic.subtopics.len().to_string()),
                            ),
                    );
                }
            }
        }

        div()
            .w(px(244.0))
            .h_full()
            .flex_shrink_0()
            .bg(c(BG_SIDEBAR))
            .border_l_1()
            .border_color(c(BORDER_SUBTLE))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(14.0))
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
                            .gap(px(7.0))
                            .child(icon("book-open", 14.0, c(ACCENT)))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("TOS TOPICS"),
                            ),
                    )
                    .child(icon_button(
                        "tos-sidebar-collapse",
                        "panel-right",
                        false,
                        c(ACCENT),
                        cx.listener(|this, _, _, cx| {
                            this.folder_panel_collapsed = true;
                            cx.notify();
                        }),
                    )),
            )
            .child(tree)
            .child(
                div()
                    .px(px(14.0))
                    .py(px(10.0))
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .text_size(px(11.0))
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child(format!("Showing {visible_count} of {total_tos_count} topics")),
            )
    }

    fn render_looksfam_browser(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let query = self.looksfam.search_input.read(cx).value().to_lowercase();
        let subj_filter = self.looksfam.subject_filter.clone();
        let folder_filter = self.looksfam.folder_filter.clone();
        let fav_only = self.looksfam.favorites_only;
        let filter_type = self.looksfam.filter_type;
        let filter_tags = self.looksfam.filter_tags.clone();
        let sort_by = self.looksfam.sort_by;
        let sort_desc = self.looksfam.sort_desc;

        let view_mode = self.looksfam.view_mode;
        let tos_filter = self.looksfam.tos_filter.clone();
        let all_mcq_decks: Vec<_> = self.decks.iter().filter(|d| d.has_mcq()).cloned().collect();
        let all_tos_decks: Vec<_> = if view_mode == LooksFamViewMode::TosTopics {
            self.build_virtual_tos_decks()
        } else {
            Vec::new()
        };

        // Collect all unique tags from configured Source Tags + MCQ decks for Advanced Filters
        let mut available_tags: BTreeSet<String> = self
            .config
            .source_tags
            .iter()
            .cloned()
            .collect();
        for d in &all_mcq_decks {
            for t in &d.tags {
                available_tags.insert(t.clone());
            }
        }

        let mut filtered: Vec<_> = if view_mode == LooksFamViewMode::TosTopics {
            all_tos_decks
                .iter()
                .filter(|d| {
                    if let Some(ref sf) = subj_filter {
                        if &d.subject_code != sf {
                            return false;
                        }
                    }
                    if let Some(ref tf) = tos_filter {
                        if let Some(sc) = tf.strip_prefix("SUBJ:") {
                            if d.subject_code != sc {
                                return false;
                            }
                        } else if let Some(tid) = tf.strip_prefix("TOPIC:") {
                            if d.folder_name != tid {
                                return false;
                            }
                        }
                    }
                    if !query.is_empty() {
                        let hay = format!(
                            "{} {} {} {}",
                            d.name,
                            d.subject_code,
                            d.description,
                            d.tags.join(" ")
                        )
                        .to_lowercase();
                        if !hay.contains(&query) {
                            return false;
                        }
                    }
                    true
                })
                .cloned()
                .collect()
        } else {
            all_mcq_decks
                .iter()
                .filter(|d| {
                    if fav_only && !d.is_favorite {
                        return false;
                    }
                    if let Some(ref sf) = subj_filter {
                        if &d.subject_code != sf {
                            return false;
                        }
                    }
                    if let Some(ref ff) = folder_filter {
                        if !deck_matches_folder(d, ff, &self.folders) {
                            return false;
                        }
                    }
                    match filter_type {
                        DeckTypeFilter::All => {}
                        DeckTypeFilter::Mcq => {
                            if d.types.len() > 1 {
                                return false;
                            }
                        }
                        DeckTypeFilter::Mixed => {
                            if d.types.len() <= 1 {
                                return false;
                            }
                        }
                    }
                    if !filter_tags.is_empty()
                        && !filter_tags
                            .iter()
                            .any(|ft| d.tags.iter().any(|t| t.eq_ignore_ascii_case(ft)))
                    {
                        return false;
                    }
                    if !query.is_empty() {
                        let hay = format!(
                            "{} {} {} {} {}",
                            d.name,
                            d.subject,
                            d.description,
                            d.folder_name,
                            d.tags.join(" ")
                        )
                        .to_lowercase();
                        if !hay.contains(&query) {
                            return false;
                        }
                    }
                    true
                })
                .cloned()
                .collect()
        };

        if view_mode == LooksFamViewMode::CustomDecks {
            filtered.sort_by(|a, b| {
                let ord = match sort_by {
                    DeckSortBy::Date => a.created_at.unwrap_or(0).cmp(&b.created_at.unwrap_or(0)),
                    DeckSortBy::Title => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    DeckSortBy::Mastery => a
                        .mastery
                        .partial_cmp(&b.mastery)
                        .unwrap_or(std::cmp::Ordering::Equal),
                };
                if sort_desc { ord.reverse() } else { ord }
            });
        }

        let active_adv_count = usize::from(filter_type != DeckTypeFilter::All) + filter_tags.len();

        // Exact Electron subject filter pills
        let mut subject_pills = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .p(px(4.0))
            .rounded(px(9.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(c(BORDER_SUBTLE));
        let mut subject_codes = vec!["All".to_string()];
        subject_codes.extend(self.config.active_subjects());
        for (si, code) in subject_codes.into_iter().enumerate() {
            let is_active = if code == "All" {
                subj_filter.is_none()
            } else {
                subj_filter.as_deref() == Some(code.as_str())
            };
            let display_label = if code == "All" {
                "All".to_string()
            } else {
                self.config.subject_label(&code)
            };
            let color_rgb = if code == "All" {
                None
            } else {
                Some(self.config.subject_color_rgb(&code))
            };
            let code_owned = code.clone();
            subject_pills = subject_pills.child(subject_filter_pill(
                ("lf-subj", si),
                &code,
                display_label,
                color_rgb,
                is_active,
                cx.listener(move |this, _, _, cx| {
                    this.looksfam.subject_filter = if code_owned == "All" {
                        None
                    } else {
                        Some(code_owned.clone())
                    };
                    cx.notify();
                }),
            ));
        }

        // Legend strip matching Electron Screenshot 4
        // Compact 2-row command bar (removed non-interactive static legend strip)

        // Advanced Filters collapsible panel
        let adv_panel = if self.looksfam.show_advanced_filters {
            let mut tag_chips = div().flex().flex_wrap().gap(px(6.0));
            for (ti, tag) in available_tags.iter().enumerate() {
                let on = filter_tags.contains(tag);
                let tag_owned = tag.clone();
                tag_chips = tag_chips.child(
                    div()
                        .id(("lf-adv-tag", ti))
                        .px(px(8.0))
                        .py(px(3.5))
                        .rounded(px(6.0))
                        .bg(if on { c(ACCENT_TINT) } else { c(BG_BUTTON_DARK) })
                        .border_1()
                        .border_color(if on { c(ACCENT) } else { c(BORDER_DEFAULT) })
                        .cursor_pointer()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(if on { c(ACCENT) } else { c(TEXT_MUTED) })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.looksfam.filter_tags.remove(&tag_owned) {
                                this.looksfam.filter_tags.insert(tag_owned.clone());
                            }
                            cx.notify();
                        }))
                        .child(tag.to_uppercase()),
                );
            }

            Some(
                div()
                    .w_full()
                    .p(px(14.0))
                    .rounded(px(10.0))
                    .bg(c(BG_SURFACE_ALT))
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
                            .flex_wrap()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child("SORT:"),
                                    )
                                    .child(lab_button(
                                        "lf-sort-date",
                                        "Date",
                                        None,
                                        if sort_by == DeckSortBy::Date {
                                            BtnVariant::Primary
                                        } else {
                                            BtnVariant::Secondary
                                        },
                                        cx.listener(|this, _, _, cx| {
                                            this.looksfam.sort_by = DeckSortBy::Date;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(lab_button(
                                        "lf-sort-title",
                                        "Title",
                                        None,
                                        if sort_by == DeckSortBy::Title {
                                            BtnVariant::Primary
                                        } else {
                                            BtnVariant::Secondary
                                        },
                                        cx.listener(|this, _, _, cx| {
                                            this.looksfam.sort_by = DeckSortBy::Title;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(lab_button(
                                        "lf-sort-mastery",
                                        "Mastery",
                                        None,
                                        if sort_by == DeckSortBy::Mastery {
                                            BtnVariant::Primary
                                        } else {
                                            BtnVariant::Secondary
                                        },
                                        cx.listener(|this, _, _, cx| {
                                            this.looksfam.sort_by = DeckSortBy::Mastery;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(lab_button(
                                        "lf-sort-dir",
                                        if sort_desc { "Desc ↓" } else { "Asc ↑" },
                                        None,
                                        BtnVariant::Secondary,
                                        cx.listener(|this, _, _, cx| {
                                            this.looksfam.sort_desc = !this.looksfam.sort_desc;
                                            cx.notify();
                                        }),
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child("TYPE:"),
                                    )
                                    .child(lab_button(
                                        "lf-type-all",
                                        "All",
                                        None,
                                        if filter_type == DeckTypeFilter::All {
                                            BtnVariant::Primary
                                        } else {
                                            BtnVariant::Secondary
                                        },
                                        cx.listener(|this, _, _, cx| {
                                            this.looksfam.filter_type = DeckTypeFilter::All;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(lab_button(
                                        "lf-type-mcq",
                                        "MCQ Only",
                                        None,
                                        if filter_type == DeckTypeFilter::Mcq {
                                            BtnVariant::Primary
                                        } else {
                                            BtnVariant::Secondary
                                        },
                                        cx.listener(|this, _, _, cx| {
                                            this.looksfam.filter_type = DeckTypeFilter::Mcq;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(lab_button(
                                        "lf-type-mix",
                                        "Mixed",
                                        None,
                                        if filter_type == DeckTypeFilter::Mixed {
                                            BtnVariant::Primary
                                        } else {
                                            BtnVariant::Secondary
                                        },
                                        cx.listener(|this, _, _, cx| {
                                            this.looksfam.filter_type = DeckTypeFilter::Mixed;
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child("TAGS:"),
                            )
                            .child(tag_chips),
                    ),
            )
        } else {
            None
        };

        let mut header = div()
            .w_full()
            .px(px(28.0))
            .pt(px(20.0))
            .pb(px(14.0))
            .border_b_1()
            .border_color(c(BORDER_SUBTLE))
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
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(icon("brain", 24.0, c(ACCENT)))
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
                                                    .child("LooksFam"),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(c(TEXT_MUTED))
                                                    .child(if view_mode == LooksFamViewMode::TosTopics {
                                                        format!(
                                                            "{} PRC ToS syllabus subtopics ready for Learn or Test",
                                                            filtered.len()
                                                        )
                                                    } else {
                                                        format!(
                                                            "{} MCQ decks ready for Learn or Test mode",
                                                            filtered.len()
                                                        )
                                                    }),
                                            ),
                                    ),
                            )
                            // Electron CUSTOM DECKS | TOS TOPICS segmented view switcher
                            .child(
                                div()
                                    .p(px(3.0))
                                    .rounded(px(9.0))
                                    .bg(c(BG_BUTTON_DARK))
                                    .border_1()
                                    .border_color(c(BORDER_DEFAULT))
                                    .flex()
                                    .items_center()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .id("lf-mode-custom")
                                            .px(px(10.0))
                                            .py(px(5.0))
                                            .rounded(px(6.0))
                                            .bg(if view_mode == LooksFamViewMode::CustomDecks {
                                                c(ACCENT_TINT)
                                            } else {
                                                rgba(0x000000_00).into()
                                            })
                                            .border_1()
                                            .border_color(if view_mode == LooksFamViewMode::CustomDecks {
                                                c(BORDER_ACCENT)
                                            } else {
                                                rgba(0x000000_00).into()
                                            })
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .text_size(px(13.0))
                                            .font_family(crate::theme::font_ui())
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(if view_mode == LooksFamViewMode::CustomDecks {
                                                c(ACCENT)
                                            } else {
                                                c(TEXT_MUTED)
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.looksfam.view_mode = LooksFamViewMode::CustomDecks;
                                                cx.notify();
                                            }))
                                            .child(icon(
                                                "folder",
                                                12.0,
                                                if view_mode == LooksFamViewMode::CustomDecks {
                                                    c(ACCENT)
                                                } else {
                                                    c(TEXT_MUTED)
                                                },
                                            ))
                                            .child("CUSTOM DECKS"),
                                    )
                                    .child(
                                        div()
                                            .id("lf-mode-tos")
                                            .px(px(10.0))
                                            .py(px(5.0))
                                            .rounded(px(6.0))
                                            .bg(if view_mode == LooksFamViewMode::TosTopics {
                                                c(ACCENT_TINT)
                                            } else {
                                                rgba(0x000000_00).into()
                                            })
                                            .border_1()
                                            .border_color(if view_mode == LooksFamViewMode::TosTopics {
                                                c(BORDER_ACCENT)
                                            } else {
                                                rgba(0x000000_00).into()
                                            })
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .text_size(px(13.0))
                                            .font_family(crate::theme::font_ui())
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(if view_mode == LooksFamViewMode::TosTopics {
                                                c(ACCENT)
                                            } else {
                                                c(TEXT_MUTED)
                                            })
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.looksfam.view_mode = LooksFamViewMode::TosTopics;
                                                cx.notify();
                                            }))
                                            .child(icon(
                                                "book-open",
                                                12.0,
                                                if view_mode == LooksFamViewMode::TosTopics {
                                                    c(ACCENT)
                                                } else {
                                                    c(TEXT_MUTED)
                                                },
                                            ))
                                            .child("TOS TOPICS"),
                                    ),
                            ),
                    )
                    .child(lab_button(
                        "lf-new-deck",
                        "Add MCQ deck",
                        Some("plus"),
                        BtnVariant::SolidAccent,
                        cx.listener(|this, _, window, cx| {
                            this.editor_reset_new(window, cx);
                            this.switch_nav(NavTab::Editor, cx);
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .flex_wrap()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(240.0))
                            .child(Input::new(&self.looksfam.search_input)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .flex_wrap()
                            .child(lab_button(
                                "lf-adv-toggle",
                                if active_adv_count > 0 {
                                    format!("Filters ({active_adv_count})")
                                } else {
                                    "Filters".into()
                                },
                                Some("sliders"),
                                if self.looksfam.show_advanced_filters || active_adv_count > 0 {
                                    BtnVariant::Primary
                                } else {
                                    BtnVariant::Secondary
                                },
                                cx.listener(|this, _, _, cx| {
                                    this.looksfam.show_advanced_filters =
                                        !this.looksfam.show_advanced_filters;
                                    cx.notify();
                                }),
                            ))
                            .child(icon_button(
                                "lf-fav-filter",
                                if fav_only { "star-filled" } else { "star" },
                                fav_only,
                                c(ACCENT),
                                cx.listener(|this, _, _, cx| {
                                    this.looksfam.favorites_only = !this.looksfam.favorites_only;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .justify_center()
                            .child(subject_pills),
                    ),
            );

        if let Some(ap) = adv_panel {
            header = header.child(ap);
        }

        // Virtualized single-column list via GPUI uniform_list (renders ONLY visible cards -> 60+ FPS!)
        let list_count = filtered.len();
        let list_body: AnyElement = if filtered.is_empty() {
            div()
                .flex_1()
                .w_full()
                .py(px(64.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .child(icon("search", 28.0, c(TEXT_MUTED)))
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_SECONDARY))
                        .child("No decks match your current filter"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(c(TEXT_MUTED))
                        .child("Try selecting All folders or clearing filters."),
                )
                .into_any_element()
        } else {
            let decks_for_list = filtered;
            div()
                .flex_1()
                .w_full()
                .min_h_0()
                .pt(px(18.0))
                .child(
                    uniform_list(
                        "lf-virtual-deck-list",
                        list_count,
                        cx.processor(
                            move |this, range: Range<usize>, _window, cx| -> Vec<AnyElement> {
                                range
                                    .filter_map(|ix| {
                                        decks_for_list
                                            .get(ix)
                                            .map(|deck| this.render_looksfam_deck_card(deck, ix, cx))
                                    })
                                    .collect()
                            },
                        ),
                    )
                    .size_full()
                    .track_scroll(&self.looksfam.list_scroll_handle),
                )
                .into_any_element()
        };

        let folder_panel: AnyElement = if view_mode == LooksFamViewMode::TosTopics {
            self.render_looksfam_tos_sidebar(all_tos_decks.len(), list_count, cx)
                .into_any_element()
        } else {
            self.render_folder_panel(
                &all_mcq_decks,
                list_count,
                self.looksfam.folder_filter.as_deref(),
                |app, next_folder, cx| {
                    app.looksfam.folder_filter = next_folder;
                    app.looksfam.armed_delete_deck_id = None;
                    cx.notify();
                },
                cx,
            )
            .into_any_element()
        };

        let mut root = div()
            .relative()
            .flex()
            .flex_row()
            .size_full()
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(header)
                    .child(list_body),
            )
            .child(folder_panel);

        if let Some(modal) = self.render_learn_settings_modal(cx) {
            root = root.child(modal);
        }
        if let Some(modal) = self.render_test_settings_modal(cx) {
            root = root.child(modal);
        }
        if let Some(modal) = self.render_bookmark_modal(cx) {
            root = root.child(modal);
        }

        root.into_any_element()
    }

    fn render_learn_settings_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (deck_id, deck_name, card_count) = self.looksfam.learn_modal_deck.clone()?;
        let s = self.looksfam.learn_settings.clone();

        let mut body = div().p(px(20.0)).flex().flex_col().gap(px(16.0));

        // Item count selector (when deck > 20 items, exact LearnSettingsModal.tsx parity)
        if card_count > 20 {
            let mut opts: Vec<Option<usize>> = vec![None];
            for n in [20usize, 50, 100] {
                if (n as i64) < card_count {
                    opts.push(Some(n));
                }
            }
            let mut row = div().flex().items_center().gap(px(8.0));
            for (oi, opt) in opts.into_iter().enumerate() {
                let active = s.item_count == opt;
                let lbl = opt.map(|n| n.to_string()).unwrap_or_else(|| "All".into());
                row = row.child(div().flex_1().child(lab_button(
                    ("lm-cnt", oi),
                    lbl,
                    None,
                    if active {
                        BtnVariant::Primary
                    } else {
                        BtnVariant::Secondary
                    },
                    cx.listener(move |this, _, _, cx| {
                        this.looksfam.learn_settings.item_count = opt;
                        cx.notify();
                    }),
                )));
            }
            row = row.child(
                div()
                    .w(px(84.0))
                    .child(Input::new(&self.looksfam.learn_custom_count_input)),
            );
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!("NUMBER OF ITEMS (MAX {card_count})")),
                    )
                    .child(row),
            );
        }

        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child("MODIFIERS"),
                )
                .child(toggle_switch_row(
                    "lm-shuf-q",
                    "Shuffle Questions",
                    "shuffle",
                    s.shuffle_questions,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam.learn_settings.shuffle_questions =
                            !this.looksfam.learn_settings.shuffle_questions;
                        cx.notify();
                    }),
                ))
                .child(toggle_switch_row(
                    "lm-shuf-c",
                    "Shuffle Choices",
                    "shuffle",
                    s.shuffle_choices,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam.learn_settings.shuffle_choices =
                            !this.looksfam.learn_settings.shuffle_choices;
                        cx.notify();
                    }),
                ))
                .child(toggle_switch_row(
                    "lm-bm",
                    "Bookmarked Only",
                    "bookmark",
                    s.bookmarked_only,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam.learn_settings.bookmarked_only =
                            !this.looksfam.learn_settings.bookmarked_only;
                        cx.notify();
                    }),
                ))
                .child(toggle_switch_row(
                    "lm-rand",
                    "Random Sample",
                    "sparkles",
                    s.random_sample,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam.learn_settings.random_sample =
                            !this.looksfam.learn_settings.random_sample;
                        cx.notify();
                    }),
                ))
                .child(toggle_switch_row(
                    "lm-tts",
                    "Read Questions Aloud (TTS)",
                    "volume",
                    s.tts_enabled,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam.learn_settings.tts_enabled =
                            !this.looksfam.learn_settings.tts_enabled;
                        cx.notify();
                    }),
                )),
        );

        Some(
            div()
                .id("learn-settings-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000_CC))
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.looksfam.learn_modal_deck = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("learn-settings-dialog")
                        .w_full()
                        .max_w(px(460.0))
                        .rounded(px(12.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .shadow(card_shadows())
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(20.0))
                                .py(px(16.0))
                                .bg(c(BG_SURFACE_ALT))
                                .border_b_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(icon("sliders", 18.0, c(ACCENT)))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .child(
                                                    div()
                                                        .text_base()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(c(TEXT_PRIMARY))
                                                        .child("LEARN SETTINGS"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(c(TEXT_MUTED))
                                                        .truncate()
                                                        .child(deck_name.clone()),
                                                ),
                                        ),
                                )
                                .child(icon_button(
                                    "lm-close",
                                    "x",
                                    false,
                                    c(TEXT_PRIMARY),
                                    cx.listener(|this, _, _, cx| {
                                        this.looksfam.learn_modal_deck = None;
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(body)
                        .child(
                            div()
                                .px(px(20.0))
                                .py(px(14.0))
                                .bg(c(BG_SURFACE_ALT))
                                .border_t_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(10.0))
                                .child(lab_button(
                                    "lm-cancel",
                                    "Cancel",
                                    None,
                                    BtnVariant::Secondary,
                                    cx.listener(|this, _, _, cx| {
                                        this.looksfam.learn_modal_deck = None;
                                        cx.notify();
                                    }),
                                ))
                                .child(lab_button(
                                    "lm-start",
                                    "Start Learn",
                                    Some("play"),
                                    BtnVariant::SolidAccent,
                                    cx.listener(move |this, _, _, cx| {
                                        let mut cfg = this.looksfam.learn_settings.clone();
                                        let custom = this
                                            .looksfam
                                            .learn_custom_count_input
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .parse::<usize>()
                                            .ok();
                                        if let Some(n) = custom {
                                            if n > 0 {
                                                cfg.item_count = Some(n);
                                            }
                                        }
                                        this.looksfam_start_learn_with_settings(
                                            &deck_id,
                                            deck_name.clone(),
                                            cfg,
                                            cx,
                                        );
                                    }),
                                )),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_test_settings_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (deck_id, deck_name, card_count) = self.looksfam.test_modal_deck.clone()?;
        let s = self.looksfam.test_settings.clone();

        let mut body = div().p(px(20.0)).flex().flex_col().gap(px(16.0));

        if card_count > 20 {
            let mut opts: Vec<Option<usize>> = vec![None];
            for n in [20usize, 50, 100] {
                if (n as i64) < card_count {
                    opts.push(Some(n));
                }
            }
            let mut row = div().flex().items_center().gap(px(8.0));
            for (oi, opt) in opts.into_iter().enumerate() {
                let active = s.item_count == opt;
                let lbl = opt.map(|n| n.to_string()).unwrap_or_else(|| "All".into());
                row = row.child(div().flex_1().child(lab_button(
                    ("tm-cnt", oi),
                    lbl,
                    None,
                    if active {
                        BtnVariant::Primary
                    } else {
                        BtnVariant::Secondary
                    },
                    cx.listener(move |this, _, _, cx| {
                        this.looksfam.test_settings.item_count = opt;
                        cx.notify();
                    }),
                )));
            }
            row = row.child(
                div()
                    .w(px(84.0))
                    .child(Input::new(&self.looksfam.test_custom_count_input)),
            );
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!("NUMBER OF ITEMS (MAX {card_count})")),
                    )
                    .child(row),
            );
        }

        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child("OPTIONS"),
                )
                .child(toggle_switch_row(
                    "tm-instant",
                    "Instant Checking",
                    "zap",
                    s.instant_checking,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam.test_settings.instant_checking =
                            !this.looksfam.test_settings.instant_checking;
                        cx.notify();
                    }),
                ))
                .child(toggle_switch_row(
                    "tm-shuf-q",
                    "Shuffle Questions",
                    "shuffle",
                    s.shuffle_questions,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam.test_settings.shuffle_questions =
                            !this.looksfam.test_settings.shuffle_questions;
                        cx.notify();
                    }),
                ))
                .child(toggle_switch_row(
                    "tm-shuf-c",
                    "Shuffle Choices",
                    "shuffle",
                    s.shuffle_choices,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam.test_settings.shuffle_choices =
                            !this.looksfam.test_settings.shuffle_choices;
                        cx.notify();
                    }),
                ))
                .child(toggle_switch_row(
                    "tm-bm",
                    "Bookmarked Only",
                    "bookmark",
                    s.bookmarked_only,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam.test_settings.bookmarked_only =
                            !this.looksfam.test_settings.bookmarked_only;
                        cx.notify();
                    }),
                ))
                .child(toggle_switch_row(
                    "tm-rand",
                    "Random Sample",
                    "sparkles",
                    s.random_sample,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam.test_settings.random_sample =
                            !this.looksfam.test_settings.random_sample;
                        cx.notify();
                    }),
                )),
        );

        Some(
            div()
                .id("test-settings-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000_CC))
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.looksfam.test_modal_deck = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("test-settings-dialog")
                        .w_full()
                        .max_w(px(460.0))
                        .rounded(px(12.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .shadow(card_shadows())
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(20.0))
                                .py(px(16.0))
                                .bg(c(BG_SURFACE_ALT))
                                .border_b_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(icon("clipboard", 18.0, c(ACCENT)))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .child(
                                                    div()
                                                        .text_base()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(c(TEXT_PRIMARY))
                                                        .child("TEST SETTINGS"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(c(TEXT_MUTED))
                                                        .truncate()
                                                        .child(deck_name.clone()),
                                                ),
                                        ),
                                )
                                .child(icon_button(
                                    "tm-close",
                                    "x",
                                    false,
                                    c(TEXT_PRIMARY),
                                    cx.listener(|this, _, _, cx| {
                                        this.looksfam.test_modal_deck = None;
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(body)
                        .child(
                            div()
                                .px(px(20.0))
                                .py(px(14.0))
                                .bg(c(BG_SURFACE_ALT))
                                .border_t_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(10.0))
                                .child(lab_button(
                                    "tm-cancel",
                                    "Cancel",
                                    None,
                                    BtnVariant::Secondary,
                                    cx.listener(|this, _, _, cx| {
                                        this.looksfam.test_modal_deck = None;
                                        cx.notify();
                                    }),
                                ))
                                .child(lab_button(
                                    "tm-start",
                                    "Start Test",
                                    Some("play"),
                                    BtnVariant::SolidAccent,
                                    cx.listener(move |this, _, _, cx| {
                                        let mut cfg = this.looksfam.test_settings.clone();
                                        let custom = this
                                            .looksfam
                                            .test_custom_count_input
                                            .read(cx)
                                            .value()
                                            .trim()
                                            .parse::<usize>()
                                            .ok();
                                        if let Some(n) = custom {
                                            if n > 0 {
                                                cfg.item_count = Some(n);
                                            }
                                        }
                                        this.looksfam_start_test_with_settings(
                                            &deck_id,
                                            deck_name.clone(),
                                            cfg,
                                            cx,
                                        );
                                    }),
                                )),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_bookmark_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let bm = self.looksfam.bookmark_modal.as_ref()?;
        let deck_id = bm.deck_id.clone();
        let deck_name = bm.deck_name.clone();

        let mut list = div().flex().flex_col().gap(px(10.0));
        if bm.cards.is_empty() {
            list = list.child(
                div()
                    .py(px(32.0))
                    .text_center()
                    .text_sm()
                    .text_color(c(TEXT_MUTED))
                    .child("No bookmarked items left in this deck."),
            );
        } else {
            for (i, card) in bm.cards.iter().enumerate() {
                let cid = card.id.clone();
                let did = deck_id.clone();
                let dname = deck_name.clone();
                let ans_txt = card.choices.get(card.answer_index).cloned().unwrap_or_default();
                list = list.child(
                    div()
                        .p(px(14.0))
                        .rounded(px(9.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(format_rich_text(&card.question)),
                                )
                                .child(icon_button(
                                    ("bm-modal-rm", i),
                                    "bookmark-filled",
                                    true,
                                    c(ACCENT),
                                    cx.listener(move |this, _, _, cx| {
                                        this.toggle_bookmark(&cid, cx);
                                        this.looksfam_open_bookmark_modal(
                                            did.clone(),
                                            dname.clone(),
                                            cx,
                                        );
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(icon("check", 13.0, c(ACCENT)))
                                .child(math_or_text_view(
                                    &ans_txt,
                                    13.0,
                                    520.0,
                                    c(ACCENT),
                                    "#00FF41",
                                )),
                        ),
                );
            }
        }

        Some(
            div()
                .id("bm-modal-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000_CC))
                .flex()
                .items_center()
                .justify_center()
                .p(px(28.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.looksfam.bookmark_modal = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("bm-modal-dialog")
                        .w_full()
                        .max_w(px(680.0))
                        .max_h(px(620.0))
                        .rounded(px(12.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .shadow(card_shadows())
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(20.0))
                                .py(px(15.0))
                                .bg(c(BG_SURFACE_ALT))
                                .border_b_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(icon("bookmark-filled", 17.0, c(ACCENT)))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .child(
                                                    div()
                                                        .text_base()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(c(TEXT_PRIMARY))
                                                        .child("BOOKMARKED ITEMS"),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(FONT_MONO)
                                                        .text_color(c(TEXT_MUTED))
                                                        .child(format!(
                                                            "{} · {} saved",
                                                            deck_name,
                                                            bm.cards.len()
                                                        )),
                                                ),
                                        ),
                                )
                                .child(icon_button(
                                    "bm-modal-close",
                                    "x",
                                    false,
                                    c(TEXT_PRIMARY),
                                    cx.listener(|this, _, _, cx| {
                                        this.looksfam.bookmark_modal = None;
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scrollbar()
                                .p(px(18.0))
                                .child(list),
                        )
                        .child(
                            div()
                                .px(px(20.0))
                                .py(px(14.0))
                                .bg(c(BG_SURFACE_ALT))
                                .border_t_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(px(10.0))
                                .child(lab_button(
                                    "bm-modal-done",
                                    "Close",
                                    None,
                                    BtnVariant::Secondary,
                                    cx.listener(|this, _, _, cx| {
                                        this.looksfam.bookmark_modal = None;
                                        cx.notify();
                                    }),
                                ))
                                .when(!bm.cards.is_empty(), |this| {
                                    this.child(lab_button(
                                        "bm-modal-study",
                                        "Study Bookmarked",
                                        Some("play"),
                                        BtnVariant::SolidAccent,
                                        cx.listener(move |this, _, _, cx| {
                                            let cfg = LearnModalSettings {
                                                bookmarked_only: true,
                                                ..LearnModalSettings::default()
                                            };
                                            this.looksfam_start_learn_with_settings(
                                                &deck_id,
                                                deck_name.clone(),
                                                cfg,
                                                cx,
                                            );
                                        }),
                                    ))
                                }),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_looksfam_learn(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let sess = match &self.looksfam.mode {
            LooksFamMode::Learn(s) => s.clone(),
            _ => return div().into_any_element(),
        };

        // Retry Interstitial screen between initial pass and retry pass
        if sess.view_state == LearnViewState::RetryIntro {
            let missed_cards: Vec<ParsedMcq> = sess
                .partitions
                .get(sess.partition_index)
                .map(|part| {
                    part.iter()
                        .filter(|c| sess.partition_wrong_ids.contains(&c.id))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let missed_count = missed_cards.len();
            let mut preview = div().flex().flex_col().gap(px(6.0)).w_full();
            for (idx, c_item) in missed_cards.iter().take(4).enumerate() {
                let overall_q = sess
                    .all_cards
                    .iter()
                    .position(|x| x.id == c_item.id)
                    .map(|p| p + 1)
                    .unwrap_or(idx + 1);
                preview = preview.child(
                    div()
                        .w_full()
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(7.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(WARN))
                                .child(format!("Q{overall_q}")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(c(TEXT_SECONDARY))
                                .child(format_rich_text(&c_item.question)),
                        ),
                );
            }
            if missed_count > 4 {
                preview = preview.child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child(format!("+{} more missed items", missed_count - 4)),
                );
            }

            return div()
                .size_full()
                .p(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(620.0))
                        .p(px(28.0))
                        .rounded(px(16.0))
                        .bg(c(BG_SURFACE))
                        .border_1()
                        .border_color(c(WARN))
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
                                        .px(px(9.0))
                                        .py(px(3.0))
                                        .rounded(px(5.0))
                                        .bg(rgba(0xFFB800_22))
                                        .border_1()
                                        .border_color(c(WARN))
                                        .text_size(px(10.5))
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(WARN))
                                        .child(format!(
                                            "RETRY ROUND · ROUND {}/{}",
                                            sess.partition_index + 1,
                                            sess.partitions.len()
                                        )),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_MUTED))
                                        .child(sess.deck_name.to_uppercase()),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .font_family(font_display())
                                        .text_xl()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(format!(
                                            "{missed_count} missed {} to master",
                                            if missed_count == 1 { "item" } else { "items" }
                                        )),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(c(TEXT_SECONDARY))
                                        .child("Answer every missed question correctly to complete this round."),
                                ),
                        )
                        .child(preview)
                        .child(
                            div()
                                .pt(px(6.0))
                                .border_t_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(lab_button(
                                    "lr-retry-exit",
                                    "Exit Learn",
                                    Some("arrow-left"),
                                    BtnVariant::Secondary,
                                    cx.listener(|this, _, _, cx| {
                                        this.services.tts.kill_all();
                                        this.looksfam.mode = LooksFamMode::Browser;
                                        this.reload_library();
                                        cx.notify();
                                    }),
                                ))
                                .child(lab_button(
                                    "lr-retry-start",
                                    "Start Retry (Space)",
                                    Some("arrow-right"),
                                    BtnVariant::SolidAccent,
                                    cx.listener(|this, _, _, cx| {
                                        this.looksfam_learn_start_retry(cx);
                                    }),
                                )),
                        ),
                )
                .into_any_element();
        }

        // Round Complete framed modal screen (exact Electron LearnMode.tsx layout!)
        if sess.view_state == LearnViewState::RoundComplete {
            let round_cards = sess
                .partitions
                .get(sess.partition_index)
                .cloned()
                .unwrap_or_default();
            let is_last = sess.partition_index + 1 >= sess.partitions.len();
            let flawless_count = round_cards
                .iter()
                .filter(|c_item| {
                    sess.card_stats
                        .get(&c_item.id)
                        .is_some_and(|st| st.was_correct_first_try)
                })
                .count();
            let ai_badge = crate::components::active_ai_badge(&self.services.config);

            let mut review_rows = div().flex().flex_col().gap(px(10.0)).w_full();
            for (idx, card) in round_cards.iter().enumerate() {
                let overall_q = sess
                    .all_cards
                    .iter()
                    .position(|x| x.id == card.id)
                    .map(|p| p + 1)
                    .unwrap_or(idx + 1);
                let stat = sess.card_stats.get(&card.id);
                let is_bm = self.ui_state.bookmarked_ids.contains(&card.id);
                let cid_bm = card.id.clone();
                let ans_raw = card
                    .choices
                    .get(card.answer_index)
                    .cloned()
                    .unwrap_or_default();
                let card_for_ai = card.clone();
                let ai_open = sess.review_ai_idx == Some(idx);

                let mut item = div()
                    .w_full()
                    .p(px(16.0))
                    .rounded(px(10.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_1()
                    .border_color(c(BORDER_ACCENT))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_MUTED))
                                    .child(format!("Q{overall_q}")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format_rich_text(&card.question)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .flex_shrink_0()
                                    .child(icon_button(
                                        ("lr-bm", idx),
                                        if is_bm { "bookmark-filled" } else { "bookmark" },
                                        is_bm,
                                        c(ACCENT),
                                        cx.listener(move |this, _, _, cx| {
                                            this.toggle_bookmark(&cid_bm, cx);
                                        }),
                                    ))
                                    .child(icon_button(
                                        ("lr-ai", idx),
                                        "sparkles",
                                        ai_open,
                                        c(ACCENT),
                                        cx.listener(move |this, _, _, cx| {
                                            this.looksfam_request_review_ai(
                                                idx,
                                                card_for_ai.clone(),
                                                false,
                                                cx,
                                            );
                                        }),
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .pl(px(24.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .flex_1()
                                    .min_w_0()
                                    .child(icon("check", 14.0, c(ACCENT)))
                                    .child(math_or_text_view(
                                        &ans_raw,
                                        13.5,
                                        540.0,
                                        c(ACCENT),
                                        "#00FF41",
                                    )),
                            )
                            .when_some(stat, |this, st| {
                                if st.used_idk {
                                    this.child(
                                        div()
                                            .px(px(7.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .bg(rgba(0xFFB800_26))
                                            .text_size(px(10.0))
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(WARN))
                                            .child("IDK"),
                                    )
                                } else if !st.was_correct_first_try {
                                    this.child(
                                        div()
                                            .px(px(7.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .bg(c(DANGER_TINT))
                                            .text_size(px(10.0))
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(DANGER))
                                            .child("MISSED"),
                                    )
                                } else {
                                    this
                                }
                            }),
                    );

                if ai_open {
                    let lr_ai_copy = sess.review_ai_text.clone().unwrap_or_default();
                    item = item.child(ai_explanation_panel(
                        format!("lr-ai-panel-{idx}"),
                        ai_badge.clone(),
                        sess.review_ai_loading,
                        sess.review_ai_text.as_deref(),
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(lr_ai_copy.clone()));
                            this.set_toast("Copied AI explanation", false, cx);
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.switch_nav(NavTab::Settings, cx);
                        }),
                    ));
                }

                review_rows = review_rows.child(item);
            }

            return div()
                .size_full()
                .p(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(820.0))
                        .h(relative(0.86))
                        .rounded(px(16.0))
                        .bg(c(BG_SURFACE))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .shadow(card_shadows())
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .w_full()
                                .px(px(24.0))
                                .py(px(16.0))
                                .bg(c(BG_SURFACE_ALT))
                                .border_b_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .font_family(font_display())
                                        .text_xl()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(ACCENT))
                                        .child(if is_last {
                                            "Set Complete!".to_string()
                                        } else {
                                            format!(
                                                "Round {} of {} Complete",
                                                sess.partition_index + 1,
                                                sess.partitions.len()
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_MUTED))
                                        .child(sess.deck_name.to_uppercase()),
                                )
                                .child(
                                    div()
                                        .px(px(12.0))
                                        .py(px(4.0))
                                        .rounded_full()
                                        .bg(c(ACCENT_TINT))
                                        .border_1()
                                        .border_color(c(BORDER_ACCENT))
                                        .text_xs()
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(ACCENT))
                                        .child(format!(
                                            "{flawless_count} / {} flawless answers",
                                            round_cards.len()
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .id("lr-complete-scroll")
                                .flex_1()
                                .w_full()
                                .overflow_y_scrollbar()
                                .px(px(24.0))
                                .py(px(20.0))
                                .child(review_rows),
                        )
                        .child(
                            div()
                                .w_full()
                                .px(px(20.0))
                                .py(px(12.0))
                                .bg(c(BG_SURFACE_ALT))
                                .border_t_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(lab_button(
                                    "lr-restart",
                                    "Restart Round",
                                    Some("rotate"),
                                    BtnVariant::Secondary,
                                    cx.listener(|this, _, _, cx| {
                                        this.looksfam_learn_continue_round(true, cx);
                                    }),
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(lab_button(
                                            "lr-exit",
                                            "Exit",
                                            Some("arrow-left"),
                                            BtnVariant::Secondary,
                                            cx.listener(|this, _, _, cx| {
                                                this.looksfam.mode = LooksFamMode::Browser;
                                                this.reload_library();
                                                cx.notify();
                                            }),
                                        ))
                                        .child(lab_button(
                                            "lr-continue",
                                            if is_last { "Study Again" } else { "Continue" },
                                            Some("arrow-right"),
                                            BtnVariant::SolidAccent,
                                            cx.listener(|this, _, _, cx| {
                                                this.looksfam_learn_continue_round(false, cx);
                                            }),
                                        )),
                                ),
                        ),
                )
                .into_any_element();
        }

        let Some(card) = sess.active_queue.get(sess.queue_index).cloned() else {
            return div().into_any_element();
        };

        let overall_pos = sess
            .all_cards
            .iter()
            .position(|c| c.id == card.id)
            .map(|i| i + 1)
            .unwrap_or(1);
        let total = sess.all_cards.len();
        let progress = overall_pos as f32 / total.max(1) as f32;
        let is_bookmarked = self.ui_state.bookmarked_ids.contains(&card.id);
        let is_feedback = sess.view_state == LearnViewState::Feedback;

        let q_img = card
            .image_path
            .as_deref()
            .and_then(|p| self.services.resolve_image(p));
        let sol_img = card
            .solution_image_path
            .as_deref()
            .and_then(|p| self.services.resolve_image(p));

        let card_id_bm = card.id.clone();
        let speak_q = format_rich_text(&card.question);
        let copy_ctx_str = build_mcq_context_string(&card, &sess.deck_name);

        // Card-aligned HUD directly above the question card (Electron LearnMode.tsx placement)
        let card_hud = div()
            .w_full()
            .max_w(px(780.0))
            .rounded(px(12.0))
            .bg(c(BG_SURFACE))
            .border_1()
            .border_color(if sess.in_retry_pass {
                c(WARN)
            } else {
                c(BORDER_DEFAULT)
            })
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(11.0))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(8.0))
                            .min_w_0()
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(ACCENT))
                                    .child(sess.deck_name.to_uppercase()),
                            )
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(c(BG_BUTTON_DARK))
                                    .border_1()
                                    .border_color(c(BORDER_SUBTLE))
                                    .text_size(px(10.0))
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(format!("Question {overall_pos} of {total}")),
                            )
                            .when(sess.partitions.len() > 1, |this| {
                                this.child(
                                    div()
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .bg(c(BG_BUTTON_DARK))
                                        .border_1()
                                        .border_color(c(BORDER_SUBTLE))
                                        .text_size(px(10.0))
                                        .font_family(FONT_MONO)
                                        .text_color(c(TEXT_MUTED))
                                        .child(format!(
                                            "Round {}/{}",
                                            sess.partition_index + 1,
                                            sess.partitions.len()
                                        )),
                                )
                            })
                            .when(sess.in_retry_pass, |this| {
                                this.child(
                                    div()
                                        .px(px(7.0))
                                        .py(px(2.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0xFFB800_22))
                                        .border_1()
                                        .border_color(c(WARN))
                                        .text_size(px(10.0))
                                        .font_family(FONT_MONO)
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(WARN))
                                        .child("RETRY PASS"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(ACCENT))
                                    .child(div().size(px(6.0)).rounded_full().bg(c(ACCENT)))
                                    .child(format!("{} correct", sess.partition_correct_ids.len())),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(if sess.partition_wrong_ids.is_empty() {
                                        c(TEXT_MUTED)
                                    } else {
                                        c(DANGER)
                                    })
                                    .child(div().size(px(6.0)).rounded_full().bg(
                                        if sess.partition_wrong_ids.is_empty() {
                                            c(TEXT_MUTED)
                                        } else {
                                            c(DANGER)
                                        },
                                    ))
                                    .child(format!("{} to retry", sess.partition_wrong_ids.len())),
                            )
                            .child(lab_button(
                                "learn-tts",
                                "Read",
                                Some("volume"),
                                BtnVariant::Secondary,
                                cx.listener(move |this, _, _, cx| {
                                    this.speak_text(speak_q.clone(), cx);
                                }),
                            ))
                            .child(lab_button(
                                "learn-back",
                                "Exit",
                                Some("arrow-left"),
                                BtnVariant::Ghost,
                                cx.listener(|this, _, _, cx| {
                                    if let LooksFamMode::Learn(ref mut s) = this.looksfam.mode {
                                        s.confirm_exit_open = true;
                                        cx.notify();
                                    }
                                }),
                            )),
                    ),
            )
            .child(study_progress_bar(progress));

        // Choices: adaptive 2x2 vs stacked 1-col + Typst SVG for pure-math choices!
        let stacked = should_stack_choices(&card.choices);
        let letters = ["A", "B", "C", "D", "E", "F"];
        let mut choice_els: Vec<AnyElement> = Vec::new();

        for (disp_i, &orig_i) in sess.choice_order.iter().enumerate() {
            let Some(choice_txt) = card.choices.get(orig_i) else {
                continue;
            };
            let is_picked = sess.selected == Some(disp_i);
            let is_right_choice = orig_i == card.answer_index;

            let (row_bg, row_border, text_col, hex_col, badge_icon, dim) = if !is_feedback {
                (
                    c(0x121212_FF),
                    c(0x2C2C2C_FF),
                    c(TEXT_SECONDARY),
                    "#B4B4B4",
                    None,
                    1.0,
                )
            } else if is_right_choice {
                (
                    c(MCQ_CORRECT_BG),
                    c(ACCENT),
                    c(TEXT_PRIMARY),
                    "#E8E8E8",
                    Some(("check-circle", c(ACCENT))),
                    1.0,
                )
            } else if is_picked {
                (
                    c(MCQ_WRONG_BG),
                    c(DANGER),
                    c(TEXT_PRIMARY),
                    "#E8E8E8",
                    Some(("x-circle", c(DANGER))),
                    1.0,
                )
            } else {
                (
                    c(0x0E0E0E_FF),
                    c(BORDER_SUBTLE),
                    c(0x444444_FF),
                    "#444444",
                    None,
                    0.50,
                )
            };

            let letter_bg = if is_feedback && is_right_choice {
                c(ACCENT)
            } else if is_feedback && is_picked {
                c(DANGER)
            } else {
                rgba(0x000000_00).into()
            };
            let letter_fg = if is_feedback && is_right_choice {
                c(TEXT_ON_LIGHT)
            } else if is_feedback && is_picked {
                c(TEXT_PRIMARY)
            } else {
                c(TEXT_MUTED)
            };
            let letter_border = if is_feedback && is_right_choice {
                c(ACCENT)
            } else if is_feedback && is_picked {
                c(DANGER)
            } else {
                c(0x444444_FF)
            };

            let max_choice_w = if stacked { 560.0 } else { 260.0 };

            let mut row = div()
                .id(("learn-choice", disp_i))
                .w_full()
                .min_h(px(54.0))
                .px(px(16.0))
                .py(px(13.0))
                .rounded(px(9.0))
                .bg(row_bg)
                .border_1()
                .border_color(row_border)
                .opacity(dim)
                .when(is_feedback && is_right_choice, |d| {
                    d.shadow(mcq_correct_glow_shadow())
                })
                .when(is_feedback && is_picked && !is_right_choice, |d| {
                    d.shadow(mcq_wrong_glow_shadow())
                })
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .when(!is_feedback, |this| {
                    this.cursor_pointer()
                        .hover(|s| {
                            s.bg(c(0x1C1C1C_FF))
                                .border_color(c(BORDER_ACCENT))
                                .text_color(c(TEXT_PRIMARY))
                        })
                        .active(|s| s.opacity(0.86))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.looksfam_submit_learn(Some(disp_i), cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .size(px(26.0))
                                .rounded(px(5.0))
                                .bg(letter_bg)
                                .border_1()
                                .border_color(letter_border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(letter_fg)
                                .child(letters.get(disp_i).copied().unwrap_or("?")),
                        )
                        .child(div().flex_1().min_w_0().child(math_or_text_view(
                            choice_txt,
                            15.0,
                            max_choice_w,
                            text_col,
                            hex_col,
                        ))),
                );

            if let Some((ic, col)) = badge_icon {
                row = row.child(animate_badge_pop(
                    div().flex_shrink_0().child(icon(ic, 20.0, col)),
                    ("learn-badge-pop", sess.answer_anim_nonce * 16 + disp_i),
                ));
            }

            let choice_el: AnyElement = if is_feedback && is_right_choice {
                animate_mcq_correct(row, ("learn-ok-anim", sess.answer_anim_nonce * 16 + disp_i))
                    .into_any_element()
            } else if is_feedback && is_picked && !is_right_choice {
                animate_mcq_wrong_shake(
                    row,
                    ("learn-wrong-anim", sess.answer_anim_nonce * 16 + disp_i),
                )
                .into_any_element()
            } else {
                row.into_any_element()
            };
            choice_els.push(choice_el);
        }

        let choices_block = if stacked {
            let mut col = div().flex().flex_col().gap(px(10.0)).w_full();
            for el in choice_els {
                col = col.child(el);
            }
            col
        } else {
            let mut col = div().flex().flex_col().gap(px(10.0)).w_full();
            let mut iter = choice_els.into_iter();
            while let Some(left) = iter.next() {
                let mut row = div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(12.0))
                    .child(div().flex_1().min_w_0().child(left));
                if let Some(right) = iter.next() {
                    row = row.child(div().flex_1().min_w_0().child(right));
                } else {
                    row = row.child(div().flex_1().min_w_0());
                }
                col = col.child(row);
            }
            col
        };

        let mut study_card = div()
            .w_full()
            .max_w(px(780.0))
            .p(px(28.0))
            .rounded(px(14.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .shadow(card_shadows())
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(2.5))
                            .rounded(px(5.0))
                            .bg(c(ACCENT_TINT))
                            .border_1()
                            .border_color(c(BORDER_ACCENT))
                            .text_size(px(10.5))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(ACCENT))
                            .child(format!("QUESTION {overall_pos}")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .when(is_feedback, |this| {
                                let ok = sess.last_correct;
                                this.child(animate_badge_pop(
                                    div()
                                        .px(px(10.0))
                                        .py(px(3.5))
                                        .rounded_full()
                                        .bg(if ok { c(ACCENT_TINT) } else { c(DANGER_TINT) })
                                        .border_1()
                                        .border_color(if ok { c(ACCENT) } else { c(DANGER) })
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if ok { c(ACCENT) } else { c(DANGER) })
                                        .child(icon(
                                            if ok { "check" } else { "x" },
                                            13.0,
                                            if ok { c(ACCENT) } else { c(DANGER) },
                                        ))
                                        .child(if ok {
                                            "Correct"
                                        } else if sess.used_idk {
                                            "Skipped (IDK)"
                                        } else {
                                            "Incorrect — will retry"
                                        }),
                                    ("learn-status-pop", sess.answer_anim_nonce),
                                ))
                            })
                            .child(icon_button(
                                "learn-bookmark",
                                if is_bookmarked {
                                    "bookmark-filled"
                                } else {
                                    "bookmark"
                                },
                                is_bookmarked,
                                c(ACCENT),
                                cx.listener(move |this, _, _, cx| {
                                    this.toggle_bookmark(&card_id_bm, cx);
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(relative(1.55))
                    .text_color(c(TEXT_PRIMARY))
                    .child(format_rich_text(&card.question)),
            );

        if let Some(img_path) = q_img {
            let zoom_path = img_path.clone();
            study_card = study_card.child(constrained_image(
                "learn-q-img",
                img_path,
                640.0,
                250.0,
                cx.listener(move |this, _, _, cx| {
                    this.lightbox_image = Some(zoom_path.clone());
                    cx.notify();
                }),
            ));
        }

        study_card = study_card.child(choices_block);

        // Solution notes panel — fixed 4px left neon green bar + neutral 3-side border!
        if is_feedback && (!card.explanation.trim().is_empty() || sol_img.is_some()) {
            let mut inner = div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(ACCENT))
                        .child("SOLUTION"),
                );
            if !card.explanation.trim().is_empty() {
                inner = inner.child(rich_text_block(&card.explanation, 14.0, c(TEXT_PRIMARY)));
            }
            if let Some(sp) = sol_img {
                let zoom_p = sp.clone();
                inner = inner.child(constrained_image(
                    "learn-sol-img",
                    sp,
                    620.0,
                    260.0,
                    cx.listener(move |this, _, _, cx| {
                        this.lightbox_image = Some(zoom_p.clone());
                        cx.notify();
                    }),
                ));
            }
            study_card = study_card.child(accent_left_card(c(ACCENT), c(BG_BUTTON_DARK), inner));
        }

        // Hybrid AI Explanation panel (ONLY post-answer) — JetBrains Mono + Typst/MiTeX formulas + Copy + Settings shortcut
        if is_feedback && (sess.ai_loading || sess.ai_text.is_some()) {
            let ai_copy = sess.ai_text.clone().unwrap_or_default();
            let ai_badge = crate::components::active_ai_badge(&self.services.config);
            study_card = study_card.child(ai_explanation_panel(
                "learn-ai-panel",
                ai_badge,
                sess.ai_loading,
                sess.ai_text.as_deref(),
                cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(ai_copy.clone()));
                    this.set_toast("Copied AI explanation", false, cx);
                }),
                cx.listener(|this, _, _, cx| {
                    this.switch_nav(NavTab::Settings, cx);
                }),
            ));
        }

        let learn_ctx_data = ContextPromptData {
            kind: "mcq",
            deck_name: sess.deck_name.clone(),
            subject: card.subject.clone(),
            tos_topic: card.tos_topic_id.clone(),
            card_index: sess
                .all_cards
                .iter()
                .position(|c| c.id == card.id)
                .unwrap_or(0),
            total_cards: sess.all_cards.len(),
            question_or_front: card.question.clone(),
            choices: card.choices.clone(),
            correct_index: Some(card.answer_index),
            answer_or_back: card
                .choices
                .get(card.answer_index)
                .cloned()
                .unwrap_or_default(),
            explanation: card.explanation.clone(),
            image_note: card
                .image_path
                .clone()
                .or_else(|| card.solution_image_path.clone()),
        };
        let learn_text_prompt = build_text_explanation_prompt(&learn_ctx_data);
        let learn_visual_prompt = build_visual_breakdown_prompt(&learn_ctx_data);
        let learn_ctx_open = self.open_context_menu.as_deref() == Some("learn-ctx");
        let _ = copy_ctx_str;

        // Footer inside card matching Electron LearnMode.tsx:
        // Before answer: ONLY "I Don't Know" (NO Explain spoiler!).
        // After answer: Prominent "Next (Space)" + Split "GET CONTEXT" (Text + Visual Breakdown) + "EXPLAIN".
        let card_footer = if !is_feedback {
            div()
                .w_full()
                .pt(px(14.0))
                .border_t_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .justify_center()
                .child(lab_button(
                    "learn-idk",
                    "I Don't Know",
                    None,
                    BtnVariant::Secondary,
                    cx.listener(|this, _, _, cx| {
                        this.looksfam_submit_learn(None, cx);
                    }),
                ))
        } else {
            div()
                .w_full()
                .pt(px(16.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .when(!sess.last_correct, |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(7.0))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(DANGER))
                            .child(icon("alert-triangle", 14.0, c(DANGER)))
                            .child("REVIEW THE CORRECT ANSWER AND CONTINUE"),
                    )
                })
                .child(div().w(px(340.0)).child(lab_button(
                    "learn-next",
                    "NEXT  (SPACE)",
                    Some("arrow-right"),
                    BtnVariant::SolidAccent,
                    cx.listener(|this, _, _, cx| this.looksfam_learn_next(cx)),
                )))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(get_context_split_button(
                            "learn-ctx",
                            learn_ctx_open,
                            true,
                            cx.listener(move |this, _, _, cx| {
                                this.open_context_menu = None;
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    learn_text_prompt.clone(),
                                ));
                                this.set_toast("Copied Text Explanation context", false, cx);
                            }),
                            cx.listener(move |this, _, _, cx| {
                                this.open_context_menu = None;
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    learn_visual_prompt.clone(),
                                ));
                                this.set_toast("Copied Visual Breakdown (Image) context", false, cx);
                            }),
                            cx.listener(|this, _, _, cx| {
                                if this.open_context_menu.as_deref() == Some("learn-ctx") {
                                    this.open_context_menu = None;
                                } else {
                                    this.open_context_menu = Some("learn-ctx".into());
                                }
                                cx.notify();
                            }),
                        ))
                        .child(lab_button(
                            "learn-ai",
                            if sess.ai_loading {
                                "THINKING..."
                            } else {
                                "EXPLAIN"
                            },
                            Some("sparkles"),
                            BtnVariant::Primary,
                            cx.listener(|this, _, _, cx| this.looksfam_request_ai(cx)),
                        )),
                )
        };

        study_card = study_card.child(card_footer);

        let stage = div()
            .flex_1()
            .w_full()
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
                    .gap(px(14.0))
                    .child(card_hud)
                    .child(animate_slide_in(
                        study_card,
                        ("learn-card-anim", sess.slide_nonce),
                        sess.slide_dir,
                    )),
            );

        let mut root = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .child(stage);

        if sess.confirm_exit_open {
            root = root.child(
                div()
                    .id("learn-exit-confirm-backdrop")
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
                            .max_w(px(420.0))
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
                                    .font_family(font_display())
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Exit Learn Session?"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(c(TEXT_SECONDARY))
                                    .child("Your answered items so far are saved, but the current round queue will end."),
                            )
                            .child(
                                div()
                                    .pt(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(8.0))
                                    .child(lab_button(
                                        "learn-exit-cancel",
                                        "Keep Studying",
                                        None,
                                        BtnVariant::Secondary,
                                        cx.listener(|this, _, _, cx| {
                                            if let LooksFamMode::Learn(ref mut s) =
                                                this.looksfam.mode
                                            {
                                                s.confirm_exit_open = false;
                                                cx.notify();
                                            }
                                        }),
                                    ))
                                    .child(lab_button(
                                        "learn-exit-confirm",
                                        "Exit Session",
                                        Some("arrow-left"),
                                        BtnVariant::Danger,
                                        cx.listener(|this, _, _, cx| {
                                            this.services.tts.kill_all();
                                            this.looksfam.mode = LooksFamMode::Browser;
                                            this.reload_library();
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    ),
            );
        }

        root.into_any_element()
    }

    fn render_looksfam_test(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let sess = match &self.looksfam.mode {
            LooksFamMode::Test(s) => s.clone(),
            _ => return div().into_any_element(),
        };
        let total = sess.cards.len();
        let answered = sess.answers.len();
        let progress = answered as f32 / total.max(1) as f32;
        let letters = ["A", "B", "C", "D", "E", "F"];

        // Post-submit Score Summary + Review Mode with per-question Explain & Copy Context
        if sess.submitted {
            let correct = sess
                .cards
                .iter()
                .enumerate()
                .filter(|(i, card)| {
                    sess.answers
                        .get(i)
                        .and_then(|&d| sess.choice_orders.get(*i).and_then(|o| o.get(d)).copied())
                        == Some(card.answer_index)
                })
                .count();
            let pct = if total > 0 {
                (correct as f64 / total as f64) * 100.0
            } else {
                0.0
            };
            let passed = pct >= 75.0;
            let elapsed_secs = sess
                .elapsed_secs_final
                .unwrap_or_else(|| sess.started_at.elapsed().as_secs());
            let time_str = format!("{:02}:{:02}", elapsed_secs / 60, elapsed_secs % 60);
            let deck_id = sess.deck_id.clone();
            let deck_name = sess.deck_name.clone();
            let retake_settings = self.looksfam.test_settings.clone();

            let wrong_cards: Vec<ParsedMcq> = sess
                .cards
                .iter()
                .enumerate()
                .filter(|(i, card)| {
                    sess.answers
                        .get(i)
                        .and_then(|&d| sess.choice_orders.get(*i).and_then(|o| o.get(d)).copied())
                        != Some(card.answer_index)
                })
                .map(|(_, c)| c.clone())
                .collect();
            let wrong_count = wrong_cards.len();

            // Stage 1: Electron-style centered Summary Card
            if !sess.review_mode {
                let wrong_for_retry = wrong_cards.clone();
                let retry_deck_id = deck_id.clone();
                let retry_deck_name = format!("{} (Missed)", deck_name);
                return div()
                    .size_full()
                    .p(px(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(660.0))
                            .p(px(32.0))
                            .rounded(px(16.0))
                            .bg(c(BG_SURFACE))
                            .border_1()
                            .border_color(if passed { c(BORDER_ACCENT) } else { c(DANGER_BORDER) })
                            .shadow(card_shadows())
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(20.0))
                            .child(
                                div()
                                    .size(px(56.0))
                                    .rounded_full()
                                    .bg(if passed { c(ACCENT_TINT) } else { c(DANGER_TINT) })
                                    .border_1()
                                    .border_color(if passed { c(ACCENT) } else { c(DANGER) })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(icon(
                                        if passed { "check" } else { "x" },
                                        26.0,
                                        if passed { c(ACCENT) } else { c(DANGER) },
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .font_family(font_display())
                                            .text_2xl()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .child("Test Completed"),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child(deck_name.to_uppercase()),
                                    )
                                    .child(
                                        div()
                                            .mt(px(4.0))
                                            .px(px(12.0))
                                            .py(px(3.5))
                                            .rounded_full()
                                            .bg(if passed { c(ACCENT_TINT) } else { c(DANGER_TINT) })
                                            .border_1()
                                            .border_color(if passed { c(ACCENT) } else { c(DANGER) })
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(if passed { c(ACCENT) } else { c(DANGER) })
                                            .child(if passed {
                                                "PASSED (≥ 75%)"
                                            } else {
                                                "FAILED (< 75%)"
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .grid()
                                    .grid_cols(3)
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .p(px(14.0))
                                            .rounded(px(10.0))
                                            .bg(c(BG_SURFACE_ALT))
                                            .border_1()
                                            .border_color(c(BORDER_SUBTLE))
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .font_family(FONT_MONO)
                                                    .text_color(c(TEXT_MUTED))
                                                    .child("SCORE"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(30.0))
                                                    .font_family(FONT_MONO)
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(if passed {
                                                        c(ACCENT)
                                                    } else {
                                                        c(DANGER)
                                                    })
                                                    .child(format!("{pct:.0}%")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .p(px(14.0))
                                            .rounded(px(10.0))
                                            .bg(c(BG_SURFACE_ALT))
                                            .border_1()
                                            .border_color(c(BORDER_SUBTLE))
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .font_family(FONT_MONO)
                                                    .text_color(c(TEXT_MUTED))
                                                    .child("CORRECT"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(26.0))
                                                    .font_family(FONT_MONO)
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(TEXT_PRIMARY))
                                                    .child(format!("{correct}/{total}")),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .p(px(14.0))
                                            .rounded(px(10.0))
                                            .bg(c(BG_SURFACE_ALT))
                                            .border_1()
                                            .border_color(c(BORDER_SUBTLE))
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .font_family(FONT_MONO)
                                                    .text_color(c(TEXT_MUTED))
                                                    .child("TIME"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(26.0))
                                                    .font_family(FONT_MONO)
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(TEXT_PRIMARY))
                                                    .child(time_str),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .pt(px(6.0))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(10.0))
                                    .when(wrong_count > 0, |this| {
                                        this.child(lab_button(
                                            "test-retry-wrong",
                                            format!("Retry Wrong Items ({wrong_count})"),
                                            Some("rotate"),
                                            BtnVariant::SolidAccent,
                                            cx.listener(move |this, _, _, cx| {
                                                this.looksfam_start_learn_cards(
                                                    retry_deck_id.clone(),
                                                    retry_deck_name.clone(),
                                                    wrong_for_retry.clone(),
                                                    true,
                                                    cx,
                                                );
                                            }),
                                        ))
                                    })
                                    .child(lab_button(
                                        "test-open-review",
                                        "Review Answers",
                                        Some("book-open"),
                                        BtnVariant::Primary,
                                        cx.listener(|this, _, _, cx| {
                                            if let LooksFamMode::Test(ref mut s) = this.looksfam.mode
                                            {
                                                s.review_mode = true;
                                                cx.notify();
                                            }
                                        }),
                                    ))
                                    .child(lab_button(
                                        "test-retake",
                                        "Retake Exam",
                                        Some("rotate"),
                                        BtnVariant::Secondary,
                                        cx.listener(move |this, _, _, cx| {
                                            this.looksfam_start_test_with_settings(
                                                &deck_id,
                                                deck_name.clone(),
                                                retake_settings.clone(),
                                                cx,
                                            );
                                        }),
                                    ))
                                    .child(lab_button(
                                        "test-done",
                                        "Back to Decks",
                                        Some("arrow-left"),
                                        BtnVariant::Ghost,
                                        cx.listener(|this, _, _, cx| {
                                            this.looksfam.mode = LooksFamMode::Browser;
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    )
                    .into_any_element();
            }

            // Stage 2: Full Answer Review (with 4-choice breakdown + solutions + AI Explain)
            let mut review_list = div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .w_full()
                .max_w(px(820.0));
            for (i, card) in sess.cards.iter().enumerate() {
                let disp_picked = sess.answers.get(&i).copied();
                let orig_picked = disp_picked
                    .and_then(|d| sess.choice_orders.get(i).and_then(|o| o.get(d)).copied());
                let is_ok = orig_picked == Some(card.answer_index);
                let card_for_ai = card.clone();
                let copy_ctx = build_mcq_context_string(card, &sess.deck_name);
                let ai_open = sess.review_ai_idx == Some(i);

                let mut choices_review = div().w_full().grid().grid_cols(2).gap(px(8.0));
                for (c_idx, c_txt) in card.choices.iter().enumerate() {
                    let is_right = c_idx == card.answer_index;
                    let is_user_wrong = orig_picked == Some(c_idx) && !is_right;
                    let (bg, border, fg, hex) = if is_right {
                        (c(ACCENT_TINT), c(BORDER_ACCENT), c(ACCENT), "#00FF41")
                    } else if is_user_wrong {
                        (c(DANGER_TINT), c(DANGER_BORDER), c(DANGER), "#FF4757")
                    } else {
                        (c(BG_BUTTON_DARK), c(BORDER_SUBTLE), c(TEXT_SECONDARY), "#A0A8B8")
                    };
                    choices_review = choices_review.child(
                        div()
                            .px(px(10.0))
                            .py(px(8.0))
                            .rounded(px(7.0))
                            .bg(bg)
                            .border_1()
                            .border_color(border)
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(fg)
                                    .child(letters.get(c_idx).copied().unwrap_or("?")),
                            )
                            .child(div().flex_1().min_w_0().child(math_or_text_view(
                                c_txt, 13.0, 320.0, fg, hex,
                            ))),
                    );
                }

                let mut item = div()
                    .p(px(18.0))
                    .rounded(px(12.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(if is_ok {
                        c(BORDER_ACCENT)
                    } else {
                        c(DANGER_BORDER)
                    })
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
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child(format!(
                                        "QUESTION {} · {}",
                                        i + 1,
                                        if is_ok {
                                            "CORRECT"
                                        } else if orig_picked.is_none() {
                                            "UNANSWERED"
                                        } else {
                                            "INCORRECT"
                                        }
                                    )),
                            )
                            .child(icon(
                                if is_ok { "check" } else { "x" },
                                15.0,
                                if is_ok { c(ACCENT) } else { c(DANGER) },
                            )),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(TEXT_PRIMARY))
                            .child(format_rich_text(&card.question)),
                    )
                    .child(choices_review)
                    .when(!card.explanation.trim().is_empty(), |this| {
                        this.child(accent_left_card(
                            c(ACCENT),
                            c(BG_BUTTON_DARK),
                            div().child(rich_text_block(
                                &card.explanation,
                                13.0,
                                c(TEXT_SECONDARY),
                            )),
                        ))
                    });

                    let tr_ctx_data = ContextPromptData {
                        kind: "mcq",
                        deck_name: sess.deck_name.clone(),
                        subject: card.subject.clone(),
                        tos_topic: card.tos_topic_id.clone(),
                        card_index: i,
                        total_cards: sess.cards.len(),
                        question_or_front: card.question.clone(),
                        choices: card.choices.clone(),
                        correct_index: Some(card.answer_index),
                        answer_or_back: card
                            .choices
                            .get(card.answer_index)
                            .cloned()
                            .unwrap_or_default(),
                        explanation: card.explanation.clone(),
                        image_note: card
                            .image_path
                            .clone()
                            .or_else(|| card.solution_image_path.clone()),
                    };
                    let tr_text = build_text_explanation_prompt(&tr_ctx_data);
                    let tr_visual = build_visual_breakdown_prompt(&tr_ctx_data);
                    let tr_menu_id = format!("tr-ctx-{i}");
                    let tr_menu_open =
                        self.open_context_menu.as_deref() == Some(tr_menu_id.as_str());
                    let tr_menu_id_toggle = tr_menu_id.clone();
                    let _ = copy_ctx;

                    item = item.child(
                        div()
                            .pt(px(4.0))
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(get_context_split_button(
                                tr_menu_id,
                                tr_menu_open,
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    this.open_context_menu = None;
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        tr_text.clone(),
                                    ));
                                    this.set_toast("Copied Text Explanation context", false, cx);
                                }),
                                cx.listener(move |this, _, _, cx| {
                                    this.open_context_menu = None;
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        tr_visual.clone(),
                                    ));
                                    this.set_toast(
                                        "Copied Visual Breakdown (Image) context",
                                        false,
                                        cx,
                                    );
                                }),
                                cx.listener(move |this, _, _, cx| {
                                    if this.open_context_menu.as_deref()
                                        == Some(tr_menu_id_toggle.as_str())
                                    {
                                        this.open_context_menu = None;
                                    } else {
                                        this.open_context_menu = Some(tr_menu_id_toggle.clone());
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(lab_button(
                                ("tr-ai", i),
                                if ai_open { "Hide Explain" } else { "Explain" },
                                Some("sparkles"),
                                if ai_open {
                                    BtnVariant::Primary
                                } else {
                                    BtnVariant::DeckAction
                                },
                                cx.listener(move |this, _, _, cx| {
                                    this.looksfam_request_review_ai(
                                        i,
                                        card_for_ai.clone(),
                                        true,
                                        cx,
                                    );
                                }),
                            )),
                    );

                if ai_open {
                    let rev_ai_copy = sess.review_ai_text.clone().unwrap_or_default();
                    let ai_badge = crate::components::active_ai_badge(&self.services.config);
                    item = item.child(ai_explanation_panel(
                        format!("tr-ai-panel-{i}"),
                        ai_badge,
                        sess.review_ai_loading,
                        sess.review_ai_text.as_deref(),
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(rev_ai_copy.clone()));
                            this.set_toast("Copied AI explanation", false, cx);
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.switch_nav(NavTab::Settings, cx);
                        }),
                    ));
                }

                review_list = review_list.child(item);
            }

            return div()
                .flex_1()
                .size_full()
                .overflow_y_scrollbar()
                .child(
                    div()
                        .w_full()
                        .px(px(28.0))
                        .py(px(32.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(22.0))
                        .child(
                            div()
                                .w_full()
                                .max_w(px(820.0))
                                .p(px(28.0))
                                .rounded(px(14.0))
                                .bg(c(BG_SURFACE))
                                .border_1()
                                .border_color(if passed { c(ACCENT) } else { c(DANGER) })
                                .shadow(card_shadows())
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(c(TEXT_MUTED))
                                                .child(format!("Exam complete — {}", sess.deck_name.to_uppercase())),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(32.0))
                                                .font_family(FONT_MONO)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if passed {
                                                    c(ACCENT)
                                                } else {
                                                    c(DANGER)
                                                })
                                                .child(format!("{pct:.1}% ({correct}/{total})")),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(lab_button(
                                            "test-back-summary",
                                            "Summary",
                                            Some("arrow-left"),
                                            BtnVariant::Secondary,
                                            cx.listener(|this, _, _, cx| {
                                                if let LooksFamMode::Test(ref mut s) =
                                                    this.looksfam.mode
                                                {
                                                    s.review_mode = false;
                                                    cx.notify();
                                                }
                                            }),
                                        ))
                                        .child(lab_button(
                                            "test-retake",
                                            "Retake exam",
                                            Some("rotate"),
                                            BtnVariant::SolidAccent,
                                            cx.listener(move |this, _, _, cx| {
                                                this.looksfam_start_test_with_settings(
                                                    &deck_id,
                                                    deck_name.clone(),
                                                    retake_settings.clone(),
                                                    cx,
                                                );
                                            }),
                                        ))
                                        .child(lab_button(
                                            "test-done",
                                            "Back to decks",
                                            Some("arrow-left"),
                                            BtnVariant::Secondary,
                                            cx.listener(|this, _, _, cx| {
                                                this.looksfam.mode = LooksFamMode::Browser;
                                                cx.notify();
                                            }),
                                        )),
                                ),
                        )
                        .child(review_list),
                )
                .into_any_element();
        }

        // Top exam header
        let header = div()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .px(px(24.0))
                    .py(px(13.0))
                    .bg(c(BG_SIDEBAR))
                    .border_b_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.0))
                            .child(lab_button(
                                "test-exit",
                                "Exit test",
                                Some("arrow-left"),
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    if let LooksFamMode::Test(ref mut s) = this.looksfam.mode {
                                        s.confirm_exit_open = true;
                                        cx.notify();
                                    }
                                }),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(TEXT_PRIMARY))
                                                    .child(sess.deck_name.to_uppercase()),
                                            )
                                            .when(sess.instant_checking, |this| {
                                                this.child(
                                                    div()
                                                        .px(px(6.5))
                                                        .py(px(1.5))
                                                        .rounded(px(4.0))
                                                        .bg(c(ACCENT_TINT))
                                                        .border_1()
                                                        .border_color(c(BORDER_ACCENT))
                                                        .text_size(px(10.0))
                                                        .font_family(FONT_MONO)
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(c(ACCENT))
                                                        .child("INSTANT CHECK"),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child(format!(
                                                "{answered} of {total} answered"
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child({
                                let elapsed = sess.started_at.elapsed().as_secs();
                                div()
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(c(BG_BUTTON_DARK))
                                    .border_1()
                                    .border_color(c(BORDER_DEFAULT))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(icon("clock", 13.0, c(ACCENT)))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .child(format!(
                                                "{:02}:{:02}",
                                                elapsed / 60,
                                                elapsed % 60
                                            )),
                                    )
                            })
                            .child(lab_button(
                                "test-rail-toggle",
                                if sess.nav_rail_open {
                                    "Hide navigator"
                                } else {
                                    "Navigator"
                                },
                                Some("panel-left"),
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    if let LooksFamMode::Test(ref mut s) = this.looksfam.mode {
                                        s.nav_rail_open = !s.nav_rail_open;
                                        cx.notify();
                                    }
                                }),
                            ))
                            .child(lab_button(
                                "test-submit",
                                "Submit exam",
                                Some("check"),
                                BtnVariant::SolidAccent,
                                cx.listener(|this, _, _, cx| {
                                    if let LooksFamMode::Test(ref mut s) = this.looksfam.mode {
                                        s.confirm_submit_open = true;
                                        cx.notify();
                                    }
                                }),
                            )),
                    ),
            )
            .child(study_progress_bar(progress));

        // Left-hand collapsible TestNavRail (jumps directly to Question i in the continuous list!)
        let nav_rail = if sess.nav_rail_open {
            let mut items = div().flex().flex_col().gap(px(3.0));
            for i in 0..total {
                let is_curr = i == sess.active_nav_idx;
                let picked_opt = sess.answers.get(&i).copied();
                let is_ans = picked_opt.is_some();
                let is_bm = self.ui_state.bookmarked_ids.contains(&sess.cards[i].id);
                let instant_status = if sess.instant_checking {
                    picked_opt.map(|d| {
                        let orig = sess
                            .choice_orders
                            .get(i)
                            .and_then(|o| o.get(d))
                            .copied()
                            .unwrap_or(d);
                        orig == sess.cards[i].answer_index
                    })
                } else {
                    None
                };

                let text_col = match instant_status {
                    Some(true) => c(ACCENT),
                    Some(false) => c(DANGER),
                    None if is_curr => c(TEXT_PRIMARY),
                    None if is_ans => c(ACCENT),
                    None => c(TEXT_SECONDARY),
                };

                let mut row = div()
                    .id(("test-nav-q", i))
                    .relative()
                    .w_full()
                    .px(px(12.0))
                    .py(px(7.0))
                    .rounded(px(6.0))
                    .bg(if is_curr {
                        c(ACCENT_TINT)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(c(BG_SURFACE)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let LooksFamMode::Test(ref mut s) = this.looksfam.mode {
                            s.active_nav_idx = i;
                            s.scroll_handle.scroll_to_top_of_item(i);
                            cx.notify();
                        }
                    }))
                    .flex()
                    .items_center()
                    .justify_between();

                if is_curr {
                    row = row.child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(5.0))
                            .bottom(px(5.0))
                            .w(px(3.0))
                            .rounded_r(px(2.0))
                            .bg(c(ACCENT))
                            .shadow(accent_glow_shadow()),
                    );
                }

                row = row
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .font_weight(if is_curr {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .text_color(text_col)
                            .child(format!("Question {}", i + 1)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .when(is_bm, |this| {
                                this.child(icon("bookmark-filled", 11.0, c(ACCENT)))
                            })
                            .when(instant_status == Some(false), |this| {
                                this.child(icon("x", 12.0, c(DANGER)))
                            })
                            .when(instant_status == Some(true) || (instant_status.is_none() && is_ans), |this| {
                                this.child(icon("check", 12.0, c(ACCENT)))
                            }),
                    );

                items = items.child(row);
            }

            Some(
                div()
                    .w(px(184.0))
                    .h_full()
                    .flex_shrink_0()
                    .bg(c(BG_SIDEBAR))
                    .border_r_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(12.0))
                            .border_b_1()
                            .border_color(c(BORDER_SUBTLE))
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
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(TEXT_SECONDARY))
                                            .child("Item navigator"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .text_color(c(ACCENT))
                                            .child(format!("{answered}/{total}")),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(3.0))
                                    .rounded_full()
                                    .bg(c(BG_BUTTON_DARK))
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(progress))
                                            .rounded_full()
                                            .bg(c(ACCENT)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .w_full()
                            .overflow_y_scrollbar()
                            .p(px(10.0))
                            .child(items),
                    ),
            )
        } else {
            None
        };

        // Continuous scrollable list of all questions (exact Electron TestMode.tsx parity!)
        let mut questions_col = div()
            .id("test-continuous-list")
            .track_scroll(&sess.scroll_handle)
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .px(px(28.0))
            .py(px(24.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(20.0));

        for (q_idx, card) in sess.cards.iter().enumerate() {
            let picked = sess.answers.get(&q_idx).copied();
            let is_answered = picked.is_some();
            let show_fb = sess.instant_checking && is_answered;
            let choice_order = sess
                .choice_orders
                .get(q_idx)
                .cloned()
                .unwrap_or_else(|| (0..card.choices.len()).collect());
            let is_bm = self.ui_state.bookmarked_ids.contains(&card.id);
            let card_id_bm = card.id.clone();
            let is_correct = picked
                .and_then(|d| choice_order.get(d).copied())
                == Some(card.answer_index);

            let stacked = should_stack_choices(&card.choices);
            let max_cw = if stacked { 560.0 } else { 260.0 };
            let mut c_els: Vec<AnyElement> = Vec::new();

            for (disp_i, &orig_i) in choice_order.iter().enumerate() {
                let Some(choice_txt) = card.choices.get(orig_i) else {
                    continue;
                };
                let is_sel = picked == Some(disp_i);
                let is_right = orig_i == card.answer_index;

                let (bg, border, fg, hex_fg, badge_ic, dim) = if show_fb {
                    if is_right {
                        (
                            c(MCQ_CORRECT_BG),
                            c(ACCENT),
                            c(TEXT_PRIMARY),
                            "#E8E8E8",
                            Some(("check-circle", c(ACCENT))),
                            1.0,
                        )
                    } else if is_sel {
                        (
                            c(MCQ_WRONG_BG),
                            c(DANGER),
                            c(TEXT_PRIMARY),
                            "#E8E8E8",
                            Some(("x-circle", c(DANGER))),
                            1.0,
                        )
                    } else {
                        (
                            c(0x0E0E0E_FF),
                            c(BORDER_SUBTLE),
                            c(0x444444_FF),
                            "#444444",
                            None,
                            0.50,
                        )
                    }
                } else if is_sel {
                    (c(MCQ_CORRECT_BG), c(ACCENT), c(TEXT_PRIMARY), "#E8E8E8", None, 1.0)
                } else {
                    (c(0x121212_FF), c(0x2C2C2C_FF), c(TEXT_SECONDARY), "#B4B4B4", None, 1.0)
                };

                let mut btn = div()
                    .id(("tq-choice", q_idx * 16 + disp_i))
                    .w_full()
                    .min_h(px(50.0))
                    .px(px(14.0))
                    .py(px(11.0))
                    .rounded(px(9.0))
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .opacity(dim)
                    .when(show_fb && is_right, |d| d.shadow(mcq_correct_glow_shadow()))
                    .when(show_fb && is_sel && !is_right, |d| d.shadow(mcq_wrong_glow_shadow()))
                    .when(!show_fb, |this| {
                        this.cursor_pointer()
                            .hover(|s| {
                                s.bg(c(0x1C1C1C_FF))
                                    .border_color(c(BORDER_ACCENT))
                                    .text_color(c(TEXT_PRIMARY))
                            })
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.looksfam_test_select(q_idx, disp_i, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .size(px(24.0))
                                    .rounded(px(5.0))
                                    .bg(if (show_fb && is_right) || (!show_fb && is_sel) {
                                        c(ACCENT)
                                    } else if show_fb && is_sel {
                                        c(DANGER)
                                    } else {
                                        rgba(0x000000_00).into()
                                    })
                                    .border_1()
                                    .border_color(if (show_fb && is_right) || (!show_fb && is_sel) {
                                        c(ACCENT)
                                    } else if show_fb && is_sel {
                                        c(DANGER)
                                    } else {
                                        c(BORDER_STRONG)
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if (show_fb && is_right) || (!show_fb && is_sel) {
                                        c(TEXT_ON_LIGHT)
                                    } else {
                                        c(TEXT_SECONDARY)
                                    })
                                    .child(letters.get(disp_i).copied().unwrap_or("?")),
                            )
                            .child(div().flex_1().min_w_0().child(math_or_text_view(
                                choice_txt,
                                14.5,
                                max_cw,
                                fg,
                                hex_fg,
                            ))),
                    );
                if let Some((ic, col)) = badge_ic {
                    btn = btn.child(icon(ic, 16.0, col));
                }
                c_els.push(btn.into_any_element());
            }

            let choices_grid = if stacked {
                let mut col = div().flex().flex_col().gap(px(8.0)).w_full();
                for el in c_els {
                    col = col.child(el);
                }
                col
            } else {
                let mut col = div().flex().flex_col().gap(px(8.0)).w_full();
                let mut it = c_els.into_iter();
                while let Some(l) = it.next() {
                    let mut r = div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .gap(px(10.0))
                        .child(div().flex_1().min_w_0().child(l));
                    if let Some(rr) = it.next() {
                        r = r.child(div().flex_1().min_w_0().child(rr));
                    } else {
                        r = r.child(div().flex_1().min_w_0());
                    }
                    col = col.child(r);
                }
                col
            };

            let q_img = card
                .image_path
                .as_deref()
                .and_then(|p| self.services.resolve_image(p));
            let sol_img = card
                .solution_image_path
                .as_deref()
                .and_then(|p| self.services.resolve_image(p));

            let card_border = if show_fb {
                if is_correct {
                    c(BORDER_ACCENT)
                } else {
                    c(DANGER_BORDER)
                }
            } else if is_answered {
                c(BORDER_STRONG)
            } else {
                c(BORDER_SUBTLE)
            };

            let mut q_card = div()
                .id(("test-q-card", q_idx))
                .w_full()
                .max_w(px(780.0))
                .flex_shrink_0()
                .p(px(24.0))
                .rounded(px(12.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(card_border)
                .overflow_hidden()
                .flex()
                .flex_col()
                .gap(px(16.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.5))
                                .rounded(px(5.0))
                                .bg(c(ACCENT_TINT))
                                .border_1()
                                .border_color(c(BORDER_ACCENT))
                                .text_size(px(10.5))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(ACCENT))
                                .child(format!("QUESTION {}", q_idx + 1)),
                        )
                        .child(icon_button(
                            ("tq-bm", q_idx),
                            if is_bm { "bookmark-filled" } else { "bookmark" },
                            is_bm,
                            c(ACCENT),
                            cx.listener(move |this, _, _, cx| {
                                this.toggle_bookmark(&card_id_bm, cx);
                            }),
                        )),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(px(17.0))
                        .font_weight(FontWeight::MEDIUM)
                        .line_height(relative(1.5))
                        .text_color(c(TEXT_PRIMARY))
                        .child(format_rich_text(&card.question)),
                );

            if let Some(p) = q_img {
                let zp = p.clone();
                q_card = q_card.child(constrained_image(
                    ("tq-img", q_idx),
                    p,
                    620.0,
                    240.0,
                    cx.listener(move |this, _, _, cx| {
                        this.lightbox_image = Some(zp.clone());
                        cx.notify();
                    }),
                ));
            }
            q_card = q_card.child(choices_grid);

            if show_fb && (!card.explanation.trim().is_empty() || sol_img.is_some()) {
                let mut inner = div().flex().flex_col().gap(px(8.0)).child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(ACCENT))
                        .child("SOLUTION"),
                );
                if !card.explanation.trim().is_empty() {
                    inner = inner.child(rich_text_block(&card.explanation, 13.5, c(TEXT_PRIMARY)));
                }
                if let Some(sp) = sol_img {
                    let zp = sp.clone();
                    inner = inner.child(constrained_image(
                        ("tq-sol-img", q_idx),
                        sp,
                        600.0,
                        220.0,
                        cx.listener(move |this, _, _, cx| {
                            this.lightbox_image = Some(zp.clone());
                            cx.notify();
                        }),
                    ));
                }
                q_card = q_card.child(accent_left_card(c(ACCENT), c(BG_BUTTON_DARK), inner));
            }

            questions_col = questions_col.child(q_card);
        }

        // Bottom Submit Exam button at end of scroll list
        questions_col = questions_col.child(
            div()
                .w_full()
                .max_w(px(780.0))
                .py(px(16.0))
                .flex()
                .justify_center()
                .child(lab_button(
                    "test-submit-bottom",
                    format!("Submit Exam ({answered}/{total} answered)"),
                    Some("check"),
                    BtnVariant::SolidAccent,
                    cx.listener(|this, _, _, cx| {
                        if let LooksFamMode::Test(ref mut s) = this.looksfam.mode {
                            s.confirm_submit_open = true;
                            cx.notify();
                        }
                    }),
                )),
        );

        let mut body = div().flex_1().w_full().overflow_hidden().flex();
        if let Some(rail) = nav_rail {
            body = body.child(
                div()
                    .p(px(12.0))
                    .h_full()
                    .flex()
                    .child(
                        div()
                            .h_full()
                            .rounded(px(12.0))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .overflow_hidden()
                            .flex()
                            .child(rail),
                    ),
            );
        }
        body = body.child(questions_col);

        let unanswered = total.saturating_sub(answered);
        let mut root = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(body);

        if sess.confirm_submit_open {
            root = root.child(
                div()
                    .id("test-submit-confirm-backdrop")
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
                            .max_w(px(440.0))
                            .p(px(24.0))
                            .rounded(px(14.0))
                            .bg(c(BG_SURFACE))
                            .border_1()
                            .border_color(if unanswered > 0 {
                                c(WARN)
                            } else {
                                c(BORDER_ACCENT)
                            })
                            .shadow(card_shadows())
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Submit Exam?"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(if unanswered > 0 {
                                        format!(
                                            "You have answered {answered} of {total} questions ({unanswered} unanswered). Unanswered questions will be marked incorrect."
                                        )
                                    } else {
                                        format!(
                                            "All {total} questions answered. Ready to grade your exam?"
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .pt(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(8.0))
                                    .child(lab_button(
                                        "test-confirm-cancel",
                                        "Keep Working",
                                        None,
                                        BtnVariant::Secondary,
                                        cx.listener(|this, _, _, cx| {
                                            if let LooksFamMode::Test(ref mut s) =
                                                this.looksfam.mode
                                            {
                                                s.confirm_submit_open = false;
                                                cx.notify();
                                            }
                                        }),
                                    ))
                                    .child(lab_button(
                                        "test-confirm-yes",
                                        "Submit Now",
                                        Some("check"),
                                        BtnVariant::SolidAccent,
                                        cx.listener(|this, _, _, cx| this.looksfam_test_submit(cx)),
                                    )),
                            ),
                    ),
            );
        }

        if sess.confirm_exit_open {
            root = root.child(
                div()
                    .id("test-exit-confirm-backdrop")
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
                            .max_w(px(420.0))
                            .p(px(24.0))
                            .rounded(px(14.0))
                            .bg(c(BG_SURFACE))
                            .border_1()
                            .border_color(c(DANGER_BORDER))
                            .shadow(card_shadows())
                            .flex()
                            .flex_col()
                            .gap(px(14.0))
                            .child(
                                div()
                                    .font_family(font_display())
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child("Exit Test Session?"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(c(TEXT_SECONDARY))
                                    .child(format!(
                                        "You have answered {answered} of {total} questions. Leaving now discards this unsubmitted test."
                                    )),
                            )
                            .child(
                                div()
                                    .pt(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(8.0))
                                    .child(lab_button(
                                        "test-exit-cancel",
                                        "Keep Working",
                                        None,
                                        BtnVariant::Secondary,
                                        cx.listener(|this, _, _, cx| {
                                            if let LooksFamMode::Test(ref mut s) =
                                                this.looksfam.mode
                                            {
                                                s.confirm_exit_open = false;
                                                cx.notify();
                                            }
                                        }),
                                    ))
                                    .child(lab_button(
                                        "test-exit-confirm",
                                        "Exit Test",
                                        Some("arrow-left"),
                                        BtnVariant::Danger,
                                        cx.listener(|this, _, _, cx| {
                                            this.looksfam.mode = LooksFamMode::Browser;
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    ),
            );
        }

        root.into_any_element()
    }
}
