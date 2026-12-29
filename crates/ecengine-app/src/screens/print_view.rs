//! Native Floating **Test Paper View (PrintView)** child window.
//!
//! Ported 1:1 from Electron's `PrintView.tsx` + `print.ipc.ts`:
//! - Opens as a native floating Wayland child window (`WindowKind::Floating`, 900×800)
//!   titled `Test Paper View — <Deck Name>` so Hyprland floats and centers it automatically.
//! - Live interactive toolbar:
//!   - Layout: `Glossary` (document), `Table` (2-col), `Q&A` (compact)
//!   - Paper Theme: `LIGHT`, `SEPIA`, `DARK`
//!   - Toggles: `ANS` (answer highlight), `SOL` (solutions/notes), `BOLD` (flashcards), `KEY` (PDF answer key page)
//!   - Zoom: `- 100% +` (70%–150%)
//!   - Inline Search with match counter & highlight
//!   - `EXPORT PDF`: opens GPUI's native Wayland-parented modal Save File dialog (`prompt_for_new_path`)
//!     and compiles a styled Typst A4 PDF matching the exact selected theme, layout, and options.

use std::path::PathBuf;

use ecengine_core::decks::{get_cards_by_topic, get_cards_by_tos_id, get_topics};
use ecengine_core::math::format_rich_text;
use ecengine_core::pdf_export::{
    export_deck_to_a4_pdf, export_tos_topic_to_a4_pdf, BoldSide, PdfExportOptions, PrintLayout,
    PrintTheme,
};
use gpui::{
    div, img, prelude::FluentBuilder, px, rgba, AppContext, Context, Entity, FocusHandle,
    Focusable, FontWeight, Hsla, InteractiveElement, IntoElement, KeyDownEvent, ObjectFit,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
};
use gpui_component::input::{Input, InputState};
use gpui_component::scroll::ScrollableElement;
use serde_json::Value;

use crate::assets::APP_LOGO_PATH;
use crate::components::{
    handle_window_shortcuts, icon, icon_button, lab_button, lightbox_image_view, math_or_text_view,
    paper_image, render_app_titlebar, should_show_titlebar, should_stack_choices, BtnVariant,
};
use crate::services::AppServices;
use crate::theme::{
    accent_glow_shadow, c, card_shadows, ACCENT, ACCENT_TINT, BG_BUTTON_DARK, BG_CANVAS,
    BG_SURFACE, BG_SURFACE_ALT, BORDER_ACCENT, BORDER_DEFAULT, BORDER_SUBTLE, DANGER,
    DANGER_BORDER, DANGER_TINT, FONT_MONO, TEXT_MUTED, TEXT_ON_LIGHT, TEXT_PRIMARY,
    TEXT_SECONDARY,
};

#[derive(Debug, Clone)]
enum PaperCard {
    Mcq {
        question: String,
        choices: Vec<String>,
        answer: usize,
        explanation: String,
        image_path: Option<String>,
        solution_image_path: Option<String>,
    },
    Formula {
        name: String,
        latex: String,
        variables: String,
        back_is_plain_text: bool,
        description: String,
        explanation: String,
        image_path: Option<String>,
    },
    Flashcard {
        front: String,
        back: String,
        image_path: Option<String>,
        image_back_path: Option<String>,
    },
}

impl PaperCard {
    fn searchable_text(&self) -> String {
        match self {
            Self::Mcq {
                question,
                choices,
                explanation,
                ..
            } => format!("{} {} {}", question, choices.join(" "), explanation).to_lowercase(),
            Self::Formula {
                name,
                latex,
                description,
                explanation,
                ..
            } => format!("{name} {latex} {description} {explanation}").to_lowercase(),
            Self::Flashcard { front, back, .. } => format!("{front} {back}").to_lowercase(),
        }
    }
}

struct PaperPalette {
    outer_bg: Hsla,
    paper_bg: Hsla,
    text_primary: Hsla,
    text_secondary: Hsla,
    text_body: Hsla,
    text_body_hex: &'static str,
    text_muted: Hsla,
    border: Hsla,
    border_light: Hsla,
    thead_bg: Hsla,
    answer_bg: Hsla,
    answer_text: Hsla,
    answer_text_hex: &'static str,
    formula_bg: Hsla,
    rule: Hsla,
}

fn paper_palette(theme: PrintTheme) -> PaperPalette {
    match theme {
        PrintTheme::Light => PaperPalette {
            outer_bg: c(0xE5E7EB_FF),
            paper_bg: c(0xFFFFFF_FF),
            text_primary: c(0x111827_FF),
            text_secondary: c(0x6B7280_FF),
            text_body: c(0x374151_FF),
            text_body_hex: "#374151",
            text_muted: c(0x9CA3AF_FF),
            border: c(0xD1D5DB_FF),
            border_light: c(0xE5E7EB_FF),
            thead_bg: c(0xF9FAFB_FF),
            answer_bg: c(0xFEF3C7_FF),
            answer_text: c(0x92400E_FF),
            answer_text_hex: "#92400E",
            formula_bg: c(0xF3F4F6_FF),
            rule: c(0x111827_FF),
        },
        PrintTheme::Sepia => PaperPalette {
            outer_bg: c(0xC8B89A_FF),
            paper_bg: c(0xF5EAD7_FF),
            text_primary: c(0x2C1A0E_FF),
            text_secondary: c(0x7A5C3E_FF),
            text_body: c(0x3D2B1A_FF),
            text_body_hex: "#3D2B1A",
            text_muted: c(0xA08060_FF),
            border: c(0xC4A882_FF),
            border_light: c(0xDDD0B8_FF),
            thead_bg: c(0xEDE0C4_FF),
            answer_bg: c(0xE8D5A3_FF),
            answer_text: c(0x5C3A00_FF),
            answer_text_hex: "#5C3A00",
            formula_bg: c(0xEDE0C4_FF),
            rule: c(0x2C1A0E_FF),
        },
        PrintTheme::Dark => PaperPalette {
            outer_bg: c(0x1A1D23_FF),
            paper_bg: c(0x252931_FF),
            text_primary: c(0xE8EAF0_FF),
            text_secondary: c(0x9099A8_FF),
            text_body: c(0xC8CDD6_FF),
            text_body_hex: "#C8CDD6",
            text_muted: c(0x5A6070_FF),
            border: c(0x363B45_FF),
            border_light: c(0x2E3340_FF),
            thead_bg: c(0x1E2128_FF),
            answer_bg: rgba(0x00FF41_24).into(),
            answer_text: c(0x00FF41_FF),
            answer_text_hex: "#00FF41",
            formula_bg: c(0x1E2128_FF),
            rule: c(0x4A5060_FF),
        },
    }
}

