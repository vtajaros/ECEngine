use std::collections::{BTreeSet, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

use ecengine_core::ai::{ExplainFlashcardPayload, GroqClient};
use ecengine_core::db::{get_cards_with_progress, today_local_day};
use ecengine_core::decks::{delete_topic, toggle_favorite};
use ecengine_core::math::format_rich_text;
use ecengine_core::progress::{save_progress, SaveProgressInput};
use ecengine_core::sm2::{calculate_sm2, next_review_date_str};
use gpui::{
    div, prelude::FluentBuilder, px, relative, rgba, uniform_list, AnyElement, AppContext,
    ClipboardItem, Context, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, StatefulInteractiveElement, Styled, UniformListScrollHandle, Window,
};
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement;
use rand::seq::SliceRandom;

use crate::app::{EcEngineApp, NavTab};
use crate::audio::SoundCue;
use crate::components::{
    ai_explanation_panel, animate_flip_fold_out, animate_flip_unfold_in, animate_slide_in,
    build_text_explanation_prompt, build_visual_breakdown_prompt, constrained_image,
    get_context_split_button, icon, icon_button, kbd_cap, lab_button, rich_text_block,
    stacked_deck_card, study_progress_bar, subject_badge, subject_filter_pill, toggle_switch_row,
    typst_math_view, BtnVariant, ContextPromptData,
};
use crate::folder_panel::{deck_matches_folder, DragDeck};
use crate::models::{DeckItem, ParsedStudyCard};
use crate::theme::{
    c, card_shadows, ACCENT, ACCENT_TINT, BG_BUTTON_DARK, BG_SIDEBAR, BG_SURFACE, BG_SURFACE_ALT,
    BORDER_ACCENT, BORDER_DEFAULT, BORDER_STRONG, BORDER_SUBTLE, DANGER, DANGER_BORDER,
    DANGER_TINT, FONT_MONO, INFO, TEXT_MUTED, TEXT_ON_LIGHT, TEXT_PRIMARY, TEXT_SECONDARY, WARN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlipPhase {
    Idle,
    FoldingOut,
    UnfoldingIn,
}

#[derive(Debug, Clone)]
pub struct FlashCardModalSettings {
    pub shuffle_cards: bool,
    pub swapped_terms: bool,
    pub bookmarked_only: bool,
    pub tts_enabled: bool,
    pub autoplay: bool,
    pub autoplay_delay_ms: u64,
}

impl Default for FlashCardModalSettings {
    fn default() -> Self {
        Self {
            shuffle_cards: false,
            swapped_terms: false,
            bookmarked_only: false,
            tts_enabled: false,
            autoplay: false,
            autoplay_delay_ms: 2000,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ReviewCounts {
    pub again: usize,
    pub hard: usize,
    pub good: usize,
    pub easy: usize,
}

#[derive(Debug, Clone)]
pub struct FlipSession {
    pub deck_id: String,
    pub deck_name: String,
    pub preview_mode: bool,
    pub cards: Vec<ParsedStudyCard>,
    pub index: usize,
    pub flipped: bool,
    pub swapped: bool,
    pub tts_enabled: bool,
    pub autoplay: bool,
    pub autoplay_delay_ms: u64,
    pub autoplay_nonce: usize,
    pub flip_phase: FlipPhase,
    pub finished: bool,
    pub counts: ReviewCounts,
    pub card_started_at: Instant,
    pub ai_text: Option<String>,
    pub ai_loading: bool,
    pub flip_nonce: usize,
    pub slide_nonce: usize,
    pub slide_dir: i8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashcardsSortBy {
    Date,
    Title,
    Mastery,
}

pub struct FlashcardsState {
    pub search_input: Entity<InputState>,
    pub subject_filter: Option<String>,
    pub folder_filter: Option<String>,
    pub formulas_mode: bool,
    pub include_mcq: bool,
    pub favorites_only: bool,
    pub sort_by: FlashcardsSortBy,
    pub sort_desc: bool,
    pub selected_tags: HashSet<String>,
    pub show_filters: bool,
    pub armed_delete_deck_id: Option<String>,
    pub list_scroll_handle: UniformListScrollHandle,

    pub settings_modal_deck: Option<(String, String)>,
    pub modal_settings: FlashCardModalSettings,

    pub session: Option<FlipSession>,
}

impl FlashcardsState {
    pub fn new(window: &mut Window, cx: &mut Context<EcEngineApp>, include_mcq: bool) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search flashcard or formula decks...")
        });
        Self {
            search_input,
            subject_filter: None,
            folder_filter: None,
            formulas_mode: false,
            include_mcq,
            favorites_only: false,
            sort_by: FlashcardsSortBy::Date,
            sort_desc: true,
            selected_tags: HashSet::new(),
            show_filters: false,
            armed_delete_deck_id: None,
            list_scroll_handle: UniformListScrollHandle::new(),
            settings_modal_deck: None,
            modal_settings: FlashCardModalSettings::default(),
            session: None,
        }
    }
}

fn format_created_date(ts: Option<i64>) -> String {
    let Some(secs) = ts else {
        return String::new();
    };
    chrono::DateTime::from_timestamp(secs, 0)
        .map(|dt| dt.format("%b %d, %Y").to_string().to_uppercase())
        .unwrap_or_default()
}

impl EcEngineApp {
    pub fn flashcards_open_settings_modal(
        &mut self,
        deck_id: String,
        deck_name: String,
        cx: &mut Context<Self>,
    ) {
        self.flashcards.modal_settings.tts_enabled = self.ui_state.tts_enabled;
        self.flashcards.modal_settings.bookmarked_only = false;
        self.flashcards.settings_modal_deck = Some((deck_id, deck_name));
        cx.notify();
    }

    pub fn flashcards_start_deck_with_settings(
        &mut self,
        deck_id: &str,
        deck_name: String,
        settings: FlashCardModalSettings,
        preview_mode: bool,
        cx: &mut Context<Self>,
    ) {
        let id = deck_id.to_string();
        let rows = self
            .services
            .db
            .call_blocking(move |conn| get_cards_with_progress(conn, &id, false))
            .unwrap_or_default();

        let formulas_only = self.flashcards.formulas_mode;
        let include_mcq = self.flashcards.include_mcq;
        let mut cards: Vec<ParsedStudyCard> = rows
            .iter()
            .filter(|r| {
                if formulas_only {
                    r.card_type == "formula"
                } else if include_mcq {
                    true
                } else {
                    r.card_type != "mcq"
                }
            })
            .filter_map(ParsedStudyCard::from_progress_row)
            .collect();

        if settings.bookmarked_only {
            cards.retain(|c| self.ui_state.bookmarked_ids.contains(&c.id));
        }
        if cards.is_empty() {
            self.set_toast(
                if settings.bookmarked_only {
                    "No bookmarked cards in this deck."
                } else {
                    "No matching study cards in this deck."
                },
                true,
                cx,
            );
            return;
        }

        if settings.shuffle_cards {
            let mut rng = rand::thread_rng();
            cards.shuffle(&mut rng);
        }

        let first_speak = if settings.tts_enabled {
            cards.first().map(|c| {
                if settings.swapped_terms {
                    format_rich_text(&c.back)
                } else {
                    format_rich_text(&c.front)
                }
            })
        } else {
            None
        };

        let autoplay_on = settings.autoplay && !preview_mode;
        self.flashcards.settings_modal_deck = None;
        self.flashcards.armed_delete_deck_id = None;
        self.flashcards.session = Some(FlipSession {
            deck_id: deck_id.to_string(),
            deck_name,
            preview_mode,
            cards,
            index: 0,
            flipped: false,
            swapped: settings.swapped_terms,
            tts_enabled: settings.tts_enabled,
            autoplay: autoplay_on,
            autoplay_delay_ms: settings.autoplay_delay_ms,
            autoplay_nonce: 1,
            flip_phase: FlipPhase::Idle,
            finished: false,
            counts: ReviewCounts::default(),
            card_started_at: Instant::now(),
            ai_text: None,
            ai_loading: false,
            flip_nonce: 1,
            slide_nonce: 1,
            slide_dir: 0,
        });

        if let Some(txt) = first_speak {
            self.speak_text(txt, cx);
        }
        if autoplay_on {
            self.flashcards_schedule_autoplay_tick(cx);
        }
        cx.notify();
    }

    fn flashcards_schedule_autoplay_tick(&mut self, cx: &mut Context<Self>) {
        let Some(ref mut sess) = self.flashcards.session else {
            return;
        };
        if !sess.autoplay || sess.finished {
            return;
        }
        sess.autoplay_nonce += 1;
        let nonce = sess.autoplay_nonce;
        let delay = Duration::from_millis(sess.autoplay_delay_ms.max(1000));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |app, cx| {
                let action = app.flashcards.session.as_ref().and_then(|s| {
                    if !s.autoplay || s.finished || s.autoplay_nonce != nonce {
                        return None;
                    }
                    Some(s.flipped)
                });
                match action {
                    Some(false) => {
                        app.flashcards_flip(cx);
                        app.flashcards_schedule_autoplay_tick(cx);
                    }
                    Some(true) => {
                        let at_end = app
                            .flashcards
                            .session
                            .as_ref()
                            .map(|s| s.index + 1 >= s.cards.len())
                            .unwrap_or(true);
                        if at_end {
                            if let Some(ref mut s) = app.flashcards.session {
                                s.autoplay = false;
                                s.finished = true;
                            }
                            app.sound.play(SoundCue::Finish);
                            cx.notify();
                        } else {
                            app.flashcards_step(1, cx);
                            app.flashcards_schedule_autoplay_tick(cx);
                        }
                    }
                    None => {}
                }
            });
        })
        .detach();
    }

    /// Physical 2-phase interruptible vertical card flip (~430ms total, shared by Flashcards & Formulas):
    /// Phase 1 (~190ms) folds outgoing face vertically toward the spine -> swaps face at midpoint ->
    /// Phase 2 (~240ms ease-out quint) unfolds incoming face smoothly back to full height.
    pub fn flashcards_flip(&mut self, cx: &mut Context<Self>) {
        self.services.tts.kill_all();
        let Some(ref mut sess) = self.flashcards.session else {
            return;
        };
        if sess.finished {
            return;
        }
        self.sound.play(SoundCue::Flip);

        if sess.flip_phase == FlipPhase::FoldingOut {
            sess.flipped = !sess.flipped;
            sess.flip_phase = FlipPhase::UnfoldingIn;
            sess.flip_nonce += 1;
            let unfold_nonce = sess.flip_nonce;
            cx.notify();
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(245))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    if let Some(ref mut s) = app.flashcards.session {
                        if s.flip_nonce == unfold_nonce {
                            s.flip_phase = FlipPhase::Idle;
                            cx.notify();
                        }
                    }
                });
            })
            .detach();
            return;
        }

        sess.flip_phase = FlipPhase::FoldingOut;
        sess.flip_nonce += 1;
        let fold_nonce = sess.flip_nonce;
        cx.notify();

        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(190))
                .await;
            let mut next_nonce = None;
            let _ = this.update(cx, |app, cx| {
                if let Some(ref mut s) = app.flashcards.session {
                    if s.flip_nonce == fold_nonce {
                        s.flipped = !s.flipped;
                        s.flip_phase = FlipPhase::UnfoldingIn;
                        s.flip_nonce += 1;
                        next_nonce = Some(s.flip_nonce);
                        cx.notify();
                    }
                }
            });

            if let Some(unfold_nonce) = next_nonce {
                cx.background_executor()
                    .timer(Duration::from_millis(245))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    if let Some(ref mut s) = app.flashcards.session {
                        if s.flip_nonce == unfold_nonce {
                            s.flip_phase = FlipPhase::Idle;
                            cx.notify();
                        }
                    }
                });
            }
        })
        .detach();
    }

    pub fn flashcards_step(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.services.tts.kill_all();
        let mut speak_next = None;
        if let Some(ref mut sess) = self.flashcards.session {
            let next = (sess.index as isize + delta)
                .clamp(0, sess.cards.len().saturating_sub(1) as isize) as usize;
            if next != sess.index {
                sess.index = next;
                sess.flipped = false;
                sess.flip_phase = FlipPhase::Idle;
                sess.ai_text = None;
                sess.ai_loading = false;
                sess.card_started_at = Instant::now();
                sess.flip_nonce += 1;
                sess.slide_nonce += 1;
                sess.slide_dir = if delta > 0 { 1 } else { -1 };
                if sess.tts_enabled {
                    if let Some(c) = sess.cards.get(next) {
                        speak_next = Some(if sess.swapped {
                            format_rich_text(&c.back)
                        } else {
                            format_rich_text(&c.front)
                        });
                    }
                }
            }
        }
        if let Some(txt) = speak_next {
            self.speak_text(txt, cx);
        }
        cx.notify();
    }

    pub fn flashcards_rate(&mut self, quality: u8, cx: &mut Context<Self>) {
        let mut save_payload = None;
        let mut advance = false;
        let mut finished_now = false;

        // Exact Electron FlashcardSession.tsx: ONLY rating 1 ("Again") plays wrong sound;
        // Hard (2), Good (3), Easy (4) play clean correct chime!
        let is_again = quality == 1;
        let is_good = quality >= 3;

        if let Some(ref mut sess) = self.flashcards.session {
            if sess.preview_mode || sess.finished {
                return;
            }
            if let Some(card) = sess.cards.get_mut(sess.index) {
                let res = calculate_sm2(
                    quality as i64,
                    card.repetitions,
                    card.interval,
                    card.ease_factor,
                );
                let next_review = next_review_date_str(res.interval);
                card.ease_factor = res.ease_factor;
                card.repetitions = res.repetitions;
                card.interval = res.interval;
                card.next_review = Some(next_review.clone());

                match quality {
                    1 => sess.counts.again += 1,
                    2 => sess.counts.hard += 1,
                    3 => sess.counts.good += 1,
                    _ => sess.counts.easy += 1,
                }

                let last_result = match quality {
                    1 => "again",
                    2 => "hard",
                    3 => "good",
                    _ => "easy",
                };
                let elapsed_ms = sess.card_started_at.elapsed().as_secs_f64() * 1000.0;
                save_payload = Some(SaveProgressInput {
                    card_id: card.id.clone(),
                    ease_factor: res.ease_factor,
                    interval: res.interval,
                    repetitions: res.repetitions,
                    next_review,
                    last_reviewed: today_local_day(),
                    correct_increment: if is_good { 1 } else { 0 },
                    last_result: last_result.into(),
                    quality: Some(quality as i64),
                    response_ms: Some(elapsed_ms),
                    answered_at: Some(chrono::Utc::now().timestamp_millis() as f64),
                    mode: if card.card_type == "formula" {
                        "formula".into()
                    } else {
                        "flashcard".into()
                    },
                });
                advance = true;
            }
        }

        if let Some(payload) = save_payload {
            let _ = self
                .services
                .db
                .call_blocking(move |conn| save_progress(conn, &payload));
        }

        if advance {
            let at_end = self
                .flashcards
                .session
                .as_ref()
                .map(|s| s.index + 1 >= s.cards.len())
                .unwrap_or(false);
            if at_end {
                if let Some(ref mut s) = self.flashcards.session {
                    s.finished = true;
                    s.autoplay = false;
                }
                finished_now = true;
                self.reload_library();
            } else {
                self.flashcards_step(1, cx);
            }
        }

        self.sound.play(if finished_now {
            SoundCue::Finish
        } else if is_again {
            SoundCue::Wrong
        } else {
            SoundCue::Correct
        });
        cx.notify();
    }

    /// Requests AI explanation — strictly gated to AFTER the card has been flipped!
    pub fn flashcards_request_ai(&mut self, cx: &mut Context<Self>) {
        let req = match &mut self.flashcards.session {
            Some(sess) => {
                if !sess.flipped || sess.ai_loading {
                    return;
                }
                let Some(card) = sess.cards.get(sess.index) else {
                    return;
                };
                sess.ai_loading = true;
                sess.ai_text = None;
                let def_str = card
                    .latex
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| card.back.clone());
                ExplainFlashcardPayload {
                    term: card.front.clone(),
                    definition: def_str,
                }
            }
            None => return,
        };
        cx.notify();

        let groq: GroqClient = self.services.groq.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let result = rt
                .spawn(async move { groq.explain_flashcard(&req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(ref mut sess) = app.flashcards.session {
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

    pub fn flashcards_handle_key(&mut self, key: &str, cx: &mut Context<Self>) {
        if key == "escape" && self.flashcards.settings_modal_deck.is_some() {
            self.flashcards.settings_modal_deck = None;
            cx.notify();
            return;
        }
        let Some(sess) = self.flashcards.session.clone() else {
            return;
        };
        if sess.finished {
            if key == "escape" {
                self.flashcards.session = None;
                cx.notify();
            }
            return;
        }
        match key {
            "space" | "enter" => self.flashcards_flip(cx),
            "1" if sess.flipped && !sess.preview_mode => self.flashcards_rate(1, cx),
            "2" if sess.flipped && !sess.preview_mode => self.flashcards_rate(2, cx),
            "3" if sess.flipped && !sess.preview_mode => self.flashcards_rate(3, cx),
            "4" if sess.flipped && !sess.preview_mode => self.flashcards_rate(4, cx),
            // Right arrow only advances in Preview mode (SM-2 study requires picking a rating!)
            "right" if sess.preview_mode => self.flashcards_step(1, cx),
            "left" => self.flashcards_step(-1, cx),
            "b" => {
                if let Some(card) = sess.cards.get(sess.index) {
                    self.toggle_bookmark(&card.id, cx);
                }
            }
            "e" if sess.flipped => self.flashcards_request_ai(cx),
            "escape" => {
                self.services.tts.kill_all();
                self.flashcards.session = None;
                self.reload_library();
                cx.notify();
            }
            _ => {}
        }
    }

    pub fn render_flashcards(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.flashcards.session.is_some() {
            return self.render_flip_stage(cx);
        }
        self.render_flashcards_browser(cx)
    }

    fn render_flashcards_deck_card(
        &self,
        deck: &DeckItem,
        idx: usize,
        formulas_mode: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let d_id = deck.id.clone();
        let d_name = deck.name.clone();
        let d_prev_id = deck.id.clone();
        let d_prev_name = deck.name.clone();
        let d_edit = deck.id.clone();
        let d_fav = deck.id.clone();
        let d_del = deck.id.clone();
        let d_del_name = deck.name.clone();
        let d_pdf_id = deck.id.clone();
        let d_pdf_name = deck.name.clone();
        let d_bm_id = deck.id.clone();
        let d_bm_name = deck.name.clone();

        let is_delete_armed =
            self.flashcards.armed_delete_deck_id.as_deref() == Some(deck.id.as_str());
        let mastery_pct = (deck.mastery.clamp(0.0, 1.0) * 100.0).round() as u32;
        let deck_type_tag = if formulas_mode || deck.is_formula_only() {
            "FORMULA"
        } else if deck.types.len() > 1 {
            "MIX"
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
                    .child(icon_button(
                        ("fc-fav-btn", idx),
                        if deck.is_favorite {
                            "star-filled"
                        } else {
                            "star"
                        },
                        deck.is_favorite,
                        c(ACCENT),
                        cx.listener(move |this, _, _, cx| {
                            let id = d_fav.clone();
                            let _ = this
                                .services
                                .db
                                .call_blocking(move |conn| toggle_favorite(conn, &id));
                            this.reload_library();
                            cx.notify();
                        }),
                    ))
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
                    .when(!created_label.is_empty(), |this| {
                        this.child(
                            div()
                                .text_size(px(10.0))
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_MUTED))
                                .child(created_label),
                        )
                    }),
            );

        let mut actions = div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .flex_shrink_0()
            .child(lab_button(
                ("fc-study", idx),
                if formulas_mode { "Drill" } else { "Learn" },
                Some("play"),
                BtnVariant::DeckAction,
                cx.listener(move |this, _, _, cx| {
                    this.flashcards_open_settings_modal(d_id.clone(), d_name.clone(), cx);
                }),
            ))
            .when(formulas_mode, |this| {
                this.child(lab_button(
                    ("fc-preview", idx),
                    "Preview",
                    Some("eye"),
                    BtnVariant::DeckAction,
                    cx.listener(move |this, _, _, cx| {
                        this.flashcards_start_deck_with_settings(
                            &d_prev_id,
                            d_prev_name.clone(),
                            FlashCardModalSettings::default(),
                            true,
                            cx,
                        );
                    }),
                ))
            });

        if deck.bookmark_count > 0 {
            let bm_label = if deck.bookmark_count > 9 {
                "9+".to_string()
            } else {
                deck.bookmark_count.to_string()
            };
            actions = actions.child(
                div()
                    .id(("fc-bm-badge", idx))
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
                        let cfg = FlashCardModalSettings {
                            bookmarked_only: true,
                            ..FlashCardModalSettings::default()
                        };
                        this.flashcards_start_deck_with_settings(
                            &d_bm_id,
                            d_bm_name.clone(),
                            cfg,
                            false,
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

        actions = actions
            .child(icon_button(
                ("fc-print", idx),
                "scroll-text",
                false,
                c(ACCENT),
                cx.listener(move |this, _, _, cx| {
                    this.export_deck_pdf(&d_pdf_id, &d_pdf_name, cx);
                }),
            ))
            .child(icon_button(
                ("fc-edit", idx),
                "edit",
                false,
                c(ACCENT),
                cx.listener(move |this, _, window, cx| {
                    this.flashcards.armed_delete_deck_id = None;
                    this.editor_load_deck(&d_edit, window, cx);
                    this.switch_nav(NavTab::Editor, cx);
                }),
            ))
            .child(if is_delete_armed {
                lab_button(
                    ("fc-del-confirm", idx),
                    "Confirm",
                    Some("trash"),
                    BtnVariant::Danger,
                    cx.listener(move |this, _, _, cx| {
                        let id = d_del.clone();
                        let res = this
                            .services
                            .db
                            .call_blocking(move |conn| delete_topic(conn, &id));
                        this.flashcards.armed_delete_deck_id = None;
                        match res {
                            Ok(()) => {
                                this.reload_library();
                                this.set_toast(
                                    format!("Deleted deck \"{d_del_name}\""),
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
                    .id(("fc-del-arm", idx))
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
                        this.flashcards.armed_delete_deck_id = Some(d_del.clone());
                        cx.notify();
                    }))
                    .child(icon("trash", 14.0, c(TEXT_MUTED)))
                    .into_any_element()
            });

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

        let drag_deck = DragDeck {
            topic_id: deck.id.clone(),
            name: deck.name.clone(),
        };
        div()
            .id(("fc-deck-drag", idx))
            .w_full()
            .h(px(224.0))
            .px(px(28.0))
            .pb(px(18.0))
            .on_drag(drag_deck, |drag, _, _, cx| {
                let lbl = drag.name.clone();
                cx.new(|_| crate::folder_panel::DragDeckPreview { label: lbl })
            })
            .child(stacked_deck_card(("fc-deck-card", idx), body))
            .into_any_element()
    }

    fn render_flashcard_settings_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (deck_id, deck_name) = self.flashcards.settings_modal_deck.clone()?;
        let s = self.flashcards.modal_settings.clone();

        let mut body = div()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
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
                        "fcm-shuf",
                        "Shuffle Cards",
                        "shuffle",
                        s.shuffle_cards,
                        cx.listener(|this, _, _, cx| {
                            this.flashcards.modal_settings.shuffle_cards =
                                !this.flashcards.modal_settings.shuffle_cards;
                            cx.notify();
                        }),
                    ))
                    .child(toggle_switch_row(
                        "fcm-swap",
                        "Swap Term / Definition",
                        "rotate",
                        s.swapped_terms,
                        cx.listener(|this, _, _, cx| {
                            this.flashcards.modal_settings.swapped_terms =
                                !this.flashcards.modal_settings.swapped_terms;
                            cx.notify();
                        }),
                    ))
                    .child(toggle_switch_row(
                        "fcm-bm",
                        "Bookmarked Only",
                        "bookmark",
                        s.bookmarked_only,
                        cx.listener(|this, _, _, cx| {
                            this.flashcards.modal_settings.bookmarked_only =
                                !this.flashcards.modal_settings.bookmarked_only;
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child("AUTOPLAY & VOICE"),
                    )
                    .child(toggle_switch_row(
                        "fcm-auto",
                        "Auto-Advance Cards",
                        "clock",
                        s.autoplay,
                        cx.listener(|this, _, _, cx| {
                            this.flashcards.modal_settings.autoplay =
                                !this.flashcards.modal_settings.autoplay;
                            cx.notify();
                        }),
                    ))
                    .when(s.autoplay, |this| {
                        let mut pills = div().flex().items_center().gap(px(6.0));
                        for (di, (lbl, ms)) in [
                            ("1.5s", 1500u64),
                            ("2s", 2000),
                            ("3s", 3000),
                            ("5s", 5000),
                            ("10s", 10000),
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            let active = s.autoplay_delay_ms == ms;
                            pills = pills.child(lab_button(
                                ("fcm-delay", di),
                                lbl,
                                None,
                                if active {
                                    BtnVariant::Primary
                                } else {
                                    BtnVariant::Secondary
                                },
                                cx.listener(move |this, _, _, cx| {
                                    this.flashcards.modal_settings.autoplay_delay_ms = ms;
                                    cx.notify();
                                }),
                            ));
                        }
                        this.child(
                            div()
                                .p(px(10.0))
                                .rounded(px(8.0))
                                .bg(c(BG_SURFACE_ALT))
                                .border_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(c(TEXT_SECONDARY))
                                        .child("Delay per side"),
                                )
                                .child(pills),
                        )
                    })
                    .child(toggle_switch_row(
                        "fcm-tts",
                        "Read Terms Aloud (TTS)",
                        "volume",
                        s.tts_enabled,
                        cx.listener(|this, _, _, cx| {
                            this.flashcards.modal_settings.tts_enabled =
                                !this.flashcards.modal_settings.tts_enabled;
                            cx.notify();
                        }),
                    )),
            );

        let _ = &mut body;

        Some(
            div()
                .id("fc-settings-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000_CC))
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.flashcards.settings_modal_deck = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("fc-settings-dialog")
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
                                                        .child("FLASHCARD SETTINGS"),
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
                                    "fcm-close",
                                    "x",
                                    false,
                                    c(TEXT_PRIMARY),
                                    cx.listener(|this, _, _, cx| {
                                        this.flashcards.settings_modal_deck = None;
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
                                .justify_between()
                                .gap(px(10.0))
                                .child({
                                    let exp_id = deck_id.clone();
                                    let exp_name = deck_name.clone();
                                    lab_button(
                                        "fcm-export-apkg",
                                        "Export .apkg",
                                        Some("download"),
                                        BtnVariant::Secondary,
                                        cx.listener(move |this, _, _, cx| {
                                            this.flashcards.settings_modal_deck = None;
                                            this.anki_export_decks_picker(
                                                Some(vec![exp_id.clone()]),
                                                None,
                                                exp_name.clone(),
                                                false,
                                                cx,
                                            );
                                        }),
                                    )
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(lab_button(
                                            "fcm-cancel",
                                            "Cancel",
                                            None,
                                            BtnVariant::Secondary,
                                            cx.listener(|this, _, _, cx| {
                                                this.flashcards.settings_modal_deck = None;
                                                cx.notify();
                                            }),
                                        ))
                                        .child(lab_button(
                                            "fcm-start",
                                            "Start Session",
                                            Some("play"),
                                            BtnVariant::SolidAccent,
                                            cx.listener(move |this, _, _, cx| {
                                                let cfg = this.flashcards.modal_settings.clone();
                                                this.flashcards_start_deck_with_settings(
                                                    &deck_id,
                                                    deck_name.clone(),
                                                    cfg,
                                                    false,
                                                    cx,
                                                );
                                            }),
                                        )),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_flashcards_browser(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let formulas_mode = self.flashcards.formulas_mode;
        let include_mcq = self.flashcards.include_mcq;
        let query = self.flashcards.search_input.read(cx).value().to_lowercase();
        let subj_filter = self.flashcards.subject_filter.clone();
        let folder_filter = self.flashcards.folder_filter.clone();
        let fav_only = self.flashcards.favorites_only;
        let sort_by = self.flashcards.sort_by;
        let sort_desc = self.flashcards.sort_desc;
        let selected_tags = self.flashcards.selected_tags.clone();
        let show_filters = self.flashcards.show_filters;

        let scope_decks: Vec<_> = self
            .decks
            .iter()
            .filter(|d| {
                if formulas_mode {
                    d.types.iter().any(|t| t == "formula")
                } else if include_mcq {
                    true
                } else {
                    d.has_flashcard_or_formula() && !d.is_formula_only()
                }
            })
            .cloned()
            .collect();

        let mut available_tags: BTreeSet<String> = self
            .config
            .source_tags
            .iter()
            .cloned()
            .collect();
        for d in &scope_decks {
            for t in &d.tags {
                available_tags.insert(t.clone());
            }
        }

        let mut filtered: Vec<_> = scope_decks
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
                    if !deck_matches_folder(d, ff, self.current_folders()) {
                        return false;
                    }
                }
                if !selected_tags.is_empty()
                    && !selected_tags
                        .iter()
                        .all(|t| d.tags.iter().any(|dt| dt.eq_ignore_ascii_case(t)))
                {
                    return false;
                }
                if !query.is_empty() {
                    let hay = format!(
                        "{} {} {} {}",
                        d.name,
                        d.subject,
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
            .collect();

        filtered.sort_by(|a, b| {
            let ord = match sort_by {
                FlashcardsSortBy::Date => a.created_at.unwrap_or(0).cmp(&b.created_at.unwrap_or(0)),
                FlashcardsSortBy::Title => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                FlashcardsSortBy::Mastery => a
                    .mastery
                    .partial_cmp(&b.mastery)
                    .unwrap_or(std::cmp::Ordering::Equal),
            };
            if sort_desc { ord.reverse() } else { ord }
        });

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
            let active = if code == "All" {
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
            let owned = code.clone();
            subject_pills = subject_pills.child(subject_filter_pill(
                ("fc-subj", si),
                &code,
                display_label,
                color_rgb,
                active,
                cx.listener(move |this, _, _, cx| {
                    this.flashcards.subject_filter = if owned == "All" {
                        None
                    } else {
                        Some(owned.clone())
                    };
                    cx.notify();
                }),
            ));
        }

        let header = div()
            .w_full()
            .px(px(28.0))
            .pt(px(16.0))
            .pb(px(12.0))
            .border_b_1()
            .border_color(c(BORDER_SUBTLE))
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
                            .gap(px(11.0))
                            .child(icon(
                                if formulas_mode { "sigma" } else { "layers" },
                                22.0,
                                c(ACCENT),
                            ))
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
                                            .child(if formulas_mode {
                                                "Formulas"
                                            } else {
                                                "Flashcards"
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(c(TEXT_MUTED))
                                            .child(if formulas_mode {
                                                format!("{} formula decks · SM-2 Drill or Preview", filtered.len())
                                            } else {
                                                format!(
                                                    "{} decks scheduled with SM-2 active recall",
                                                    filtered.len()
                                                )
                                            }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .when(!formulas_mode, |this| {
                                this.child(lab_button(
                                    "fc-include-mcq",
                                    if include_mcq {
                                        "Include MCQ: On"
                                    } else {
                                        "Include MCQ"
                                    },
                                    Some("layers"),
                                    if include_mcq {
                                        BtnVariant::ActiveFilter
                                    } else {
                                        BtnVariant::Secondary
                                    },
                                    cx.listener(|this, _, _, cx| {
                                        let next = !this.flashcards.include_mcq;
                                        this.flashcards.include_mcq = next;
                                        if let Ok(updated) = this
                                            .services
                                            .ui_state
                                            .update(|s| s.flashcards_include_mcq = next)
                                        {
                                            this.ui_state = updated;
                                        }
                                        cx.notify();
                                    }),
                                ))
                            })
                            .child(lab_button(
                                "fc-import-anki",
                                "Import .apkg",
                                Some("upload"),
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| {
                                    this.anki_open_import_picker(cx);
                                }),
                            ))
                            .child(lab_button(
                                "fc-add-deck",
                                if formulas_mode {
                                    "New formula deck"
                                } else {
                                    "New deck"
                                },
                                Some("plus"),
                                BtnVariant::SolidAccent,
                                cx.listener(|this, _, window, cx| {
                                    this.editor_reset_new(window, cx);
                                    this.switch_nav(NavTab::Editor, cx);
                                }),
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .flex_wrap()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(240.0))
                            .child(Input::new(&self.flashcards.search_input)),
                    )
                    .child(lab_button(
                        "fc-toggle-filters",
                        if selected_tags.is_empty() {
                            "Filters".to_string()
                        } else {
                            format!("Filters ({})", selected_tags.len())
                        },
                        Some("sliders"),
                        if show_filters || !selected_tags.is_empty() {
                            BtnVariant::ActiveFilter
                        } else {
                            BtnVariant::Secondary
                        },
                        cx.listener(|this, _, _, cx| {
                            this.flashcards.show_filters = !this.flashcards.show_filters;
                            cx.notify();
                        }),
                    ))
                    .child(icon_button(
                        "fc-favorites-only",
                        if fav_only { "star-filled" } else { "star" },
                        fav_only,
                        c(ACCENT),
                        cx.listener(|this, _, _, cx| {
                            this.flashcards.favorites_only = !this.flashcards.favorites_only;
                            cx.notify();
                        }),
                    )),
            )
            .when(show_filters, |this| {
                let mut tag_chips = div().flex().flex_wrap().items_center().gap(px(6.0));
                if available_tags.is_empty() {
                    tag_chips = tag_chips.child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child("No tags yet"),
                    );
                } else {
                    for (ti, tag) in available_tags.iter().enumerate() {
                        let active = selected_tags.contains(tag);
                        let t_owned = tag.clone();
                        tag_chips = tag_chips.child(lab_button(
                            ("fc-tag-flt", ti),
                            tag.clone(),
                            None,
                            if active {
                                BtnVariant::ActiveFilter
                            } else {
                                BtnVariant::Secondary
                            },
                            cx.listener(move |this, _, _, cx| {
                                if this.flashcards.selected_tags.contains(&t_owned) {
                                    this.flashcards.selected_tags.remove(&t_owned);
                                } else {
                                    this.flashcards.selected_tags.insert(t_owned.clone());
                                }
                                cx.notify();
                            }),
                        ));
                    }
                }
                this.child(
                    div()
                        .w_full()
                        .px(px(12.0))
                        .py(px(10.0))
                        .rounded(px(9.0))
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
                                .flex_wrap()
                                .gap(px(8.0))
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
                                            "fc-sort-date",
                                            "Date",
                                            None,
                                            if sort_by == FlashcardsSortBy::Date {
                                                BtnVariant::ActiveFilter
                                            } else {
                                                BtnVariant::Secondary
                                            },
                                            cx.listener(|this, _, _, cx| {
                                                this.flashcards.sort_by = FlashcardsSortBy::Date;
                                                cx.notify();
                                            }),
                                        ))
                                        .child(lab_button(
                                            "fc-sort-title",
                                            "Title",
                                            None,
                                            if sort_by == FlashcardsSortBy::Title {
                                                BtnVariant::ActiveFilter
                                            } else {
                                                BtnVariant::Secondary
                                            },
                                            cx.listener(|this, _, _, cx| {
                                                this.flashcards.sort_by = FlashcardsSortBy::Title;
                                                cx.notify();
                                            }),
                                        ))
                                        .child(lab_button(
                                            "fc-sort-mastery",
                                            "Mastery",
                                            None,
                                            if sort_by == FlashcardsSortBy::Mastery {
                                                BtnVariant::ActiveFilter
                                            } else {
                                                BtnVariant::Secondary
                                            },
                                            cx.listener(|this, _, _, cx| {
                                                this.flashcards.sort_by = FlashcardsSortBy::Mastery;
                                                cx.notify();
                                            }),
                                        ))
                                        .child(lab_button(
                                            "fc-sort-dir",
                                            if sort_desc { "Desc ↓" } else { "Asc ↑" },
                                            None,
                                            BtnVariant::Secondary,
                                            cx.listener(|this, _, _, cx| {
                                                this.flashcards.sort_desc =
                                                    !this.flashcards.sort_desc;
                                                cx.notify();
                                            }),
                                        )),
                                )
                                .when(!selected_tags.is_empty(), |row| {
                                    row.child(lab_button(
                                        "fc-clear-tags",
                                        "Clear Tags",
                                        Some("x"),
                                        BtnVariant::Ghost,
                                        cx.listener(|this, _, _, cx| {
                                            this.flashcards.selected_tags.clear();
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        )
                        .child(tag_chips),
                )
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(subject_pills),
            );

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
                .child(icon(
                    if formulas_mode { "sigma" } else { "layers" },
                    28.0,
                    c(TEXT_MUTED),
                ))
                .child(
                    div()
                        .text_base()
                        .text_color(c(TEXT_SECONDARY))
                        .child("No matching decks found"),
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
                        "fc-virtual-deck-list",
                        list_count,
                        cx.processor(
                            move |this, range: Range<usize>, _window, cx| -> Vec<AnyElement> {
                                range
                                    .filter_map(|ix| {
                                        decks_for_list.get(ix).map(|deck| {
                                            this.render_flashcards_deck_card(
                                                deck,
                                                ix,
                                                formulas_mode,
                                                cx,
                                            )
                                        })
                                    })
                                    .collect()
                            },
                        ),
                    )
                    .size_full()
                    .track_scroll(&self.flashcards.list_scroll_handle),
                )
                .into_any_element()
        };

        let folder_panel = self.render_folder_panel(
            &scope_decks,
            list_count,
            self.flashcards.folder_filter.as_deref(),
            |app, next_folder, cx| {
                app.flashcards.folder_filter = next_folder;
                app.flashcards.armed_delete_deck_id = None;
                cx.notify();
            },
            cx,
        );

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

        if let Some(modal) = self.render_flashcard_settings_modal(cx) {
            root = root.child(modal);
        }

        root.into_any_element()
    }

    fn render_flip_stage(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(sess) = self.flashcards.session.clone() else {
            return div().into_any_element();
        };

        // Session Review Summary Screen (full Electron parity: per-card list, bookmark, Get Context, Drill Weak Cards)
        if sess.finished {
            let deck_id = sess.deck_id.clone();
            let deck_name = sess.deck_name.clone();
            let total = sess.cards.len();
            let cfg = self.flashcards.modal_settings.clone();
            let preview_mode = sess.preview_mode;
            let weak_cards: Vec<ParsedStudyCard> = sess
                .cards
                .iter()
                .filter(|c| c.repetitions == 0 || c.ease_factor < 2.2)
                .cloned()
                .collect();
            let has_weak = !weak_cards.is_empty();

            let stat_pill = |lbl: &'static str, n: usize, col| {
                div()
                    .flex_1()
                    .p(px(12.0))
                    .rounded(px(9.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(col)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.0))
                    .child(
                        div()
                            .font_family(crate::theme::font_display())
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(col)
                            .child(n.to_string()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(lbl),
                    )
            };

            let mut card_rows = div().w_full().flex().flex_col().gap(px(8.0));
            for (ci, sc) in sess.cards.iter().enumerate() {
                let is_bm = self.ui_state.bookmarked_ids.contains(&sc.id);
                let bm_id = sc.id.clone();
                let ctx_data = ContextPromptData {
                    kind: if sc.card_type == "formula" {
                        "formula"
                    } else {
                        "flashcard"
                    },
                    deck_name: deck_name.clone(),
                    subject: "ECE".into(),
                    tos_topic: None,
                    card_index: ci,
                    total_cards: total,
                    question_or_front: sc.front.clone(),
                    choices: Vec::new(),
                    correct_index: None,
                    answer_or_back: sc
                        .latex
                        .clone()
                        .unwrap_or_else(|| sc.back.clone()),
                    explanation: sc.explanation.clone(),
                    image_note: sc.image_front.clone().or_else(|| sc.image_back.clone()),
                };
                let text_p = build_text_explanation_prompt(&ctx_data);
                let visual_p = build_visual_breakdown_prompt(&ctx_data);
                let menu_id = format!("fc-sum-ctx-{ci}");
                let menu_open = self.open_context_menu.as_deref() == Some(menu_id.as_str());
                let menu_toggle = menu_id.clone();

                card_rows = card_rows.child(
                    div()
                        .w_full()
                        .p(px(14.0))
                        .rounded(px(9.0))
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
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c(ACCENT))
                                                .child(format!("#{}", ci + 1)),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .text_color(c(TEXT_MUTED))
                                                .child(format!(
                                                    "EF {:.2} · {}d interval",
                                                    sc.ease_factor, sc.interval
                                                )),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(icon_button(
                                            ("fc-sum-bm", ci),
                                            if is_bm { "bookmark-filled" } else { "bookmark" },
                                            is_bm,
                                            c(WARN),
                                            cx.listener(move |this, _, _, cx| {
                                                this.toggle_bookmark(&bm_id, cx);
                                            }),
                                        ))
                                        .child(get_context_split_button(
                                            menu_id,
                                            menu_open,
                                            false,
                                            cx.listener(move |this, _, _, cx| {
                                                this.open_context_menu = None;
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    text_p.clone(),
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
                                                    visual_p.clone(),
                                                ));
                                                this.set_toast(
                                                    "Copied Visual Breakdown (Image) context",
                                                    false,
                                                    cx,
                                                );
                                            }),
                                            cx.listener(move |this, _, _, cx| {
                                                if this.open_context_menu.as_deref()
                                                    == Some(menu_toggle.as_str())
                                                {
                                                    this.open_context_menu = None;
                                                } else {
                                                    this.open_context_menu =
                                                        Some(menu_toggle.clone());
                                                }
                                                cx.notify();
                                            }),
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .grid()
                                .grid_cols(2)
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .p(px(10.0))
                                        .rounded(px(6.0))
                                        .bg(c(BG_BUTTON_DARK))
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child(format_rich_text(&sc.front)),
                                )
                                .child(
                                    div()
                                        .p(px(10.0))
                                        .rounded(px(6.0))
                                        .bg(c(BG_BUTTON_DARK))
                                        .text_sm()
                                        .text_color(c(TEXT_SECONDARY))
                                        .child(if let Some(ref tex) = sc.latex {
                                            if sc.back_is_plain_text {
                                                rich_text_block(tex, 13.0, c(TEXT_PRIMARY))
                                            } else {
                                                typst_math_view(tex, 16.0, 320.0, "#E8E8E8")
                                            }
                                        } else {
                                            rich_text_block(&sc.back, 13.0, c(TEXT_SECONDARY))
                                        }),
                                ),
                        ),
                );
            }

            return div()
                .size_full()
                .overflow_y_scrollbar()
                .p(px(28.0))
                .child(
                    div()
                        .w_full()
                        .max_w(px(860.0))
                        .mx_auto()
                        .flex()
                        .flex_col()
                        .gap(px(18.0))
                        .child(
                            div()
                                .w_full()
                                .p(px(24.0))
                                .rounded(px(14.0))
                                .bg(c(BG_SURFACE))
                                .border_1()
                                .border_color(c(ACCENT))
                                .shadow(card_shadows())
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(14.0))
                                .child(icon("check", 38.0, c(ACCENT)))
                                .child(
                                    div()
                                        .font_family(crate::theme::font_display())
                                        .text_2xl()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c(TEXT_PRIMARY))
                                        .child("SESSION COMPLETE"),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(c(TEXT_MUTED))
                                        .child(format!(
                                            "Reviewed {} cards in \"{}\" — SM-2 intervals saved.",
                                            total, deck_name
                                        )),
                                )
                                .when(!preview_mode, |this| {
                                    this.child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .gap(px(10.0))
                                            .child(stat_pill("AGAIN", sess.counts.again, c(DANGER)))
                                            .child(stat_pill("HARD", sess.counts.hard, c(WARN)))
                                            .child(stat_pill("GOOD", sess.counts.good, c(ACCENT)))
                                            .child(stat_pill("EASY", sess.counts.easy, c(INFO))),
                                    )
                                })
                                .child(
                                    div()
                                        .w_full()
                                        .pt(px(6.0))
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_center()
                                        .gap(px(10.0))
                                        .child(lab_button(
                                            "fc-sum-back",
                                            "Back to Decks",
                                            Some("arrow-left"),
                                            BtnVariant::Secondary,
                                            cx.listener(|this, _, _, cx| {
                                                this.sound.stop_media();
                                                this.flashcards.session = None;
                                                cx.notify();
                                            }),
                                        ))
                                        .when(has_weak, |this| {
                                            let weak = weak_cards.clone();
                                            let d_id = deck_id.clone();
                                            let d_name = format!("{deck_name} (Weak Cards)");
                                            this.child(lab_button(
                                                "fc-sum-drill-weak",
                                                format!("Drill Weak Cards ({})", weak.len()),
                                                Some("zap"),
                                                BtnVariant::Primary,
                                                cx.listener(move |this, _, _, cx| {
                                                    this.flashcards.session = Some(FlipSession {
                                                        deck_id: d_id.clone(),
                                                        deck_name: d_name.clone(),
                                                        preview_mode: false,
                                                        cards: weak.clone(),
                                                        index: 0,
                                                        flipped: false,
                                                        swapped: false,
                                                        tts_enabled: false,
                                                        autoplay: false,
                                                        autoplay_delay_ms: 2000,
                                                        autoplay_nonce: 0,
                                                        flip_phase: FlipPhase::Idle,
                                                        finished: false,
                                                        counts: ReviewCounts::default(),
                                                        card_started_at: Instant::now(),
                                                        ai_text: None,
                                                        ai_loading: false,
                                                        flip_nonce: 0,
                                                        slide_nonce: 0,
                                                        slide_dir: 0,
                                                    });
                                                    cx.notify();
                                                }),
                                            ))
                                        })
                                        .child(lab_button(
                                            "fc-sum-again",
                                            "Review Again",
                                            Some("rotate"),
                                            BtnVariant::SolidAccent,
                                            cx.listener(move |this, _, _, cx| {
                                                this.flashcards_start_deck_with_settings(
                                                    &deck_id,
                                                    deck_name.clone(),
                                                    cfg.clone(),
                                                    preview_mode,
                                                    cx,
                                                );
                                            }),
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_MUTED))
                                .child(format!("CARDS REVIEWED ({total})")),
                        )
                        .child(card_rows),
                )
                .into_any_element();
        }

        let Some(card) = sess.cards.get(sess.index).cloned() else {
            return div().into_any_element();
        };

        let total = sess.cards.len();
        let progress = (sess.index + 1) as f32 / total.max(1) as f32;
        let is_bookmarked = self.ui_state.bookmarked_ids.contains(&card.id);
        let card_id_bm = card.id.clone();

        let showing_back = sess.flipped ^ sess.swapped;
        let is_formula = card.card_type == "formula";
        let side_label = if is_formula {
            if showing_back { "FORMULA" } else { "CONCEPT" }
        } else if showing_back {
            "ANSWER"
        } else {
            "TERM"
        };

        let speak_text = if showing_back {
            if !card.back.is_empty() {
                format_rich_text(&card.back)
            } else {
                card.latex
                    .as_deref()
                    .map(ecengine_core::math::latex_to_unicode)
                    .unwrap_or_default()
            }
        } else {
            format_rich_text(&card.front)
        };

        let copy_ctx_str = format!(
            "Deck: {}\nTerm: {}\nDefinition: {}\n\nPlease explain this ECE concept clearly with a memory tip.",
            sess.deck_name,
            card.front,
            card.latex
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&card.back)
        );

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
                            .child(icon_button(
                                "flip-close",
                                "x",
                                false,
                                c(TEXT_PRIMARY),
                                cx.listener(|this, _, _, cx| {
                                    this.services.tts.kill_all();
                                    this.sound.stop_media();
                                    this.flashcards.session = None;
                                    this.reload_library();
                                    cx.notify();
                                }),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(ACCENT))
                                                    .child(sess.deck_name.to_uppercase()),
                                            )
                                            .when(sess.preview_mode, |this| {
                                                this.child(
                                                    div()
                                                        .px(px(6.5))
                                                        .py(px(1.5))
                                                        .rounded(px(4.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(c(BORDER_DEFAULT))
                                                        .text_size(px(10.0))
                                                        .font_family(FONT_MONO)
                                                        .text_color(c(INFO))
                                                        .child("PREVIEW MODE"),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child(format!("Card {} of {}", sess.index + 1, total)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .when(!sess.preview_mode, |this| {
                                this.child(lab_button(
                                    "flip-autoplay",
                                    if sess.autoplay { "Pause" } else { "Autoplay" },
                                    Some(if sess.autoplay { "pause" } else { "play" }),
                                    if sess.autoplay {
                                        BtnVariant::Primary
                                    } else {
                                        BtnVariant::Secondary
                                    },
                                    cx.listener(|this, _, _, cx| {
                                        let turned_on = if let Some(ref mut s) =
                                            this.flashcards.session
                                        {
                                            s.autoplay = !s.autoplay;
                                            s.autoplay_nonce += 1;
                                            s.autoplay
                                        } else {
                                            false
                                        };
                                        if turned_on {
                                            this.flashcards_schedule_autoplay_tick(cx);
                                        }
                                        cx.notify();
                                    }),
                                ))
                            })
                            .child(lab_button(
                                "flip-swap",
                                if sess.swapped { "Swapped" } else { "Swap" },
                                Some("rotate"),
                                if sess.swapped {
                                    BtnVariant::ActiveFilter
                                } else {
                                    BtnVariant::Secondary
                                },
                                cx.listener(|this, _, _, cx| {
                                    if let Some(ref mut s) = this.flashcards.session {
                                        s.swapped = !s.swapped;
                                        s.flip_nonce += 1;
                                        this.sound.play(SoundCue::Flip);
                                        cx.notify();
                                    }
                                }),
                            ))
                            .child(lab_button(
                                "flip-tts",
                                "Read aloud",
                                Some("volume"),
                                BtnVariant::Secondary,
                                cx.listener(move |this, _, _, cx| {
                                    this.speak_text(speak_text.clone(), cx);
                                }),
                            )),
                    ),
            )
            .child(study_progress_bar(progress));

        let resolved_images: Vec<std::path::PathBuf> = if showing_back {
            &card.images_back
        } else {
            &card.images_front
        }
        .iter()
        .filter_map(|p| self.services.resolve_image(p))
        .collect();

        let resolved_audio: Vec<(String, std::path::PathBuf)> = if showing_back {
            &card.audio_back
        } else {
            &card.audio_front
        }
        .iter()
        .filter_map(|fname| {
            self.services
                .resolve_audio_media(fname)
                .map(|path| (fname.clone(), path))
        })
        .collect();

        let is_animating_flip = sess.flip_phase != FlipPhase::Idle;
        let has_rich_markup = |s: &str| {
            s.contains('$') || s.contains("**") || s.contains('*') || s.contains('`') || s.contains('\n')
        };

        let mut center_body = div()
            .flex_1()
            .w_full()
            .min_w_0()
            .py(px(16.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.0));

        if showing_back {
            if let Some(ref latex) = card.latex {
                if card.back_is_plain_text {
                    center_body = center_body.child(
                        div()
                            .w_full()
                            .max_w(px(620.0))
                            .min_w_0()
                            .px(px(16.0))
                            .py(px(12.0))
                            .rounded(px(8.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(c(BORDER_SUBTLE))
                            .font_family(FONT_MONO)
                            .child(rich_text_block(latex, 18.0, c(TEXT_PRIMARY))),
                    );
                } else {
                    center_body = center_body.child(typst_math_view(latex, 26.0, 640.0, "#E8E8E8"));
                }
            }
            if !card.variables.trim().is_empty() {
                center_body = center_body.child(
                    div()
                        .w_full()
                        .max_w(px(620.0))
                        .min_w_0()
                        .px(px(14.0))
                        .py(px(10.0))
                        .rounded(px(8.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .font_family(FONT_MONO)
                        .child(rich_text_block(&card.variables, 13.0, c(TEXT_SECONDARY))),
                );
            }
            if !card.back.trim().is_empty() {
                if has_rich_markup(&card.back) {
                    center_body = center_body.child(
                        div()
                            .w_full()
                            .max_w(px(640.0))
                            .min_w_0()
                            .px(px(12.0))
                            .child(rich_text_block(
                                &card.back,
                                if card.latex.is_some() { 15.0 } else { 19.0 },
                                if card.latex.is_some() {
                                    c(TEXT_SECONDARY)
                                } else {
                                    c(TEXT_PRIMARY)
                                },
                            )),
                    );
                } else {
                    center_body = center_body.child(
                        div()
                            .w_full()
                            .max_w(px(640.0))
                            .min_w_0()
                            .px(px(12.0))
                            .text_center()
                            .text_size(if card.latex.is_some() {
                                px(15.0)
                            } else {
                                px(21.0)
                            })
                            .font_weight(if card.latex.is_some() {
                                FontWeight::NORMAL
                            } else {
                                FontWeight::SEMIBOLD
                            })
                            .line_height(relative(1.5))
                            .text_color(if card.latex.is_some() {
                                c(TEXT_SECONDARY)
                            } else {
                                c(TEXT_PRIMARY)
                            })
                            .child(format_rich_text(&card.back)),
                    );
                }
            }
            if !card.explanation.trim().is_empty() {
                center_body = center_body.child(
                    div()
                        .w_full()
                        .max_w(px(640.0))
                        .min_w_0()
                        .p(px(16.0))
                        .rounded(px(9.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(c(BORDER_SUBTLE))
                        .overflow_hidden()
                        .child(rich_text_block(&card.explanation, 13.5, c(TEXT_SECONDARY))),
                );
            }
        } else if has_rich_markup(&card.front) {
            center_body = center_body.child(
                div()
                    .w_full()
                    .max_w(px(640.0))
                    .min_w_0()
                    .px(px(12.0))
                    .child(rich_text_block(&card.front, 20.0, c(TEXT_PRIMARY))),
            );
        } else {
            center_body = center_body.child(
                div()
                    .w_full()
                    .max_w(px(640.0))
                    .min_w_0()
                    .px(px(12.0))
                    .text_center()
                    .text_size(px(22.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(relative(1.45))
                    .text_color(c(TEXT_PRIMARY))
                    .child(format_rich_text(&card.front)),
            );
        }

        if !resolved_images.is_empty() {
            let mut img_row = div()
                .w_full()
                .max_w(px(640.0))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                });
            let max_w = if resolved_images.len() == 1 { 580.0 } else { 290.0 };
            for (ii, p) in resolved_images.into_iter().enumerate() {
                let zoom_p = p.clone();
                img_row = img_row.child(constrained_image(
                    format!("flip-card-img-{ii}"),
                    p,
                    max_w,
                    220.0,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.lightbox_image = Some(zoom_p.clone());
                        cx.notify();
                    }),
                ));
            }
            center_body = center_body.child(img_row);
        }

        if !resolved_audio.is_empty() {
            let mut aud_row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation();
                });
            for (ai, (_fname, path)) in resolved_audio.into_iter().enumerate() {
                let label = if ai == 0 {
                    "Play Audio".to_string()
                } else {
                    format!("Audio {}", ai + 1)
                };
                aud_row = aud_row.child(
                    div()
                        .id(gpui::SharedString::from(format!(
                            "fc-play-audio-{}-{}",
                            if showing_back { "b" } else { "f" },
                            ai
                        )))
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .bg(c(ACCENT_TINT))
                        .border_1()
                        .border_color(c(BORDER_ACCENT))
                        .cursor_pointer()
                        .hover(|s| s.opacity(0.9))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.sound.play_media_file(path.clone());
                        }))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .font_family(crate::theme::font_ui())
                        .text_size(px(12.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(ACCENT))
                        .child(icon("volume", 13.0, c(ACCENT)))
                        .child(label),
                );
            }
            center_body = center_body.child(aud_row);
        }

        let mut inner_face = div()
            .min_h(px(300.0))
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .px(px(9.0))
                            .py(px(3.0))
                            .rounded(px(5.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(if showing_back {
                                c(BORDER_ACCENT)
                            } else {
                                c(BORDER_DEFAULT)
                            })
                            .text_size(px(10.5))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(if showing_back {
                                c(ACCENT)
                            } else {
                                c(TEXT_MUTED)
                            })
                            .child(side_label),
                    )
                    .child(
                        div()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(icon_button(
                                "flip-bookmark",
                                if is_bookmarked {
                                    "bookmark-filled"
                                } else {
                                    "bookmark"
                                },
                                is_bookmarked,
                                c(ACCENT),
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_bookmark(&card_id_bm, cx);
                                }),
                            )),
                    ),
            )
            .child(center_body)
            .child(
                div()
                    .w_full()
                    .pt(px(8.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .text_xs()
                    .text_color(c(TEXT_MUTED))
                    .child("Click card or press")
                    .child(kbd_cap("Space", false))
                    .child(if sess.flipped {
                        "to flip back"
                    } else {
                        "to reveal"
                    }),
            );

        inner_face = if is_animating_flip {
            inner_face.w(px(692.0)).flex_shrink_0()
        } else {
            inner_face.w_full().min_w_0()
        };

        let flip_card = div()
            .id("study-flip-card")
            .w_full()
            .min_h(px(350.0))
            .p(px(24.0))
            .rounded(px(12.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(if sess.flipped {
                c(ACCENT)
            } else {
                c(BORDER_ACCENT)
            })
            .shadow(card_shadows())
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.border_color(c(ACCENT)))
            .on_click(cx.listener(|this, _, _, cx| this.flashcards_flip(cx)))
            .child(inner_face);

        let flip_shell: AnyElement = match sess.flip_phase {
            FlipPhase::FoldingOut => div()
                .w_full()
                .max_w(px(740.0))
                .flex()
                .justify_center()
                .child(animate_flip_fold_out(
                    flip_card,
                    ("fc-fold-out", sess.slide_nonce * 1000 + sess.flip_nonce),
                ))
                .into_any_element(),
            FlipPhase::UnfoldingIn => div()
                .w_full()
                .max_w(px(740.0))
                .flex()
                .justify_center()
                .child(animate_flip_unfold_in(
                    flip_card,
                    ("fc-unfold-in", sess.slide_nonce * 1000 + sess.flip_nonce),
                ))
                .into_any_element(),
            FlipPhase::Idle => {
                if sess.flip_nonce == 1 {
                    div()
                        .w_full()
                        .max_w(px(740.0))
                        .child(animate_slide_in(
                            flip_card,
                            ("fc-slide-anim", sess.slide_nonce),
                            sess.slide_dir,
                        ))
                        .into_any_element()
                } else {
                    div()
                        .w_full()
                        .max_w(px(740.0))
                        .child(flip_card)
                        .into_any_element()
                }
            }
        };

        // SM-2 rating pills (ONLY in SM-2 study mode after flip — exact Electron labels `< 1m`, `~5m`, `~10m`, `4d+`)
        let rating_bar = if sess.flipped && !sess.preview_mode {
            let btns = [
                (1u8, "Again", "< 1m", "Wrong or blank", c(DANGER)),
                (2u8, "Hard", "~5m", "Struggled", c(WARN)),
                (3u8, "Good", "~10m", "Some effort", c(ACCENT)),
                (4u8, "Easy", "4d+", "Instant recall", c(ACCENT)),
            ];
            let mut row = div().w_full().max_w(px(740.0)).flex().gap(px(12.0));
            for (q, label, sub, hint, color) in btns {
                row = row.child(
                    div()
                        .id(("sm2-rate", q as usize))
                        .flex_1()
                        .py(px(10.0))
                        .px(px(14.0))
                        .rounded(px(8.0))
                        .bg(c(BG_BUTTON_DARK))
                        .border_1()
                        .border_color(color)
                        .cursor_pointer()
                        .hover(|s| s.bg(c(BG_SURFACE_ALT)).border_color(c(BORDER_STRONG)))
                        .active(|s| s.opacity(0.80))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.flashcards_rate(q, cx);
                        }))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(kbd_cap(format!("{q}"), false))
                                .child(
                                    div()
                                        .text_base()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(color)
                                        .child(label),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_SECONDARY))
                                .child(sub),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .font_family(FONT_MONO)
                                .text_color(c(TEXT_MUTED))
                                .child(hint),
                        ),
                );
            }
            Some(row)
        } else {
            None
        };

        // Utility row:
        // - In SM-2 study mode: NO Skip button! Only Previous + (after flip) Copy Context & Explain [E].
        // - In Preview mode: Previous + (after flip) Copy Context & Explain [E] + Next.
        let mut nav_row = div()
            .w_full()
            .max_w(px(740.0))
            .flex()
            .items_center()
            .justify_between()
            .child(lab_button(
                "flip-prev",
                "Previous",
                Some("arrow-left"),
                BtnVariant::Secondary,
                cx.listener(|this, _, _, cx| this.flashcards_step(-1, cx)),
            ));

        if sess.flipped {
            let flip_ctx_data = ContextPromptData {
                kind: if card.card_type == "formula" {
                    "formula"
                } else {
                    "flashcard"
                },
                deck_name: sess.deck_name.clone(),
                subject: "ECE".into(),
                tos_topic: None,
                card_index: sess.index,
                total_cards: total,
                question_or_front: card.front.clone(),
                choices: Vec::new(),
                correct_index: None,
                answer_or_back: card
                    .latex
                    .clone()
                    .unwrap_or_else(|| card.back.clone()),
                explanation: card.explanation.clone(),
                image_note: card.image_front.clone().or_else(|| card.image_back.clone()),
            };
            let flip_text_p = build_text_explanation_prompt(&flip_ctx_data);
            let flip_visual_p = build_visual_breakdown_prompt(&flip_ctx_data);
            let flip_ctx_open = self.open_context_menu.as_deref() == Some("flip-ctx");
            let _ = copy_ctx_str;

            nav_row = nav_row.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(get_context_split_button(
                        "flip-ctx",
                        flip_ctx_open,
                        true,
                        cx.listener(move |this, _, _, cx| {
                            this.open_context_menu = None;
                            cx.write_to_clipboard(ClipboardItem::new_string(flip_text_p.clone()));
                            this.set_toast("Copied Text Explanation context", false, cx);
                        }),
                        cx.listener(move |this, _, _, cx| {
                            this.open_context_menu = None;
                            cx.write_to_clipboard(ClipboardItem::new_string(flip_visual_p.clone()));
                            this.set_toast("Copied Visual Breakdown (Image) context", false, cx);
                        }),
                        cx.listener(|this, _, _, cx| {
                            if this.open_context_menu.as_deref() == Some("flip-ctx") {
                                this.open_context_menu = None;
                            } else {
                                this.open_context_menu = Some("flip-ctx".into());
                            }
                            cx.notify();
                        }),
                    ))
                    .child(lab_button(
                        "flip-ai",
                        if sess.ai_loading {
                            "Thinking..."
                        } else {
                            "Explain [E]"
                        },
                        Some("sparkles"),
                        BtnVariant::Primary,
                        cx.listener(|this, _, _, cx| this.flashcards_request_ai(cx)),
                    )),
            );
        }

        if sess.preview_mode {
            nav_row = nav_row.child(lab_button(
                "flip-next-preview",
                if sess.index + 1 >= total {
                    "Finish"
                } else {
                    "Next"
                },
                Some("arrow-right"),
                BtnVariant::DeckAction,
                cx.listener(move |this, _, _, cx| {
                    if sess.index + 1 >= total {
                        if let Some(ref mut s) = this.flashcards.session {
                            s.finished = true;
                        }
                        this.sound.play(SoundCue::Finish);
                        cx.notify();
                    } else {
                        this.flashcards_step(1, cx);
                    }
                }),
            ));
        } else {
            nav_row = nav_row.child(
                div()
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(c(TEXT_MUTED))
                    .child(if sess.flipped {
                        "Rate 1–4 to continue"
                    } else {
                        "Flip card to rate"
                    }),
            );
        }

        // Hybrid AI Explanation panel (ONLY post-flip) — JetBrains Mono + Typst/MiTeX formulas + Copy + Settings shortcut
        let ai_box = if sess.flipped && (sess.ai_loading || sess.ai_text.is_some()) {
            let fc_ai_copy = sess.ai_text.clone().unwrap_or_default();
            let ai_badge = crate::components::active_ai_badge(&self.services.config);
            Some(
                div().w_full().max_w(px(740.0)).child(ai_explanation_panel(
                    "fc-ai-panel",
                    ai_badge,
                    sess.ai_loading,
                    sess.ai_text.as_deref(),
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(fc_ai_copy.clone()));
                        this.set_toast("Copied AI explanation", false, cx);
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.switch_nav(NavTab::Settings, cx);
                    }),
                )),
            )
        } else {
            None
        };

        let mut stage_inner = div()
            .w_full()
            .min_h_full()
            .px(px(28.0))
            .py(px(28.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(18.0))
            .child(flip_shell);

        if let Some(rb) = rating_bar {
            stage_inner = stage_inner.child(rb);
        }
        stage_inner = stage_inner.child(nav_row);
        if let Some(ab) = ai_box {
            stage_inner = stage_inner.child(ab);
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(stage_inner),
            )
            .into_any_element()
    }
}
