use std::collections::{HashMap, HashSet};

use ecengine_core::ai::{GroqClient, SummarizeDeckPayload};
use ecengine_core::deck_transfer::{build_deck_export, import_decks, DeckPayload, Resolution};
use ecengine_core::decks::{
    add_deck_with_cards, delete_topic, get_cards_by_topic, get_topics, update_deck_with_cards,
    AddDeckPayload, CardInput, FolderRow, UpdateDeckPayload,
};
use ecengine_core::export::export_deck_to_text_content;
use ecengine_core::images::save_image;
use ecengine_core::math::is_pure_math;
use ecengine_core::math_ast::{MathEditorDoc, PathStep};
use ecengine_core::parser::{
    auto_fix_mcq_text, detect_quizlet_format, parse_imported_flashcards, parse_imported_mcqs,
    try_convert_quizlet, QuizletFormat,
};
use ecengine_core::tos::{subtopic_id, TOS_DATA};
use gpui::{
    div, prelude::FluentBuilder, px, rgba, AnyElement, AppContext, Context, Entity, FocusHandle,
    FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::input::{Input, InputState, Textarea, TextareaState};
use gpui_component::scroll::ScrollableElement;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::app::{EcEngineApp, NavTab};
use crate::components::{
    accent_left_card, constrained_image, icon, icon_button, lab_button, subject_filter_pill,
    typst_math_view, BtnVariant, IsolatedScrollExt,
};
use crate::math_editor::{
    apply_keypad_action, field_math_controls, handle_math_key_down,
    render_inline_equation_inserter, render_virtual_math_keyboard, render_wysiwyg_math_field,
    KeypadAction, MathFieldTarget, MathKeyboardModule,
};
use crate::theme::{
    c, card_shadows, subject_badge_colors, subtle_card_shadows, ACCENT, ACCENT_TINT,
    BG_BUTTON_DARK, BG_SIDEBAR, BG_SURFACE, BG_SURFACE_ALT, BG_SURFACE_HOVER, BORDER_ACCENT,
    BORDER_DEFAULT, BORDER_STRONG, BORDER_SUBTLE, DANGER, DANGER_TINT, FONT_MONO, INFO,
    INFO_BORDER, INFO_TINT, SUBJ_MATH, SUBJ_MATH_BG, SUBJ_MATH_BORDER, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SECONDARY, WARN,
};



#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorSetMode {
    Mcq,
    Flashcard,
    Formula,
}

impl EditorSetMode {
    pub fn card_type(&self) -> &'static str {
        match self {
            Self::Mcq => "mcq",
            Self::Flashcard => "flashcard",
            Self::Formula => "formula",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteImportKind {
    Mcq,
    Flashcard,
}

#[derive(Debug, Clone)]
pub struct DraftCard {
    pub id: String,
    pub card_type: String,
    pub is_new: bool,
    pub question: String,
    pub choices: [String; 4],
    pub answer_index: usize,
    pub front: String,
    pub back: String,
    pub latex: String,
    pub variables: String,
    pub back_is_plain_text: bool,
    pub explanation: String,
    pub image_front: Option<String>,
    pub image_back: Option<String>,
    pub tos_topic_id: Option<String>,
}

impl DraftCard {
    pub fn new_of_type(card_type: &str) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            card_type: card_type.to_string(),
            is_new: true,
            question: String::new(),
            choices: [String::new(), String::new(), String::new(), String::new()],
            answer_index: 0,
            front: String::new(),
            back: String::new(),
            latex: String::new(),
            variables: String::new(),
            back_is_plain_text: false,
            explanation: String::new(),
            image_front: None,
            image_back: None,
            tos_topic_id: None,
        }
    }

    pub fn duplicated(&self) -> Self {
        let mut copy = self.clone();
        copy.id = Uuid::new_v4().to_string();
        copy.is_new = true;
        copy
    }

    pub fn title_preview(&self) -> String {
        let raw = match self.card_type.as_str() {
            "mcq" => &self.question,
            _ => &self.front,
        };
        let t = raw.trim().lines().next().unwrap_or("").trim();
        if t.is_empty() {
            match self.card_type.as_str() {
                "mcq" => "(empty question)".into(),
                "formula" => "(empty formula)".into(),
                _ => "(empty flashcard)".into(),
            }
        } else if t.chars().count() > 54 {
            format!("{}…", t.chars().take(54).collect::<String>())
        } else {
            t.to_string()
        }
    }

    pub fn is_blank(&self) -> bool {
        self.question.trim().is_empty()
            && self.front.trim().is_empty()
            && self.back.trim().is_empty()
            && self.latex.trim().is_empty()
            && self.choices.iter().all(|c| c.trim().is_empty())
    }

    pub fn to_card_input(&self, default_tos_topic_id: Option<&str>) -> CardInput {
        let data = match self.card_type.as_str() {
            "mcq" => {
                let mut obj = json!({
                    "question": self.question.trim(),
                    "choices": self.choices.iter().map(|s| s.trim()).collect::<Vec<_>>(),
                    "answer": self.answer_index,
                    "explanation": self.explanation.trim(),
                });
                if let Some(ref p) = self.image_front {
                    obj["imagePath"] = json!(p);
                }
                if let Some(ref p) = self.image_back {
                    obj["solutionImagePath"] = json!(p);
                }
                obj.to_string()
            }
            "formula" => {
                let mut obj = json!({
                    "name": self.front.trim(),
                    "latex": self.latex.trim(),
                    "description": self.back.trim(),
                    "variables": self.variables.trim(),
                    "backIsPlainText": self.back_is_plain_text,
                    "explanation": self.explanation.trim(),
                });
                if let Some(ref p) = self.image_front {
                    obj["imagePath"] = json!(p);
                }
                if let Some(ref p) = self.image_back {
                    obj["explanationImagePath"] = json!(p);
                }
                obj.to_string()
            }
            _ => {
                let mut obj = json!({
                    "front": self.front.trim(),
                    "back": self.back.trim(),
                    "explanation": self.explanation.trim(),
                });
                if let Some(ref p) = self.image_front {
                    obj["imagePathFront"] = json!(p);
                }
                if let Some(ref p) = self.image_back {
                    obj["imageBack"] = json!(p);
                }
                obj.to_string()
            }
        };

        CardInput {
            id: self.id.clone(),
            card_type: self.card_type.clone(),
            data,
            is_custom: Some(1),
            is_new: Some(self.is_new),
            tos_topic_id: self
                .tos_topic_id
                .clone()
                .or_else(|| default_tos_topic_id.map(str::to_string)),
        }
    }
}

pub struct EditorState {
    pub edit_deck_id: Option<String>,
    pub set_mode: EditorSetMode,
    pub subject: String,
    pub selected_folder_id: Option<String>,
    pub selected_folder_name: String,
    pub folder_dropdown_open: bool,
    pub default_tos_topic_id: Option<String>,
    pub default_tos_dropdown_open: bool,
    pub card_tos_dropdown_idx: Option<usize>,
    pub show_formatting_guide: bool,
    pub ai_desc_loading: bool,
    // Pure-Rust WYSIWYG Math Editor & Virtual Keyboard state (shared across Add & Edit Decks)
    pub math_focus_handle: FocusHandle,
    pub math_focus_handles: HashMap<MathFieldTarget, FocusHandle>,
    pub inline_math_focus_handle: FocusHandle,
    pub math_mode_fields: HashSet<MathFieldTarget>,
    pub math_docs: HashMap<MathFieldTarget, MathEditorDoc>,
    pub math_active_target: Option<MathFieldTarget>,
    pub math_inline_inserter: Option<(MathFieldTarget, MathEditorDoc)>,
    pub math_keypad_open: bool,
    pub math_keypad_tab: MathKeyboardModule,
    pub math_keypad_abc: bool,
    pub math_keypad_shift: bool,
    pub math_show_latex: bool,

    pub title_input: Entity<InputState>,
    pub desc_input: Entity<InputState>,
    pub custom_tag_input: Entity<InputState>,
    pub tags: Vec<String>,

    pub cards: Vec<DraftCard>,
    pub deleted_card_ids: Vec<String>,
    pub selected_idx: usize,
    pub delete_armed: bool,
    pub clean_snapshot: String,
    pub pending_reset_new: bool,

    // Paste Import Modal state
    pub paste_modal: Option<PasteImportKind>,
    pub paste_textarea: Entity<TextareaState>,
    pub paste_show_guide: bool,
    pub paste_show_warnings: bool,

    pub question_input: Entity<TextareaState>,
    pub choice_inputs: [Entity<InputState>; 4],
    pub front_input: Entity<TextareaState>,
    pub back_input: Entity<TextareaState>,
    pub latex_input: Entity<InputState>,
    pub explanation_input: Entity<TextareaState>,
}

impl EditorState {
    pub fn new(window: &mut Window, cx: &mut Context<EcEngineApp>) -> Self {
        let title_input = cx.new(|cx| InputState::new(window, cx).placeholder("Enter deck title..."));
        let desc_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Add a description... (optional)"));
        let custom_tag_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("ADD CUSTOM TAG..."));
        let paste_textarea = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Paste your MCQ or Flashcard text here...")
                .soft_wrap(true)
                .rows(10)
        });

        let question_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Enter question text...")
                .soft_wrap(true)
                .rows(3)
        });
        let choice_inputs = [
            cx.new(|cx| InputState::new(window, cx).placeholder("Choice A...")),
            cx.new(|cx| InputState::new(window, cx).placeholder("Choice B...")),
            cx.new(|cx| InputState::new(window, cx).placeholder("Choice C...")),
            cx.new(|cx| InputState::new(window, cx).placeholder("Choice D...")),
        ];
        let front_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Front term or formula name...")
                .soft_wrap(true)
                .rows(2)
        });
        let back_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Definition or variable notes...")
                .soft_wrap(true)
                .rows(4)
        });
        let latex_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(r"LaTeX equation, e.g. R=\rho\frac{L}{A}")
        });
        let explanation_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("Notes, derivation, or mnemonic (optional)...")
                .soft_wrap(true)
                .rows(3)
        });

        Self {
            edit_deck_id: None,
            set_mode: EditorSetMode::Mcq,
            subject: "ELECS".into(),
            selected_folder_id: None,
            selected_folder_name: "Uncategorized".into(),
            folder_dropdown_open: false,
            default_tos_topic_id: None,
            default_tos_dropdown_open: false,
            card_tos_dropdown_idx: None,
            show_formatting_guide: false,
            ai_desc_loading: false,
            math_focus_handle: cx.focus_handle(),
            math_focus_handles: [
                MathFieldTarget::Question,
                MathFieldTarget::Choice(0),
                MathFieldTarget::Choice(1),
                MathFieldTarget::Choice(2),
                MathFieldTarget::Choice(3),
                MathFieldTarget::Front,
                MathFieldTarget::Back,
                MathFieldTarget::FormulaLatex,
                MathFieldTarget::Explanation,
            ]
            .into_iter()
            .map(|t| (t, cx.focus_handle()))
            .collect(),
            inline_math_focus_handle: cx.focus_handle(),
            math_mode_fields: HashSet::new(),
            math_docs: HashMap::new(),
            math_active_target: None,
            math_inline_inserter: None,
            math_keypad_open: false,
            math_keypad_tab: MathKeyboardModule::Basic,
            math_keypad_abc: false,
            math_keypad_shift: false,
            math_show_latex: false,
            title_input,
            desc_input,
            custom_tag_input,
            tags: Vec::new(),
            cards: vec![DraftCard::new_of_type("mcq")],
            deleted_card_ids: Vec::new(),
            selected_idx: 0,
            delete_armed: false,
            clean_snapshot: String::new(),
            pending_reset_new: false,
            paste_modal: None,
            paste_textarea,
            paste_show_guide: false,
            paste_show_warnings: false,
            question_input,
            choice_inputs,
            front_input,
            back_input,
            latex_input,
            explanation_input,
        }
    }
}

fn format_tos_label(subject: &str, tos_id: &str) -> String {
    for subj in TOS_DATA {
        if subj.code == subject {
            for topic in subj.topics {
                for &sub in topic.subtopics {
                    if subtopic_id(subj.code, sub) == tos_id {
                        return format!("{tos_id} · {sub}");
                    }
                }
            }
        }
    }
    for subj in TOS_DATA {
        for topic in subj.topics {
            for &sub in topic.subtopics {
                if subtopic_id(subj.code, sub) == tos_id {
                    return format!("{tos_id} · {sub}");
                }
            }
        }
    }
    tos_id.to_string()
}

fn build_folder_options(folders: &[FolderRow]) -> Vec<(Option<String>, String, bool)> {
    let mut out: Vec<(Option<String>, String, bool)> = Vec::new();
    out.push((None, "Uncategorized".into(), false));

    let mut children_by_parent: HashMap<&str, Vec<&FolderRow>> = HashMap::new();
    let mut roots: Vec<&FolderRow> = Vec::new();
    let known_ids: HashSet<&str> = folders.iter().map(|f| f.id.as_str()).collect();

    for f in folders {
        let name = f.name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("Uncategorized") {
            continue;
        }
        if let Some(ref pid) = f.parent_id {
            if known_ids.contains(pid.as_str()) {
                children_by_parent.entry(pid.as_str()).or_default().push(f);
                continue;
            }
        }
        roots.push(f);
    }

    roots.sort_by(|a, b| a.order_index.cmp(&b.order_index).then(a.name.cmp(&b.name)));
    for root in roots {
        out.push((Some(root.id.clone()), root.name.trim().to_string(), false));
        if let Some(kids) = children_by_parent.get(root.id.as_str()) {
            let mut sorted = kids.clone();
            sorted.sort_by(|a, b| a.order_index.cmp(&b.order_index).then(a.name.cmp(&b.name)));
            for k in sorted {
                out.push((Some(k.id.clone()), k.name.trim().to_string(), true));
            }
        }
    }
    out
}

impl EditorState {
    pub fn math_focus_handle_for(&self, target: MathFieldTarget) -> &FocusHandle {
        self.math_focus_handles
            .get(&target)
            .unwrap_or(&self.math_focus_handle)
    }

    pub fn is_any_math_focused(&self, window: &Window) -> bool {
        self.math_focus_handle.is_focused(window)
            || self.inline_math_focus_handle.is_focused(window)
            || self
                .math_focus_handles
                .values()
                .any(|h| h.is_focused(window))
    }
}

