//! Pure-Rust Native Typst A4 Exam & Study Sheet PDF Exporter.
//!
//! Compiles any ECEngine deck (MCQs, Flashcards, Formulas) directly into crisp A4 PDF bytes
//! using embedded Typst 0.15 + MiTeX 0.2 + New Computer Modern fonts (zero Chromium, zero external binaries).
//!
//! Supports full Test Paper View parity:
//! - 3 Paper Themes (`Light`, `Sepia`, `Dark`)
//! - 3 Layouts (`Glossary`, `Table`, `Qa`)
//! - Flashcard Bold Side (`Term`, `Definition`, `None`)
//! - Inline Answer Highlighting, Solutions & Notes, and optional 4-column Answer Key page.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rusqlite::Connection;
use serde_json::Value;
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, Source};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;
use typst_pdf::PdfOptions;

use crate::decks::{get_cards_by_topic, get_cards_by_tos_id, get_topics, CardRow};
use crate::error::{CoreError, Result};
use crate::math::{
    compile_typst_math_svg, format_rich_text, is_pure_math, normalize_latex, parse_rich_spans,
    RichSpan, MITEX_TYPST_PRELUDE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintTheme {
    Light,
    Sepia,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintLayout {
    Glossary,
    Table,
    Qa,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoldSide {
    Term,
    Definition,
    None,
}

#[derive(Debug, Clone)]
pub struct PdfExportOptions {
    pub theme: PrintTheme,
    pub layout: PrintLayout,
    pub bold_side: BoldSide,
    pub show_answers: bool,
    pub show_solutions: bool,
    pub include_answer_key_page: bool,
    /// Optional images directory so card/solution images embed 1:1 into the PDF.
    pub images_dir: Option<PathBuf>,
}

impl Default for PdfExportOptions {
    fn default() -> Self {
        Self {
            theme: PrintTheme::Dark,
            layout: PrintLayout::Glossary,
            bold_side: BoldSide::Term,
            show_answers: true,
            show_solutions: true,
            include_answer_key_page: false,
            images_dir: None,
        }
    }
}

struct ThemePalette {
    paper_bg: &'static str,
    text_primary: &'static str,
    text_secondary: &'static str,
    text_body: &'static str,
    border: &'static str,
    thead_bg: &'static str,
    answer_bg: &'static str,
    answer_text: &'static str,
    formula_bg: &'static str,
    rule: &'static str,
    solution_accent: &'static str,
}

fn palette_for(theme: PrintTheme) -> ThemePalette {
    match theme {
        PrintTheme::Light => ThemePalette {
            paper_bg: "#FFFFFF",
            text_primary: "#111827",
            text_secondary: "#6B7280",
            text_body: "#374151",
            border: "#D1D5DB",
            thead_bg: "#F9FAFB",
            answer_bg: "#FEF3C7",
            answer_text: "#92400E",
            formula_bg: "#F3F4F6",
            rule: "#111827",
            solution_accent: "#0077B6",
        },
        PrintTheme::Sepia => ThemePalette {
            paper_bg: "#F5EAD7",
            text_primary: "#2C1A0E",
            text_secondary: "#7A5C3E",
            text_body: "#3D2B1A",
            border: "#C4A882",
            thead_bg: "#EDE0C4",
            answer_bg: "#E8D5A3",
            answer_text: "#5C3A00",
            formula_bg: "#EDE0C4",
            rule: "#2C1A0E",
            solution_accent: "#8A5A2B",
        },
        PrintTheme::Dark => ThemePalette {
            paper_bg: "#252931",
            text_primary: "#E8EAF0",
            text_secondary: "#9099A8",
            text_body: "#C8CDD6",
            border: "#363B45",
            thead_bg: "#1E2128",
            answer_bg: "#1C3B28",
            answer_text: "#00FF41",
            formula_bg: "#1E2128",
            rule: "#4A5060",
            solution_accent: "#00BFFF",
        },
    }
}

const APP_PDF_FONTS: &[&[u8]] = &[
    include_bytes!("../../ecengine-app/assets/fonts/rajdhani-400.ttf"),
    include_bytes!("../../ecengine-app/assets/fonts/rajdhani-500.ttf"),
    include_bytes!("../../ecengine-app/assets/fonts/rajdhani-600.ttf"),
    include_bytes!("../../ecengine-app/assets/fonts/rajdhani-700.ttf"),
    include_bytes!("../../ecengine-app/assets/fonts/orbitron-400.ttf"),
    include_bytes!("../../ecengine-app/assets/fonts/orbitron-700.ttf"),
    include_bytes!("../../ecengine-app/assets/fonts/orbitron-900.ttf"),
    include_bytes!("../../ecengine-app/assets/fonts/jetbrains-mono-400.ttf"),
    include_bytes!("../../ecengine-app/assets/fonts/jetbrains-mono-700.ttf"),
];

struct PdfEnv {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

static PDF_ENV: OnceLock<PdfEnv> = OnceLock::new();

fn pdf_env() -> &'static PdfEnv {
    PDF_ENV.get_or_init(|| {
        let mut book = FontBook::new();
        let mut fonts = Vec::new();
        for &data in APP_PDF_FONTS {
            let buffer = Bytes::new(data);
            for font in Font::iter(buffer) {
                book.push(font.info().clone());
                fonts.push(font);
            }
        }
        for data in typst_assets::fonts() {
            let buffer = Bytes::new(data);
            for font in Font::iter(buffer) {
                book.push(font.info().clone());
                fonts.push(font);
            }
        }
        PdfEnv {
            library: LazyHash::new(Library::default()),
            book: LazyHash::new(book),
            fonts,
        }
    })
}

struct DocWorld {
    env: &'static PdfEnv,
    source: Source,
    images_dir: Option<PathBuf>,
}

impl World for DocWorld {
    fn library(&self) -> &LazyHash<Library> {
        &self.env.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &self.env.book
    }
    fn main(&self) -> FileId {
        self.source.id()
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.source.id() {
            Ok(self.source.clone())
        } else {
            Err(FileError::NotFound(id.vpath().get_without_slash().into()))
        }
    }
    fn file(&self, id: FileId) -> FileResult<Bytes> {
        let rel = id.vpath().get_without_slash();
        if let Some(ref dir) = self.images_dir {
            let rel_path = Path::new(rel);
            if rel_path
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
            {
                return Err(FileError::AccessDenied);
            }
            let candidate = dir.join(rel_path);
            if candidate.is_file() {
                if let (Ok(canon_dir), Ok(canon_file)) =
                    (std::fs::canonicalize(dir), std::fs::canonicalize(&candidate))
                {
                    if !canon_file.starts_with(&canon_dir) {
                        return Err(FileError::AccessDenied);
                    }
                    if let Ok(bytes) = std::fs::read(&canon_file) {
                        let is_webp = canon_file
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("webp"));
                        if is_webp {
                            if let Ok(img) = image::load_from_memory(&bytes) {
                                let mut png_buf = std::io::Cursor::new(Vec::new());
                                if img.write_to(&mut png_buf, image::ImageFormat::Png).is_ok() {
                                    return Ok(Bytes::new(png_buf.into_inner()));
                                }
                            }
                        }
                        return Ok(Bytes::new(bytes));
                    }
                }
            }
        }
        Err(FileError::NotFound(PathBuf::from(rel)))
    }
    fn font(&self, index: usize) -> Option<Font> {
        self.env.fonts.get(index).cloned()
    }
    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

/// Same 2-column vs stacked heuristic as Print Preview (`should_stack_choices`).
fn should_stack_choices_pdf(choices: &[String]) -> bool {
    choices.len() != 4
        || choices
            .iter()
            .any(|c| c.chars().count() > 48 || c.contains('\n'))
}

/// Resolves a card image filename inside `images_dir` to a safe Typst `#image(...)` snippet.
fn pdf_image_markup(images_dir: Option<&PathBuf>, filename: Option<&str>, max_w: &str) -> String {
    let (Some(dir), Some(fname)) = (images_dir, filename) else {
        return String::new();
    };
    let clean = fname.trim().trim_start_matches('/');
    if clean.is_empty() || clean.contains('\0') || clean.contains("..") || clean.contains('\\') {
        return String::new();
    }
    let rel = Path::new(clean);
    if rel
        .components()
        .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return String::new();
    }
    let full = dir.join(rel);
    if !full.is_file() {
        return String::new();
    }
    let (Ok(canon_dir), Ok(canon_file)) = (std::fs::canonicalize(dir), std::fs::canonicalize(&full))
    else {
        return String::new();
    };
    if !canon_file.starts_with(&canon_dir) {
        return String::new();
    }
    let ext = full
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    // Native Typst formats + `.webp` (transcoded to PNG in DocWorld::file)
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp") {
        return String::new();
    }
    let escaped = clean.replace('\\', "/").replace('"', "\\\"");
    format!("#v(4pt)\n#align(center)[#image(\"{escaped}\", width: {max_w})]\n#v(4pt)\n")
}

/// Escapes plain text safely for Typst markup mode while preserving explicit line breaks.
fn escape_typst(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    for ch in s.chars() {
        match ch {
            '\n' => out.push_str(" \\\n"),
            '\r' => {}
            '\\' | '#' | '$' | '*' | '_' | '`' | '<' | '>' | '@' | '[' | ']' | '~' | '=' | '/' => {
                out.push('\\');
                out.push(ch);
            }
            other => out.push(other),
        }
    }
    out
}

/// Converts a math expression to a Typst `$ ... $` block if MiTeX + Typst succeed,
/// or safely falls back to Unicode text for that expression alone (never failing the whole PDF).
fn render_typst_math_or_text(raw: &str, display: bool) -> String {
    let normalized = normalize_latex(raw);
    if !normalized.is_empty() {
        if let Ok(converted) = mitex::convert_math(&normalized, None) {
            if !converted.trim().is_empty()
                && compile_typst_math_svg(&normalized, 11.0, "#111111").is_some()
            {
                return if display {
                    format!("$ {converted} $")
                } else {
                    format!("${converted}$")
                };
            }
        }
    }
    escape_typst(&format_rich_text(raw))
}

/// Converts rich text containing `$math$`, `**bold**`, `*italic*`, `__underline__`, and newlines
/// into native Typst markup with real rendered inline/display equations.
fn render_typst_rich_text(raw: &str) -> String {
    if is_pure_math(raw) {
        return render_typst_math_or_text(raw, false);
    }
    let mut out = String::with_capacity(raw.len() + 24);
    for span in parse_rich_spans(raw) {
        match span {
            RichSpan::Plain(s) => out.push_str(&escape_typst(&s)),
            RichSpan::Bold(s) => {
                let esc = escape_typst(&s);
                if !esc.trim().is_empty() {
                    out.push_str(&format!("*{esc}*"));
                }
            }
            RichSpan::Italic(s) => {
                let esc = escape_typst(&s);
                if !esc.trim().is_empty() {
                    out.push_str(&format!("_{esc}_"));
                }
            }
            RichSpan::Underline(s) => {
                let esc = escape_typst(&s);
                if !esc.trim().is_empty() {
                    out.push_str(&format!("#underline[{esc}]"));
                }
            }
            RichSpan::Code(s) => {
                let esc = escape_typst(&s);
                out.push_str(&format!("#raw(\"{}\")", s.replace('\\', "\\\\").replace('"', "\\\"")));
                let _ = esc;
            }
            RichSpan::InlineMath(tex) => out.push_str(&render_typst_math_or_text(&tex, false)),
            RichSpan::DisplayMath(tex) => {
                out.push('\n');
                out.push_str(&render_typst_math_or_text(&tex, true));
                out.push('\n');
            }
        }
    }
    out
}

/// Compiles a Typst source document directly into A4 PDF bytes.
pub fn compile_typst_to_pdf(typst_src: &str) -> Result<Vec<u8>> {
    compile_typst_to_pdf_with_images(typst_src, None)
}

fn compile_typst_to_pdf_with_images(
    typst_src: &str,
    images_dir: Option<PathBuf>,
) -> Result<Vec<u8>> {
    let world = DocWorld {
        env: pdf_env(),
        source: Source::detached(typst_src.to_string()),
        images_dir,
    };
    let doc: PagedDocument = typst::compile(&world)
        .output
        .map_err(|errs| CoreError::Other(format!("Typst compile failed: {errs:?}")))?;
    typst_pdf::pdf(&doc, &PdfOptions::default())
        .map_err(|errs| CoreError::Other(format!("Typst PDF export failed: {errs:?}")))
}

/// Exports any deck in SQLite into a formatted A4 Typst PDF matching the selected
/// Test Paper View theme, layout, answer highlighting, solutions, and bolding.
pub fn export_deck_to_a4_pdf(
    conn: &Connection,
    topic_id: &str,
    options: &PdfExportOptions,
) -> Result<Vec<u8>> {
    let topics = get_topics(conn)?;
    let topic = topics
        .into_iter()
        .find(|t| t.id == topic_id)
        .ok_or_else(|| CoreError::NotFound(format!("Deck not found: {topic_id}")))?;
    let cards = get_cards_by_topic(conn, topic_id)?;
    export_cards_to_a4_pdf(
        &topic.name,
        topic.description.as_deref().unwrap_or(""),
        &topic.subject,
        &cards,
        options,
    )
}

/// Exports all cards belonging to a PRC ToS topic/subtopic ID into a formatted A4 Typst PDF.
pub fn export_tos_topic_to_a4_pdf(
    conn: &Connection,
    tos_topic_id: &str,
    title: &str,
    subject: &str,
    options: &PdfExportOptions,
) -> Result<Vec<u8>> {
    let cards = get_cards_by_tos_id(conn, tos_topic_id)?;
    export_cards_to_a4_pdf(title, "PRC Board Exam Syllabus", subject, &cards, options)
}

fn export_cards_to_a4_pdf(
    title: &str,
    description: &str,
    _subject: &str,
    cards: &[CardRow],
    options: &PdfExportOptions,
) -> Result<Vec<u8>> {
    let pal = palette_for(options.theme);
    let title_upper = title.to_uppercase();
    let title_esc = escape_typst(&title_upper);
    let desc_esc = escape_typst(description);

    let mut src = format!(
        r##"{MITEX_TYPST_PRELUDE}
#set page(
  paper: "a4",
  fill: rgb("{paper_bg}"),
  margin: (top: 17mm, bottom: 17mm, left: 16mm, right: 16mm),
  numbering: "1 / 1",
  footer: context [
    #set text(font: "JetBrains Mono", size: 7.5pt, fill: rgb("{text_secondary}"))
    #align(right)[Page #counter(page).display("1 / 1", both: true)]
  ],
)
#set text(font: "Rajdhani", size: 11pt, fill: rgb("{text_primary}"))
#set par(leading: 0.65em, justify: false)

#block(
  width: 100%,
  inset: (bottom: 11pt),
  stroke: (bottom: 1.5pt + rgb("{rule}")),
)[
  #align(center)[
    #text(font: "Orbitron", size: 17pt, weight: "bold", fill: rgb("{text_primary}"))[{title_esc}]
    {desc_block}
  ]
]
#v(12pt)
"##,
        paper_bg = pal.paper_bg,
        text_primary = pal.text_primary,
        text_secondary = pal.text_secondary,
        rule = pal.rule,
        desc_block = if desc_esc.trim().is_empty() {
            String::new()
        } else {
            format!(
                "#v(4pt)\n    #text(size: 10pt, fill: rgb(\"{}\"))[{}]",
                pal.text_secondary, desc_esc
            )
        },
    );

    let letters = ["A", "B", "C", "D", "E", "F"];
    let mut answer_key: Vec<(usize, String, String)> = Vec::new();

    if options.layout == PrintLayout::Table {
        src.push_str(&format!(
            r##"#table(
  columns: (65%, 35%),
  stroke: 0.5pt + rgb("{border}"),
  inset: 8pt,
  fill: (_, row) => if row == 0 {{ rgb("{thead_bg}") }} else {{ none }},
  table.header(
    [#text(size: 9pt, weight: "bold", fill: rgb("{text_secondary}"))[QUESTION / TERM]],
    [#text(size: 9pt, weight: "bold", fill: rgb("{text_secondary}"))[ANSWER / SOLUTION]],
  ),
"##,
            border = pal.border,
            thead_bg = pal.thead_bg,
            text_secondary = pal.text_secondary,
        ));
    }

    for (idx, row) in cards.iter().enumerate() {
        let num = idx + 1;
        let v: Value = serde_json::from_str(&row.data).unwrap_or(Value::Null);
        let Some(obj) = v.as_object() else {
            continue;
        };

        match row.card_type.as_str() {
            "mcq" => {
                let q = obj.get("question").and_then(Value::as_str).unwrap_or("");
                let choices: Vec<String> = obj
                    .get("choices")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|x| x.as_str().unwrap_or("").to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                let ans_idx = obj.get("answer").and_then(Value::as_u64).unwrap_or(0) as usize;
                let expl = obj.get("explanation").and_then(Value::as_str).unwrap_or("");
                let img_path = obj.get("imagePath").and_then(Value::as_str);
                let sol_img_path = obj.get("solutionImagePath").and_then(Value::as_str);
                let q_img_markup = pdf_image_markup(options.images_dir.as_ref(), img_path, "62%");
                let sol_img_markup = if options.show_solutions {
                    pdf_image_markup(options.images_dir.as_ref(), sol_img_path, "68%")
                } else {
                    String::new()
                };
                let q_fmt = render_typst_rich_text(q);
                let ans_letter = letters.get(ans_idx).copied().unwrap_or("A").to_string();
                let ans_text = choices.get(ans_idx).cloned().unwrap_or_default();
                answer_key.push((num, ans_letter.clone(), ans_text.clone()));

                let choice_cell = |ci: usize, ch: &str| -> String {
                    let letter = letters.get(ci).copied().unwrap_or("?");
                    let is_ans = options.show_answers && ci == ans_idx;
                    let ch_rendered = render_typst_rich_text(ch);
                    if is_ans {
                        format!(
                            "#block(width: 100%, fill: rgb(\"{abg}\"), inset: (x: 8pt, y: 4.5pt), radius: 4pt, spacing: 3pt)[#text(weight: \"semibold\", fill: rgb(\"{afg}\"))[*{letter}.* {ch_rendered}]]",
                            abg = pal.answer_bg,
                            afg = pal.answer_text,
                        )
                    } else {
                        format!(
                            "#block(width: 100%, inset: (x: 8pt, y: 3.5pt), spacing: 3pt)[#text(fill: rgb(\"{tb}\"))[*{letter}.* {ch_rendered}]]",
                            tb = pal.text_body,
                        )
                    }
                };

                let choices_markup = if options.layout == PrintLayout::Glossary
                    && !should_stack_choices_pdf(&choices)
                {
                    let c0 = choice_cell(0, &choices[0]);
                    let c1 = choice_cell(1, &choices[1]);
                    let c2 = choice_cell(2, &choices[2]);
                    let c3 = choice_cell(3, &choices[3]);
                    format!(
                        "#grid(columns: (1fr, 1fr), column-gutter: 10pt, row-gutter: 4pt,\n  [{c0}], [{c1}],\n  [{c2}], [{c3}],\n)\n"
                    )
                } else {
                    let mut stacked = String::new();
                    for (ci, ch) in choices.iter().enumerate() {
                        stacked.push_str(&choice_cell(ci, ch));
                        stacked.push('\n');
                    }
                    stacked
                };

                let sol_markup = if options.show_solutions
                    && (!expl.trim().is_empty() || !sol_img_markup.is_empty())
                {
                    let expl_fmt = render_typst_rich_text(expl);
                    let expl_line = if expl.trim().is_empty() {
                        String::new()
                    } else {
                        format!(
                            "#text(size: 9pt, fill: rgb(\"{ts}\"))[*Solution:* {expl_fmt}]",
                            ts = pal.text_secondary
                        )
                    };
                    format!(
                        "#v(3pt)\n#block(width: 100%, inset: (left: 8pt, y: 4pt), stroke: (left: 2pt + rgb(\"{sa}\")))[{expl_line}{sol_img_markup}]\n",
                        sa = pal.solution_accent,
                    )
                } else {
                    String::new()
                };

                match options.layout {
                    PrintLayout::Table => {
                        let right_col = if options.show_answers {
                            let ans_fmt = if is_pure_math(&ans_text) {
                                render_typst_math_or_text(&ans_text, false)
                            } else {
                                escape_typst(&format_rich_text(&ans_text))
                            };
                            format!(
                                "#text(weight: \"bold\", fill: rgb(\"{afg}\"))[{ans_letter}. {ans_fmt}]\n{sol_markup}",
                                afg = pal.answer_text
                            )
                        } else {
                            format!("#text(fill: rgb(\"{}\"))[—]", pal.text_secondary)
                        };
                        src.push_str(&format!(
                            "  [*{num}.* {q_fmt}\n#v(4pt)\n{choices_markup}],\n  [{right_col}],\n"
                        ));
                    }
                    PrintLayout::Qa => {
                        let ans_line = if options.show_answers {
                            let ans_fmt = if is_pure_math(&ans_text) {
                                render_typst_math_or_text(&ans_text, false)
                            } else {
                                escape_typst(&format_rich_text(&ans_text))
                            };
                            format!(
                                "#box(fill: rgb(\"{abg}\"), inset: (x: 5pt, y: 2.5pt), radius: 3pt)[#text(weight: \"bold\", fill: rgb(\"{afg}\"))[Answer: {ans_letter}. {ans_fmt}]]\n",
                                abg = pal.answer_bg,
                                afg = pal.answer_text,
                            )
                        } else {
                            format!("#text(fill: rgb(\"{}\"))[Answer: _______________]\n", pal.text_secondary)
                        };
                        src.push_str(&format!(
                            "#block(breakable: false, spacing: 10pt)[\n*{num}.* {q_fmt}\n#v(3pt)\n{ans_line}{sol_markup}]\n"
                        ));
                    }
                    PrintLayout::Glossary => {
                        src.push_str(&format!(
                            "#block(breakable: false, spacing: 13pt)[\n#grid(columns: (22pt, 1fr), column-gutter: 4pt,\n  [#text(weight: \"bold\", fill: rgb(\"{tp}\"))[{num}.]],\n  [#text(weight: \"bold\", fill: rgb(\"{tp}\"))[{q_fmt}]\n{q_img_markup}#v(5pt)\n{choices_markup}{sol_markup}],\n)\n]\n",
                            tp = pal.text_primary,
                        ));
                    }
                }
            }
            "formula" => {
                let name = obj
                    .get("name")
                    .or_else(|| obj.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or("Formula");
                let latex = obj
                    .get("latex")
                    .or_else(|| obj.get("formula"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let desc = obj.get("description").and_then(Value::as_str).unwrap_or("");
                let vars = obj.get("variables").and_then(Value::as_str).unwrap_or("");
                let expl = obj.get("explanation").and_then(Value::as_str).unwrap_or("");
                let back_is_plain = obj
                    .get("backIsPlainText")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);

                let name_fmt = render_typst_rich_text(name);
                let eq_fmt = if back_is_plain {
                    render_typst_rich_text(latex)
                } else {
                    render_typst_math_or_text(latex, true)
                };
                let d_fmt = render_typst_rich_text(desc);
                let v_fmt = render_typst_rich_text(vars);
                let e_fmt = render_typst_rich_text(expl);

                if options.layout == PrintLayout::Table {
                    let mut right = format!(
                        "#box(fill: rgb(\"{fbg}\"), inset: 5pt, radius: 3pt)[{eq_fmt}]",
                        fbg = pal.formula_bg
                    );
                    if !v_fmt.trim().is_empty() {
                        right.push_str(&format!(
                            "\n#v(3pt)\n#text(size: 8.5pt, fill: rgb(\"{}\"))[{}]",
                            pal.text_body, v_fmt
                        ));
                    }
                    if options.show_solutions && !e_fmt.trim().is_empty() {
                        right.push_str(&format!(
                            "\n#v(3pt)\n#text(size: 8.5pt, fill: rgb(\"{}\"))[{}]",
                            pal.text_secondary, e_fmt
                        ));
                    }
                    let mut left = format!("*{num}. {name_fmt}*");
                    if !d_fmt.trim().is_empty() {
                        left.push_str(&format!(
                            "\n#v(2pt)\n#text(size: 9pt, fill: rgb(\"{}\"))[{}]",
                            pal.text_body, d_fmt
                        ));
                    }
                    src.push_str(&format!("  [{left}],\n  [{right}],\n"));
                } else {
                    let eq_align = if back_is_plain {
                        format!("#align(left)[{eq_fmt}]")
                    } else {
                        format!("#align(center)[{eq_fmt}]")
                    };
                    src.push_str(&format!(
                        "#block(breakable: false, width: 100%, fill: rgb(\"{fbg}\"), inset: 8pt, radius: 4pt, stroke: 0.6pt + rgb(\"{border}\"), spacing: 9pt)[\n*{num}. {name_fmt}*\n#v(4pt)\n{eq_align}\n",
                        fbg = pal.formula_bg,
                        border = pal.border,
                    ));
                    if !v_fmt.trim().is_empty() {
                        src.push_str(&format!(
                            "#v(3pt)\n#text(size: 8.5pt, fill: rgb(\"{}\"))[{}]\n",
                            pal.text_body, v_fmt
                        ));
                    }
                    if !d_fmt.trim().is_empty() {
                        src.push_str(&format!(
                            "#text(size: 9pt, fill: rgb(\"{}\"))[{}]\n",
                            pal.text_body, d_fmt
                        ));
                    }
                    if options.show_solutions && !e_fmt.trim().is_empty() {
                        src.push_str(&format!(
                            "#v(2pt)\n#text(size: 8.5pt, fill: rgb(\"{}\"))[{}]\n",
                            pal.text_secondary, e_fmt
                        ));
                    }
                    src.push_str("]\n");
                }
            }
            _ => {
                let front = obj
                    .get("front")
                    .or_else(|| obj.get("term"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let back = obj
                    .get("back")
                    .or_else(|| obj.get("definition"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let f_fmt = escape_typst(&format_rich_text(front));
                let b_fmt = escape_typst(&format_rich_text(back));

                let f_styled = match options.bold_side {
                    BoldSide::Term => format!("*{f_fmt}*"),
                    _ => f_fmt.clone(),
                };
                let b_styled = if options.show_answers {
                    match options.bold_side {
                        BoldSide::Definition => format!("*{b_fmt}*"),
                        _ => b_fmt.clone(),
                    }
                } else {
                    format!("#text(fill: rgb(\"{}\"))[—]", pal.text_secondary)
                };

                if options.layout == PrintLayout::Table {
                    src.push_str(&format!(
                        "  [*{num}.* {f_styled}],\n  [#text(fill: rgb(\"{}\"))[{b_styled}]],\n",
                        pal.text_body
                    ));
                } else {
                    src.push_str(&format!(
                        "#block(breakable: false, width: 100%, inset: 8pt, radius: 4pt, stroke: 0.5pt + rgb(\"{border}\"), spacing: 8pt)[\n*{num}.* {f_styled}\n#v(3pt)\n#text(size: 9.5pt, fill: rgb(\"{tb}\"))[{b_styled}]\n]\n",
                        border = pal.border,
                        tb = pal.text_body,
                    ));
                }
            }
        }
    }

    if options.layout == PrintLayout::Table {
        src.push_str(")\n");
    }

    if options.include_answer_key_page && !answer_key.is_empty() {
        src.push_str("\n#pagebreak()\n");
        src.push_str(&format!(
            "#text(size: 14pt, weight: \"bold\", fill: rgb(\"{}\"))[Answer Key]\n#v(8pt)\n",
            pal.text_primary
        ));
        src.push_str("#grid(columns: (1fr, 1fr, 1fr, 1fr), row-gutter: 6pt, column-gutter: 8pt,\n");
        for (num, letter, _) in &answer_key {
            src.push_str(&format!(
                "  [*{num}.* #text(weight: \"bold\", fill: rgb(\"{}\"))[{letter}]],\n",
                pal.answer_text
            ));
        }
        src.push_str(")\n");
    }

    match compile_typst_to_pdf_with_images(&src, options.images_dir.clone()) {
        Ok(pdf) => Ok(pdf),
        Err(_) => {
            let mut safe_src = format!(
                r##"#set page(paper: "a4", fill: rgb("{paper_bg}"), margin: 18mm, numbering: "1 / 1")
#set text(size: 10pt, fill: rgb("{text_primary}"))
#text(size: 16pt, weight: "bold")[{title_esc}]
#v(6pt)
"##,
                paper_bg = pal.paper_bg,
                text_primary = pal.text_primary,
            );
            for (idx, row) in cards.iter().enumerate() {
                let v: Value = serde_json::from_str(&row.data).unwrap_or(Value::Null);
                let txt = v
                    .get("question")
                    .or_else(|| v.get("front"))
                    .or_else(|| v.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                safe_src.push_str(&format!(
                    "*{}.* {} \\\n",
                    idx + 1,
                    escape_typst(&format_rich_text(txt))
                ));
            }
            compile_typst_to_pdf(&safe_src)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_database;
    use crate::decks::{add_deck_with_cards, AddDeckPayload, CardInput};

    #[test]
    fn generates_valid_a4_pdf_bytes_across_themes_and_layouts() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("pdf_test.sqlite");
        let mut conn = open_database(&db_path).unwrap();
        add_deck_with_cards(
            &mut conn,
            &AddDeckPayload {
                topic_id: "topic_pdf_1".into(),
                name: "Sample ECE Mock Exam".into(),
                subject: "ELECS".into(),
                description: "PDF export test".into(),
                tags: "[\"EXCEL\"]".into(),
                folder_name: "Uncategorized".into(),
                folder_id: None,
                scope: Some("study".into()),
                default_tos_topic_id: None,
                cards: vec![
                    CardInput {
                        id: "c1".into(),
                        card_type: "mcq".into(),
                        data: r#"{"question":"Evaluate the integral","choices":["\\int\\frac{u}{u^2+1}du","\\int\\frac{2u^2}{u^2+1}du","0","1"],"answer":1,"explanation":"By u-substitution."}"#.into(),
                        is_custom: Some(1),
                        is_new: Some(true),
                        tos_topic_id: None,
                    },
                    CardInput {
                        id: "c2".into(),
                        card_type: "formula".into(),
                        data: r#"{"name":"Resistance","latex":"R=\\rho\\frac{L}{A}","description":"Ohm's resistance formula","explanation":"R in ohms"}"#.into(),
                        is_custom: Some(1),
                        is_new: Some(true),
                        tos_topic_id: None,
                    },
                    CardInput {
                        id: "c3".into(),
                        card_type: "flashcard".into(),
                        data: r#"{"front":"Impedance","back":"Total opposition to AC current"}"#.into(),
                        is_custom: Some(1),
                        is_new: Some(true),
                        tos_topic_id: None,
                    },
                ],
            },
        )
        .unwrap();

        for theme in [PrintTheme::Light, PrintTheme::Sepia, PrintTheme::Dark] {
            for layout in [PrintLayout::Glossary, PrintLayout::Table, PrintLayout::Qa] {
                let bytes = export_deck_to_a4_pdf(
                    &conn,
                    "topic_pdf_1",
                    &PdfExportOptions {
                        theme,
                        layout,
                        bold_side: BoldSide::Term,
                        show_answers: true,
                        show_solutions: true,
                        include_answer_key_page: true,
                        images_dir: None,
                    },
                )
                .unwrap();
                assert!(bytes.starts_with(b"%PDF-"), "valid PDF header for {theme:?}/{layout:?}");
                assert!(bytes.len() > 2000, "non-trivial PDF for {theme:?}/{layout:?}");
            }
        }
    }
}