pub struct PrintViewWindow {
    services: AppServices,
    focus_handle: FocusHandle,
    deck_id: String,
    deck_name: String,
    deck_description: String,
    deck_subject: String,
    cards: Vec<PaperCard>,
    has_flashcards: bool,
    has_mcqs: bool,

    theme: PrintTheme,
    layout: PrintLayout,
    bold_side: BoldSide,
    show_answers: bool,
    show_solutions: bool,
    include_answer_key_page: bool,
    zoom_pct: i32,

    search_open: bool,
    search_input: Entity<InputState>,
    exporting: bool,
    toast: Option<(String, bool)>,
    lightbox_image: Option<PathBuf>,
}

impl Focusable for PrintViewWindow {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl PrintViewWindow {
    pub fn new(
        services: AppServices,
        deck_id: String,
        deck_name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search questions, choices, terms..."));

        let id_q = deck_id.clone();
        let is_tos_virtual = id_q.starts_with("tos:");
        let loaded = services.db.call_blocking(move |conn| {
            if let Some(tos_id) = id_q.strip_prefix("tos:") {
                let rows = get_cards_by_tos_id(conn, tos_id)?;
                Ok((None, rows))
            } else {
                let topic = get_topics(conn)?.into_iter().find(|t| t.id == id_q);
                let rows = get_cards_by_topic(conn, &id_q)?;
                Ok((topic, rows))
            }
        });

        let mut deck_description = if is_tos_virtual {
            "PRC Board Exam Table of Specifications Syllabus".to_string()
        } else {
            String::new()
        };
        let mut deck_subject = if let Some(tos_id) = deck_id.strip_prefix("tos:") {
            tos_id.split('-').next().unwrap_or("ECE").to_string()
        } else {
            String::new()
        };
        let mut cards = Vec::new();
        let mut has_flashcards = false;
        let mut has_mcqs = false;

        if let Ok((topic_opt, rows)) = loaded {
            if let Some(t) = topic_opt {
                deck_description = t.description.unwrap_or_default();
                deck_subject = t.subject;
            }
            for row in rows {
                let v: Value = serde_json::from_str(&row.data).unwrap_or(Value::Null);
                let Some(obj) = v.as_object() else { continue };
                match row.card_type.as_str() {
                    "mcq" => {
                        has_mcqs = true;
                        let question = obj
                            .get("question")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let choices = obj
                            .get("choices")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .map(|x| x.as_str().unwrap_or("").to_string())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let answer = obj.get("answer").and_then(Value::as_u64).unwrap_or(0) as usize;
                        let explanation = obj
                            .get("explanation")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let image_path = obj
                            .get("imagePath")
                            .or_else(|| obj.get("imagePathFront"))
                            .or_else(|| obj.get("imageFront"))
                            .or_else(|| obj.get("explanationImagePath"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .map(String::from);
                        let solution_image_path = obj
                            .get("solutionImagePath")
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .map(String::from);
                        cards.push(PaperCard::Mcq {
                            question,
                            choices,
                            answer,
                            explanation,
                            image_path,
                            solution_image_path,
                        });
                    }
                    "formula" => {
                        let name = obj
                            .get("name")
                            .or_else(|| obj.get("title"))
                            .and_then(Value::as_str)
                            .unwrap_or("Formula")
                            .to_string();
                        let latex = obj
                            .get("latex")
                            .or_else(|| obj.get("formula"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let variables = obj
                            .get("variables")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let back_is_plain_text = obj
                            .get("backIsPlainText")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let description = obj
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let explanation = obj
                            .get("explanation")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let image_path = obj
                            .get("imagePath")
                            .or_else(|| obj.get("imagePathFront"))
                            .or_else(|| obj.get("imageFront"))
                            .or_else(|| obj.get("explanationImagePath"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .map(String::from);
                        cards.push(PaperCard::Formula {
                            name,
                            latex,
                            variables,
                            back_is_plain_text,
                            description,
                            explanation,
                            image_path,
                        });
                    }
                    _ => {
                        has_flashcards = true;
                        let front = obj
                            .get("front")
                            .or_else(|| obj.get("term"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let back = obj
                            .get("back")
                            .or_else(|| obj.get("definition"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let image_path = obj
                            .get("imagePathFront")
                            .or_else(|| obj.get("imageFront"))
                            .or_else(|| obj.get("imagePath"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .map(String::from);
                        let image_back_path = obj
                            .get("imageBack")
                            .or_else(|| obj.get("imagePathBack"))
                            .or_else(|| obj.get("solutionImagePath"))
                            .or_else(|| obj.get("explanationImagePath"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .map(String::from);
                        cards.push(PaperCard::Flashcard {
                            front,
                            back,
                            image_path,
                            image_back_path,
                        });
                    }
                }
            }
        }

        Self {
            services,
            focus_handle,
            deck_id,
            deck_name,
            deck_description,
            deck_subject,
            cards,
            has_flashcards,
            has_mcqs,
            theme: PrintTheme::Dark,
            layout: PrintLayout::Glossary,
            bold_side: BoldSide::Term,
            show_answers: true,
            show_solutions: true,
            include_answer_key_page: false,
            zoom_pct: 100,
            search_open: false,
            search_input,
            exporting: false,
            toast: None,
            lightbox_image: None,
        }
    }

    fn export_pdf(&mut self, cx: &mut Context<Self>) {
        if self.exporting {
            return;
        }
        let safe_name: String = self
            .deck_name
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == ' ' {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        let suggested = format!("{}.pdf", safe_name.trim().replace(' ', "_"));
        let start_dir = crate::app::default_save_dir();

        let rx = cx.prompt_for_new_path(&start_dir, Some(&suggested));
        let deck_id = self.deck_id.clone();
        let deck_title_pdf = self.deck_name.clone();
        let deck_subj_pdf = self.deck_subject.clone();
        let opts = PdfExportOptions {
            theme: self.theme,
            layout: self.layout,
            bold_side: self.bold_side,
            show_answers: self.show_answers,
            show_solutions: self.show_solutions,
            include_answer_key_page: self.include_answer_key_page,
            images_dir: Some(self.services.config.resolve_images_path()),
        };
        let db = self.services.db.clone();
        self.exporting = true;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let picked = rx.await.ok().and_then(|r| r.ok()).flatten();
            let result = if let Some(mut dest) = picked {
                if dest.extension().is_none() {
                    dest.set_extension("pdf");
                }
                let dest_clone = dest.clone();
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let bytes = db.call_blocking(move |conn| {
                            if let Some(tos_id) = deck_id.strip_prefix("tos:") {
                                export_tos_topic_to_a4_pdf(
                                    conn,
                                    tos_id,
                                    &deck_title_pdf,
                                    &deck_subj_pdf,
                                    &opts,
                                )
                            } else {
                                export_deck_to_a4_pdf(conn, &deck_id, &opts)
                            }
                        })?;
                        let tmp = dest_clone.with_extension("pdf.tmp");
                        std::fs::write(&tmp, &bytes).map_err(|e| {
                            ecengine_core::CoreError::Other(format!("Failed writing PDF: {e}"))
                        })?;
                        std::fs::rename(&tmp, &dest_clone).map_err(|e| {
                            let _ = std::fs::remove_file(&tmp);
                            ecengine_core::CoreError::Other(format!("Failed saving PDF: {e}"))
                        })?;
                        Ok::<(PathBuf, usize), ecengine_core::CoreError>((dest_clone, bytes.len()))
                    })
                    .await;
                Some(res)
            } else {
                None
            };

            let _ = this.update(cx, |win, cx| {
                win.exporting = false;
                if let Some(res) = result {
                    match res {
                        Ok((path, len)) => {
                            win.toast = Some((
                                format!(
                                    "Exported A4 PDF ({:.1} KB) → {}",
                                    len as f64 / 1024.0,
                                    path.display()
                                ),
                                false,
                            ));
                        }
                        Err(e) => {
                            win.toast = Some((format!("PDF export failed: {e}"), true));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if handle_window_shortcuts(event, window) {
            cx.notify();
            return;
        }
        let key = event.keystroke.key.as_str();
        if (event.keystroke.modifiers.control || event.keystroke.modifiers.platform)
            && key.eq_ignore_ascii_case("f")
        {
            self.search_open = !self.search_open;
            if self.search_open {
                let fh = self.search_input.read(cx).focus_handle(cx);
                window.focus(&fh, cx);
            }
            cx.notify();
            return;
        }
        if key == "escape" {
            if self.lightbox_image.is_some() {
                self.lightbox_image = None;
                cx.notify();
            } else if self.search_open {
                self.search_open = false;
                self.search_input.update(cx, |inp, cx| inp.set_value("", window, cx));
                cx.notify();
            }
        }
    }

    fn render_toolbar(&self, match_count: Option<usize>, cx: &mut Context<Self>) -> impl IntoElement {
        let layout_btn = |id: &'static str,
                          mode: PrintLayout,
                          ic: &'static str,
                          cx: &mut Context<Self>| {
            let active = self.layout == mode;
            div()
                .id(id)
                .size(px(30.0))
                .rounded(px(6.0))
                .bg(if active {
                    c(ACCENT)
                } else {
                    rgba(0x000000_00).into()
                })
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(if active {
                        c(ACCENT)
                    } else {
                        c(BG_SURFACE_ALT)
                    })
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.layout = mode;
                    cx.notify();
                }))
                .child(icon(
                    ic,
                    15.0,
                    if active { c(TEXT_ON_LIGHT) } else { c(TEXT_MUTED) },
                ))
        };

        let theme_btn = |id: &'static str,
                         t: PrintTheme,
                         label: &'static str,
                         cx: &mut Context<Self>| {
            let active = self.theme == t;
            div()
                .id(id)
                .px(px(9.0))
                .py(px(5.0))
                .rounded(px(5.0))
                .bg(if active {
                    c(ACCENT)
                } else {
                    rgba(0x000000_00).into()
                })
                .text_size(px(11.0))
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(if active { c(TEXT_ON_LIGHT) } else { c(TEXT_MUTED) })
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(if active {
                        c(ACCENT)
                    } else {
                        c(BG_SURFACE_ALT)
                    })
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.theme = t;
                    cx.notify();
                }))
                .child(label)
        };

        type ToggleClickHandler<T> = Box<dyn Fn(&mut T, &mut Context<T>) + 'static>;
        let toggle_chip = |id: &'static str,
                           label: &'static str,
                           active: bool,
                           on_click: ToggleClickHandler<Self>,
                           cx: &mut Context<Self>| {
            div()
                .id(id)
                .px(px(9.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(if active {
                    c(ACCENT_TINT)
                } else {
                    c(BG_BUTTON_DARK)
                })
                .border_1()
                .border_color(if active {
                    c(BORDER_ACCENT)
                } else {
                    c(BORDER_DEFAULT)
                })
                .flex()
                .items_center()
                .gap(px(5.0))
                .text_size(px(11.0))
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(if active { c(ACCENT) } else { c(TEXT_MUTED) })
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    on_click(this, cx);
                }))
                .when(active, |d| d.child(icon("check", 12.0, c(ACCENT))))
                .child(label)
        };

        let bold_label = match self.bold_side {
            BoldSide::Term => "BOLD: TERM",
            BoldSide::Definition => "BOLD: DEF",
            BoldSide::None => "BOLD: OFF",
        };

        div()
            .w_full()
            .bg(c(0x14171D_FF))
            .border_b_1()
            .border_color(c(0x282D37_FF))
            .flex()
            .flex_col()
            .child(
                // Top title strip matching Electron PrintView header
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(c(0x22262F_FF))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                img(APP_LOGO_PATH)
                                    .size(px(18.0))
                                    .rounded(px(4.0))
                                    .object_fit(ObjectFit::Contain),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(ACCENT))
                                    .child("TEST PAPER VIEW"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child("—"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(SharedString::from(self.deck_name.to_uppercase())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .child(format!("· {} cards", self.cards.len())),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child("Ctrl+F Search · Typst A4 Engine"),
                    ),
            )
            .child(
                // Interactive control bar matching Electron screenshot
                div()
                    .w_full()
                    .px(px(14.0))
                    .py(px(9.0))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    // Layout switcher
                    .child(
                        div()
                            .p(px(3.0))
                            .rounded(px(8.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .child(layout_btn("pv-layout-gloss", PrintLayout::Glossary, "list", cx))
                            .child(layout_btn("pv-layout-table", PrintLayout::Table, "table", cx))
                            .child(layout_btn("pv-layout-qa", PrintLayout::Qa, "book-open", cx)),
                    )
                    // Theme switcher (LIGHT | SEPIA | DARK)
                    .child(
                        div()
                            .p(px(3.0))
                            .rounded(px(8.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .flex()
                            .items_center()
                            .gap(px(2.0))
                            .child(theme_btn("pv-theme-light", PrintTheme::Light, "LIGHT", cx))
                            .child(theme_btn("pv-theme-sepia", PrintTheme::Sepia, "SEPIA", cx))
                            .child(theme_btn("pv-theme-dark", PrintTheme::Dark, "DARK", cx)),
                    )
                    // ANS / SOL / KEY / BOLD toggles
                    .child(toggle_chip(
                        "pv-ans",
                        "ANS",
                        self.show_answers,
                        Box::new(|this, cx| {
                            this.show_answers = !this.show_answers;
                            cx.notify();
                        }),
                        cx,
                    ))
                    .child(toggle_chip(
                        "pv-sol",
                        "SOLN",
                        self.show_solutions,
                        Box::new(|this, cx| {
                            this.show_solutions = !this.show_solutions;
                            cx.notify();
                        }),
                        cx,
                    ))
                    .when(self.has_mcqs, |d| {
                        d.child(toggle_chip(
                            "pv-key",
                            "KEY",
                            self.include_answer_key_page,
                            Box::new(|this, cx| {
                                this.include_answer_key_page = !this.include_answer_key_page;
                                cx.notify();
                            }),
                            cx,
                        ))
                    })
                    .when(self.has_flashcards, |d| {
                        d.child(
                            div()
                                .id("pv-bold-cycle")
                                .px(px(9.0))
                                .py(px(5.0))
                                .rounded(px(6.0))
                                .bg(c(BG_BUTTON_DARK))
                                .border_1()
                                .border_color(c(BORDER_DEFAULT))
                                .text_size(px(11.0))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_SECONDARY))
                                .cursor_pointer()
                                .hover(|s| s.border_color(c(ACCENT)).text_color(c(ACCENT)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.bold_side = match this.bold_side {
                                        BoldSide::Term => BoldSide::Definition,
                                        BoldSide::Definition => BoldSide::None,
                                        BoldSide::None => BoldSide::Term,
                                    };
                                    cx.notify();
                                }))
                                .child(bold_label),
                        )
                    })
                    // Zoom control (- 100% +)
                    .child(
                        div()
                            .px(px(6.0))
                            .py(px(3.0))
                            .rounded(px(7.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .id("pv-zoom-out")
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_SECONDARY))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(BG_SURFACE_ALT)).text_color(c(TEXT_PRIMARY)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.zoom_pct = (this.zoom_pct - 10).max(70);
                                        cx.notify();
                                    }))
                                    .child("−"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_PRIMARY))
                                    .child(format!("{}%", self.zoom_pct)),
                            )
                            .child(
                                div()
                                    .id("pv-zoom-in")
                                    .px(px(5.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(TEXT_SECONDARY))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(BG_SURFACE_ALT)).text_color(c(TEXT_PRIMARY)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.zoom_pct = (this.zoom_pct + 10).min(150);
                                        cx.notify();
                                    }))
                                    .child("+"),
                            ),
                    )
                    // Search icon toggle
                    .child(icon_button(
                        "pv-search-toggle",
                        "search",
                        self.search_open,
                        c(ACCENT),
                        cx.listener(|this, _, window, cx| {
                            this.search_open = !this.search_open;
                            if this.search_open {
                                let fh = this.search_input.read(cx).focus_handle(cx);
                                window.focus(&fh, cx);
                            }
                            cx.notify();
                        }),
                    ))
                    // Big green EXPORT PDF CTA
                    .child(lab_button(
                        "pv-export-pdf",
                        if self.exporting {
                            "EXPORTING..."
                        } else {
                            "EXPORT PDF"
                        },
                        Some("file-text"),
                        BtnVariant::SolidAccent,
                        cx.listener(|this, _, _, cx| this.export_pdf(cx)),
                    )),
            )
            .when(self.search_open, |d| {
                d.child(
                    div()
                        .w_full()
                        .px(px(16.0))
                        .py(px(8.0))
                        .bg(c(0x101217_FF))
                        .border_t_1()
                        .border_color(c(0x22262F_FF))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(icon("search", 14.0, c(TEXT_MUTED)))
                        .child(div().flex_1().child(Input::new(&self.search_input)))
                        .when_some(match_count, |r, cnt| {
                            r.child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(if cnt > 0 { c(ACCENT) } else { c(TEXT_MUTED) })
                                    .child(format!("{cnt} matching")),
                            )
                        })
                        .child(icon_button(
                            "pv-search-close",
                            "x",
                            false,
                            c(TEXT_PRIMARY),
                            cx.listener(|this, _, window, cx| {
                                this.search_open = false;
                                this.search_input
                                    .update(cx, |inp, cx| inp.set_value("", window, cx));
                                cx.notify();
                            }),
                        )),
                )
            })
    }

    fn render_paper(&self, query: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = paper_palette(self.theme);
        let scale = self.zoom_pct as f32 / 100.0;
        let q_size = 15.0 * scale;
        let choice_size = 13.5 * scale;
        let meta_size = 12.0 * scale;
        let title_size = 24.0 * scale;
        let letters = ["A", "B", "C", "D", "E", "F"];
        let q_lower = query.trim().to_lowercase();

        let filtered: Vec<(usize, &PaperCard)> = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, c)| q_lower.is_empty() || c.searchable_text().contains(&q_lower))
            .collect();

        let mut paper = div()
            .w_full()
            .max_w(px(960.0))
            .px(px(70.0))
            .py(px(54.0))
            .rounded(px(6.0))
            .bg(pal.paper_bg)
            .border_1()
            .border_color(pal.border)
            .shadow(card_shadows())
            .flex()
            .flex_col()
            .gap(px(16.0))
            // Paper Header (1:1 parity with Electron PrintView & Exported PDF)
            .child(
                div()
                    .w_full()
                    .pb(px(14.0))
                    .border_b_2()
                    .border_color(pal.rule)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(title_size))
                            .font_family(crate::theme::font_display())
                            .font_weight(FontWeight::BOLD)
                            .text_color(pal.text_primary)
                            .text_center()
                            .child(SharedString::from(self.deck_name.to_uppercase())),
                    )
                    .when(!self.deck_description.trim().is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(meta_size))
                                .text_color(pal.text_secondary)
                                .text_center()
                                .child(SharedString::from(self.deck_description.clone())),
                        )
                    }),
            );