impl EcEngineApp {
    fn editor_flush_current_card(&mut self, cx: &Context<Self>) {
        // Commit any unfinished inline `\command` inside active WYSIWYG math docs first
        for doc in self.editor.math_docs.values_mut() {
            doc.commit_cmd_if_any();
        }
        let idx = self.editor.selected_idx;
        if let Some(card) = self.editor.cards.get_mut(idx) {
            card.question = self.editor.question_input.read(cx).value().to_string();
            for i in 0..4 {
                card.choices[i] = self.editor.choice_inputs[i].read(cx).value().to_string();
            }
            card.front = self.editor.front_input.read(cx).value().to_string();
            card.back = self.editor.back_input.read(cx).value().to_string();
            card.latex = self.editor.latex_input.read(cx).value().to_string();
            card.explanation = self.editor.explanation_input.read(cx).value().to_string();
            // Overwrite with committed WYSIWYG math LaTeX for fields currently in math mode
            for (&target, doc) in &self.editor.math_docs {
                if self.editor.math_mode_fields.contains(&target) {
                    let tex = doc.to_latex();
                    match target {
                        MathFieldTarget::Question => card.question = tex,
                        MathFieldTarget::Choice(i) if i < 4 => card.choices[i] = tex,
                        MathFieldTarget::Front => card.front = tex,
                        MathFieldTarget::Back => card.back = tex,
                        MathFieldTarget::FormulaLatex => card.latex = tex,
                        MathFieldTarget::Explanation => card.explanation = tex,
                        _ => {}
                    }
                }
            }
        }
    }

    fn editor_move_card(
        &mut self,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if from == to || from >= self.editor.cards.len() || to >= self.editor.cards.len() {
            return;
        }
        self.editor_flush_current_card(cx);
        self.editor.cards.swap(from, to);
        if self.editor.selected_idx == from {
            self.editor.selected_idx = to;
        } else if self.editor.selected_idx == to {
            self.editor.selected_idx = from;
        }
        self.editor.card_tos_dropdown_idx = None;
        self.editor_sync_inputs_from_card(window, cx);
        cx.notify();
    }

    fn editor_sync_inputs_from_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let idx = self.editor.selected_idx;
        let Some(card) = self.editor.cards.get(idx).cloned() else {
            return;
        };

        self.editor.math_mode_fields.clear();
        self.editor.math_docs.clear();
        self.editor.math_inline_inserter = None;
        self.editor.math_active_target = None;

        // Default Formula Equation to live WYSIWYG Math mode (unless Plain Text is enabled)
        if card.card_type == "formula" && !card.back_is_plain_text {
            self.editor
                .math_mode_fields
                .insert(MathFieldTarget::FormulaLatex);
            self.editor.math_docs.insert(
                MathFieldTarget::FormulaLatex,
                MathEditorDoc::from_latex(&card.latex),
            );
            self.editor.math_active_target = Some(MathFieldTarget::FormulaLatex);
        }
        // Auto-enable live WYSIWYG Math mode on choices that already contain pure LaTeX
        if card.card_type == "mcq" {
            for (i, ch) in card.choices.iter().enumerate() {
                if !ch.trim().is_empty() && is_pure_math(ch) {
                    let t = MathFieldTarget::Choice(i);
                    self.editor.math_mode_fields.insert(t);
                    self.editor
                        .math_docs
                        .insert(t, MathEditorDoc::from_latex(ch));
                }
            }
        }

        self.editor
            .question_input
            .update(cx, |s, cx| s.set_value(card.question, window, cx));
        for i in 0..4 {
            let val = card.choices[i].clone();
            self.editor.choice_inputs[i].update(cx, |s, cx| s.set_value(val, window, cx));
        }
        self.editor
            .front_input
            .update(cx, |s, cx| s.set_value(card.front, window, cx));
        self.editor
            .back_input
            .update(cx, |s, cx| s.set_value(card.back, window, cx));
        self.editor
            .latex_input
            .update(cx, |s, cx| s.set_value(card.latex, window, cx));
        self.editor
            .explanation_input
            .update(cx, |s, cx| s.set_value(card.explanation, window, cx));
    }

    pub fn editor_snapshot(&self, cx: &Context<Self>) -> String {
        let title = self.editor.title_input.read(cx).value().to_string();
        let desc = self.editor.desc_input.read(cx).value().to_string();
        let sel = self.editor.selected_idx;
        let cards_snap: Vec<Value> = self
            .editor
            .cards
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let (q, ch, front, back, latex, expl) = if i == sel {
                    (
                        self.editor.question_input.read(cx).value().to_string(),
                        [
                            self.editor.choice_inputs[0].read(cx).value().to_string(),
                            self.editor.choice_inputs[1].read(cx).value().to_string(),
                            self.editor.choice_inputs[2].read(cx).value().to_string(),
                            self.editor.choice_inputs[3].read(cx).value().to_string(),
                        ],
                        self.editor.front_input.read(cx).value().to_string(),
                        self.editor.back_input.read(cx).value().to_string(),
                        self.editor.latex_input.read(cx).value().to_string(),
                        self.editor.explanation_input.read(cx).value().to_string(),
                    )
                } else {
                    (
                        c.question.clone(),
                        c.choices.clone(),
                        c.front.clone(),
                        c.back.clone(),
                        c.latex.clone(),
                        c.explanation.clone(),
                    )
                };
                json!({
                    "id": c.id,
                    "t": c.card_type,
                    "q": q,
                    "ch": ch,
                    "a": c.answer_index,
                    "f": front,
                    "b": back,
                    "l": latex,
                    "v": c.variables,
                    "pt": c.back_is_plain_text,
                    "e": expl,
                    "if": c.image_front,
                    "ib": c.image_back,
                    "tos": c.tos_topic_id,
                })
            })
            .collect();

        json!({
            "edit_id": self.editor.edit_deck_id,
            "mode": self.editor.set_mode.card_type(),
            "title": title,
            "desc": desc,
            "subj": self.editor.subject,
            "folder": self.editor.selected_folder_id,
            "def_tos": self.editor.default_tos_topic_id,
            "tags": self.editor.tags,
            "del": self.editor.deleted_card_ids,
            "cards": cards_snap,
        })
        .to_string()
    }

    pub fn editor_mark_clean(&mut self, cx: &Context<Self>) {
        self.editor.clean_snapshot = self.editor_snapshot(cx);
    }

    pub fn editor_is_dirty(&self, cx: &Context<Self>) -> bool {
        if self.editor.clean_snapshot.is_empty() {
            return false;
        }
        self.editor_snapshot(cx) != self.editor.clean_snapshot
    }

    pub fn editor_reset_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.edit_deck_id = None;
        self.editor.pending_reset_new = false;
        self.editor.set_mode = EditorSetMode::Mcq;
        self.editor.subject = "ELECS".into();
        self.editor.selected_folder_id = None;
        self.editor.selected_folder_name = "Uncategorized".into();
        self.editor.folder_dropdown_open = false;
        self.editor.default_tos_topic_id = None;
        self.editor.default_tos_dropdown_open = false;
        self.editor.card_tos_dropdown_idx = None;
        self.editor.show_formatting_guide = false;
        self.editor.delete_armed = false;
        self.editor.deleted_card_ids.clear();
        self.editor.tags.clear();
        self.editor.paste_modal = None;
        self.editor
            .title_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.editor
            .desc_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.editor
            .custom_tag_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.editor.cards = vec![DraftCard::new_of_type("mcq")];
        self.editor.selected_idx = 0;
        self.editor_sync_inputs_from_card(window, cx);
        self.editor_mark_clean(cx);
        cx.notify();
    }

    pub fn editor_load_deck(&mut self, deck_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(deck) = self.decks.iter().find(|d| d.id == deck_id).cloned() else {
            return;
        };
        let id_owned = deck_id.to_string();
        let (rows, loaded_default_tos) = self
            .services
            .db
            .call_blocking(move |conn| {
                let cards = get_cards_by_topic(conn, &id_owned)?;
                let default_tos = get_topics(conn)?
                    .into_iter()
                    .find(|t| t.id == id_owned)
                    .and_then(|t| t.default_tos_topic_id)
                    .filter(|s| !s.trim().is_empty());
                Ok((cards, default_tos))
            })
            .unwrap_or_default();

        let mut drafts = Vec::new();
        for r in rows {
            let v: Value = serde_json::from_str(&r.data).unwrap_or(Value::Null);
            let obj = v.as_object();
            let mut d = DraftCard::new_of_type(&r.card_type);
            d.id = r.id;
            d.is_new = false;
            d.tos_topic_id = r.tos_topic_id.filter(|s| !s.trim().is_empty());
            if let Some(m) = obj {
                match r.card_type.as_str() {
                    "mcq" => {
                        d.question = m
                            .get("question")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if let Some(arr) = m.get("choices").and_then(Value::as_array) {
                            for (i, item) in arr.iter().take(4).enumerate() {
                                d.choices[i] = item.as_str().unwrap_or("").to_string();
                            }
                        }
                        d.answer_index =
                            m.get("answer").and_then(Value::as_u64).unwrap_or(0) as usize;
                        d.explanation = m
                            .get("explanation")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        d.image_front = m
                            .get("imagePath")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        d.image_back = m
                            .get("solutionImagePath")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                    }
                    "formula" => {
                        d.front = m
                            .get("name")
                            .or_else(|| m.get("title"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        d.latex = m
                            .get("latex")
                            .or_else(|| m.get("formula"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        d.back = m
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        d.variables = m
                            .get("variables")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        d.back_is_plain_text = m
                            .get("backIsPlainText")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        d.explanation = m
                            .get("explanation")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        d.image_front = m
                            .get("imagePath")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        d.image_back = m
                            .get("explanationImagePath")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                    }
                    _ => {
                        d.front = m
                            .get("front")
                            .or_else(|| m.get("term"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        d.back = m
                            .get("back")
                            .or_else(|| m.get("definition"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        d.explanation = m
                            .get("explanation")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        d.image_front = m
                            .get("imagePathFront")
                            .or_else(|| m.get("imageFront"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        d.image_back = m
                            .get("imageBack")
                            .or_else(|| m.get("imagePathBack"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                    }
                }
            }
            drafts.push(d);
        }
        if drafts.is_empty() {
            drafts.push(DraftCard::new_of_type("mcq"));
        }

        let detected_mode = match drafts.first().map(|c| c.card_type.as_str()) {
            Some("formula") => EditorSetMode::Formula,
            Some("flashcard" | "concept") => EditorSetMode::Flashcard,
            _ => EditorSetMode::Mcq,
        };

        let resolved_folder_id = deck.folder_id.clone().or_else(|| {
            self.folders
                .iter()
                .find(|f| f.name.trim() == deck.folder_name.trim())
                .map(|f| f.id.clone())
        });

        self.editor.edit_deck_id = Some(deck.id);
        self.editor.pending_reset_new = false;
        self.editor.set_mode = detected_mode;
        self.editor.subject = deck.subject_code;
        self.editor.selected_folder_id = resolved_folder_id;
        self.editor.selected_folder_name = deck.folder_name;
        self.editor.folder_dropdown_open = false;
        self.editor.default_tos_topic_id = loaded_default_tos;
        self.editor.default_tos_dropdown_open = false;
        self.editor.card_tos_dropdown_idx = None;
        self.editor.show_formatting_guide = false;
        self.editor.delete_armed = false;
        self.editor.deleted_card_ids.clear();
        self.editor.tags = deck.tags;
        self.editor.paste_modal = None;
        self.editor
            .title_input
            .update(cx, |s, cx| s.set_value(deck.name, window, cx));
        self.editor
            .desc_input
            .update(cx, |s, cx| s.set_value(deck.description, window, cx));
        self.editor.cards = drafts;
        self.editor.selected_idx = 0;
        self.editor_sync_inputs_from_card(window, cx);
        self.editor_mark_clean(cx);
        cx.notify();
    }

    fn editor_select_card(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.editor_flush_current_card(cx);
        if idx < self.editor.cards.len() {
            self.editor.selected_idx = idx;
            self.editor_sync_inputs_from_card(window, cx);
            cx.notify();
        }
    }

    fn editor_add_card(&mut self, card_type: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.editor_flush_current_card(cx);
        self.editor.cards.push(DraftCard::new_of_type(card_type));
        self.editor.selected_idx = self.editor.cards.len() - 1;
        self.editor_sync_inputs_from_card(window, cx);
        cx.notify();
    }

    fn editor_switch_set_mode(
        &mut self,
        mode: EditorSetMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor_flush_current_card(cx);
        self.editor.set_mode = mode;
        // If there is only 1 blank starter card, switch its type immediately (matches Electron AddDeck!)
        if self.editor.cards.len() == 1 && self.editor.cards[0].is_blank() {
            self.editor.cards[0].card_type = mode.card_type().to_string();
            self.editor_sync_inputs_from_card(window, cx);
        }
        cx.notify();
    }

    fn editor_duplicate_card(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.editor_flush_current_card(cx);
        if let Some(orig) = self.editor.cards.get(idx).cloned() {
            let insert_at = idx + 1;
            self.editor.cards.insert(insert_at, orig.duplicated());
            self.editor.selected_idx = insert_at;
            self.editor_sync_inputs_from_card(window, cx);
            self.set_toast("Duplicated card", false, cx);
        }
    }

    fn editor_delete_card_at(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.cards.len() <= 1 {
            self.set_toast("A deck must have at least one card.", true, cx);
            return;
        }
        self.editor_flush_current_card(cx);
        if idx < self.editor.cards.len() {
            let removed = self.editor.cards.remove(idx);
            if !removed.is_new {
                self.editor.deleted_card_ids.push(removed.id);
            }
            if idx < self.editor.selected_idx {
                self.editor.selected_idx = self.editor.selected_idx.saturating_sub(1);
            } else if self.editor.selected_idx >= self.editor.cards.len() {
                self.editor.selected_idx = self.editor.cards.len() - 1;
            }
            self.editor.card_tos_dropdown_idx = None;
            self.editor_sync_inputs_from_card(window, cx);
            cx.notify();
        }
    }

    fn editor_generate_ai_description(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.ai_desc_loading {
            return;
        }
        self.editor_flush_current_card(cx);
        let samples: Vec<String> = self
            .editor
            .cards
            .iter()
            .take(15)
            .filter_map(|c| {
                let s = match c.card_type.as_str() {
                    "mcq" => c.question.trim(),
                    _ => c.front.trim(),
                };
                if s.is_empty() { None } else { Some(s.to_string()) }
            })
            .collect();
        if samples.is_empty() {
            self.set_toast("Add at least one card with text before generating a description.", true, cx);
            return;
        }
        let payload = SummarizeDeckPayload {
            title: Some(self.editor.title_input.read(cx).value().trim().to_string()),
            subject: Some(self.editor.subject.clone()),
            total_cards: self.editor.cards.len(),
            card_items: samples,
        };
        self.editor.ai_desc_loading = true;
        cx.notify();

        let groq: GroqClient = self.services.groq.clone();
        let rt = self.rt.clone();
        let desc_entity = self.editor.desc_input.clone();
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { groq.summarize_deck(&payload).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.editor.ai_desc_loading = false;
                match res {
                    Ok(resp) => {
                        if let Some(txt) = resp.text {
                            let _ = window_handle.update(cx, |_, window, cx| {
                                desc_entity.update(cx, |s, cx| s.set_value(txt.clone(), window, cx));
                            });
                            app.set_toast("AI description generated", false, cx);
                        } else {
                            let err = resp
                                .detail
                                .or(resp.error)
                                .unwrap_or_else(|| "Groq error".into());
                            app.set_toast(format!("AI description: {err}"), true, cx);
                        }
                    }
                    Err(e) => app.set_toast(format!("AI description failed: {e}"), true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn editor_commit_paste_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.editor.paste_modal else {
            return;
        };
        self.editor_flush_current_card(cx);
        let raw = self.editor.paste_textarea.read(cx).value().to_string();

        let imported: Vec<DraftCard> = match kind {
            PasteImportKind::Mcq => {
                let res = parse_imported_mcqs(&raw);
                res.cards
                    .into_iter()
                    .map(|c| {
                        let mut d = DraftCard::new_of_type("mcq");
                        d.question = c.question;
                        for (i, ch) in c.choices.into_iter().take(4).enumerate() {
                            d.choices[i] = ch;
                        }
                        d.answer_index = c.answer.min(3);
                        d.explanation = c.explanation;
                        d
                    })
                    .collect()
            }
            PasteImportKind::Flashcard => {
                let res = parse_imported_flashcards(&raw);
                res.cards
                    .into_iter()
                    .map(|c| {
                        let mut d = DraftCard::new_of_type("flashcard");
                        d.front = c.front;
                        d.back = c.back;
                        d
                    })
                    .collect()
            }
        };

        if imported.is_empty() {
            self.set_toast("No valid cards detected in pasted text.", true, cx);
            return;
        }
        let count = imported.len();
        // Replace initial single empty starter card cleanly
        if self.editor.cards.len() == 1 && self.editor.cards[0].is_blank() {
            self.editor.cards = imported;
            self.editor.selected_idx = 0;
        } else {
            let first_new = self.editor.cards.len();
            self.editor.cards.extend(imported);
            self.editor.selected_idx = first_new;
        }
        self.editor.set_mode = match kind {
            PasteImportKind::Mcq => EditorSetMode::Mcq,
            PasteImportKind::Flashcard => EditorSetMode::Flashcard,
        };
        self.editor.paste_modal = None;
        self.editor
            .paste_textarea
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.editor_sync_inputs_from_card(window, cx);
        self.set_toast(format!("Imported {count} cards into draft"), false, cx);
    }

    // ── Pure-Rust WYSIWYG Math Editor Controllers (Add Decks & Edit Decks) ──

    fn editor_read_field_value(&self, target: MathFieldTarget, cx: &Context<Self>) -> String {
        match target {
            MathFieldTarget::Question => self.editor.question_input.read(cx).value().to_string(),
            MathFieldTarget::Choice(i) => self
                .editor
                .choice_inputs
                .get(i)
                .map(|e| e.read(cx).value().to_string())
                .unwrap_or_default(),
            MathFieldTarget::Front => self.editor.front_input.read(cx).value().to_string(),
            MathFieldTarget::Back => self.editor.back_input.read(cx).value().to_string(),
            MathFieldTarget::FormulaLatex => self.editor.latex_input.read(cx).value().to_string(),
            MathFieldTarget::Explanation => {
                self.editor.explanation_input.read(cx).value().to_string()
            }
        }
    }

    fn editor_write_field_value(
        &mut self,
        target: MathFieldTarget,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            MathFieldTarget::Question => {
                self.editor
                    .question_input
                    .update(cx, |s, cx| s.set_value(value, window, cx));
            }
            MathFieldTarget::Choice(i) => {
                if let Some(inp) = self.editor.choice_inputs.get(i) {
                    inp.update(cx, |s, cx| s.set_value(value, window, cx));
                }
            }
            MathFieldTarget::Front => {
                self.editor
                    .front_input
                    .update(cx, |s, cx| s.set_value(value, window, cx));
            }
            MathFieldTarget::Back => {
                self.editor
                    .back_input
                    .update(cx, |s, cx| s.set_value(value, window, cx));
            }
            MathFieldTarget::FormulaLatex => {
                self.editor
                    .latex_input
                    .update(cx, |s, cx| s.set_value(value, window, cx));
            }
            MathFieldTarget::Explanation => {
                self.editor
                    .explanation_input
                    .update(cx, |s, cx| s.set_value(value, window, cx));
            }
        }
    }

    pub fn editor_toggle_field_math_mode(
        &mut self,
        target: MathFieldTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor.math_mode_fields.contains(&target) {
            // Sync latest WYSIWYG AST back to text input before exiting math mode
            if let Some(doc) = self.editor.math_docs.get(&target).cloned() {
                self.editor_write_field_value(target, doc.to_latex(), window, cx);
            }
            self.editor.math_mode_fields.remove(&target);
            if self.editor.math_active_target == Some(target) {
                self.editor.math_active_target = None;
                self.editor.math_keypad_open = false;
            }
        } else {
            let current = self.editor_read_field_value(target, cx);
            let doc = MathEditorDoc::from_latex(&current);
            self.editor.math_docs.insert(target, doc);
            self.editor.math_mode_fields.insert(target);
            self.editor.math_inline_inserter = None;
            self.editor.math_active_target = Some(target);
            let fh = self.editor.math_focus_handle_for(target).clone();
            window.focus(&fh, cx);
        }
        cx.notify();
    }

    pub fn editor_open_inline_inserter(
        &mut self,
        target: MathFieldTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .editor
            .math_inline_inserter
            .as_ref()
            .is_some_and(|(t, _)| *t == target)
        {
            self.editor.math_inline_inserter = None;
            self.editor.math_keypad_open = false;
            cx.notify();
            return;
        }
        self.editor.math_inline_inserter = Some((target, MathEditorDoc::new()));
        self.editor.math_active_target = Some(target);
        let fh = self.editor.inline_math_focus_handle.clone();
        window.focus(&fh, cx);
        cx.notify();
    }

    pub fn editor_close_inline_inserter(&mut self, cx: &mut Context<Self>) {
        self.editor.math_inline_inserter = None;
        self.editor.math_keypad_open = false;
        cx.notify();
    }

    pub fn editor_commit_inline_equation(
        &mut self,
        target: MathFieldTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((ins_target, mut doc)) = self.editor.math_inline_inserter.take() else {
            return;
        };
        if ins_target != target {
            self.editor.math_inline_inserter = Some((ins_target, doc));
            return;
        }
        doc.commit_cmd_if_any();
        let latex = doc.to_latex();
        if !latex.is_empty() {
            let existing = self.editor_read_field_value(target, cx);
            let next = if existing.is_empty() || existing.ends_with(char::is_whitespace) {
                format!("{existing}${latex}$")
            } else {
                format!("{existing} ${latex}$")
            };
            self.editor_write_field_value(target, next, window, cx);
        }
        self.editor.math_keypad_open = false;
        cx.notify();
    }

    fn editor_focus_handle_for_active(&self, target: MathFieldTarget) -> FocusHandle {
        if self
            .editor
            .math_inline_inserter
            .as_ref()
            .is_some_and(|(ins_t, _)| *ins_t == target)
        {
            self.editor.inline_math_focus_handle.clone()
        } else {
            self.editor.math_focus_handle_for(target).clone()
        }
    }

    pub fn editor_focus_math_target(
        &mut self,
        target: MathFieldTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.math_active_target = Some(target);
        let fh = self.editor_focus_handle_for_active(target);
        window.focus(&fh, cx);
        cx.notify();
    }

    pub fn editor_toggle_math_keypad(
        &mut self,
        target: MathFieldTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor.math_keypad_open && self.editor.math_active_target == Some(target) {
            self.editor.math_keypad_open = false;
        } else {
            self.editor.math_active_target = Some(target);
            self.editor.math_keypad_open = true;
            let fh = self.editor_focus_handle_for_active(target);
            window.focus(&fh, cx);
        }
        cx.notify();
    }

    pub fn editor_click_math_slot(
        &mut self,
        target: MathFieldTarget,
        path: Vec<PathStep>,
        offset: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.math_active_target = Some(target);
        let fh = self.editor_focus_handle_for_active(target);
        window.focus(&fh, cx);
        if let Some((ins_t, ref mut doc)) = self.editor.math_inline_inserter {
            if ins_t == target {
                doc.set_cursor(path, offset);
                cx.notify();
                return;
            }
        }
        if let Some(doc) = self.editor.math_docs.get_mut(&target) {
            doc.set_cursor(path, offset);
        }
        cx.notify();
    }

    pub fn editor_handle_math_key(
        &mut self,
        target: MathFieldTarget,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Inline equation inserter Enter commits when not completing a `\command`
        if let Some((ins_t, ref mut doc)) = self.editor.math_inline_inserter {
            if ins_t == target {
                if ev.keystroke.key == "escape" {
                    self.editor.math_inline_inserter = None;
                    self.editor.math_keypad_open = false;
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if ev.keystroke.key == "enter" && doc.cmd_buf.is_none() && !doc.is_empty() {
                    self.editor_commit_inline_equation(target, window, cx);
                    cx.stop_propagation();
                    return;
                }
                if handle_math_key_down(doc, ev, cx) {
                    cx.stop_propagation();
                    cx.notify();
                }
                return;
            }
        }

        if let Some(doc) = self.editor.math_docs.get_mut(&target) {
            if handle_math_key_down(doc, ev, cx) {
                let updated = doc.to_latex();
                self.editor_write_field_value(target, updated, window, cx);
                cx.stop_propagation();
                cx.notify();
            }
        }
    }

    pub fn editor_apply_keypad(
        &mut self,
        action: KeypadAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(action, KeypadAction::ToggleAbc) {
            self.editor.math_keypad_abc = !self.editor.math_keypad_abc;
            cx.notify();
            return;
        }
        if matches!(action, KeypadAction::ToggleShift) {
            self.editor.math_keypad_shift = !self.editor.math_keypad_shift;
            cx.notify();
            return;
        }
        let Some(target) = self.editor.math_active_target else {
            return;
        };
        let fh = self.editor_focus_handle_for_active(target);
        window.focus(&fh, cx);

        if let Some((ins_t, ref mut doc)) = self.editor.math_inline_inserter {
            if ins_t == target {
                if matches!(action, KeypadAction::EnterOrDone)
                    && doc.cmd_buf.is_none()
                    && !doc.is_empty()
                {
                    self.editor_commit_inline_equation(target, window, cx);
                    return;
                }
                apply_keypad_action(doc, action);
                cx.notify();
                return;
            }
        }

        if let Some(doc) = self.editor.math_docs.get_mut(&target) {
            apply_keypad_action(doc, action);
            let updated = doc.to_latex();
            self.editor_write_field_value(target, updated, window, cx);
            cx.notify();
        }
    }

    fn editor_save_deck(&mut self, cx: &mut Context<Self>) {
        self.editor_flush_current_card(cx);
        let name = self.editor.title_input.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.set_toast("Enter a deck title before saving.", true, cx);
            return;
        }
        let desc = self.editor.desc_input.read(cx).value().trim().to_string();
        let folder_name = {
            let f = self.editor.selected_folder_name.trim().to_string();
            if f.is_empty() {
                "Uncategorized".into()
            } else {
                f
            }
        };
        let folder_id = self.editor.selected_folder_id.clone();
        let tags_json = serde_json::to_string(&self.editor.tags).unwrap_or_else(|_| "[]".into());
        let subject = self.editor.subject.clone();
        let default_tos = self.editor.default_tos_topic_id.clone();
        let card_inputs: Vec<CardInput> = self
            .editor
            .cards
            .iter()
            .map(|c| c.to_card_input(default_tos.as_deref()))
            .collect();
        let deleted_ids = self.editor.deleted_card_ids.clone();

        let res = if let Some(deck_id) = self.editor.edit_deck_id.clone() {
            let payload = UpdateDeckPayload {
                deck_id,
                title: name.clone(),
                subject,
                description: desc,
                tags: tags_json,
                folder_name,
                folder_id,
                scope: Some("study".into()),
                default_tos_topic_id: default_tos,
                cards: card_inputs,
                deleted_card_ids: deleted_ids,
            };
            self.services
                .db
                .call_blocking(move |conn| update_deck_with_cards(conn, &payload))
        } else {
            let new_id = Uuid::new_v4().to_string();
            let payload = AddDeckPayload {
                topic_id: new_id.clone(),
                name: name.clone(),
                subject,
                description: desc,
                tags: tags_json,
                folder_name,
                folder_id,
                scope: Some("study".into()),
                default_tos_topic_id: default_tos,
                cards: card_inputs,
            };
            let r = self
                .services
                .db
                .call_blocking(move |conn| add_deck_with_cards(conn, &payload));
            if r.is_ok() {
                self.editor.edit_deck_id = Some(new_id);
            }
            r
        };

        match res {
            Ok(()) => {
                for c in &mut self.editor.cards {
                    c.is_new = false;
                }
                self.editor.deleted_card_ids.clear();
                self.editor_mark_clean(cx);
                self.reload_library();
                self.set_toast(format!("Saved deck \"{name}\""), false, cx);
            }
            Err(e) => self.set_toast(format!("Failed to save deck: {e}"), true, cx),
        }
    }

    fn editor_attach_image(&mut self, is_front: bool, cx: &mut Context<Self>) {
        self.editor_flush_current_card(cx);
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Attach Diagram Image".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = rx
                .await
                .ok()
                .and_then(|r| r.ok())
                .flatten()
                .and_then(|v| v.into_iter().next());
            let Some(src) = picked else { return };
            let _ = this.update(cx, |app, cx| {
                let images_dir = app.services.config.resolve_images_path();
                match save_image(&src, &images_dir, Some(&app.services.images)) {
                    Ok(saved_name) => {
                        if let Some(card) = app.editor.cards.get_mut(app.editor.selected_idx) {
                            if is_front {
                                card.image_front = Some(saved_name.clone());
                            } else {
                                card.image_back = Some(saved_name.clone());
                            }
                        }
                        app.set_toast(format!("Attached {saved_name}"), false, cx);
                    }
                    Err(e) => app.set_toast(format!("Image save failed: {e}"), true, cx),
                }
            });
        })
        .detach();
    }

    fn editor_import_json(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import ECEngine Deck JSON".into()),
        });
        let db = self.services.db.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let picked = rx
                .await
                .ok()
                .and_then(|r| r.ok())
                .flatten()
                .and_then(|v| v.into_iter().next());
            let Some(path) = picked else { return };
            let res = rt
                .spawn(async move {
                    let raw = tokio::fs::read_to_string(&path)
                        .await
                        .map_err(|_| "Could not read JSON file.".to_string())?;
                    let bundle = serde_json::from_str::<DeckPayload>(&raw)
                        .map_err(|_| "Invalid ECEngine deck bundle JSON.".to_string())?;
                    let mut resolutions = HashMap::new();
                    for t in &bundle.topics {
                        resolutions.insert(t.id.clone(), Resolution::Overwrite);
                    }
                    db.call(move |conn| import_decks(conn, &bundle, None, Some(&resolutions)))
                        .await
                        .map_err(|e| format!("Import failed: {e}"))
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(Ok((_, summary))) => {
                    app.reload_library();
                    app.set_toast(
                        format!(
                            "Imported {} new, {} updated",
                            summary.imported, summary.overwritten
                        ),
                        false,
                        cx,
                    );
                }
                Ok(Err(msg)) => app.set_toast(msg, true, cx),
                Err(e) => app.set_toast(format!("Import task error: {e}"), true, cx),
            });
        })
        .detach();
    }

    fn editor_export_json(&mut self, cx: &mut Context<Self>) {
        let Some(deck_id) = self.editor.edit_deck_id.clone() else {
            self.set_toast("Save the deck first before exporting.", true, cx);
            return;
        };
        let title = self.editor.title_input.read(cx).value().to_string();
        let suggested = format!("{}.json", title.trim().replace(' ', "_"));
        let start_dir = crate::app::default_save_dir();
        let db = self.services.db.clone();
        let rt = self.rt.clone();
        let rx = cx.prompt_for_new_path(&start_dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            let Some(dest) = rx.await.ok().and_then(|r| r.ok()).flatten() else {
                return;
            };
            let res = rt
                .spawn(async move {
                    let bundle = db
                        .call(move |conn| build_deck_export(conn, Some(&[deck_id]), None))
                        .await
                        .map_err(|e| format!("Export failed: {e}"))?;
                    let json = serde_json::to_string_pretty(&bundle)
                        .map_err(|_| "Failed serializing export JSON".to_string())?;
                    tokio::fs::write(&dest, json)
                        .await
                        .map_err(|_| "Failed writing export file".to_string())
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(Ok(())) => app.set_toast("Exported deck JSON", false, cx),
                Ok(Err(msg)) => app.set_toast(msg, true, cx),
                Err(e) => app.set_toast(format!("Export task error: {e}"), true, cx),
            });
        })
        .detach();
    }

    fn editor_export_txt(&mut self, cx: &mut Context<Self>) {
        let Some(deck_id) = self.editor.edit_deck_id.clone() else {
            self.set_toast("Save the deck first before exporting.", true, cx);
            return;
        };
        let title = self.editor.title_input.read(cx).value().to_string();
        let suggested = format!("{}.txt", title.trim().replace(' ', "_"));
        let start_dir = crate::app::default_save_dir();
        let db = self.services.db.clone();
        let rt = self.rt.clone();
        let rx = cx.prompt_for_new_path(&start_dir, Some(&suggested));
        cx.spawn(async move |this, cx| {
            let Some(dest) = rx.await.ok().and_then(|r| r.ok()).flatten() else {
                return;
            };
            let res = rt
                .spawn(async move {
                    let text = db
                        .call(move |conn| export_deck_to_text_content(conn, &deck_id))
                        .await
                        .map_err(|e| format!("Export failed: {e}"))?;
                    tokio::fs::write(&dest, text)
                        .await
                        .map_err(|_| "Failed writing .txt file".to_string())
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(Ok(())) => app.set_toast("Exported MCQ text file", false, cx),
                Ok(Err(msg)) => app.set_toast(msg, true, cx),
                Err(e) => app.set_toast(format!("Export task error: {e}"), true, cx),
            });
        })
        .detach();
    }

    fn render_formatting_guide_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.editor.show_formatting_guide {
            return None;
        }

        let section_header = |title: &'static str| {
            div()
                .text_xs()
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(c(ACCENT))
                .child(title)
        };

        let key_row = |keys: &'static str, desc: &'static str| {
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
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(2.5))
                        .rounded(px(5.0))
                        .bg(c(BG_SURFACE))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .text_xs()
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_PRIMARY))
                        .child(keys),
                )
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_SECONDARY))
                        .child(format!("→ {desc}")),
                )
        };

        let example_card = |input: &'static str, output: &'static str| {
            div()
                .w_full()
                .p(px(11.0))
                .rounded(px(8.0))
                .bg(c(BG_BUTTON_DARK))
                .border_1()
                .border_color(c(BORDER_SUBTLE))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(TEXT_MUTED))
                        .child(input),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c(TEXT_PRIMARY))
                        .child(
                            div()
                                .font_family(FONT_MONO)
                                .text_color(c(ACCENT))
                                .child("→"),
                        )
                        .child(output),
                )
        };

        Some(
            div()
                .id("formatting-guide-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000_CC))
                .flex()
                .items_center()
                .justify_center()
                .p(px(28.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.editor.show_formatting_guide = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("formatting-guide-dialog")
                        .w_full()
                        .max_w(px(700.0))
                        .max_h(px(680.0))
                        .rounded(px(12.0))
                        .bg(c(BG_SURFACE_ALT))
                        .border_1()
                        .border_color(c(BORDER_DEFAULT))
                        .shadow(card_shadows())
                        .overflow_hidden()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .flex()
                        .flex_col()
                        .child(
                            // Header
                            div()
                                .px(px(22.0))
                                .py(px(16.0))
                                .border_b_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(12.0))
                                        .child(
                                            div()
                                                .size(px(34.0))
                                                .rounded(px(8.0))
                                                .bg(c(ACCENT_TINT))
                                                .border_1()
                                                .border_color(c(BORDER_ACCENT))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(icon("file-text", 17.0, c(ACCENT))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_base()
                                                        .font_family(FONT_MONO)
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(c(ACCENT))
                                                        .child("FORMATTING GUIDE"),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .font_family(FONT_MONO)
                                                        .text_color(c(TEXT_MUTED))
                                                        .child("FOR EXPLANATION, NOTES, AND TEXT FIELDS"),
                                                ),
                                        ),
                                )
                                .child(icon_button(
                                    "fg-close",
                                    "x",
                                    false,
                                    c(TEXT_PRIMARY),
                                    cx.listener(|this, _, _, cx| {
                                        this.editor.show_formatting_guide = false;
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(
                            // Scrollable body
                            div()
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scrollbar()
                                .p(px(22.0))
                                .flex()
                                .flex_col()
                                .gap(px(18.0))
                                .child(
                                    // Section 1: Keyboard Shortcuts
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(section_header("KEYBOARD SHORTCUTS"))
                                        .child(key_row("Ctrl + B", "Bold text (**text**)"))
                                        .child(key_row("Ctrl + I", "Italic text (*text*)"))
                                        .child(key_row("Ctrl + U", "Underline text (__text__)"))
                                        .child(key_row("Tab", "Indent (4 spaces)")),
                                )
                                .child(
                                    // Section 2: Text Formatting — Type Directly
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(section_header("TEXT FORMATTING — TYPE DIRECTLY"))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .px(px(12.0))
                                                        .py(px(8.0))
                                                        .rounded(px(7.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(c(BORDER_SUBTLE))
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_family(FONT_MONO)
                                                                .text_color(c(TEXT_SECONDARY))
                                                                .child("**bold text**"),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(6.0))
                                                                .text_xs()
                                                                .child(
                                                                    div()
                                                                        .font_family(FONT_MONO)
                                                                        .text_color(c(ACCENT))
                                                                        .child("→"),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .font_weight(FontWeight::BOLD)
                                                                        .text_color(c(TEXT_PRIMARY))
                                                                        .child("Bold"),
                                                                ),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(12.0))
                                                        .py(px(8.0))
                                                        .rounded(px(7.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(c(BORDER_SUBTLE))
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_family(FONT_MONO)
                                                                .text_color(c(TEXT_SECONDARY))
                                                                .child("*italic text*"),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(6.0))
                                                                .text_xs()
                                                                .child(
                                                                    div()
                                                                        .font_family(FONT_MONO)
                                                                        .text_color(c(ACCENT))
                                                                        .child("→"),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .italic()
                                                                        .text_color(c(TEXT_PRIMARY))
                                                                        .child("Italic"),
                                                                ),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .px(px(12.0))
                                                        .py(px(8.0))
                                                        .rounded(px(7.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(c(BORDER_SUBTLE))
                                                        .flex()
                                                        .items_center()
                                                        .justify_between()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_family(FONT_MONO)
                                                                .text_color(c(TEXT_SECONDARY))
                                                                .child("__underline__"),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .items_center()
                                                                .gap(px(6.0))
                                                                .text_xs()
                                                                .child(
                                                                    div()
                                                                        .font_family(FONT_MONO)
                                                                        .text_color(c(ACCENT))
                                                                        .child("→"),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .underline()
                                                                        .text_color(c(TEXT_PRIMARY))
                                                                        .child("Underline"),
                                                                ),
                                                        ),
                                                ),
                                        ),
                                )
                                .child(
                                    // Section 3: Superscript & Subscript (all 6 Electron rows, real rendered previews)
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(section_header("SUPERSCRIPT & SUBSCRIPT"))
                                        .child(
                                            div()
                                                .grid()
                                                .grid_cols(3)
                                                .gap(px(8.0))
                                                .child(example_card("x^2", "x²"))
                                                .child(example_card("10^{-8}", "10⁻⁸"))
                                                .child(example_card("e^(v - u)", "e⁽ᵛ ⁻ ᵘ⁾"))
                                                .child(example_card("R_L", "Rₗ"))
                                                .child(example_card("f_(n + 1)", "f₍ₙ ₊ ₁₎"))
                                                .child(
                                                    div()
                                                        .p(px(11.0))
                                                        .rounded(px(7.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(c(BORDER_SUBTLE))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(5.0))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_family(FONT_MONO)
                                                                .text_color(c(TEXT_MUTED))
                                                                .child("$V_{BE}$"),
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
                                                                        .text_color(c(ACCENT))
                                                                        .child("→"),
                                                                )
                                                                .child(crate::components::rich_text_block(
                                                                    "$V_{BE}$",
                                                                    13.0,
                                                                    c(TEXT_PRIMARY),
                                                                )),
                                                        ),
                                                ),
                                        ),
                                )
                                .child(
                                    // Section 4: Inline & Display LaTeX Examples + Note Box
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(section_header("INLINE & DISPLAY LATEX"))
                                        .child(
                                            div()
                                                .grid()
                                                .grid_cols(2)
                                                .gap(px(8.0))
                                                .child(
                                                    div()
                                                        .p(px(11.0))
                                                        .rounded(px(7.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(c(BORDER_SUBTLE))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(5.0))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_family(FONT_MONO)
                                                                .text_color(c(TEXT_MUTED))
                                                                .child(r"$\sin\theta = \frac{y}{r}$"),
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
                                                                        .text_color(c(ACCENT))
                                                                        .child("→"),
                                                                )
                                                                .child(crate::components::rich_text_block(
                                                                    r"$\sin\theta = \frac{y}{r}$",
                                                                    13.0,
                                                                    c(TEXT_PRIMARY),
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .p(px(11.0))
                                                        .rounded(px(7.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(c(BORDER_SUBTLE))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(5.0))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_family(FONT_MONO)
                                                                .text_color(c(TEXT_MUTED))
                                                                .child(r"$$f_c = \frac{1}{2\pi\sqrt{LC}}$$"),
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
                                                                        .text_color(c(ACCENT))
                                                                        .child("→"),
                                                                )
                                                                .child(crate::components::rich_text_block(
                                                                    r"$f_c = \frac{1}{2\pi\sqrt{LC}}$",
                                                                    13.0,
                                                                    c(TEXT_PRIMARY),
                                                                )),
                                                        ),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .p(px(13.0))
                                                .rounded(px(8.0))
                                                .bg(c(ACCENT_TINT))
                                                .border_1()
                                                .border_color(c(BORDER_ACCENT))
                                                .flex()
                                                .items_start()
                                                .gap(px(10.0))
                                                .child(icon("sigma", 15.0, c(ACCENT)))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_xs()
                                                        .font_family(FONT_MONO)
                                                        .text_color(c(TEXT_PRIMARY))
                                                        .child("LaTeX inside $ ... $ is rendered by Typst/MiTeX. Text formatting markers outside $ blocks render as styled text. Do not mix **bold** inside a LaTeX block."),
                                                ),
                                        ),
                                )
                                .child(
                                    // Section 5: ECE Examples (6 crisp dark cards using live rich_text_block previews!)
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.0))
                                        .child(section_header("ECE EXAMPLES"))
                                        .child(
                                            div()
                                                .grid()
                                                .grid_cols(2)
                                                .gap(px(8.0))
                                                .child(example_card(
                                                    "Copper = 1.7x10^{-8} ohm-meter",
                                                    "Copper = 1.7x10⁻⁸ ohm-meter",
                                                ))
                                                .child(example_card(
                                                    "e^(v - u) — parenthesized exponent",
                                                    "e⁽ᵛ ⁻ ᵘ⁾ — parenthesized exponent",
                                                ))
                                                .child(example_card(
                                                    "u = ln(e^v + c)",
                                                    "u = ln(eᵛ + c)",
                                                ))
                                                .child(
                                                    div()
                                                        .p(px(11.0))
                                                        .rounded(px(7.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(c(BORDER_SUBTLE))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(5.0))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_family(FONT_MONO)
                                                                .text_color(c(TEXT_MUTED))
                                                                .child("$V_{BE}$ = 0.7V for silicon BJT"),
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
                                                                        .text_color(c(ACCENT))
                                                                        .child("→"),
                                                                )
                                                                .child(crate::components::rich_text_block(
                                                                    "$V_{BE}$ = 0.7V for silicon BJT",
                                                                    12.5,
                                                                    c(TEXT_PRIMARY),
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .p(px(11.0))
                                                        .rounded(px(7.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(c(BORDER_SUBTLE))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(5.0))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_family(FONT_MONO)
                                                                .text_color(c(TEXT_MUTED))
                                                                .child("**R** = resistance, *ρ* = resistivity"),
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
                                                                        .text_color(c(ACCENT))
                                                                        .child("→"),
                                                                )
                                                                .child(crate::components::rich_text_block(
                                                                    "**R** = resistance, *ρ* = resistivity",
                                                                    12.5,
                                                                    c(TEXT_PRIMARY),
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .p(px(11.0))
                                                        .rounded(px(7.0))
                                                        .bg(c(BG_BUTTON_DARK))
                                                        .border_1()
                                                        .border_color(c(BORDER_SUBTLE))
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(5.0))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_family(FONT_MONO)
                                                                .text_color(c(TEXT_MUTED))
                                                                .child(r"$f_c = \frac{1}{2\pi\sqrt{LC}}$"),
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
                                                                        .text_color(c(ACCENT))
                                                                        .child("→"),
                                                                )
                                                                .child(crate::components::rich_text_block(
                                                                    r"$f_c = \frac{1}{2\pi\sqrt{LC}}$",
                                                                    12.5,
                                                                    c(TEXT_PRIMARY),
                                                                )),
                                                        ),
                                                ),
                                        ),
                                ),
                        )
                        .child(
                            // Footer
                            div()
                                .px(px(22.0))
                                .py(px(14.0))
                                .border_t_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_end()
                                .child(lab_button(
                                    "fg-got-it",
                                    "GOT IT",
                                    None,
                                    BtnVariant::SolidAccent,
                                    cx.listener(|this, _, _, cx| {
                                        this.editor.show_formatting_guide = false;
                                        cx.notify();
                                    }),
                                )),
                        ),
                )
                .into_any_element(),
        )
    }

    fn render_paste_import_modal(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let kind = self.editor.paste_modal?;
        let raw_text = self.editor.paste_textarea.read(cx).value().to_string();
        let show_guide = self.editor.paste_show_guide;
        let show_warnings = self.editor.paste_show_warnings;

        let (detected_count, warnings) = if raw_text.trim().is_empty() {
            (0usize, Vec::new())
        } else {
            match kind {
                PasteImportKind::Mcq => {
                    let r = parse_imported_mcqs(&raw_text);
                    (r.cards.len(), r.warnings)
                }
                PasteImportKind::Flashcard => {
                    let r = parse_imported_flashcards(&raw_text);
                    (r.cards.len(), r.warnings)
                }
            }
        };

        let quizlet_fmt = if !raw_text.trim().is_empty() {
            detect_quizlet_format(&raw_text)
        } else {
            QuizletFormat::Unknown
        };
        let show_quizlet_banner = matches!(
            (kind, quizlet_fmt),
            (PasteImportKind::Mcq, QuizletFormat::Mcq)
                | (PasteImportKind::Flashcard, QuizletFormat::Flashcard)
        );

        let (title, subtitle, guide_text) = match kind {
            PasteImportKind::Mcq => (
                "IMPORT MCQ QUESTIONS",
                "Paste your questions using the format below",
                "Q: Your question here\nA: First choice\nB: Second choice\nC: Third choice\nD: Fourth choice\nANS: B\n\nQ: Second question here\nA: ...\n...\nANS: D",
            ),
            PasteImportKind::Flashcard => (
                "IMPORT FLASHCARDS",
                "Paste your Q:/A: flashcard pairs separated by blank lines",
                "Q: Impedance\nA: Total opposition to alternating current flow in a circuit\n\nQ: Admittance\nA: Reciprocal of impedance (measured in Siemens)",
            ),
        };

        let guide_card = accent_left_card(
            c(ACCENT),
            c(BG_BUTTON_DARK),
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .id("pm-guide-toggle")
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.editor.paste_show_guide = !this.editor.paste_show_guide;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.0))
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(ACCENT))
                                .child(icon("file-text", 13.0, c(ACCENT)))
                                .child("FORMAT GUIDE"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .text_color(c(ACCENT))
                                .child(if show_guide { "[ HIDE ]" } else { "[ SHOW ]" }),
                        ),
                )
                .when(show_guide, |this| {
                    this.child(
                        div()
                            .w_full()
                            .pt(px(6.0))
                            .border_t_1()
                            .border_color(c(BORDER_SUBTLE))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_PRIMARY))
                            .child(guide_text),
                    )
                }),
        );

        let mut warnings_box = div().flex().flex_col().gap(px(4.0));
        if show_warnings {
            for w in warnings.iter().take(8) {
                warnings_box = warnings_box.child(
                    div()
                        .text_xs()
                        .font_family(FONT_MONO)
                        .text_color(c(WARN))
                        .child(format!("• {w}")),
                );
            }
        }

        Some(
            div()
                .id("paste-import-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x000000_CC))
                .flex()
                .items_center()
                .justify_center()
                .p(px(28.0))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.editor.paste_modal = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("paste-import-dialog")
                        .w_full()
                        .max_w(px(760.0))
                        .max_h(px(720.0))
                        .rounded(px(12.0))
                        .bg(c(BG_SURFACE_ALT))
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
                                .px(px(22.0))
                                .py(px(16.0))
                                .border_b_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(12.0))
                                        .child(
                                            div()
                                                .size(px(34.0))
                                                .rounded(px(8.0))
                                                .bg(c(ACCENT_TINT))
                                                .border_1()
                                                .border_color(c(BORDER_ACCENT))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(icon("file-text", 17.0, c(ACCENT))),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_base()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(c(TEXT_PRIMARY))
                                                        .child(title),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(FONT_MONO)
                                                        .text_color(c(TEXT_MUTED))
                                                        .child(subtitle),
                                                ),
                                        ),
                                )
                                .child(icon_button(
                                    "pm-close",
                                    "x",
                                    false,
                                    c(TEXT_PRIMARY),
                                    cx.listener(|this, _, _, cx| {
                                        this.editor.paste_modal = None;
                                        cx.notify();
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scrollbar()
                                .p(px(22.0))
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .child(guide_card)
                                .when(show_quizlet_banner, |this| {
                                    this.child(
                                        div()
                                            .w_full()
                                            .p(px(12.0))
                                            .rounded(px(8.0))
                                            .bg(c(ACCENT_TINT))
                                            .border_1()
                                            .border_color(c(ACCENT))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_family(FONT_MONO)
                                                    .text_color(c(ACCENT))
                                                    .child("Quizlet format detected — convert automatically to ECEngine format?"),
                                            )
                                            .child(lab_button(
                                                "pm-quizlet-convert",
                                                "Convert Quizlet",
                                                Some("wand"),
                                                BtnVariant::SolidAccent,
                                                cx.listener(|this, _, window, cx| {
                                                    let raw = this
                                                        .editor
                                                        .paste_textarea
                                                        .read(cx)
                                                        .value()
                                                        .to_string();
                                                    if let Some(conv) = try_convert_quizlet(&raw) {
                                                        this.editor.paste_textarea.update(
                                                            cx,
                                                            |s, cx| {
                                                                s.set_value(
                                                                    conv.ec_engine_text,
                                                                    window,
                                                                    cx,
                                                                )
                                                            },
                                                        );
                                                        this.set_toast(
                                                            format!(
                                                                "Converted {} items from Quizlet ({} symbol fixes)",
                                                                conv.converted, conv.symbol_fixes
                                                            ),
                                                            false,
                                                            cx,
                                                        );
                                                    }
                                                }),
                                            )),
                                    )
                                })
                                .child(Textarea::new(&self.editor.paste_textarea).h(px(230.0)))
                                .child(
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
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .text_color(if detected_count > 0 {
                                                    c(ACCENT)
                                                } else {
                                                    c(TEXT_MUTED)
                                                })
                                                .child(if detected_count == 0 {
                                                    "No questions detected".to_string()
                                                } else {
                                                    format!("{detected_count} cards detected")
                                                }),
                                        )
                                        .when(!warnings.is_empty(), |this| {
                                            this.child(
                                                div()
                                                    .id("pm-toggle-warn")
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .font_family(FONT_MONO)
                                                    .text_color(c(WARN))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.editor.paste_show_warnings =
                                                            !this.editor.paste_show_warnings;
                                                        cx.notify();
                                                    }))
                                                    .child(format!(
                                                        "{} warnings ({})",
                                                        warnings.len(),
                                                        if show_warnings { "hide" } else { "show" }
                                                    )),
                                            )
                                        }),
                                )
                                .when(show_warnings && !warnings.is_empty(), |this| {
                                    this.child(
                                        div()
                                            .w_full()
                                            .p(px(10.0))
                                            .rounded(px(7.0))
                                            .bg(c(BG_BUTTON_DARK))
                                            .border_1()
                                            .border_color(c(WARN))
                                            .child(warnings_box),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .px(px(22.0))
                                .py(px(14.0))
                                .border_t_1()
                                .border_color(c(BORDER_SUBTLE))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .when(kind == PasteImportKind::Mcq, |this| {
                                            this.child(lab_button(
                                                "pm-autofix",
                                                "AUTO-FIX",
                                                Some("wand"),
                                                BtnVariant::Secondary,
                                                cx.listener(|this, _, window, cx| {
                                                    let raw = this
                                                        .editor
                                                        .paste_textarea
                                                        .read(cx)
                                                        .value()
                                                        .to_string();
                                                    let fixed = auto_fix_mcq_text(&raw);
                                                    this.editor.paste_textarea.update(cx, |s, cx| {
                                                        s.set_value(fixed, window, cx)
                                                    });
                                                    this.set_toast("Auto-fix applied", false, cx);
                                                }),
                                            ))
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(lab_button(
                                            "pm-cancel",
                                            "Cancel",
                                            None,
                                            BtnVariant::Ghost,
                                            cx.listener(|this, _, _, cx| {
                                                this.editor.paste_modal = None;
                                                cx.notify();
                                            }),
                                        ))
                                        .child(lab_button(
                                            "pm-confirm",
                                            format!("+ IMPORT {detected_count} CARDS"),
                                            None,
                                            if detected_count > 0 {
                                                BtnVariant::SolidAccent
                                            } else {
                                                BtnVariant::Secondary
                                            },
                                            cx.listener(|this, _, window, cx| {
                                                this.editor_commit_paste_import(window, cx);
                                            }),
                                        )),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    pub fn render_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.editor.pending_reset_new {
            self.editor_reset_new(window, cx);
        }
        let is_editing = self.editor.edit_deck_id.is_some();
        let card_count = self.editor.cards.len();
        let selected_idx = self.editor.selected_idx;
        let current_latex = self.editor.latex_input.read(cx).value().to_string();
        let title_len = self.editor.title_input.read(cx).value().chars().count();
        let folder_dropdown_open = self.editor.folder_dropdown_open;
        let set_mode = self.editor.set_mode;

        // 1. Top Header Bar (exact Screenshot 3: Cancel, Format Guide, ADD DECKS, JSON/TXT, Save Deck)
        let top_bar = div()
            .w_full()
            .px(px(24.0))
            .py(px(13.0))
            .bg(c(BG_SIDEBAR))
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
                    .gap(px(8.0))
                    .child(lab_button(
                        "ed-cancel",
                        "Cancel",
                        Some("x"),
                        BtnVariant::Ghost,
                        cx.listener(|this, _, _, cx| {
                            this.switch_nav(NavTab::LooksFam, cx);
                        }),
                    ))
                    .child(lab_button(
                        "ed-guide",
                        "Format Guide",
                        Some("file-text"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| {
                            this.editor.show_formatting_guide = true;
                            cx.notify();
                        }),
                    ))
                    .child(lab_button(
                        "ed-import-json",
                        "Import JSON",
                        Some("upload"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| this.editor_import_json(cx)),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .child(icon("plus", 19.0, c(ACCENT)))
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(ACCENT))
                            .font_family(crate::theme::font_display())
                            .child(if is_editing { "EDIT" } else { "ADD" }),
                    )
                    .child(
                        div()
                            .font_family(crate::theme::font_display())
                            .text_xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_PRIMARY))
                            .child("DECKS"),
                    )
                    .child(
                        div()
                            .px(px(7.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(c(BG_BUTTON_DARK))
                            .border_1()
                            .border_color(c(BORDER_DEFAULT))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(c(TEXT_MUTED))
                            .child(format!("{card_count} cards")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(lab_button(
                        "ed-new",
                        "New",
                        Some("plus"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, window, cx| this.editor_reset_new(window, cx)),
                    ))
                    .child(lab_button(
                        "ed-export-json",
                        "JSON",
                        Some("download"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| this.editor_export_json(cx)),
                    ))
                    .child(lab_button(
                        "ed-export-txt",
                        ".txt",
                        Some("download"),
                        BtnVariant::Secondary,
                        cx.listener(|this, _, _, cx| this.editor_export_txt(cx)),
                    ))
                    .when(is_editing, |this| {
                        this.child(lab_button(
                            "ed-export-apkg",
                            ".apkg",
                            Some("download"),
                            BtnVariant::Secondary,
                            cx.listener(|this, _, _, cx| {
                                let Some(deck_id) = this.editor.edit_deck_id.clone() else {
                                    this.set_toast("Save the deck first before exporting.", true, cx);
                                    return;
                                };
                                let title = this.editor.title_input.read(cx).value().trim().to_string();
                                let suggested = if title.is_empty() {
                                    "ecengine-deck".to_string()
                                } else {
                                    title
                                };
                                this.anki_export_decks_picker(
                                    Some(vec![deck_id]),
                                    None,
                                    suggested,
                                    false,
                                    cx,
                                );
                            }),
                        ))
                    })
                    .when(is_editing, |this| {
                        let armed = self.editor.delete_armed;
                        this.child(lab_button(
                            "ed-del-deck",
                            if armed { "Confirm?" } else { "Delete" },
                            Some("trash"),
                            BtnVariant::Danger,
                            cx.listener(|this, _, window, cx| {
                                if !this.editor.delete_armed {
                                    this.editor.delete_armed = true;
                                    cx.notify();
                                    return;
                                }
                                if let Some(id) = this.editor.edit_deck_id.clone() {
                                    let _ = this
                                        .services
                                        .db
                                        .call_blocking(move |conn| delete_topic(conn, &id));
                                    this.reload_library();
                                    this.editor_reset_new(window, cx);
                                    this.set_toast("Deck deleted", false, cx);
                                    this.switch_nav(NavTab::LooksFam, cx);
                                }
                            }),
                        ))
                    })
                    .child(lab_button(
                        "ed-save",
                        "Save Deck",
                        Some("save"),
                        BtnVariant::SolidAccent,
                        cx.listener(|this, _, _, cx| this.editor_save_deck(cx)),
                    )),
            );

        // 2. Left Deck Metadata Card (exact Screenshot 3: Title 0/80, Desc + AI sparkle, Folder dropdown, Subject pills, Source Tag chips!)
        let folder_options = build_folder_options(&self.folders);
        let folder_trigger = div()
            .id("ed-folder-trigger")
            .w_full()
            .h(px(36.0))
            .px(px(11.0))
            .rounded(px(7.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(if folder_dropdown_open {
                c(ACCENT)
            } else {
                c(BORDER_DEFAULT)
            })
            .cursor_pointer()
            .hover(|s| s.border_color(c(BORDER_STRONG)))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.editor.folder_dropdown_open = !this.editor.folder_dropdown_open;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.0))
                    .min_w_0()
                    .child(icon("folder", 14.0, c(ACCENT)))
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .text_color(c(TEXT_PRIMARY))
                            .child(self.editor.selected_folder_name.clone()),
                    ),
            )
            .child(icon(
                if folder_dropdown_open {
                    "chevron-up"
                } else {
                    "chevron-down"
                },
                13.0,
                c(TEXT_MUTED),
            ));

        let mut folder_menu = div()
            .w_full()
            .p(px(6.0))
            .rounded(px(7.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .flex()
            .flex_col()
            .gap(px(3.0));
        for (fi, (opt_id, opt_name, is_child)) in folder_options.into_iter().enumerate() {
            let is_curr = self.editor.selected_folder_id == opt_id
                && self.editor.selected_folder_name.trim() == opt_name.trim();
            let id_clone = opt_id.clone();
            let name_clone = opt_name.clone();
            let display = if is_child {
                format!("  ↳ {opt_name}")
            } else {
                opt_name
            };
            folder_menu = folder_menu.child(
                div()
                    .id(("ed-folder-opt", fi))
                    .w_full()
                    .px(px(9.0))
                    .py(px(5.0))
                    .rounded(px(5.0))
                    .bg(if is_curr {
                        c(ACCENT_TINT)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(c(BG_SURFACE)))
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(if is_curr { c(ACCENT) } else { c(TEXT_SECONDARY) })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.editor.selected_folder_id = id_clone.clone();
                        this.editor.selected_folder_name = name_clone.clone();
                        this.editor.folder_dropdown_open = false;
                        cx.notify();
                    }))
                    .child(display),
            );
        }

        let mut subject_pills = div().w_full().flex().flex_wrap().items_center().gap(px(5.0));
        for (si, code) in self.config.active_subjects().into_iter().enumerate() {
            let active = self.editor.subject == code;
            let display_label = self.config.subject_label(&code);
            let color_rgb = Some(self.config.subject_color_rgb(&code));
            let owned = code.clone();
            subject_pills = subject_pills.child(subject_filter_pill(
                ("ed-subj", si),
                &code,
                display_label,
                color_rgb,
                active,
                cx.listener(move |this, _, _, cx| {
                    this.editor.subject = owned.clone();
                    this.editor.default_tos_dropdown_open = false;
                    this.editor.card_tos_dropdown_idx = None;
                    cx.notify();
                }),
            ));
        }

        // Default Deck ToS Topic dropdown (filtered to active subject)
        let active_subject = self.editor.subject.clone();
        let default_tos_open = self.editor.default_tos_dropdown_open;
        let current_default_tos = self.editor.default_tos_topic_id.clone();
        let (subj_fg, subj_bg, subj_border) = subject_badge_colors(&active_subject);
        let default_tos_display = current_default_tos
            .as_deref()
            .map(|id| format_tos_label(&active_subject, id))
            .unwrap_or_else(|| "(None — Auto / Unassigned)".into());

        let default_tos_trigger = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .id("ed-default-tos-trigger")
                    .flex_1()
                    .min_w_0()
                    .h(px(36.0))
                    .px(px(11.0))
                    .rounded(px(7.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_1()
                    .border_color(if default_tos_open {
                        subj_fg
                    } else if current_default_tos.is_some() {
                        subj_border
                    } else {
                        c(BORDER_DEFAULT)
                    })
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(BORDER_STRONG)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.editor.default_tos_dropdown_open =
                            !this.editor.default_tos_dropdown_open;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .font_family(FONT_MONO)
                            .truncate()
                            .text_color(if current_default_tos.is_some() {
                                subj_fg
                            } else {
                                c(TEXT_MUTED)
                            })
                            .child(default_tos_display),
                    )
                    .child(icon(
                        if default_tos_open {
                            "chevron-up"
                        } else {
                            "chevron-down"
                        },
                        13.0,
                        c(TEXT_MUTED),
                    )),
            )
            .when(current_default_tos.is_some(), |this| {
                this.child(icon_button(
                    "ed-clear-default-tos",
                    "x",
                    false,
                    c(TEXT_MUTED),
                    cx.listener(|this, _, _, cx| {
                        this.editor.default_tos_topic_id = None;
                        this.editor.default_tos_dropdown_open = false;
                        cx.notify();
                    }),
                ))
            });

        let mut default_tos_menu = div()
            .w_full()
            .max_h(px(220.0))
            .overflow_y_scrollbar_isolated()
            .p(px(6.0))
            .rounded(px(7.0))
            .bg(c(BG_BUTTON_DARK))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(
                div()
                    .id("ed-default-tos-none")
                    .w_full()
                    .px(px(9.0))
                    .py(px(5.0))
                    .rounded(px(5.0))
                    .bg(if current_default_tos.is_none() {
                        c(ACCENT_TINT)
                    } else {
                        rgba(0x000000_00).into()
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(c(BG_SURFACE)))
                    .text_xs()
                    .font_family(FONT_MONO)
                    .text_color(if current_default_tos.is_none() {
                        c(ACCENT)
                    } else {
                        c(TEXT_MUTED)
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.editor.default_tos_topic_id = None;
                        this.editor.default_tos_dropdown_open = false;
                        cx.notify();
                    }))
                    .child("(None — Auto / Unassigned)"),
            );

        if let Some(subj_spec) = TOS_DATA.iter().find(|s| s.code == active_subject) {
            let mut opt_idx = 0usize;
            for topic in subj_spec.topics {
                default_tos_menu = default_tos_menu.child(
                    div()
                        .pt(px(6.0))
                        .pb(px(2.0))
                        .px(px(6.0))
                        .text_size(px(10.0))
                        .font_family(FONT_MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(c(TEXT_MUTED))
                        .child(topic.name),
                );
                for &sub in topic.subtopics {
                    let sid = subtopic_id(subj_spec.code, sub);
                    let is_curr = current_default_tos.as_deref() == Some(sid.as_str());
                    let sid_clone = sid.clone();
                    let label = format!("{sid} · {sub}");
                    let item_id = opt_idx;
                    opt_idx += 1;
                    default_tos_menu = default_tos_menu.child(
                        div()
                            .id(("ed-default-tos-opt", item_id))
                            .w_full()
                            .px(px(9.0))
                            .py(px(4.5))
                            .rounded(px(5.0))
                            .bg(if is_curr {
                                subj_bg
                            } else {
                                rgba(0x000000_00).into()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(c(BG_SURFACE)))
                            .text_xs()
                            .font_family(FONT_MONO)
                            .text_color(if is_curr { subj_fg } else { c(TEXT_SECONDARY) })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.editor.default_tos_topic_id = Some(sid_clone.clone());
                                this.editor.default_tos_dropdown_open = false;
                                cx.notify();
                            }))
                            .child(label),
                    );
                }
            }
        }

        // Source Tag toggle chips (driven by Settings → Workspace Customization → Source Tags + deck's own tags)
        let mut all_chip_tags: Vec<String> = self.config.source_tags.clone();
        for t in &self.editor.tags {
            if !all_chip_tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                all_chip_tags.push(t.clone());
            }
        }
        let mut tag_chips = div().flex().flex_wrap().gap(px(6.0));
        for (ti, tag) in all_chip_tags.into_iter().enumerate() {
            let is_active = self
                .editor
                .tags
                .iter()
                .any(|x| x.eq_ignore_ascii_case(&tag));
            let tag_owned = tag.clone();
            tag_chips = tag_chips.child(
                div()
                    .id(("ed-tag-chip", ti))
                    .px(px(9.0))
                    .py(px(4.5))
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
                        c(BORDER_DEFAULT)
                    })
                    .cursor_pointer()
                    .hover(|s| s.border_color(c(ACCENT)))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .text_xs()
                    .font_family(FONT_MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_color(if is_active { c(ACCENT) } else { c(TEXT_MUTED) })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(pos) = this
                            .editor
                            .tags
                            .iter()
                            .position(|x| x.eq_ignore_ascii_case(&tag_owned))
                        {
                            this.editor.tags.remove(pos);
                        } else {
                            this.editor.tags.push(tag_owned.clone());
                        }
                        cx.notify();
                    }))
                    .child(tag.to_uppercase())
                    .when(is_active, |this| this.child(icon("x", 10.0, c(ACCENT)))),
            );
        }

        let total_draft_cards = self.editor.cards.len();
        let tos_mapped_cards = self
            .editor
            .cards
            .iter()
            .filter(|c_item| {
                c_item.tos_topic_id.is_some() || self.editor.default_tos_topic_id.is_some()
            })
            .count();

        let left_metadata = div()
            .w(px(344.0))
            .h_full()
            .flex_shrink_0()
            .border_r_1()
            .border_color(c(BORDER_SUBTLE))
            .bg(c(BG_SIDEBAR))
            .overflow_y_scrollbar()
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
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
                                            .text_color(c(ACCENT))
                                            .child("DECK TITLE"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child(format!("{title_len} / 80")),
                                    ),
                            )
                            .child(Input::new(&self.editor.title_input)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(div().flex_1().child(Input::new(&self.editor.desc_input)))
                            .child(icon_button(
                                "ed-ai-desc",
                                "sparkles",
                                self.editor.ai_desc_loading,
                                c(ACCENT),
                                cx.listener(|this, _, window, cx| {
                                    this.editor_generate_ai_description(window, cx);
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(ACCENT))
                                    .child("FOLDER / CATEGORY"),
                            )
                            .child(folder_trigger)
                            .when(folder_dropdown_open, |this| this.child(folder_menu)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(ACCENT))
                                    .child("SUBJECT"),
                            )
                            .child(subject_pills),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(ACCENT))
                                    .child("DEFAULT TOS TOPIC (PRC SYLLABUS)"),
                            )
                            .child(default_tos_trigger)
                            .when(default_tos_open, |this| this.child(default_tos_menu)),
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
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(c(ACCENT))
                                    .child("SOURCE TAGS"),
                            )
                            .child(tag_chips)
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .child(Input::new(&self.editor.custom_tag_input)),
                                    )
                                    .child(icon_button(
                                        "ed-add-custom-tag",
                                        "plus",
                                        false,
                                        c(ACCENT),
                                        cx.listener(|this, _, window, cx| {
                                            let val = this
                                                .editor
                                                .custom_tag_input
                                                .read(cx)
                                                .value()
                                                .trim()
                                                .to_string();
                                            if !val.is_empty() {
                                                if !this
                                                    .editor
                                                    .tags
                                                    .iter()
                                                    .any(|x| x.eq_ignore_ascii_case(&val))
                                                {
                                                    this.editor.tags.push(val);
                                                }
                                                this.editor.custom_tag_input.update(cx, |s, cx| {
                                                    s.set_value("", window, cx)
                                                });
                                                cx.notify();
                                            }
                                        }),
                                    )),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .mt(px(4.0))
                    .p(px(12.0))
                    .rounded(px(10.0))
                    .bg(c(BG_SURFACE_ALT))
                    .border_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(10.0))
                            .font_family(FONT_MONO)
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT_MUTED))
                            .child("DECK SUMMARY"),
                    )
                    .child(
                        div()
                            .w_full()
                            .grid()
                            .grid_cols(2)
                            .gap(px(8.0))
                            .child(
                                div()
                                    .p(px(8.0))
                                    .rounded(px(7.0))
                                    .bg(c(BG_BUTTON_DARK))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_size(px(9.5))
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child("CARDS"),
                                    )
                                    .child(
                                        div()
                                            .text_base()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(ACCENT))
                                            .child(format!("{total_draft_cards}")),
                                    ),
                            )
                            .child(
                                div()
                                    .p(px(8.0))
                                    .rounded(px(7.0))
                                    .bg(c(BG_BUTTON_DARK))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_size(px(9.5))
                                            .font_family(FONT_MONO)
                                            .text_color(c(TEXT_MUTED))
                                            .child("TOS MAPPED"),
                                    )
                                    .child(
                                        div()
                                            .text_base()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(TEXT_PRIMARY))
                                            .child(format!("{tos_mapped_cards}/{total_draft_cards}")),
                                    ),
                            ),
                    ),
            );

        // 3. Right Pane (exact Screenshot 3): Set Mode tabs + IMPORT MCQS / IMPORT FLASHCARDS + Collapsible Card Items!
        let mode_tabs = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .p(px(4.0))
            .rounded(px(9.0))
            .bg(c(BG_SURFACE_ALT))
            .border_1()
            .border_color(c(BORDER_DEFAULT))
            .child(lab_button(
                "ed-mode-mcq",
                "MCQ SET",
                None,
                if set_mode == EditorSetMode::Mcq {
                    BtnVariant::Primary
                } else {
                    BtnVariant::Ghost
                },
                cx.listener(|this, _, window, cx| {
                    this.editor_switch_set_mode(EditorSetMode::Mcq, window, cx);
                }),
            ))
            .child(lab_button(
                "ed-mode-fc",
                "FLASHCARD SET",
                None,
                if set_mode == EditorSetMode::Flashcard {
                    BtnVariant::Primary
                } else {
                    BtnVariant::Ghost
                },
                cx.listener(|this, _, window, cx| {
                    this.editor_switch_set_mode(EditorSetMode::Flashcard, window, cx);
                }),
            ))
            .child(lab_button(
                "ed-mode-form",
                "FORMULA SET",
                None,
                if set_mode == EditorSetMode::Formula {
                    BtnVariant::Primary
                } else {
                    BtnVariant::Ghost
                },
                cx.listener(|this, _, window, cx| {
                    this.editor_switch_set_mode(EditorSetMode::Formula, window, cx);
                }),
            ));

        let import_actions = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .flex_wrap()
            .child(lab_button(
                "ed-open-import-mcq",
                "IMPORT MCQS",
                Some("upload"),
                BtnVariant::DeckAction,
                cx.listener(|this, _, window, cx| {
                    this.editor.paste_modal = Some(PasteImportKind::Mcq);
                    this.editor.paste_show_guide = false;
                    this.editor.paste_show_warnings = false;
                    this.editor
                        .paste_textarea
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    cx.notify();
                }),
            ))
            .child(lab_button(
                "ed-open-import-fc",
                "IMPORT FLASHCARDS",
                Some("upload"),
                BtnVariant::DeckAction,
                cx.listener(|this, _, window, cx| {
                    this.editor.paste_modal = Some(PasteImportKind::Flashcard);
                    this.editor.paste_show_guide = false;
                    this.editor.paste_show_warnings = false;
                    this.editor
                        .paste_textarea
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    cx.notify();
                }),
            ))
            .child(lab_button(
                "ed-add-card-btn",
                match set_mode {
                    EditorSetMode::Mcq => "+ Add MCQ",
                    EditorSetMode::Flashcard => "+ Add Flashcard",
                    EditorSetMode::Formula => "+ Add Formula",
                },
                None,
                BtnVariant::Primary,
                cx.listener(move |this, _, window, cx| {
                    this.editor_add_card(set_mode.card_type(), window, cx);
                }),
            ));

        // Collapsible Card Stack in right pane (collapsed cards are 1-line, expanded card has full form!)
        let mut cards_stack = div()
            .w_full()
            .max_w(px(860.0))
            .flex()
            .flex_col()
            .gap(px(12.0));

        for (idx, card) in self.editor.cards.iter().enumerate() {
            let is_open = idx == selected_idx;
            let tos_menu_open = self.editor.card_tos_dropdown_idx == Some(idx);
            let card_tos_id = card.tos_topic_id.clone();
            let (badge_label, badge_fg, badge_bg, badge_border) = match card.card_type.as_str() {
                "mcq" => ("MCQ", c(ACCENT), c(ACCENT_TINT), c(BORDER_ACCENT)),
                "formula" => (
                    "FORMULA",
                    c(SUBJ_MATH),
                    c(SUBJ_MATH_BG),
                    c(SUBJ_MATH_BORDER),
                ),
                _ => ("FC", c(INFO), c(INFO_TINT), c(INFO_BORDER)),
            };

            let card_tos_badge = div()
                .id(("ed-card-tos-badge", idx))
                .px(px(7.0))
                .py(px(1.5))
                .rounded(px(4.0))
                .bg(if card_tos_id.is_some() {
                    subj_bg
                } else {
                    c(BG_BUTTON_DARK)
                })
                .border_1()
                .border_color(if tos_menu_open {
                    subj_fg
                } else if card_tos_id.is_some() {
                    subj_border
                } else {
                    c(BORDER_DEFAULT)
                })
                .cursor_pointer()
                .hover(|s| s.border_color(subj_fg))
                .text_size(px(10.0))
                .font_family(FONT_MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(if card_tos_id.is_some() {
                    subj_fg
                } else {
                    c(TEXT_MUTED)
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.editor.card_tos_dropdown_idx =
                        if this.editor.card_tos_dropdown_idx == Some(idx) {
                            None
                        } else {
                            Some(idx)
                        };
                    cx.notify();
                }))
                .child(card_tos_id.clone().unwrap_or_else(|| "No ToS".into()));

            let card_header = div()
                .id(("ed-card-head", idx))
                .w_full()
                .px(px(16.0))
                .py(px(12.0))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.editor_select_card(idx, window, cx);
                }))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(if is_open { c(ACCENT) } else { c(TEXT_MUTED) })
                                .child(format!("{:02}", idx + 1)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if is_open {
                                    c(TEXT_PRIMARY)
                                } else {
                                    c(TEXT_SECONDARY)
                                })
                                .child(card.title_preview()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .flex_shrink_0()
                        .child(card_tos_badge)
                        .child(
                            div()
                                .px(px(6.5))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .bg(badge_bg)
                                .border_1()
                                .border_color(badge_border)
                                .text_size(px(10.0))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(badge_fg)
                                .child(badge_label),
                        )
                        .when(idx > 0, |this| {
                            this.child(
                                div()
                                    .id(("ed-card-up", idx))
                                    .size(px(26.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .hover(|s| s.bg(c(BG_SURFACE_HOVER)).text_color(c(ACCENT)))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        if idx > 0 {
                                            this.editor_move_card(idx, idx - 1, window, cx);
                                        }
                                    }))
                                    .child("↑"),
                            )
                        })
                        .when(idx + 1 < card_count, |this| {
                            this.child(
                                div()
                                    .id(("ed-card-down", idx))
                                    .size(px(26.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(c(TEXT_MUTED))
                                    .hover(|s| s.bg(c(BG_SURFACE_HOVER)).text_color(c(ACCENT)))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        if idx + 1 < this.editor.cards.len() {
                                            this.editor_move_card(idx, idx + 1, window, cx);
                                        }
                                    }))
                                    .child("↓"),
                            )
                        })
                        .child(
                            div()
                                .id(("ed-card-dup", idx))
                                .size(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|s| s.bg(c(BG_SURFACE_HOVER)))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.editor_duplicate_card(idx, window, cx);
                                }))
                                .child(icon("copy", 13.0, c(TEXT_MUTED))),
                        )
                        .child(
                            div()
                                .id(("ed-card-del", idx))
                                .size(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|s| s.bg(c(DANGER_TINT)))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.editor_delete_card_at(idx, window, cx);
                                }))
                                .child(icon("trash", 13.0, c(TEXT_MUTED))),
                        )
                        .child(icon(
                            if is_open { "chevron-up" } else { "chevron-down" },
                            14.0,
                            c(TEXT_MUTED),
                        )),
                );

            let mut card_box = div()
                .w_full()
                .rounded(px(11.0))
                .bg(c(BG_SURFACE_ALT))
                .border_1()
                .border_color(if is_open {
                    c(BORDER_ACCENT)
                } else {
                    c(BORDER_DEFAULT)
                })
                .shadow(subtle_card_shadows())
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(card_header);

            if tos_menu_open {
                let mut tos_picker = div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(10.0))
                    .bg(c(BG_BUTTON_DARK))
                    .border_t_1()
                    .border_color(subj_border)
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
                                    .text_size(px(10.5))
                                    .font_family(FONT_MONO)
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(subj_fg)
                                    .child(format!("CARD #{:02} · PRC TOS TOPIC ({})", idx + 1, active_subject)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when(card_tos_id.is_some(), |this| {
                                        this.child(
                                            div()
                                                .id(("ed-card-tos-clear", idx))
                                                .px(px(7.0))
                                                .py(px(2.0))
                                                .rounded(px(4.0))
                                                .bg(c(BG_SURFACE))
                                                .border_1()
                                                .border_color(c(BORDER_DEFAULT))
                                                .cursor_pointer()
                                                .hover(|s| s.border_color(c(DANGER)))
                                                .text_size(px(10.0))
                                                .font_family(FONT_MONO)
                                                .text_color(c(TEXT_MUTED))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(c) = this.editor.cards.get_mut(idx) {
                                                        c.tos_topic_id = None;
                                                    }
                                                    this.editor.card_tos_dropdown_idx = None;
                                                    cx.notify();
                                                }))
                                                .child("Clear (Inherit Default)"),
                                        )
                                    })
                                    .child(icon_button(
                                        ("ed-card-tos-close", idx),
                                        "x",
                                        false,
                                        c(TEXT_MUTED),
                                        cx.listener(|this, _, _, cx| {
                                            this.editor.card_tos_dropdown_idx = None;
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    );

                let mut tos_list = div()
                    .w_full()
                    .max_h(px(210.0))
                    .overflow_y_scrollbar_isolated()
                    .flex()
                    .flex_col()
                    .gap(px(2.0));

                if let Some(subj_spec) = TOS_DATA.iter().find(|s| s.code == active_subject) {
                    let mut opt_idx = 0usize;
                    for topic in subj_spec.topics {
                        tos_list = tos_list.child(
                            div()
                                .pt(px(5.0))
                                .pb(px(1.5))
                                .px(px(6.0))
                                .text_size(px(10.0))
                                .font_family(FONT_MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(TEXT_MUTED))
                                .child(topic.name),
                        );
                        for &sub in topic.subtopics {
                            let sid = subtopic_id(subj_spec.code, sub);
                            let is_curr = card_tos_id.as_deref() == Some(sid.as_str());
                            let sid_clone = sid.clone();
                            let label = format!("{sid} · {sub}");
                            let eid = idx * 1000 + opt_idx;
                            opt_idx += 1;
                            tos_list = tos_list.child(
                                div()
                                    .id(("ed-card-tos-opt", eid))
                                    .w_full()
                                    .px(px(8.0))
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .bg(if is_curr {
                                        subj_bg
                                    } else {
                                        rgba(0x000000_00).into()
                                    })
                                    .cursor_pointer()
                                    .hover(|s| s.bg(c(BG_SURFACE)))
                                    .text_xs()
                                    .font_family(FONT_MONO)
                                    .text_color(if is_curr { subj_fg } else { c(TEXT_SECONDARY) })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(c) = this.editor.cards.get_mut(idx) {
                                            c.tos_topic_id = Some(sid_clone.clone());
                                        }
                                        this.editor.card_tos_dropdown_idx = None;
                                        cx.notify();
                                    }))
                                    .child(label),
                            );
                        }
                    }
                }

                tos_picker = tos_picker.child(tos_list);
                card_box = card_box.child(tos_picker);
            }

            if is_open {
                let mut form_body = div()
                    .w_full()
                    .px(px(18.0))
                    .pb(px(18.0))
                    .pt(px(14.0))
                    .border_t_1()
                    .border_color(c(BORDER_SUBTLE))
                    .flex()
                    .flex_col()
                    .gap(px(14.0));

                let keypad_open = self.editor.math_keypad_open;
                let show_latex = self.editor.math_show_latex;
                let active_math_target = self.editor.math_active_target;
                let inline_inserter = self.editor.math_inline_inserter.as_ref();
                let empty_doc = MathEditorDoc::new();

                match card.card_type.as_str() {
                    "mcq" => {
                        let q_math = self
                            .editor
                            .math_mode_fields
                            .contains(&MathFieldTarget::Question);
                        let q_inserting = inline_inserter
                            .is_some_and(|(t, _)| *t == MathFieldTarget::Question);
                        form_body = form_body
                            .child(
                                div()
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
                                                    .text_color(c(ACCENT))
                                                    .child("QUESTION"),
                                            )
                                            .child(field_math_controls(
                                                "q",
                                                MathFieldTarget::Question,
                                                q_math,
                                                q_inserting,
                                                true,
                                                cx,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_stretch()
                                            .gap(px(10.0))
                                            .child(div().flex_1().child(if q_math {
                                                let doc = self
                                                    .editor
                                                    .math_docs
                                                    .get(&MathFieldTarget::Question)
                                                    .unwrap_or(&empty_doc);
                                                render_wysiwyg_math_field(
                                                    "mcq-q",
                                                    MathFieldTarget::Question,
                                                    doc,
                                                    active_math_target
                                                        == Some(MathFieldTarget::Question),
                                                    keypad_open,
                                                    show_latex,
                                                    self.editor.math_focus_handle_for(
                                                        MathFieldTarget::Question,
                                                    ),
                                                    86.0,
                                                    "Type live math question (e.g. 3/5 + x^2)...",
                                                    cx,
                                                )
                                            } else {
                                                Textarea::new(&self.editor.question_input)
                                                    .h(px(96.0))
                                                    .into_any_element()
                                            }))
                                            .child(
                                                div()
                                                    .id("ed-add-q-img")
                                                    .w(px(96.0))
                                                    .rounded(px(8.0))
                                                    .bg(c(BG_BUTTON_DARK))
                                                    .border_1()
                                                    .border_color(if card.image_front.is_some() {
                                                        c(ACCENT)
                                                    } else {
                                                        c(BORDER_DEFAULT)
                                                    })
                                                    .cursor_pointer()
                                                    .hover(|s| s.border_color(c(ACCENT)))
                                                    .flex()
                                                    .flex_col()
                                                    .items_center()
                                                    .justify_center()
                                                    .gap(px(5.0))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.editor_attach_image(true, cx);
                                                    }))
                                                    .child(icon(
                                                        "image",
                                                        18.0,
                                                        if card.image_front.is_some() {
                                                            c(ACCENT)
                                                        } else {
                                                            c(TEXT_MUTED)
                                                        },
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_size(px(10.0))
                                                            .font_family(FONT_MONO)
                                                            .text_color(c(TEXT_MUTED))
                                                            .child(if card.image_front.is_some() {
                                                                "CHANGE"
                                                            } else {
                                                                "ADD IMAGE"
                                                            }),
                                                    ),
                                            ),
                                    )
                                    .when_some(
                                        inline_inserter
                                            .filter(|(t, _)| *t == MathFieldTarget::Question),
                                        |this, (_, doc)| {
                                            this.child(render_inline_equation_inserter(
                                                MathFieldTarget::Question,
                                                doc,
                                                keypad_open,
                                                show_latex,
                                                &self.editor.inline_math_focus_handle,
                                                cx,
                                            ))
                                        },
                                    ),
                            )
                            .child({
                                let letters = ["A", "B", "C", "D"];
                                let slugs = ["c0", "c1", "c2", "c3"];
                                let mut choices_wrap = div().flex().flex_col().gap(px(8.0));
                                for i in 0..4 {
                                    let is_ans = card.answer_index == i;
                                    let target = MathFieldTarget::Choice(i);
                                    let c_math = self.editor.math_mode_fields.contains(&target);
                                    let c_ins =
                                        inline_inserter.is_some_and(|(t, _)| *t == target);
                                    choices_wrap = choices_wrap.child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_size(px(10.5))
                                                            .font_family(FONT_MONO)
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(if is_ans {
                                                                c(ACCENT)
                                                            } else {
                                                                c(TEXT_MUTED)
                                                            })
                                                            .child(format!("CHOICE {}", letters[i])),
                                                    )
                                                    .child(field_math_controls(
                                                        slugs[i], target, c_math, c_ins, true, cx,
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(10.0))
                                                    .child(
                                                        div()
                                                            .id(("ed-ans-radio", i))
                                                            .size(px(22.0))
                                                            .rounded_full()
                                                            .bg(if is_ans {
                                                                c(ACCENT_TINT)
                                                            } else {
                                                                c(BG_BUTTON_DARK)
                                                            })
                                                            .border_1()
                                                            .border_color(if is_ans {
                                                                c(ACCENT)
                                                            } else {
                                                                c(BORDER_STRONG)
                                                            })
                                                            .cursor_pointer()
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    if let Some(c) = this
                                                                        .editor
                                                                        .cards
                                                                        .get_mut(
                                                                            this.editor.selected_idx,
                                                                        )
                                                                    {
                                                                        c.answer_index = i;
                                                                        cx.notify();
                                                                    }
                                                                },
                                                            ))
                                                            .when(is_ans, |this| {
                                                                this.child(
                                                                    div()
                                                                        .size(px(10.0))
                                                                        .rounded_full()
                                                                        .bg(c(ACCENT)),
                                                                )
                                                            }),
                                                    )
                                                    .child(div().flex_1().child(if c_math {
                                                        let doc = self
                                                            .editor
                                                            .math_docs
                                                            .get(&target)
                                                            .unwrap_or(&empty_doc);
                                                        render_wysiwyg_math_field(
                                                            slugs[i],
                                                            target,
                                                            doc,
                                                            active_math_target == Some(target),
                                                            keypad_open,
                                                            show_latex,
                                                            self.editor.math_focus_handle_for(target),
                                                            58.0,
                                                            "Type live math choice...",
                                                            cx,
                                                        )
                                                    } else {
                                                        Input::new(&self.editor.choice_inputs[i])
                                                            .into_any_element()
                                                    })),
                                            )
                                            .when_some(
                                                inline_inserter.filter(|(t, _)| *t == target),
                                                |this, (_, doc)| {
                                                    this.child(render_inline_equation_inserter(
                                                        target,
                                                        doc,
                                                        keypad_open,
                                                        show_latex,
                                                        &self.editor.inline_math_focus_handle,
                                                        cx,
                                                    ))
                                                },
                                            ),
                                    );
                                }
                                choices_wrap
                            });
                    }
                    "formula" => {
                        let back_plain = self
                            .editor
                            .cards
                            .get(self.editor.selected_idx)
                            .map(|c| c.back_is_plain_text)
                            .unwrap_or(false);
                        let fname_math = self
                            .editor
                            .math_mode_fields
                            .contains(&MathFieldTarget::Front);
                        let fname_ins =
                            inline_inserter.is_some_and(|(t, _)| *t == MathFieldTarget::Front);
                        let flatex_math = !back_plain
                            && self
                                .editor
                                .math_mode_fields
                                .contains(&MathFieldTarget::FormulaLatex);
                        form_body = form_body
                            .child(
                                div()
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
                                                    .text_color(c(ACCENT))
                                                    .child("FORMULA NAME"),
                                            )
                                            .child(field_math_controls(
                                                "f-front",
                                                MathFieldTarget::Front,
                                                fname_math,
                                                fname_ins,
                                                true,
                                                cx,
                                            )),
                                    )
                                    .child(if fname_math {
                                        let doc = self
                                            .editor
                                            .math_docs
                                            .get(&MathFieldTarget::Front)
                                            .unwrap_or(&empty_doc);
                                        render_wysiwyg_math_field(
                                            "f-front",
                                            MathFieldTarget::Front,
                                            doc,
                                            active_math_target == Some(MathFieldTarget::Front),
                                            keypad_open,
                                            show_latex,
                                            self.editor.math_focus_handle_for(
                                                MathFieldTarget::Front,
                                            ),
                                            62.0,
                                            "Formula name or symbol...",
                                            cx,
                                        )
                                    } else {
                                        Textarea::new(&self.editor.front_input)
                                            .h(px(62.0))
                                            .into_any_element()
                                    })
                                    .when_some(
                                        inline_inserter
                                            .filter(|(t, _)| *t == MathFieldTarget::Front),
                                        |this, (_, doc)| {
                                            this.child(render_inline_equation_inserter(
                                                MathFieldTarget::Front,
                                                doc,
                                                keypad_open,
                                                show_latex,
                                                &self.editor.inline_math_focus_handle,
                                                cx,
                                            ))
                                        },
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_family(FONT_MONO)
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(c(ACCENT))
                                                    .child(if back_plain {
                                                        "PLAIN TEXT BACK (MULTI-LINE)"
                                                    } else {
                                                        "FORMULA EQUATION"
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .child(lab_button(
                                                        "ed-formula-plain-toggle",
                                                        if back_plain {
                                                            "Plain Text: ON"
                                                        } else {
                                                            "Plain Text: OFF"
                                                        },
                                                        Some("file-text"),
                                                        if back_plain {
                                                            BtnVariant::Primary
                                                        } else {
                                                            BtnVariant::Secondary
                                                        },
                                                        cx.listener(|this, _, window, cx| {
                                                            let idx = this.editor.selected_idx;
                                                            let mut next_plain = false;
                                                            if let Some(card) =
                                                                this.editor.cards.get_mut(idx)
                                                            {
                                                                card.back_is_plain_text =
                                                                    !card.back_is_plain_text;
                                                                next_plain =
                                                                    card.back_is_plain_text;
                                                            }
                                                            if next_plain {
                                                                this.editor
                                                                    .math_mode_fields
                                                                    .remove(&MathFieldTarget::FormulaLatex);
                                                                if this.editor.math_active_target
                                                                    == Some(MathFieldTarget::FormulaLatex)
                                                                {
                                                                    this.editor.math_active_target = None;
                                                                    this.editor.math_keypad_open = false;
                                                                }
                                                            } else {
                                                                let cur = this
                                                                    .editor
                                                                    .latex_input
                                                                    .read(cx)
                                                                    .value()
                                                                    .to_string();
                                                                this.editor.math_docs.insert(
                                                                    MathFieldTarget::FormulaLatex,
                                                                    MathEditorDoc::from_latex(&cur),
                                                                );
                                                                this.editor
                                                                    .math_mode_fields
                                                                    .insert(MathFieldTarget::FormulaLatex);
                                                                this.editor.math_active_target =
                                                                    Some(MathFieldTarget::FormulaLatex);
                                                                let fh = this
                                                                    .editor
                                                                    .math_focus_handle_for(
                                                                        MathFieldTarget::FormulaLatex,
                                                                    )
                                                                    .clone();
                                                                window.focus(&fh, cx);
                                                            }
                                                            cx.notify();
                                                        }),
                                                    ))
                                                    .when(!back_plain, |this| {
                                                        this.child(field_math_controls(
                                                            "f-latex",
                                                            MathFieldTarget::FormulaLatex,
                                                            flatex_math,
                                                            false,
                                                            false,
                                                            cx,
                                                        ))
                                                    }),
                                            ),
                                    )
                                    .child(if flatex_math {
                                        let doc = self
                                            .editor
                                            .math_docs
                                            .get(&MathFieldTarget::FormulaLatex)
                                            .unwrap_or(&empty_doc);
                                        render_wysiwyg_math_field(
                                            "f-latex",
                                            MathFieldTarget::FormulaLatex,
                                            doc,
                                            active_math_target
                                                == Some(MathFieldTarget::FormulaLatex),
                                            keypad_open,
                                            show_latex,
                                            self.editor.math_focus_handle_for(
                                                MathFieldTarget::FormulaLatex,
                                            ),
                                            76.0,
                                            "Type live formula — try R=\\rho L/A, x^2, \\sqrt, or Keypad...",
                                            cx,
                                        )
                                    } else {
                                        Input::new(&self.editor.latex_input).into_any_element()
                                    }),
                            )
                            .when(!current_latex.trim().is_empty(), |this| {
                                this.child(
                                    div()
                                        .w_full()
                                        .p(px(16.0))
                                        .rounded(px(9.0))
                                        .bg(c(BG_BUTTON_DARK))
                                        .border_1()
                                        .border_color(c(BORDER_ACCENT))
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(FONT_MONO)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c(ACCENT))
                                                .child(if back_plain {
                                                    "LIVE PLAIN TEXT PREVIEW"
                                                } else {
                                                    "LIVE EQUATION PREVIEW (TYPST)"
                                                }),
                                        )
                                        .child(if back_plain {
                                            crate::components::rich_text_block(
                                                &current_latex,
                                                16.0,
                                                c(TEXT_PRIMARY),
                                            )
                                        } else {
                                            typst_math_view(
                                                &current_latex,
                                                22.0,
                                                680.0,
                                                "#E8E8E8",
                                            )
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_family(FONT_MONO)
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(c(TEXT_SECONDARY))
                                            .child("VARIABLE NOTES / DESCRIPTION"),
                                    )
                                    .child(Textarea::new(&self.editor.back_input).h(px(86.0))),
                            );
                    }
                    _ => {
                        let front_math = self
                            .editor
                            .math_mode_fields
                            .contains(&MathFieldTarget::Front);
                        let front_ins =
                            inline_inserter.is_some_and(|(t, _)| *t == MathFieldTarget::Front);
                        let back_math = self
                            .editor
                            .math_mode_fields
                            .contains(&MathFieldTarget::Back);
                        let back_ins =
                            inline_inserter.is_some_and(|(t, _)| *t == MathFieldTarget::Back);
                        form_body = form_body
                            .child(
                                div()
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
                                                    .text_color(c(ACCENT))
                                                    .child("FRONT (TERM / PROMPT)"),
                                            )
                                            .child(field_math_controls(
                                                "fc-front",
                                                MathFieldTarget::Front,
                                                front_math,
                                                front_ins,
                                                true,
                                                cx,
                                            )),
                                    )
                                    .child(if front_math {
                                        let doc = self
                                            .editor
                                            .math_docs
                                            .get(&MathFieldTarget::Front)
                                            .unwrap_or(&empty_doc);
                                        render_wysiwyg_math_field(
                                            "fc-front",
                                            MathFieldTarget::Front,
                                            doc,
                                            active_math_target == Some(MathFieldTarget::Front),
                                            keypad_open,
                                            show_latex,
                                            self.editor.math_focus_handle_for(
                                                MathFieldTarget::Front,
                                            ),
                                            76.0,
                                            "Type live math front...",
                                            cx,
                                        )
                                    } else {
                                        Textarea::new(&self.editor.front_input)
                                            .h(px(82.0))
                                            .into_any_element()
                                    })
                                    .when_some(
                                        inline_inserter
                                            .filter(|(t, _)| *t == MathFieldTarget::Front),
                                        |this, (_, doc)| {
                                            this.child(render_inline_equation_inserter(
                                                MathFieldTarget::Front,
                                                doc,
                                                keypad_open,
                                                show_latex,
                                                &self.editor.inline_math_focus_handle,
                                                cx,
                                            ))
                                        },
                                    ),
                            )
                            .child(
                                div()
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
                                                    .text_color(c(ACCENT))
                                                    .child("BACK (DEFINITION / ANSWER)"),
                                            )
                                            .child(field_math_controls(
                                                "fc-back",
                                                MathFieldTarget::Back,
                                                back_math,
                                                back_ins,
                                                true,
                                                cx,
                                            )),
                                    )
                                    .child(if back_math {
                                        let doc = self
                                            .editor
                                            .math_docs
                                            .get(&MathFieldTarget::Back)
                                            .unwrap_or(&empty_doc);
                                        render_wysiwyg_math_field(
                                            "fc-back",
                                            MathFieldTarget::Back,
                                            doc,
                                            active_math_target == Some(MathFieldTarget::Back),
                                            keypad_open,
                                            show_latex,
                                            self.editor.math_focus_handle_for(
                                                MathFieldTarget::Back,
                                            ),
                                            86.0,
                                            "Type live math answer...",
                                            cx,
                                        )
                                    } else {
                                        Textarea::new(&self.editor.back_input)
                                            .h(px(108.0))
                                            .into_any_element()
                                    })
                                    .when_some(
                                        inline_inserter
                                            .filter(|(t, _)| *t == MathFieldTarget::Back),
                                        |this, (_, doc)| {
                                            this.child(render_inline_equation_inserter(
                                                MathFieldTarget::Back,
                                                doc,
                                                keypad_open,
                                                show_latex,
                                                &self.editor.inline_math_focus_handle,
                                                cx,
                                            ))
                                        },
                                    ),
                            );
                    }
                }

                let front_thumb = card
                    .image_front
                    .as_deref()
                    .and_then(|p| self.services.resolve_image(p));
                let back_thumb = card
                    .image_back
                    .as_deref()
                    .and_then(|p| self.services.resolve_image(p));

                let expl_math = self
                    .editor
                    .math_mode_fields
                    .contains(&MathFieldTarget::Explanation);
                let expl_ins =
                    inline_inserter.is_some_and(|(t, _)| *t == MathFieldTarget::Explanation);

                form_body = form_body
                    .child(
                        div()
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
                                            .text_color(c(TEXT_SECONDARY))
                                            .child("EXPLANATION OR DERIVATION (optional)"),
                                    )
                                    .child(field_math_controls(
                                        "expl",
                                        MathFieldTarget::Explanation,
                                        expl_math,
                                        expl_ins,
                                        true,
                                        cx,
                                    )),
                            )
                            .child(if expl_math {
                                let doc = self
                                    .editor
                                    .math_docs
                                    .get(&MathFieldTarget::Explanation)
                                    .unwrap_or(&empty_doc);
                                render_wysiwyg_math_field(
                                    "expl",
                                    MathFieldTarget::Explanation,
                                    doc,
                                    active_math_target == Some(MathFieldTarget::Explanation),
                                    keypad_open,
                                    show_latex,
                                    self.editor.math_focus_handle_for(
                                        MathFieldTarget::Explanation,
                                    ),
                                    78.0,
                                    "Type live math derivation...",
                                    cx,
                                )
                            } else {
                                Textarea::new(&self.editor.explanation_input)
                                    .h(px(84.0))
                                    .into_any_element()
                            })
                            .when_some(
                                inline_inserter
                                    .filter(|(t, _)| *t == MathFieldTarget::Explanation),
                                |this, (_, doc)| {
                                    this.child(render_inline_equation_inserter(
                                        MathFieldTarget::Explanation,
                                        doc,
                                        keypad_open,
                                        show_latex,
                                        &self.editor.inline_math_focus_handle,
                                        cx,
                                    ))
                                },
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .flex_wrap()
                            .when(card.card_type != "mcq", |this| {
                                this.child(lab_button(
                                    "ed-attach-front",
                                    if let Some(ref p) = card.image_front {
                                        SharedString::from(format!("Front: {p}"))
                                    } else {
                                        SharedString::from("Attach front image")
                                    },
                                    Some("image"),
                                    BtnVariant::Secondary,
                                    cx.listener(|this, _, _, cx| this.editor_attach_image(true, cx)),
                                ))
                            })
                            .when(card.image_front.is_some(), |this| {
                                this.child(icon_button(
                                    "ed-clear-front-img",
                                    "x",
                                    false,
                                    c(DANGER),
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(c) =
                                            this.editor.cards.get_mut(this.editor.selected_idx)
                                        {
                                            c.image_front = None;
                                            cx.notify();
                                        }
                                    }),
                                ))
                            })
                            .child(lab_button(
                                "ed-attach-back",
                                if let Some(ref p) = card.image_back {
                                    SharedString::from(format!("Solution: {p}"))
                                } else {
                                    SharedString::from("Attach solution/back image")
                                },
                                Some("image"),
                                BtnVariant::Secondary,
                                cx.listener(|this, _, _, cx| this.editor_attach_image(false, cx)),
                            ))
                            .when(card.image_back.is_some(), |this| {
                                this.child(icon_button(
                                    "ed-clear-back-img",
                                    "x",
                                    false,
                                    c(DANGER),
                                    cx.listener(|this, _, _, cx| {
                                        if let Some(c) =
                                            this.editor.cards.get_mut(this.editor.selected_idx)
                                        {
                                            c.image_back = None;
                                            cx.notify();
                                        }
                                    }),
                                ))
                            }),
                    );

                if front_thumb.is_some() || back_thumb.is_some() {
                    let mut thumbs = div().flex().gap(px(12.0)).w_full();
                    if let Some(fp) = front_thumb {
                        let zp = fp.clone();
                        thumbs = thumbs.child(div().flex_1().child(constrained_image(
                            "ed-thumb-front",
                            fp,
                            320.0,
                            140.0,
                            cx.listener(move |this, _, _, cx| {
                                this.lightbox_image = Some(zp.clone());
                                cx.notify();
                            }),
                        )));
                    }
                    if let Some(bp) = back_thumb {
                        let zp = bp.clone();
                        thumbs = thumbs.child(div().flex_1().child(constrained_image(
                            "ed-thumb-back",
                            bp,
                            320.0,
                            140.0,
                            cx.listener(move |this, _, _, cx| {
                                this.lightbox_image = Some(zp.clone());
                                cx.notify();
                            }),
                        )));
                    }
                    form_body = form_body.child(thumbs);
                }

                card_box = card_box.child(form_body);
            }

            cards_stack = cards_stack.child(card_box);
        }

        // Bottom "+ Add Card" button at end of stack
        cards_stack = cards_stack.child(
            div()
                .w_full()
                .pt(px(6.0))
                .pb(px(28.0))
                .flex()
                .justify_center()
                .child(lab_button(
                    "ed-add-card-bottom",
                    match set_mode {
                        EditorSetMode::Mcq => "+ Add MCQ Card",
                        EditorSetMode::Flashcard => "+ Add Flashcard",
                        EditorSetMode::Formula => "+ Add Formula Card",
                    },
                    None,
                    BtnVariant::DeckAction,
                    cx.listener(move |this, _, window, cx| {
                        this.editor_add_card(set_mode.card_type(), window, cx);
                    }),
                )),
        );

        let mut root = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .child(top_bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .flex()
                    .child(left_metadata)
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .overflow_y_scrollbar()
                            .p(px(24.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(16.0))
                            .child(mode_tabs)
                            .child(import_actions)
                            .child(cards_stack),
                    ),
            );

        if self.editor.math_keypad_open {
            let target_lbl = self
                .editor
                .math_active_target
                .map(|t| t.label())
                .unwrap_or("Equation");
            root = root.child(render_virtual_math_keyboard(
                self.editor.math_keypad_tab,
                self.editor.math_keypad_abc,
                self.editor.math_keypad_shift,
                target_lbl,
                cx,
            ));
        }

        if let Some(modal) = self.render_paste_import_modal(cx) {
            root = root.child(modal);
        }
        if let Some(guide_modal) = self.render_formatting_guide_modal(cx) {
            root = root.child(guide_modal);
        }

        root.into_any_element()
    }
}