        if filtered.is_empty() {
            paper = paper.child(
                div()
                    .py(px(40.0))
                    .flex()
                    .justify_center()
                    .text_sm()
                    .text_color(pal.text_secondary)
                    .child("No cards match your filter."),
            );
            return paper;
        }

        if self.layout == PrintLayout::Table {
            let mut tbl = div()
                .w_full()
                .rounded(px(4.0))
                .border_1()
                .border_color(pal.border)
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .bg(pal.thead_bg)
                        .border_b_1()
                        .border_color(pal.border)
                        .flex()
                        .flex_row()
                        .child(
                            div()
                                .w(gpui::relative(0.65))
                                .px(px(12.0))
                                .py(px(8.0))
                                .border_r_1()
                                .border_color(pal.border)
                                .text_size(px(11.0 * scale))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(pal.text_secondary)
                                .child("QUESTION / TERM"),
                        )
                        .child(
                            div()
                                .w(gpui::relative(0.35))
                                .px(px(12.0))
                                .py(px(8.0))
                                .text_size(px(11.0 * scale))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(pal.text_secondary)
                                .child("ANSWER / SOLUTION"),
                        ),
                );

            for (orig_idx, card) in filtered {
                let num = orig_idx + 1;
                let (left_cell, right_cell) = match card {
                    PaperCard::Mcq {
                        question,
                        choices,
                        answer,
                        explanation,
                        image_path,
                        ..
                    } => {
                        let mut left = div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(q_size))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pal.text_primary)
                                    .child(format!("{num}. {}", format_rich_text(question))),
                            );
                        if let Some(p) = image_path.as_deref().and_then(|s| self.services.resolve_image(s)) {
                            let lb = p.clone();
                            left = left.child(paper_image(
                                ("pv-img-t", orig_idx),
                                p,
                                360.0,
                                180.0,
                                cx.listener(move |this, _, _, cx| {
                                    this.lightbox_image = Some(lb.clone());
                                    cx.notify();
                                }),
                            ));
                        }
                        for (ci, ch) in choices.iter().enumerate() {
                            let is_ans = self.show_answers && ci == *answer;
                            left = left.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .when(is_ans, |d| d.bg(pal.answer_bg))
                                    .flex()
                                    .items_start()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(choice_size))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(if is_ans { pal.answer_text } else { pal.text_body })
                                            .child(format!("{}.", letters.get(ci).copied().unwrap_or("?"))),
                                    )
                                    .child(div().flex_1().min_w_0().child(math_or_text_view(
                                        ch,
                                        choice_size,
                                        340.0,
                                        if is_ans { pal.answer_text } else { pal.text_body },
                                        if is_ans { pal.answer_text_hex } else { pal.text_body_hex },
                                    ))),
                            );
                        }

                        let mut right = div().flex().flex_col().gap(px(6.0));
                        if self.show_answers {
                            let ans_letter = letters.get(*answer).copied().unwrap_or("A");
                            let ans_txt = choices.get(*answer).map(String::as_str).unwrap_or("");
                            right = right.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .bg(pal.answer_bg)
                                    .text_size(px(choice_size))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(pal.answer_text)
                                    .child(format!("{ans_letter}. {}", format_rich_text(ans_txt))),
                            );
                        } else {
                            right = right.child(
                                div()
                                    .text_size(px(choice_size))
                                    .text_color(pal.text_muted)
                                    .child("—"),
                            );
                        }
                        if self.show_solutions && !explanation.trim().is_empty() {
                            right = right.child(
                                div()
                                    .text_size(px(meta_size))
                                    .text_color(pal.text_secondary)
                                    .child(format_rich_text(explanation)),
                            );
                        }
                        (left, right)
                    }
                    PaperCard::Formula {
                        name,
                        latex,
                        variables,
                        back_is_plain_text,
                        description,
                        explanation,
                        ..
                    } => {
                        let left = div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(q_size))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(pal.text_primary)
                                    .child(format!("{num}. {}", format_rich_text(name))),
                            )
                            .when(!description.trim().is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(meta_size))
                                        .text_color(pal.text_body)
                                        .child(format_rich_text(description)),
                                )
                            });
                        let right = div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .p(px(6.0))
                                    .rounded(px(4.0))
                                    .bg(pal.formula_bg)
                                    .child(if *back_is_plain_text || latex.contains('\n') {
                                        crate::components::rich_text_block(
                                            latex,
                                            choice_size,
                                            pal.answer_text,
                                        )
                                    } else {
                                        crate::components::typst_math_view(
                                            latex,
                                            (choice_size * 1.05).max(13.5),
                                            420.0,
                                            pal.answer_text_hex,
                                        )
                                    }),
                            )
                            .when(!variables.trim().is_empty(), |d| {
                                d.child(crate::components::rich_text_block(
                                    variables,
                                    meta_size,
                                    pal.text_body,
                                ))
                            })
                            .when(self.show_solutions && !explanation.trim().is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(meta_size))
                                        .text_color(pal.text_secondary)
                                        .child(format_rich_text(explanation)),
                                )
                            });
                        (left, right)
                    }
                    PaperCard::Flashcard { front, back, .. } => {
                        let left = div()
                            .text_size(px(q_size))
                            .font_weight(if self.bold_side == BoldSide::Term {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(pal.text_primary)
                            .child(format!("{num}. {}", format_rich_text(front)));
                        let right = div()
                            .text_size(px(choice_size))
                            .font_weight(if self.bold_side == BoldSide::Definition {
                                FontWeight::BOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if self.show_answers {
                                pal.text_body
                            } else {
                                pal.text_muted
                            })
                            .child(if self.show_answers {
                                format_rich_text(back)
                            } else {
                                "—".to_string()
                            });
                        (left, right)
                    }
                };

                tbl = tbl.child(
                    div()
                        .w_full()
                        .border_b_1()
                        .border_color(pal.border_light)
                        .flex()
                        .flex_row()
                        .child(
                            div()
                                .w(gpui::relative(0.65))
                                .min_w_0()
                                .p(px(12.0))
                                .border_r_1()
                                .border_color(pal.border_light)
                                .child(left_cell),
                        )
                        .child(
                            div()
                                .w(gpui::relative(0.35))
                                .min_w_0()
                                .p(px(12.0))
                                .child(right_cell),
                        ),
                );
            }
            paper = paper.child(tbl);
            return paper;
        }

        // Glossary or Q&A layout
        for (orig_idx, card) in filtered {
            let num = orig_idx + 1;
            match card {
                PaperCard::Mcq {
                    question,
                    choices,
                    answer,
                    explanation,
                    image_path,
                    solution_image_path,
                } => {
                    let mut block = div()
                        .w_full()
                        .pb(px(14.0))
                        .border_b_1()
                        .border_color(pal.border_light)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .min_w(px(24.0))
                                        .text_size(px(q_size))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(pal.text_primary)
                                        .child(format!("{num}.")),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(q_size))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(pal.text_primary)
                                        .child(format_rich_text(question)),
                                ),
                        );

                    if let Some(p) = image_path.as_deref().and_then(|s| self.services.resolve_image(s)) {
                        let lb = p.clone();
                        block = block.child(div().pl(px(34.0)).child(paper_image(
                            ("pv-img-q", orig_idx),
                            p,
                            560.0,
                            220.0,
                            cx.listener(move |this, _, _, cx| {
                                this.lightbox_image = Some(lb.clone());
                                cx.notify();
                            }),
                        )));
                    }

                    if self.layout == PrintLayout::Qa {
                        let ans_letter = letters.get(*answer).copied().unwrap_or("A");
                        let ans_txt = choices.get(*answer).map(String::as_str).unwrap_or("");
                        block = block.child(
                            div().pl(px(34.0)).child(if self.show_answers {
                                div()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(5.0))
                                    .bg(pal.answer_bg)
                                    .text_size(px(choice_size))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(pal.answer_text)
                                    .child(format!("Answer: {ans_letter}. {}", format_rich_text(ans_txt)))
                            } else {
                                div()
                                    .text_size(px(choice_size))
                                    .text_color(pal.text_muted)
                                    .child("Answer: _______________________")
                            }),
                        );
                    } else {
                        let stacked = should_stack_choices(choices);
                        let mut choices_box = div()
                            .w_full()
                            .pl(px(34.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0));

                        if stacked {
                            for (ci, ch) in choices.iter().enumerate() {
                                let is_ans = self.show_answers && ci == *answer;
                                choices_box = choices_box.child(
                                    div()
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(5.0))
                                        .when(is_ans, |d| d.bg(pal.answer_bg))
                                        .flex()
                                        .items_start()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(choice_size))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if is_ans { pal.answer_text } else { pal.text_body })
                                                .child(format!("{}.", letters.get(ci).copied().unwrap_or("?"))),
                                        )
                                        .child(div().flex_1().min_w_0().child(math_or_text_view(
                                            ch,
                                            choice_size,
                                            600.0,
                                            if is_ans { pal.answer_text } else { pal.text_body },
                                            if is_ans { pal.answer_text_hex } else { pal.text_body_hex },
                                        ))),
                                );
                            }
                        } else {
                            let mut row_idx = 0;
                            while row_idx < choices.len() {
                                let mut row = div().w_full().flex().flex_row().gap(px(10.0));
                                for offset in 0..2 {
                                    let ci = row_idx + offset;
                                    if let Some(ch) = choices.get(ci) {
                                        let is_ans = self.show_answers && ci == *answer;
                                        row = row.child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .rounded(px(5.0))
                                                .when(is_ans, |d| d.bg(pal.answer_bg))
                                                .flex()
                                                .items_start()
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .text_size(px(choice_size))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(if is_ans { pal.answer_text } else { pal.text_body })
                                                        .child(format!("{}.", letters.get(ci).copied().unwrap_or("?"))),
                                                )
                                                .child(div().flex_1().min_w_0().child(math_or_text_view(
                                                    ch,
                                                    choice_size,
                                                    290.0,
                                                    if is_ans { pal.answer_text } else { pal.text_body },
                                                    if is_ans { pal.answer_text_hex } else { pal.text_body_hex },
                                                ))),
                                        );
                                    } else {
                                        row = row.child(div().flex_1());
                                    }
                                }
                                choices_box = choices_box.child(row);
                                row_idx += 2;
                            }
                        }
                        block = block.child(choices_box);
                    }

                    if self.show_solutions
                        && (!explanation.trim().is_empty() || solution_image_path.is_some())
                    {
                        let mut sol = div()
                            .ml(px(34.0))
                            .px(px(12.0))
                            .py(px(8.0))
                            .rounded(px(5.0))
                            .bg(pal.formula_bg)
                            .border_1()
                            .border_color(pal.border_light)
                            .flex()
                            .flex_col()
                            .gap(px(6.0));
                        if !explanation.trim().is_empty() {
                            sol = sol.child(
                                div()
                                    .text_size(px(meta_size))
                                    .text_color(pal.text_secondary)
                                    .child(format!("Solution: {}", format_rich_text(explanation))),
                            );
                        }
                        if let Some(p) = solution_image_path
                            .as_deref()
                            .and_then(|s| self.services.resolve_image(s))
                        {
                            let lb = p.clone();
                            sol = sol.child(paper_image(
                                ("pv-img-sol", orig_idx),
                                p,
                                680.0,
                                780.0,
                                cx.listener(move |this, _, _, cx| {
                                    this.lightbox_image = Some(lb.clone());
                                    cx.notify();
                                }),
                            ));
                        }
                        block = block.child(sol);
                    }

                    paper = paper.child(block);
                }
                PaperCard::Formula {
                    name,
                    latex,
                    variables,
                    back_is_plain_text,
                    description,
                    explanation,
                    image_path,
                } => {
                    let mut block = div()
                        .w_full()
                        .p(px(14.0))
                        .rounded(px(6.0))
                        .bg(pal.formula_bg)
                        .border_1()
                        .border_color(pal.border)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(q_size))
                                .font_weight(FontWeight::BOLD)
                                .text_color(pal.text_primary)
                                .child(format!("{num}. {}", format_rich_text(name))),
                        )
                        .child(if *back_is_plain_text || latex.contains('\n') {
                            div().w_full().py(px(4.0)).child(
                                crate::components::rich_text_block(
                                    latex,
                                    choice_size,
                                    pal.answer_text,
                                ),
                            )
                        } else {
                            div().w_full().flex().justify_center().py(px(6.0)).child(
                                crate::components::typst_math_view(
                                    latex,
                                    18.0 * scale,
                                    880.0,
                                    pal.answer_text_hex,
                                ),
                            )
                        });
                    if !variables.trim().is_empty() {
                        block = block.child(crate::components::rich_text_block(
                            variables,
                            meta_size,
                            pal.text_body,
                        ));
                    }
                    if !description.trim().is_empty() {
                        block = block.child(
                            div()
                                .text_size(px(choice_size))
                                .text_color(pal.text_body)
                                .child(format_rich_text(description)),
                        );
                    }
                    if self.show_solutions && !explanation.trim().is_empty() {
                        block = block.child(
                            div()
                                .text_size(px(meta_size))
                                .text_color(pal.text_secondary)
                                .child(format_rich_text(explanation)),
                        );
                    }
                    if let Some(p) = image_path.as_deref().and_then(|s| self.services.resolve_image(s)) {
                        let lb = p.clone();
                        block = block.child(paper_image(
                            ("pv-img-f", orig_idx),
                            p,
                            520.0,
                            200.0,
                            cx.listener(move |this, _, _, cx| {
                                this.lightbox_image = Some(lb.clone());
                                cx.notify();
                            }),
                        ));
                    }
                    paper = paper.child(block);
                }
                PaperCard::Flashcard {
                    front,
                    back,
                    image_path,
                    image_back_path,
                } => {
                    let mut block = div()
                        .w_full()
                        .pb(px(12.0))
                        .border_b_1()
                        .border_color(pal.border_light)
                        .flex()
                        .flex_col()
                        .gap(px(5.0))
                        .child(
                            div()
                                .text_size(px(q_size))
                                .font_weight(if self.bold_side == BoldSide::Term {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(pal.text_primary)
                                .child(format!("{num}. {}", format_rich_text(front))),
                        );
                    if let Some(p) = image_path.as_deref().and_then(|s| self.services.resolve_image(s)) {
                        let lb = p.clone();
                        block = block.child(paper_image(
                            ("pv-img-fc", orig_idx),
                            p,
                            520.0,
                            180.0,
                            cx.listener(move |this, _, _, cx| {
                                this.lightbox_image = Some(lb.clone());
                                cx.notify();
                            }),
                        ));
                    }
                    if self.show_answers {
                        block = block.child(
                            div()
                                .pl(px(18.0))
                                .text_size(px(choice_size))
                                .font_weight(if self.bold_side == BoldSide::Definition {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(pal.text_body)
                                .child(format_rich_text(back)),
                        );
                        if let Some(p) = image_back_path
                            .as_deref()
                            .and_then(|s| self.services.resolve_image(s))
                        {
                            let lb = p.clone();
                            block = block.child(div().pl(px(18.0)).child(paper_image(
                                ("pv-img-fcb", orig_idx),
                                p,
                                520.0,
                                180.0,
                                cx.listener(move |this, _, _, cx| {
                                    this.lightbox_image = Some(lb.clone());
                                    cx.notify();
                                }),
                            )));
                        }
                    } else {
                        block = block.child(
                            div()
                                .pl(px(18.0))
                                .text_size(px(choice_size))
                                .text_color(pal.text_muted)
                                .child("—"),
                        );
                    }
                    paper = paper.child(block);
                }
            }
        }

        paper
    }
}

impl Render for PrintViewWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pal = paper_palette(self.theme);
        let show_titlebar = should_show_titlebar(&self.services, window);
        let win_subtitle = format!("Test Paper View — {}", self.deck_name);
        let query = if self.search_open {
            self.search_input.read(cx).value().to_string()
        } else {
            String::new()
        };
        let match_count = if self.search_open && !query.trim().is_empty() {
            let ql = query.trim().to_lowercase();
            Some(
                self.cards
                    .iter()
                    .filter(|c| c.searchable_text().contains(&ql))
                    .count(),
            )
        } else {
            None
        };

        let mut root = div()
            .id("print-view-root")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .relative()
            .size_full()
            .bg(c(BG_CANVAS))
            .font_family(crate::theme::font_ui())
            .flex()
            .flex_col()
            .when(show_titlebar, |el| {
                el.child(render_app_titlebar(Some(&win_subtitle)))
            })
            .child(self.render_toolbar(match_count, cx))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .min_h_0()
                    .bg(pal.outer_bg)
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .w_full()
                            .px(px(36.0))
                            .py(px(32.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(self.render_paper(&query, cx)),
                    ),
            );

        if let Some((msg, is_err)) = self.toast.as_ref() {
            let (bg, border, fg, ic) = if *is_err {
                (c(DANGER_TINT), c(DANGER_BORDER), c(DANGER), "x")
            } else {
                (c(ACCENT_TINT), c(BORDER_ACCENT), c(ACCENT), "check")
            };
            root = root.child(
                div()
                    .id("pv-toast")
                    .absolute()
                    .bottom(px(16.0))
                    .right(px(18.0))
                    .px(px(14.0))
                    .py(px(9.0))
                    .rounded(px(9.0))
                    .bg(c(BG_SURFACE))
                    .border_1()
                    .border_color(border)
                    .shadow(accent_glow_shadow())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toast = None;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(20.0))
                            .rounded(px(5.0))
                            .bg(bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(ic, 12.0, fg)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(c(TEXT_PRIMARY))
                            .child(SharedString::from(msg.clone())),
                    ),
            );
        }

        if let Some(path) = self.lightbox_image.clone() {
            root = root.child(
                div()
                    .id("pv-lightbox")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(rgba(0x000000_D8))
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(28.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.lightbox_image = None;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .id("pv-lightbox-card")
                            .w_full()
                            .max_w(px(940.0))
                            .max_h(px(780.0))
                            .rounded(px(12.0))
                            .bg(c(BG_SURFACE))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .shadow(card_shadows())
                            .overflow_hidden()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .px(px(16.0))
                                    .py(px(10.0))
                                    .border_b_1()
                                    .border_color(c(BORDER_SUBTLE))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_SECONDARY))
                                            .child("Solution / Diagram Preview · Scroll to inspect · Click backdrop or Esc to close"),
                                    )
                                    .child(icon_button(
                                        "pv-lightbox-close",
                                        "x",
                                        false,
                                        c(TEXT_PRIMARY),
                                        cx.listener(|this, _, _, cx| {
                                            this.lightbox_image = None;
                                            cx.notify();
                                        }),
                                    )),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scrollbar()
                                    .p(px(16.0))
                                    .flex()
                                    .justify_center()
                                    .child(lightbox_image_view(path, 880.0)),
                            ),
                    ),
            );
        }

        root
    }
}
