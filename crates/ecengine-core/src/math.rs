//! Pure-Rust LaTeX math rendering (Typst + MiTeX -> transparent Computer Modern SVG)
//! plus rich-text formatting for MCQ questions, flashcard notes, and AI explanations.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, Source};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;
use typst_svg::SvgOptions;

/// Returns the embedded OpenType math & serif fonts bundled via `typst-assets`
/// (including `NewComputerModern` and `NewComputerModern Math`) so native GUIs can
/// register authentic LaTeX math typography with zero extra binary size.
pub fn bundled_math_fonts() -> Vec<&'static [u8]> {
    typst_assets::fonts().collect()
}

/// Rendered transparent SVG math expression with its intrinsic pixel dimensions.
#[derive(Debug, Clone)]
pub struct RenderedMathSvg {
    pub svg: Vec<u8>,
    pub width: f32,
    pub height: f32,
}

/// Top-level block split from multiline rich text before line-by-line inline parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RichBlock {
    DisplayMath(String),
    Line(String),
}

/// Splits multiline rich text into standalone display-math blocks (`$$...$$` or `\[...\]`,
/// including multiline equations) and regular lines so LLM multi-line equations stay intact.
pub fn split_rich_blocks(input: &str) -> Vec<RichBlock> {
    let mut blocks = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut text_buf = String::new();

    let flush_lines = |buf: &mut String, out: &mut Vec<RichBlock>| {
        if !buf.is_empty() {
            for line in buf.lines() {
                out.push(RichBlock::Line(line.to_string()));
            }
            buf.clear();
        }
    };

    while i < n {
        // Escaped `\$`
        if chars[i] == '\\' && i + 1 < n && chars[i + 1] == '$' {
            text_buf.push('\\');
            text_buf.push('$');
            i += 2;
            continue;
        }
        // Display `$$ ... $$`
        if chars[i] == '$' && i + 1 < n && chars[i + 1] == '$' {
            let start = i + 2;
            let mut j = start;
            let mut end = None;
            while j + 1 < n {
                if chars[j] == '$' && chars[j + 1] == '$' {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(e) = end {
                let raw: String = chars[start..e].iter().collect();
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    flush_lines(&mut text_buf, &mut blocks);
                    blocks.push(RichBlock::DisplayMath(trimmed.to_string()));
                    i = e + 2;
                    continue;
                }
            }
        }
        // Display `\[ ... \]`
        if chars[i] == '\\' && i + 1 < n && chars[i + 1] == '[' {
            let start = i + 2;
            let mut j = start;
            let mut end = None;
            while j + 1 < n {
                if chars[j] == '\\' && chars[j + 1] == ']' {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(e) = end {
                let raw: String = chars[start..e].iter().collect();
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    flush_lines(&mut text_buf, &mut blocks);
                    blocks.push(RichBlock::DisplayMath(trimmed.to_string()));
                    i = e + 2;
                    continue;
                }
            }
        }
        text_buf.push(chars[i]);
        i += 1;
    }

    flush_lines(&mut text_buf, &mut blocks);
    blocks
}

/// Returns `true` when an inline `$...$` span looks like English prose between two currency
/// figures (e.g. `"$500,000, but the cost was $150,000"`). Any LaTeX math syntax (`\`, `=`, `^`,
/// `_`, `/`) immediately disqualifies it as currency so `$2\pi f$` and `$50\ \Omega$` render.
fn looks_like_currency_span(raw: &str) -> bool {
    if raw.contains('\\')
        || raw.contains('=')
        || raw.contains('^')
        || raw.contains('_')
        || raw.contains('/')
    {
        return false;
    }
    raw.chars().next().is_some_and(|c| c.is_ascii_digit())
        && raw
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|w| {
                w.len() >= 2 && !MATH_FUNCTION_WORDS.contains(&w.to_ascii_lowercase().as_str())
            })
}

/// Styled inline span for rendering notes and AI explanations in native UIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RichSpan {
    Plain(String),
    Bold(String),
    Italic(String),
    Underline(String),
    Code(String),
    /// Inline LaTeX math (`$...$` or `\(...\)`), stored as raw LaTeX for Typst SVG or Unicode fallback.
    InlineMath(String),
    /// Display LaTeX math (`$$...$$` or `\[...\]`), stored as raw LaTeX.
    DisplayMath(String),
}

// ── MathLive / LaTeX Preprocessor ────────────────────────────────────────────

/// Known LaTeX backslash commands (ported from Electron `src/lib/latex.ts`)
/// used to detect bare LaTeX expressions that omit `$...$` delimiters.
const LATEX_COMMANDS: &[&str] = &[
    r"\frac", r"\dfrac", r"\tfrac", r"\sqrt", r"\sum", r"\int", r"\iint", r"\oint", r"\lim",
    r"\log", r"\ln", r"\sin", r"\cos", r"\tan", r"\cot", r"\sec", r"\csc", r"\arcsin", r"\arccos",
    r"\arctan", r"\alpha", r"\beta", r"\gamma", r"\delta", r"\epsilon", r"\varepsilon", r"\zeta",
    r"\eta", r"\theta", r"\vartheta", r"\iota", r"\kappa", r"\lambda", r"\mu", r"\nu", r"\xi",
    r"\pi", r"\rho", r"\sigma", r"\tau", r"\upsilon", r"\phi", r"\varphi", r"\chi", r"\psi",
    r"\omega", r"\Gamma", r"\Delta", r"\Theta", r"\Lambda", r"\Xi", r"\Pi", r"\Sigma", r"\Phi",
    r"\Psi", r"\Omega", r"\infty", r"\pm", r"\mp", r"\cdot", r"\times", r"\div", r"\leq", r"\geq",
    r"\neq", r"\approx", r"\equiv", r"\left", r"\right", r"\partial", r"\nabla", r"\mathrm",
    r"\mathbf", r"\mathit", r"\text", r"\vert", r"\to", r"\Rightarrow", r"\prod", r"\overline",
    r"\underline", r"\binom", r"\circ", r"\degree", r"\angle", r"\perp", r"\parallel",
];

const MATH_FUNCTION_WORDS: &[&str] = &[
    "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh",
    "log", "ln", "lg", "exp", "lim", "max", "min", "inf", "sup", "det", "dim", "mod", "arg",
    "sqrt", "dx", "dy", "dt", "du", "dv", "dr", "dz",
];

/// Converts Unicode superscript/subscript digits back into LaTeX syntax so mixed
/// expressions like `\int\frac{2u²}{u²+1}du` compile cleanly through MiTeX + Typst.
fn unicode_scripts_to_latex(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '⁰' => out.push_str("^{0}"),
            '¹' => out.push_str("^{1}"),
            '²' => out.push_str("^{2}"),
            '³' => out.push_str("^{3}"),
            '⁴' => out.push_str("^{4}"),
            '⁵' => out.push_str("^{5}"),
            '⁶' => out.push_str("^{6}"),
            '⁷' => out.push_str("^{7}"),
            '⁸' => out.push_str("^{8}"),
            '⁹' => out.push_str("^{9}"),
            '₀' => out.push_str("_{0}"),
            '₁' => out.push_str("_{1}"),
            '₂' => out.push_str("_{2}"),
            '₃' => out.push_str("_{3}"),
            '₄' => out.push_str("_{4}"),
            '₅' => out.push_str("_{5}"),
            '₆' => out.push_str("_{6}"),
            '₇' => out.push_str("_{7}"),
            '₈' => out.push_str("_{8}"),
            '₉' => out.push_str("_{9}"),
            '×' => out.push_str(r"\times "),
            '÷' => out.push_str(r"\div "),
            '±' => out.push_str(r"\pm "),
            '≤' => out.push_str(r"\leq "),
            '≥' => out.push_str(r"\geq "),
            '≠' => out.push_str(r"\neq "),
            '≈' => out.push_str(r"\approx "),
            '∞' => out.push_str(r"\infty "),
            'π' => out.push_str(r"\pi "),
            'θ' => out.push_str(r"\theta "),
            'ω' => out.push_str(r"\omega "),
            'Ω' => out.push_str(r"\Omega "),
            'α' => out.push_str(r"\alpha "),
            'β' => out.push_str(r"\beta "),
            'γ' => out.push_str(r"\gamma "),
            'Δ' => out.push_str(r"\Delta "),
            'μ' => out.push_str(r"\mu "),
            'ρ' => out.push_str(r"\rho "),
            'σ' => out.push_str(r"\sigma "),
            'φ' => out.push_str(r"\phi "),
            'ε' => out.push_str(r"\varepsilon "),
            other => out.push(other),
        }
    }
    out
}

/// Returns `true` if `text` contains LaTeX commands (`\frac`, `\int`, `\sqrt`, etc.)
/// or braced scripts (`^{...}` / `_{...}`).
pub fn is_raw_latex(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    if t.starts_with('\\') || LATEX_COMMANDS.iter().any(|cmd| t.contains(cmd)) {
        return true;
    }
    t.contains("^{") || t.contains("_{")
}

/// Returns `true` if `text` is a standalone pure-math expression (such as an MCQ choice
/// `\int\frac{2u²}{u²+1}du` or `$\frac{R_1 R_2}{R_1 + R_2}$`) suitable for direct Typst SVG rendering.
pub fn is_pure_math(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.contains('\n') {
        return false;
    }
    // Wrapped entirely in `$$ ... $$` or `$ ... $`
    if t.starts_with("$$") && t.ends_with("$$") && t.len() > 4 && !t[2..t.len() - 2].contains('$') {
        return true;
    }
    if t.starts_with('$') && t.ends_with('$') && t.len() > 2 && !t[1..t.len() - 1].contains('$') {
        return true;
    }
    if !is_raw_latex(t) || t.contains('$') {
        return false;
    }
    // Strip LaTeX commands (and arguments of \text{...}/\mathrm{...}) and check whether English prose words remain
    let mut stripped = String::with_capacity(t.len());
    let chars: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' {
            let cmd_start = i + 1;
            i += 1;
            while i < chars.len() && chars[i].is_ascii_alphabetic() {
                i += 1;
            }
            let cmd: String = chars[cmd_start..i].iter().collect();
            if matches!(cmd.as_str(), "text" | "textrm" | "mathrm" | "operatorname") {
                while i < chars.len() && chars[i].is_whitespace() {
                    i += 1;
                }
                if i < chars.len() && chars[i] == '{' {
                    let mut depth = 0usize;
                    while i < chars.len() {
                        if chars[i] == '{' {
                            depth += 1;
                        } else if chars[i] == '}' {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        i += 1;
                    }
                }
            }
            stripped.push(' ');
            continue;
        }
        stripped.push(chars[i]);
        i += 1;
    }
    let prose_words: Vec<&str> = stripped
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| w.len() >= 2 && !MATH_FUNCTION_WORDS.contains(&w.to_ascii_lowercase().as_str()))
        .collect();
    let has_space = stripped.trim().contains(' ');
    !((has_space && !prose_words.is_empty()) || prose_words.len() >= 2)
}

/// Normalizes MathLive-specific LaTeX extensions into standard LaTeX that both
/// MiTeX and our Unicode fallback handle cleanly.
pub fn normalize_latex(raw: &str) -> String {
    let mut s = unicode_scripts_to_latex(raw.trim().trim_matches('$').trim());
    if s.is_empty() {
        return s;
    }

    // MathLive hex char escapes such as `\char"0190 ` (epsilon)
    while let Some(idx) = s.find(r#"\char""#) {
        let hex_start = idx + 6;
        let hex_end = s[hex_start..]
            .find(|c: char| !c.is_ascii_hexdigit())
            .map(|rel| hex_start + rel)
            .unwrap_or(s.len());
        let hex_str = &s[hex_start..hex_end];
        let mut replace_end = hex_end;
        if s[replace_end..].starts_with(' ') {
            replace_end += 1;
        }
        let replacement = if hex_str.eq_ignore_ascii_case("0190") {
            r"\varepsilon ".to_string()
        } else if let Ok(cp) = u32::from_str_radix(hex_str, 16) {
            char::from_u32(cp)
                .map(|c| c.to_string())
                .unwrap_or_default()
        } else {
            String::new()
        };
        s.replace_range(idx..replace_end, &replacement);
    }

    // Strip TeX style-switch macros that MiTeX does not need and that cause fallback text
    s = s.replace(r"\displaystyle", "");
    s = s.replace(r"\textstyle", "");
    s = s.replace(r"\scriptstyle", "");
    s = s.replace(r"\scriptscriptstyle", "");
    s = s.replace(r"\left\lbrack", r"\left[");
    s = s.replace(r"\right\rbrack", r"\right]");
    s = s.replace(r"\lbrack", "[");
    s = s.replace(r"\rbrack", "]");
    s = s.replace(r"\differentialD", r"\mathrm{d}");
    s = s.replace(r"\imaginaryI", "i");
    s = s.replace(r"\imaginaryJ", "j");
    s = s.replace(r"\exponentialE", "e");
    s = s.replace(r"\placeholder{}", "?");
    s = s.replace(r"\textdegree", r"^{\circ}");
    s = s.replace(r"\degree", r"^{\circ}");
    s = s.replace(r"\ohm", r"\Omega");
    s = s.replace(r"\micro", r"\mu");
    s = s.replace(r"\textbf{", r"\mathbf{");
    s = s.replace(r"\textit{", r"\mathit{");
    s = s.replace(r"\dfrac{", r"\frac{");
    s = s.replace(r"\tfrac{", r"\frac{");
    s = s.replace(r"\implies", r"\Rightarrow");
    s = s.replace(r"\iff", r"\Leftrightarrow");
    s
}

// ── Embedded Typst World (New Computer Modern Math) ──────────────────────────

struct TypstMathEnv {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

type SvgCacheKey = (bool, bool, String, u16, String);
type SvgCacheMap = HashMap<SvgCacheKey, Option<RenderedMathSvg>>;

static TYPST_ENV: OnceLock<TypstMathEnv> = OnceLock::new();
static SVG_CACHE: OnceLock<Mutex<SvgCacheMap>> = OnceLock::new();

fn typst_env() -> &'static TypstMathEnv {
    TYPST_ENV.get_or_init(|| {
        let mut book = FontBook::new();
        let mut fonts = Vec::new();
        for data in typst_assets::fonts() {
            let buffer = Bytes::new(data);
            for font in Font::iter(buffer) {
                book.push(font.info().clone());
                fonts.push(font);
            }
        }
        TypstMathEnv {
            library: LazyHash::new(Library::default()),
            book: LazyHash::new(book),
            fonts,
        }
    })
}

struct MathWorld {
    env: &'static TypstMathEnv,
    source: Source,
}

impl MathWorld {
    fn new(code: String) -> Self {
        Self {
            env: typst_env(),
            source: Source::detached(code),
        }
    }
}

impl World for MathWorld {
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
        Err(FileError::NotFound(id.vpath().get_without_slash().into()))
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.env.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        None
    }
}

/// Minimal Typst prelude defining MiTeX helper shims without external packages.
pub const MITEX_TYPST_PRELUDE: &str = r#"
#let textmath(it) = text(it)
#let mitexsqrt(..args) = {
  let pos = args.pos()
  if pos.len() == 1 { math.sqrt(pos.at(0)) }
  else if pos.len() >= 2 { math.root(pos.at(0), pos.at(1)) }
  else { math.sqrt[] }
}
#let mitexdisplay(it) = math.display(it)
#let mitexinline(it) = math.inline(it)
#let mitexscript(it) = math.script(it)
#let mitexsscript(it) = math.sscript(it)
#let mitexbold(it) = math.bold(it)
#let mitexupright(it) = math.upright(it)
#let mitexitalic(it) = math.italic(it)
#let mitexcal(it) = math.cal(it)
#let mitexfrak(it) = math.frak(it)
#let mitexbb(it) = math.bb(it)
#let mitexserif(it) = math.serif(it)
#let mitexsans(it) = math.sans(it)
#let mitexmono(it) = math.mono(it)
#let mitexop(it) = math.op(it)
#let mitexlimits(it) = math.limits(it)
#let mitexnolimits(it) = math.scripts(it)
#let mitexover(a, b) = math.frac(a, b)
#let mitexbinom(a, b) = math.binom(a, b)
#let mitexbox(it) = $it$
#let mitexarray(..args) = math.mat(..args)
#let mitexmatrix(..args) = math.mat(..args)
#let mitexpmatrix(..args) = math.mat(delim: "(", ..args)
#let mitexbmatrix(..args) = math.mat(delim: "[", ..args)
#let mitexBmatrix(..args) = math.mat(delim: "{", ..args)
#let mitexvmatrix(..args) = math.mat(delim: "|", ..args)
#let mitexVmatrix(..args) = math.mat(delim: "||", ..args)
#let mitexcases(..args) = math.cases(..args)
#let mitexaligned(..args) = {
  let rows = args.pos()
  rows.join(linebreak())
}
#let matrix(..args) = math.mat(delim: none, ..args)
#let smallmatrix(..args) = math.mat(delim: none, ..args)
#let pmatrix(..args) = math.mat(delim: "(", ..args)
#let bmatrix(..args) = math.mat(delim: "[", ..args)
#let Bmatrix(..args) = math.mat(delim: "{", ..args)
#let vmatrix(..args) = math.mat(delim: "|", ..args)
#let Vmatrix(..args) = math.mat(delim: "||", ..args)
#let aligned(it) = it
#let align(it) = it
#let gathered(it) = it
#let split(it) = it
#let diff = sym.partial
#let sect = sym.inter
#let mitexquad = h(1em)
#let mitexqquad = h(2em)
#let mitexthin = h(0.167em)
#let mitexmed = h(0.222em)
#let mitexthick = h(0.278em)
#let mitexnegthin = h(-0.167em)
#let thinspace = h(0.167em)
#let medspace = h(0.222em)
#let thickspace = h(0.278em)
#let negthinspace = h(-0.167em)
#let mitexphantom(it) = hide(it)
#let mitexcolor(c, it) = it
"#;

static MATH_BOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_math_bold(bold: bool) {
    let prev = MATH_BOLD.swap(bold, std::sync::atomic::Ordering::Relaxed);
    if prev != bold {
        if let Some(cache) = SVG_CACHE.get() {
            if let Ok(mut guard) = cache.lock() {
                guard.clear();
            }
        }
    }
}

pub fn is_math_bold() -> bool {
    MATH_BOLD.load(std::sync::atomic::Ordering::Relaxed)
}

fn sanitize_hex_color(raw: &str) -> String {
    let t = raw.trim();
    if let Some(hex) = t.strip_prefix('#') {
        if (hex.len() == 6 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return t.to_string();
        }
    }
    "#E8E8E8".to_string()
}

pub fn compile_typst_math_svg(
    latex: &str,
    font_size_pt: f32,
    hex_color: &str,
) -> Option<RenderedMathSvg> {
    compile_typst_math_svg_cached(latex, font_size_pt, hex_color, true)
}

/// Renders an inline LaTeX expression to a tightly cropped transparent SVG suitable
/// for embedding inline within AI explanations, notes, and MCQ stems.
pub fn compile_typst_inline_math_svg(
    latex: &str,
    font_size_pt: f32,
    hex_color: &str,
) -> Option<RenderedMathSvg> {
    compile_typst_math_svg_cached(latex, font_size_pt, hex_color, false)
}

fn compile_typst_math_svg_cached(
    latex: &str,
    font_size_pt: f32,
    hex_color: &str,
    display: bool,
) -> Option<RenderedMathSvg> {
    let bold = is_math_bold();
    let safe_color = sanitize_hex_color(hex_color);
    let key: SvgCacheKey = (
        display,
        bold,
        latex.to_string(),
        (font_size_pt * 10.0).round() as u16,
        safe_color.clone(),
    );
    let cache = SVG_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return hit.clone();
        }
    }
    let rendered = compile_typst_math_svg_inner(latex, font_size_pt, &safe_color, display, bold);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 2048 {
            guard.clear();
        }
        guard.insert(key, rendered.clone());
    }
    rendered
}

fn compile_typst_math_svg_inner(
    latex: &str,
    font_size_pt: f32,
    hex_color: &str,
    display: bool,
    bold: bool,
) -> Option<RenderedMathSvg> {
    if latex.len() > 4096 {
        return None;
    }
    let normalized = normalize_latex(latex);
    if normalized.is_empty() {
        return None;
    }

    let typst_math = mitex::convert_math(&normalized, None).ok()?;
    if typst_math.contains('$') {
        return None;
    }
    let color = sanitize_hex_color(hex_color);
    let (margin, math_block) = if display {
        ("(x: 5pt, y: 7pt)", format!("$ {typst_math} $"))
    } else {
        ("(x: 2pt, y: 3pt)", format!("${typst_math}$"))
    };
    let weight_clause = if bold { ", weight: \"bold\"" } else { "" };
    // Prevent Typst's `layout_equation_inline` from shrinking frame height by `0.7 * leading`,
    // which otherwise clips tall fractions (`\frac{dy}{y}`) and nested superscripts (`e^{x^2}`).
    let typst_src = format!(
        "{MITEX_TYPST_PRELUDE}\n\
         #set page(width: auto, height: auto, margin: {margin}, fill: none)\n\
         #set par(leading: 0pt)\n\
         #set text(size: {font_size_pt:.1}pt, top-edge: \"bounds\", bottom-edge: \"bounds\", fill: rgb(\"{color}\"){weight_clause})\n\
         {math_block}"
    );

    let world = MathWorld::new(typst_src);
    let doc: PagedDocument = typst::compile(&world).output.ok()?;
    let page = doc.pages().first()?;

    let svg_str = typst_svg::svg(page, &SvgOptions::default());
    // Convert Typst points (1pt = 96/72 px) to exact logical pixels matching the SVG viewBox aspect ratio.
    let min_w = if display { 24.0 } else { 8.0 };
    let min_h = if display { 24.0 } else { 14.0 };
    let width = (page.frame.width().to_pt() as f32 * (96.0 / 72.0)).ceil().max(min_w);
    let height = (page.frame.height().to_pt() as f32 * (96.0 / 72.0)).ceil().max(min_h);

    Some(RenderedMathSvg {
        svg: svg_str.into_bytes(),
        width,
        height,
    })
}

/// Renders a LaTeX expression to a transparent New Computer Modern Math SVG via
/// pure-Rust Typst + MiTeX (with cached lookup and clean fallback SVG if a
/// malformed expression fails to compile).
pub fn latex_to_svg_measured(
    latex: &str,
    font_size_pt: f32,
    hex_color: &str,
) -> RenderedMathSvg {
    let safe_color = sanitize_hex_color(hex_color);
    compile_typst_math_svg_cached(latex, font_size_pt, &safe_color, true)
        .unwrap_or_else(|| fallback_svg(latex, font_size_pt, &safe_color))
}

/// Renders a LaTeX expression into standalone SVG bytes.
pub fn latex_to_svg(latex: &str, font_size_pt: f32, hex_color: &str) -> Vec<u8> {
    latex_to_svg_measured(latex, font_size_pt, hex_color).svg
}

fn fallback_svg(latex: &str, font_size: f32, color: &str) -> RenderedMathSvg {
    let text = latex_to_unicode(latex);
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let w = (text.chars().count() as f32 * font_size * 0.62 + 20.0).max(48.0);
    let h = (font_size * 1.6 + 12.0).max(28.0);
    let baseline = h * 0.68;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w:.0}" height="{h:.0}" viewBox="0 0 {w:.1} {h:.1}"><text x="10" y="{baseline:.1}" font-family="serif" font-size="{font_size:.1}" fill="{color}">{escaped}</text></svg>"#
    );
    RenderedMathSvg {
        svg: svg.into_bytes(),
        width: w,
        height: h,
    }
}

// ── Fast Unicode Math & Rich-Text Formatting ─────────────────────────────────

fn latex_symbol_to_unicode(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" | "vartheta" => "θ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "times" => "×",
        "cdot" => "·",
        "div" => "÷",
        "pm" => "±",
        "mp" => "∓",
        "approx" => "≈",
        "neq" | "ne" => "≠",
        "leq" | "le" => "≤",
        "geq" | "ge" => "≥",
        "infty" => "∞",
        "int" => "∫",
        "iint" => "∬",
        "oint" => "∮",
        "sum" => "∑",
        "prod" => "∏",
        "partial" => "∂",
        "nabla" => "∇",
        "to" | "rightarrow" => "→",
        "leftarrow" => "←",
        "Rightarrow" => "⇒",
        "leftrightarrow" => "↔",
        "circ" | "deg" | "degree" => "°",
        "angle" => "∠",
        "perp" => "⊥",
        "parallel" => "∥",
        "propto" => "∝",
        "equiv" => "≡",
        "prime" => "′",
        "vert" => "|",
        "lbrack" => "[",
        "rbrack" => "]",
        "differentialD" => "d",
        "imaginaryI" => "i",
        "sin" => "sin",
        "cos" => "cos",
        "tan" => "tan",
        "tanh" => "tanh",
        "cot" => "cot",
        "sec" => "sec",
        "csc" => "csc",
        "ln" => "ln",
        "log" => "log",
        "exp" => "exp",
        "lim" => "lim",
        "max" => "max",
        "min" => "min",
        "quad" => "  ",
        "qquad" => "    ",
        "," | ";" | ":" => " ",
        "!" => "",
        "%" => "%",
        "{" => "{",
        "}" => "}",
        "|" => "‖",
        _ => return None,
    })
}

fn to_superscript(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            '+' => '⁺',
            '-' => '⁻',
            '=' => '⁼',
            '(' => '⁽',
            ')' => '⁾',
            'a' => 'ᵃ',
            'b' => 'ᵇ',
            'c' => 'ᶜ',
            'd' => 'ᵈ',
            'e' => 'ᵉ',
            'f' => 'ᶠ',
            'g' => 'ᵍ',
            'h' => 'ʰ',
            'i' => 'ⁱ',
            'j' => 'ʲ',
            'k' => 'ᵏ',
            'l' => 'ˡ',
            'm' => 'ᵐ',
            'n' => 'ⁿ',
            'o' => 'ᵒ',
            'p' => 'ᵖ',
            'r' => 'ʳ',
            's' => 'ˢ',
            't' => 'ᵗ',
            'u' => 'ᵘ',
            'v' => 'ᵛ',
            'w' => 'ʷ',
            'x' => 'ˣ',
            'y' => 'ʸ',
            'z' => 'ᶻ',
            other => other,
        })
        .collect()
}

fn to_subscript(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '0' => '₀',
            '1' => '₁',
            '2' => '₂',
            '3' => '₃',
            '4' => '₄',
            '5' => '₅',
            '6' => '₆',
            '7' => '₇',
            '8' => '₈',
            '9' => '₉',
            '+' => '₊',
            '-' => '₋',
            '=' => '₌',
            '(' => '₍',
            ')' => '₎',
            'a' => 'ₐ',
            'e' => 'ₑ',
            'h' => 'ₕ',
            'i' => 'ᵢ',
            'j' => 'ⱼ',
            'k' => 'ₖ',
            'l' => 'ₗ',
            'm' => 'ₘ',
            'n' => 'ₙ',
            'o' | 'O' => 'ₒ',
            'p' => 'ₚ',
            'r' => 'ᵣ',
            's' => 'ₛ',
            't' => 'ₜ',
            'u' => 'ᵤ',
            'v' => 'ᵥ',
            'x' => 'ₓ',
            other => other,
        })
        .collect()
}

fn has_unicode_subscript(c: char) -> bool {
    matches!(
        c,
        '0'..='9'
            | '+'
            | '-'
            | '='
            | '('
            | ')'
            | 'a'
            | 'e'
            | 'h'
            | 'i'
            | 'j'
            | 'k'
            | 'l'
            | 'm'
            | 'n'
            | 'o'
            | 'p'
            | 'r'
            | 's'
            | 't'
            | 'u'
            | 'v'
            | 'x'
    )
}

#[derive(Debug, Clone)]
enum Node {
    Text(String),
    Seq(Vec<Node>),
    Frac(Box<Node>, Box<Node>),
    Sqrt(Box<Node>),
    Script {
        base: Box<Node>,
        sup: Option<Box<Node>>,
        sub: Option<Box<Node>>,
    },
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(src: &str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next_char(&mut self) -> Option<char> {
        let ch = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        Some(ch)
    }

    fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
    }

    fn parse_seq(&mut self, stop_at_brace: bool) -> Node {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if stop_at_brace && ch == '}' {
                self.pos += 1;
                break;
            }
            if let Some(node) = self.parse_atom_with_scripts() {
                items.push(node);
            }
        }
        if items.len() == 1 {
            if let Some(only) = items.pop() {
                return only;
            }
        }
        Node::Seq(items)
    }

    fn parse_group_or_single(&mut self) -> Node {
        self.skip_spaces();
        if self.peek() == Some('{') {
            self.pos += 1;
            return self.parse_seq(true);
        }
        self.parse_atom().unwrap_or_else(|| Node::Text(String::new()))
    }

    fn parse_atom_with_scripts(&mut self) -> Option<Node> {
        let mut base = if matches!(self.peek(), Some('^' | '_')) {
            Node::Text(String::new())
        } else {
            self.parse_atom()?
        };
        let mut sup: Option<Box<Node>> = None;
        let mut sub: Option<Box<Node>> = None;

        loop {
            let saved = self.pos;
            self.skip_spaces();
            match self.peek() {
                Some('^') => {
                    self.pos += 1;
                    sup = Some(Box::new(self.parse_group_or_single()));
                }
                Some('_') => {
                    self.pos += 1;
                    sub = Some(Box::new(self.parse_group_or_single()));
                }
                _ => {
                    self.pos = saved;
                    break;
                }
            }
        }

        if sup.is_some() || sub.is_some() {
            base = Node::Script {
                base: Box::new(base),
                sup,
                sub,
            };
        }
        Some(base)
    }

    fn parse_atom(&mut self) -> Option<Node> {
        let ch = self.next_char()?;
        match ch {
            '{' => Some(self.parse_seq(true)),
            '\\' => {
                let mut cmd = String::new();
                if let Some(next) = self.peek() {
                    if next.is_ascii_alphabetic() {
                        while let Some(c) = self.peek() {
                            if c.is_ascii_alphabetic() {
                                cmd.push(c);
                                self.pos += 1;
                            } else {
                                break;
                            }
                        }
                    } else {
                        cmd.push(next);
                        self.pos += 1;
                    }
                }
                match cmd.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let num = self.parse_group_or_single();
                        let den = self.parse_group_or_single();
                        Some(Node::Frac(Box::new(num), Box::new(den)))
                    }
                    "sqrt" => {
                        self.skip_spaces();
                        if self.peek() == Some('[') {
                            while let Some(c) = self.next_char() {
                                if c == ']' {
                                    break;
                                }
                            }
                        }
                        let inner = self.parse_group_or_single();
                        Some(Node::Sqrt(Box::new(inner)))
                    }
                    "text" | "mathrm" | "mathbf" | "mathit" | "operatorname" => {
                        Some(self.parse_group_or_single())
                    }
                    "left" | "right" | "big" | "Big" | "bigg" | "Bigg" => {
                        self.skip_spaces();
                        match self.next_char() {
                            Some('.') | None => Some(Node::Text(String::new())),
                            Some('\\') => {
                                let mut delim = String::new();
                                if let Some(c) = self.peek() {
                                    if c.is_ascii_alphabetic() {
                                        while let Some(a) = self.peek() {
                                            if a.is_ascii_alphabetic() {
                                                delim.push(a);
                                                self.pos += 1;
                                            } else {
                                                break;
                                            }
                                        }
                                        let resolved = latex_symbol_to_unicode(&delim)
                                            .unwrap_or(&delim)
                                            .to_string();
                                        return Some(Node::Text(resolved));
                                    } else {
                                        delim.push(c);
                                        self.pos += 1;
                                    }
                                }
                                Some(Node::Text(delim))
                            }
                            Some(d) => Some(Node::Text(d.to_string())),
                        }
                    }
                    "\\" => Some(Node::Text(" ; ".into())),
                    other => {
                        if let Some(sym) = latex_symbol_to_unicode(other) {
                            Some(Node::Text(sym.to_string()))
                        } else {
                            Some(Node::Text(other.to_string()))
                        }
                    }
                }
            }
            '^' => {
                let sup = self.parse_group_or_single();
                Some(Node::Script {
                    base: Box::new(Node::Text(String::new())),
                    sup: Some(Box::new(sup)),
                    sub: None,
                })
            }
            '_' => {
                let sub = self.parse_group_or_single();
                Some(Node::Script {
                    base: Box::new(Node::Text(String::new())),
                    sup: None,
                    sub: Some(Box::new(sub)),
                })
            }
            other => Some(Node::Text(other.to_string())),
        }
    }
}

fn node_to_unicode(node: &Node) -> String {
    match node {
        Node::Text(s) => s.clone(),
        Node::Seq(items) => items.iter().map(node_to_unicode).collect(),
        Node::Frac(a, b) => {
            let na = node_to_unicode(a).trim().to_string();
            let nb = node_to_unicode(b).trim().to_string();
            let lhs = if na.len() > 2 && !na.starts_with('(') {
                format!("({na})")
            } else {
                na
            };
            let rhs = if nb.len() > 2 && !nb.starts_with('(') {
                format!("({nb})")
            } else {
                nb
            };
            format!("{lhs}/{rhs}")
        }
        Node::Sqrt(inner) => format!("√({})", node_to_unicode(inner).trim()),
        Node::Script { base, sup, sub } => {
            let mut out = node_to_unicode(base);
            if let Some(sb) = sub {
                out.push_str(&to_subscript(&node_to_unicode(sb)));
            }
            if let Some(sp) = sup {
                out.push_str(&to_superscript(&node_to_unicode(sp)));
            }
            out
        }
    }
}

/// Returns `true` when an inline LaTeX expression requires 2D structural typesetting
/// (fractions, roots, integrals, sums, matrices, overlines, vectors, etc.) via Typst SVG.
/// Simple 1D linear expressions (e.g. `1.1\text{ eV}`, `_2`, `SiO_2`, `5.57\times10^{-13}`,
/// `\lambda = hc/E`, `50\ \Omega`) return `false` so they render natively inside `StyledText`
/// with exact baseline alignment, zero awkward horizontal gaps, and natural line wrapping.
pub fn needs_structural_math_svg(latex: &str) -> bool {
    let norm = normalize_latex(latex);
    if norm.is_empty() {
        return false;
    }
    const STRUCTURAL_TOKENS: &[&str] = &[
        r"\frac",
        r"\sqrt",
        r"\int",
        r"\iint",
        r"\iiint",
        r"\oint",
        r"\sum",
        r"\prod",
        r"\lim",
        r"\binom",
        r"\choose",
        r"\over",
        r"\overline",
        r"\underline",
        r"\overbrace",
        r"\underbrace",
        r"\overset",
        r"\underset",
        r"\stackrel",
        r"\vec",
        r"\hat",
        r"\bar",
        r"\dot",
        r"\ddot",
        r"\begin",
        r"\matrix",
        r"\pmatrix",
        r"\bmatrix",
        r"\cases",
        r"\\",
    ];
    if STRUCTURAL_TOKENS.iter().any(|tok| norm.contains(tok)) {
        return true;
    }
    // Check if any subscript/superscript contains complex multi-token expressions or nested scripts
    let bytes = norm.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if (b == b'_' || b == b'^') && idx + 1 < bytes.len() && bytes[idx + 1] == b'{' {
            if let Some(close_rel) = norm[idx + 2..].find('}') {
                let inner = &norm[idx + 2..idx + 2 + close_rel];
                if inner.contains('\\') || inner.contains('/') || inner.contains('{') {
                    return true;
                }
            }
        }
    }
    false
}

/// Formats a standalone LaTeX math string into clean Unicode math text.
pub fn latex_to_unicode(latex: &str) -> String {
    let normalized = normalize_latex(latex);
    if normalized.is_empty() {
        return String::new();
    }
    let mut parser = Parser::new(&normalized);
    let ast = parser.parse_seq(false);
    node_to_unicode(&ast)
}

/// Cleans plain engineering note shorthands (`sqrt(...)`, `@Low Frequency`,
/// chained subscripts like `f_M_H_z` / `r_i_n` / `X_C_T` / `V_B_E`, and inline
/// superscript/subscript notation like `10^{-8}`, `10^-12`, `e^-3t`, `m^2`, `R_2`)
/// into crisp Unicode without mangling normal `snake_case` words or emails.
fn format_inline_scripts(input: &str) -> String {
    // 1. Pre-pass for plain-text `sqrt(...)` -> `√(...)` and leading `@Word` -> `At Word`
    let mut pre = String::with_capacity(input.len());
    let src_chars: Vec<char> = input.chars().collect();
    let sn = src_chars.len();
    let mut k = 0;
    while k < sn {
        // `sqrt(` when not preceded by an ASCII letter
        if k + 5 <= sn
            && src_chars[k] == 's'
            && src_chars[k + 1] == 'q'
            && src_chars[k + 2] == 'r'
            && src_chars[k + 3] == 't'
            && src_chars[k + 4] == '('
            && (k == 0 || !src_chars[k - 1].is_ascii_alphabetic())
        {
            pre.push('√');
            pre.push('(');
            k += 5;
            continue;
        }
        // `@Low Frequency` / `@High Frequency` at line start or after whitespace (not emails)
        if src_chars[k] == '@'
            && k + 1 < sn
            && src_chars[k + 1].is_ascii_alphabetic()
            && (k == 0 || src_chars[k - 1].is_whitespace())
        {
            pre.push_str("At ");
            k += 1;
            continue;
        }
        pre.push(src_chars[k]);
        k += 1;
    }

    let chars: Vec<char> = pre.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(pre.len());
    let mut i = 0;

    let is_script_base = |ch: char| {
        ch.is_alphanumeric()
            || matches!(
                ch,
                ')' | ']' | '∫' | '∑' | '∏' | '₀'..='₉' | 'ₐ'..='ₜ' | '⁰'..='⁹'
            )
    };

    while i < n {
        // Chained single-character subscripts on a single-letter/Greek variable:
        // e.g. `f_M_H_z` -> `f_MHz`, `r_i_n` -> `rᵢₙ`, `X_C_T` -> `X_CT`,
        // `X_C_1` -> `X_C₁`, `V_B_E` -> `V_BE`.
        if chars[i] == '_'
            && i > 0
            && chars[i - 1].is_alphabetic()
            && (i == 1 || !chars[i - 2].is_alphanumeric())
            && i + 3 < n
            && chars[i + 1].is_ascii_alphanumeric()
            && chars[i + 2] == '_'
            && chars[i + 3].is_ascii_alphanumeric()
        {
            let mut j = i;
            let mut parts = Vec::new();
            while j + 1 < n && chars[j] == '_' && chars[j + 1].is_ascii_alphanumeric() {
                // Only consume single-character segments in the chain
                if j + 2 < n && chars[j + 2].is_ascii_alphanumeric() {
                    break;
                }
                parts.push(chars[j + 1]);
                j += 2;
            }
            if parts.len() >= 2 {
                let all_sub = parts.iter().all(|&c| has_unicode_subscript(c));
                if all_sub {
                    let joined: String = parts.into_iter().collect();
                    out.push_str(&to_subscript(&joined));
                } else {
                    out.push('_');
                    for ch in parts {
                        if ch.is_ascii_digit() {
                            out.push_str(&to_subscript(&ch.to_string()));
                        } else {
                            out.push(ch);
                        }
                    }
                }
                i = j;
                continue;
            }
        }

        if (chars[i] == '^' || chars[i] == '_') && i > 0 && i + 1 < n {
            let is_sup = chars[i] == '^';
            let prev = out.chars().last().unwrap_or(chars[i - 1]);
            if is_script_base(prev) {
                if chars[i + 1] == '{' {
                    if let Some(rel_end) = chars[i + 2..].iter().position(|&c| c == '}') {
                        let inner: String = chars[i + 2..i + 2 + rel_end].iter().collect();
                        out.push_str(&if is_sup {
                            to_superscript(&inner)
                        } else {
                            to_subscript(&inner)
                        });
                        i = i + 2 + rel_end + 1;
                        continue;
                    }
                } else if chars[i + 1] == '(' {
                    // Parenthesized superscript/subscript: `e^(v - u)`, `10^(-12)`, `f_(n + 1)`
                    if let Some(rel_end) = chars[i + 2..].iter().position(|&c| c == ')') {
                        if rel_end > 0 && rel_end <= 24 {
                            let inner: String = chars[i + 2..i + 2 + rel_end].iter().collect();
                            out.push_str(&if is_sup {
                                to_superscript(&inner)
                            } else {
                                to_subscript(&inner)
                            });
                            i = i + 2 + rel_end + 1;
                            continue;
                        }
                    }
                } else if is_sup {
                    // Unbraced superscript: `10^-12`, `e^-3t`, `e^-as`, `e^-2(t-3)`, `m^2`, `∫_a^b`
                    let mut j = i + 1;
                    if j < n && matches!(chars[j], '-' | '+') {
                        j += 1;
                    }
                    let body_start = j;
                    while j < n
                        && (chars[j].is_ascii_digit()
                            || (chars[j].is_ascii_lowercase() && j - body_start < 2))
                    {
                        j += 1;
                    }
                    // Optional short parenthesized factor like `(t-3)` after `^-2`
                    if j > body_start && j < n && chars[j] == '(' {
                        if let Some(close) = chars[j + 1..].iter().position(|&c| c == ')') {
                            if close <= 8 {
                                j = j + 1 + close + 1;
                            }
                        }
                    }
                    if j > body_start {
                        let inner: String = chars[i + 1..j].iter().collect();
                        out.push_str(&to_superscript(&inner));
                        i = j;
                        continue;
                    }
                } else {
                    // Unbraced subscript: `R_1`, `T_2`, `ε_0`, `∫_a` (avoid snake_case words)
                    let next = chars[i + 1];
                    let after_is_word = i + 2 < n && chars[i + 2].is_ascii_alphabetic();
                    if next.is_ascii_digit()
                        || (!after_is_word
                            && matches!(
                                next,
                                'a' | 'e' | 'h' | 'i' | 'j' | 'k' | 'l' | 'm' | 'n' | 'o' | 'p'
                                    | 'r' | 's' | 't' | 'u' | 'v' | 'x'
                            ))
                    {
                        let mut j = i + 1;
                        if next.is_ascii_digit() {
                            while j < n && chars[j].is_ascii_digit() {
                                j += 1;
                            }
                        } else {
                            j += 1;
                        }
                        let s: String = chars[i + 1..j].iter().collect();
                        out.push_str(&to_subscript(&s));
                        i = j;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

/// Converts text containing inline `$...$` / `$$...$$` LaTeX, bare LaTeX commands
/// (e.g. `\int\frac{2u²}{u²+1}du`), `10^{-8}`/`R_2` scripts, and Markdown bold/italic
/// markers into clean readable plain text while protecting currency values like `$500,000`.
pub fn format_rich_text(input: &str) -> String {
    // Fast path: standalone bare-LaTeX math expression (no prose words, no `$`)
    if is_pure_math(input) {
        return latex_to_unicode(input);
    }

    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut i = 0;

    while i < n {
        // Escaped dollar `\$` -> literal `$`
        if chars[i] == '\\' && i + 1 < n && chars[i + 1] == '$' {
            out.push('$');
            i += 2;
            continue;
        }
        if chars[i] == '$' {
            let is_display = i + 1 < n && chars[i + 1] == '$';
            let delim_len = if is_display { 2 } else { 1 };
            let start = i + delim_len;
            let mut end = None;
            let mut j = start;
            while j < n {
                if !is_display && chars[j] == '\n' {
                    break;
                }
                if chars[j] == '$' && (!is_display || (j + 1 < n && chars[j + 1] == '$')) {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(e) = end {
                let raw_math: String = chars[start..e].iter().collect();
                // Protect currency like "$500,000, but the cost was $150,000"
                let looks_like_currency = !is_display && looks_like_currency_span(&raw_math);
                if !looks_like_currency {
                    out.push_str(&latex_to_unicode(&raw_math));
                    i = e + delim_len;
                    continue;
                }
            }
        }
        // Bare inline LaTeX command inside prose (e.g. `\frac{a}{b}`, `\int`, `\sqrt{x}`, `\alpha`)
        if chars[i] == '\\' && i + 1 < n && chars[i + 1].is_ascii_alphabetic() {
            let cmd_start = i;
            let mut j = i + 1;
            while j < n && chars[j].is_ascii_alphabetic() {
                j += 1;
            }
            let cmd: String = chars[cmd_start..j].iter().collect();
            if LATEX_COMMANDS.contains(&cmd.as_str()) {
                // Consume chained LaTeX math tokens (`{...}`, `[...]`, `^...`, `_...`, or adjacent `\cmd`)
                let mut end = j;
                loop {
                    while end < n && matches!(chars[end], '{' | '[' | '^' | '_') {
                        if chars[end] == '{' || chars[end] == '[' {
                            let open = chars[end];
                            let close = if open == '{' { '}' } else { ']' };
                            let mut depth = 0usize;
                            while end < n {
                                if chars[end] == open {
                                    depth += 1;
                                } else if chars[end] == close {
                                    depth = depth.saturating_sub(1);
                                    if depth == 0 {
                                        end += 1;
                                        break;
                                    }
                                }
                                end += 1;
                            }
                        } else {
                            end += 1;
                            if end < n && chars[end] == '{' {
                                continue;
                            }
                            if end < n {
                                end += 1;
                            }
                        }
                    }
                    if end < n && chars[end] == '\\' && end + 1 < n && chars[end + 1].is_ascii_alphabetic() {
                        end += 1;
                        while end < n && chars[end].is_ascii_alphabetic() {
                            end += 1;
                        }
                        continue;
                    }
                    break;
                }
                let snippet: String = chars[cmd_start..end].iter().collect();
                out.push_str(&latex_to_unicode(&snippet));
                i = end;
                continue;
            }
        }
        if chars[i] == '*' && i + 1 < n && chars[i + 1] == '*' {
            i += 2;
            continue;
        }
        if chars[i] == '*' && i + 1 < n && !chars[i + 1].is_whitespace() {
            // Strip single *italic* markers cleanly if matched on this line
            if let Some(rel) = chars[i + 1..].iter().position(|&c| c == '*' || c == '\n') {
                if chars[i + 1 + rel] == '*' && rel > 0 {
                    let inner: String = chars[i + 1..i + 1 + rel].iter().collect();
                    out.push_str(&inner);
                    i = i + 1 + rel + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    format_inline_scripts(&out)
}

/// Parses inline markdown (`**bold**`, `*italic*`, `__underline__`, `` `code` ``)
/// and inline/display math (`$...$`, `$$...$$`, `\(...\)`, `\[...\]`) into styled spans
/// for crisp rendering in GPUI text elements while protecting currency values like `$500,000`.
pub fn parse_rich_spans(input: &str) -> Vec<RichSpan> {
    let mut spans = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let mut buf = String::new();

    let flush_plain = |buf: &mut String, spans: &mut Vec<RichSpan>| {
        if !buf.is_empty() {
            spans.push(RichSpan::Plain(format_inline_scripts(buf)));
            buf.clear();
        }
    };

    while i < n {
        // Escaped dollar `\$` -> literal `$`
        if chars[i] == '\\' && i + 1 < n && chars[i + 1] == '$' {
            buf.push('$');
            i += 2;
            continue;
        }

        // LaTeX \(...\) or \[...\] delimiters
        if chars[i] == '\\' && i + 1 < n && (chars[i + 1] == '(' || chars[i + 1] == '[') {
            let is_display = chars[i + 1] == '[';
            let close = if is_display { ']' } else { ')' };
            let start = i + 2;
            let mut j = start;
            let mut end = None;
            while j + 1 < n {
                if chars[j] == '\\' && chars[j + 1] == close {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(e) = end {
                let raw: String = chars[start..e].iter().collect();
                if !raw.trim().is_empty() {
                    flush_plain(&mut buf, &mut spans);
                    if is_display {
                        spans.push(RichSpan::DisplayMath(raw.trim().to_string()));
                    } else {
                        spans.push(RichSpan::InlineMath(raw.trim().to_string()));
                    }
                    i = e + 2;
                    continue;
                }
            }
        }

        // Inline $...$ or Display $$...$$ math (protecting currency like "$500,000 ... $150,000")
        if chars[i] == '$' {
            let is_display = i + 1 < n && chars[i + 1] == '$';
            let d = if is_display { 2 } else { 1 };
            let start = i + d;
            let mut j = start;
            let mut end = None;
            while j < n {
                if !is_display && chars[j] == '\n' {
                    break;
                }
                if chars[j] == '$' && (!is_display || (j + 1 < n && chars[j + 1] == '$')) {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(e) = end {
                let raw: String = chars[start..e].iter().collect();
                let looks_like_currency = !is_display && looks_like_currency_span(&raw);
                if !looks_like_currency && !raw.trim().is_empty() {
                    flush_plain(&mut buf, &mut spans);
                    if is_display {
                        spans.push(RichSpan::DisplayMath(raw.trim().to_string()));
                    } else {
                        spans.push(RichSpan::InlineMath(raw.trim().to_string()));
                    }
                    i = e + d;
                    continue;
                }
            }
        }

        // __underline__
        if chars[i] == '_' && i + 1 < n && chars[i + 1] == '_' {
            let start = i + 2;
            let mut j = start;
            let mut end = None;
            while j + 1 < n {
                if chars[j] == '\n' {
                    break;
                }
                if chars[j] == '_' && chars[j + 1] == '_' {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(e) = end {
                if e > start {
                    flush_plain(&mut buf, &mut spans);
                    let inner: String = chars[start..e].iter().collect();
                    spans.push(RichSpan::Underline(format_inline_scripts(&inner)));
                    i = e + 2;
                    continue;
                }
            }
        }

        // **bold** (strip stray unmatched ** cleanly if it spans across lines)
        if chars[i] == '*' && i + 1 < n && chars[i + 1] == '*' {
            let start = i + 2;
            let mut j = start;
            let mut end = None;
            while j + 1 < n {
                if chars[j] == '*' && chars[j + 1] == '*' {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            if let Some(e) = end {
                flush_plain(&mut buf, &mut spans);
                let inner: String = chars[start..e].iter().collect();
                if inner.contains('$') || inner.contains(r"\(") || inner.contains(r"\[") {
                    for sub in parse_rich_spans(&inner) {
                        match sub {
                            RichSpan::Plain(s) => spans.push(RichSpan::Bold(s)),
                            other => spans.push(other),
                        }
                    }
                } else {
                    spans.push(RichSpan::Bold(format_inline_scripts(&inner)));
                }
                i = e + 2;
                continue;
            } else {
                // Unmatched `**` on this line — drop the marker instead of leaking raw asterisks
                i += 2;
                continue;
            }
        }

        // *italic* (single-asterisk emphasis like *Copper* or *Bind-Energy $5.57\times10^{-13}$*)
        if chars[i] == '*' && i + 1 < n && !chars[i + 1].is_whitespace() {
            if let Some(rel) = chars[i + 1..].iter().position(|&c| c == '*' || c == '\n') {
                if chars[i + 1 + rel] == '*' && rel > 0 {
                    flush_plain(&mut buf, &mut spans);
                    let inner: String = chars[i + 1..i + 1 + rel].iter().collect();
                    if inner.contains('$') || inner.contains(r"\(") || inner.contains(r"\[") {
                        for sub in parse_rich_spans(&inner) {
                            match sub {
                                RichSpan::Plain(s) => spans.push(RichSpan::Italic(s)),
                                other => spans.push(other),
                            }
                        }
                    } else {
                        spans.push(RichSpan::Italic(format_inline_scripts(&inner)));
                    }
                    i = i + 1 + rel + 1;
                    continue;
                }
            }
        }

        // `code`
        if chars[i] == '`' {
            if let Some(rel) = chars[i + 1..].iter().position(|&c| c == '`' || c == '\n') {
                if chars[i + 1 + rel] == '`' && rel > 0 {
                    flush_plain(&mut buf, &mut spans);
                    let inner: String = chars[i + 1..i + 1 + rel].iter().collect();
                    spans.push(RichSpan::Code(inner));
                    i = i + 1 + rel + 1;
                    continue;
                }
            }
        }

        buf.push(chars[i]);
        i += 1;
    }

    flush_plain(&mut buf, &mut spans);
    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_real_ece_formulas_via_typst_and_mitex() {
    let samples = [
            r"R=\rho\frac{L}{A}",
            r"R_2=R_1\left\lbrack1+\alpha\left(T_2-T_1\right)\right\rbrack",
            r"e_{in}=N\frac{d\phi}{\differentialD t}=L\frac{dI}{\differentialD t}",
            r#"C=\frac{\pi\char"0190 }{\ln\left(\frac{2S}{d}\right)}"#,
            r"Z_{\imaginaryI n}=Z_{o}\left\lbrack\frac{Z_{L}+jZ_{o}\tan\left(\beta l\right)}{Z_{o}+jZ_{L}\tan\left(\beta l\right)}\right\rbrack",
            r"M=k\sqrt{L_1L_2}",
            r"W=VIt;\text{ }W=QV",
            r"SWR=\frac{1+\vert\Gamma\vert}{1-\vert\Gamma\vert}\text{   ;   }\vert\Gamma\vert=\frac{SWR-1}{SWR+1}",
        ];
        for formula in samples {
            let norm = normalize_latex(formula);
            let conv = mitex::convert_math(&norm, None);
            let rendered = compile_typst_math_svg(formula, 24.0, "#EEF2F5");
            if rendered.is_none() {
                let typst_math = conv.clone().unwrap_or_default();
                let typst_src = format!(
                    "{MITEX_TYPST_PRELUDE}\n#set page(width: auto, height: auto, margin: 4pt, fill: none)\n#set text(size: 24.0pt, fill: rgb(\"#EEF2F5\"))\n$ {typst_math} $"
                );
                let world = MathWorld::new(typst_src);
                let res: typst::diag::Warned<typst::diag::SourceResult<PagedDocument>> = typst::compile(&world);
                panic!("Typst failed on {formula}\n  mitex => {typst_math}\n  err => {:?}", res.output.err());
            }
            let rendered = rendered.unwrap();
            let svg = String::from_utf8(rendered.svg).unwrap();
            assert!(svg.contains("<svg"), "missing <svg> for {formula}");
            assert!(rendered.width > 10.0 && rendered.height > 10.0);
        }
    }

    #[test]
    fn formats_rich_text_and_notes_cleanly() {
        let rich = format_rich_text(
            r"*Copper* = 1.7x10^{-8} ohm-meter, ε_0 = 8.854x10^-12, ∫_a^b f(x) dx, e^-3t cos(4t), R_2 = final_temp (m^2)",
        );
        assert!(rich.contains("Copper = 1.7x10⁻⁸"));
        assert!(rich.contains("ε₀ = 8.854x10⁻¹²"));
        assert!(rich.contains("∫ₐᵇ"));
        assert!(rich.contains("e⁻³ᵗ"));
        assert!(rich.contains("R₂"));
        assert!(rich.contains("final_temp"));
        assert!(rich.contains("m²"));
        assert!(!rich.contains('*'));

        let spans = parse_rich_spans("**Note: spans across line without closing");
        assert!(matches!(spans.first(), Some(RichSpan::Plain(s)) if !s.contains('*')));

        let u = latex_to_unicode(r"R_2=R_1\left\lbrack1+\alpha\left(T_2-T_1\right)\right\rbrack");
        assert!(u.contains("R₂=R₁[1+α(T₂-T₁)]"));

        // Real formula variable notes cleanup: chained subscripts, sqrt(), @Low Frequency, standalone $^{8}$
        let notes = format_rich_text(
            "r_i_n = radius (inches)\nf_M_H_z = frequency (megahertz)\nX_C_T = X_C_1 + X_C_2\nV_B_E = 0.7 V\n@Low Frequency (Lossy)\nZ_o = sqrt(R/G)\nc = 3x10$^{8}$ m/s\nemail@test.com",
        );
        assert!(notes.contains("rᵢₙ = radius"), "got: {notes}");
        assert!(notes.contains("f_MHz = frequency"), "got: {notes}");
        assert!(notes.contains("X_CT = X_C₁ + X_C₂"), "got: {notes}");
        assert!(notes.contains("V_BE = 0.7 V"), "got: {notes}");
        assert!(notes.contains("At Low Frequency (Lossy)"), "got: {notes}");
        assert!(notes.contains("Zₒ = √(R/G)"), "got: {notes}");
        assert!(notes.contains("3x10⁸ m/s"), "got: {notes}");
        assert!(notes.contains("email@test.com"), "got: {notes}");

        // Screenshot 0 bare-LaTeX MCQ choice & currency protection
        let bare_choice = r"\int\frac{2u²}{u²+1}du";
        assert!(is_pure_math(bare_choice));
        let rendered_svg = compile_typst_math_svg(bare_choice, 16.0, "#E8E8E8");
        assert!(rendered_svg.is_some(), "Typst should compile bare LaTeX choice with unicode scripts");
        let fallback_choice = format_rich_text(bare_choice);
        assert!(!fallback_choice.contains(r"\frac"), "got: {fallback_choice}");
        assert!(fallback_choice.contains('∫'), "got: {fallback_choice}");

        let prose_bare = r"Evaluate \frac{a}{b} for $500,000 and $150,000";
        let prose_out = format_rich_text(prose_bare);
        assert!(prose_out.contains("a/b"), "got: {prose_out}");
        assert!(prose_out.contains("$500,000"), "got: {prose_out}");
        assert!(prose_out.contains("$150,000"), "got: {prose_out}");
    }

    #[test]
    fn ai_math_parses_digit_prefixed_latex_bold_math_and_multiline_display() {
        // Digit-prefixed LaTeX equations must NOT be misclassified as currency
        for expr in [r"$2\pi f$", r"$50\ \Omega$", r"$10\text{ kHz}$", r"$1/\sqrt{LC}$"] {
            let spans = parse_rich_spans(&format!("Use {expr} here."));
            assert!(
                spans.iter().any(|s| matches!(s, RichSpan::InlineMath(_))),
                "expected InlineMath for {expr}, got: {spans:?}"
            );
        }
        // Genuine currency stays plain text
        let currency = parse_rich_spans("Budget is $500,000, but actual cost was $150,000.");
        assert!(
            !currency.iter().any(|s| matches!(s, RichSpan::InlineMath(_))),
            "currency should not parse as InlineMath: {currency:?}"
        );

        // Math inside **bold** still parses as InlineMath
        let bold_math = parse_rich_spans(r"**Key Formula: $Z_0 = 50\ \Omega$**");
        assert!(
            bold_math.iter().any(|s| matches!(s, RichSpan::InlineMath(_))),
            "expected InlineMath inside bold, got: {bold_math:?}"
        );

        // Multiline $$...$$ and \[...\] blocks are extracted intact before line splitting
        let multi = "Explanation:\n$$\nZ_0 = \\sqrt{\\frac{R+j\\omega L}{G+j\\omega C}}\n$$\nDone.";
        let blocks = split_rich_blocks(multi);
        assert!(
            blocks.iter().any(|b| matches!(b, RichBlock::DisplayMath(tex) if tex.contains(r"\sqrt"))),
            "expected DisplayMath block, got: {blocks:?}"
        );
    }

    #[test]
    fn equation_editor_katex_latex_templates_compile_to_typst_svg() {
        let templates = [
            // Basic
            r"\frac{a}{b}",
            r"\sqrt{x}",
            r"\sqrt[n]{x}",
            r"x_{i}^{n} \pm y \mp z \cdot a \times b \div c",
            r"\left( x \right) + \left[ y \right] + \left\{ z \right\} + \left| x \right| + \left\| v \right\|",
            r"\lfloor x \rfloor + \lceil x \rceil + 90^{\circ}",
            // Relations & Sets
            r"a = b \neq c \approx d \equiv e \propto f",
            r"a \leq b \geq c \ll d \gg e",
            r"x \in A \notin B \subset C \subseteq D \cup E \cap F = \emptyset",
            r"\forall x \in \mathbb{R}, \exists y \in \mathbb{C} \therefore p \because q \Rightarrow r \Leftrightarrow s",
            // Calculus
            r"\int f(x)\,dx + \int_{a}^{b} f(x)\,dx",
            r"\iint_{D} f(x,y)\,dA + \iiint_{V} f\,dV",
            r"\oint_{C} \vec{F}\cdot d\vec{r}",
            r"\frac{d}{dx} + \frac{d^{2}}{dx^{2}} + \frac{\partial}{\partial x}",
            r"\sum_{i=1}^{n} i + \prod_{i=1}^{n} i",
            r"\lim_{x \to 0} \frac{\sin(x)}{x} = \lim_{x \to \infty} \left(1 + \frac{1}{x}\right)^{x}",
            r"\nabla \cdot \vec{E} = \frac{\rho}{\varepsilon_{0}}",
            r"\mathcal{L}\{f(t)\} + \mathcal{F}\{f(t)\}",
            // Trig & Log
            r"\sin(x) + \cos(x) + \tan(x) + \cot(x) + \sec(x) + \csc(x)",
            r"\arcsin(x) + \arccos(x) + \arctan(x)",
            r"\sinh(x) + \cosh(x) + \tanh(x)",
            r"\log(x) + \log_{10}(x) + \log_{2}(x) + \ln(x) + \exp(x) + e^{x} + 10^{x}",
            // Matrices, Cases, Aligned, Accents, Binom
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
            r"\begin{bmatrix} a & b \\ c & d \end{bmatrix}",
            r"\begin{vmatrix} a & b \\ c & d \end{vmatrix}",
            r"\begin{pmatrix} a & b & c \\ d & e & f \\ g & h & i \end{pmatrix}",
            r"\begin{cases} x, & x \ge 0 \\ -x, & x < 0 \end{cases}",
            r"\begin{aligned} y &= mx + b \\ m &= \frac{\Delta y}{\Delta x} \end{aligned}",
            r"\binom{n}{k} + \vec{v} + \hat{a} + \overline{x} + \dot{x} + \ddot{x}",
            // ECE & Units
            r"Z_{0} = 50\ \Omega \angle 45^{\circ}, f_{c} = \frac{1}{2\pi\sqrt{LC}}",
            r"V_{\text{rms}} = I_{\text{rms}} \cdot j\omega L, \mu_{0}\varepsilon_{0}, R_1 \parallel R_2 \perp \Phi \Gamma",
            r"10\text{ dB} + 50\text{ Hz} + 10\text{ kHz} + 2.4\text{ MHz} + 5\text{ mA} + 10\text{ }\mu\text{F}",
            // Full Greek
            r"\alpha\beta\gamma\delta\varepsilon\zeta\eta\theta\iota\kappa\lambda\mu\nu\xi\pi\rho\sigma\tau\upsilon\phi\chi\psi\omega",
            r"\Gamma\Delta\Theta\Lambda\Xi\Pi\Sigma\Phi\Psi\Omega",
        ];

        let mut failures = Vec::new();
        for expr in templates {
            if compile_typst_math_svg(expr, 16.0, "#00FF41").is_none() {
                let normalized = normalize_latex(expr);
                let mitex_res = mitex::convert_math(&normalized, None);
                let typst_err = mitex_res.as_ref().ok().map(|tm| {
                    let src = format!(
                        "{MITEX_TYPST_PRELUDE}\n#set page(width: auto, height: auto, margin: 6pt, fill: none)\n#set text(size: 16.0pt, fill: rgb(\"#00FF41\"))\n$ {tm} $"
                    );
                    let world = MathWorld::new(src);
                    typst::compile::<PagedDocument>(&world).output.err()
                });
                failures.push(format!("{expr}\n  mitex={mitex_res:?}\n  typst_err={typst_err:?}"));
            }
        }
        assert!(
            failures.is_empty(),
            "Equation editor templates failed to compile:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn ai_inline_math_and_orphan_scripts_render_cleanly() {
        // Orphan subscript like `SiO$_2$` must convert to `₂` without leaking `_2`
        assert_eq!(latex_to_unicode("_2"), "₂");
        assert_eq!(latex_to_unicode("^{2+}"), "²⁺");
        assert_eq!(latex_to_unicode(r"1.1\text{ eV}"), "1.1 eV");
        assert_eq!(latex_to_unicode(r"SiO_2"), "SiO₂");

        // Simple 1D inline math stays inline in StyledText; 2D constructs use Typst SVG
        assert!(!needs_structural_math_svg("_2"));
        assert!(!needs_structural_math_svg(r"1.1\text{ eV}"));
        assert!(!needs_structural_math_svg(r"5.57\times10^{-13}"));
        assert!(needs_structural_math_svg(r"\frac{R_1 R_2}{R_1 + R_2}"));
        assert!(needs_structural_math_svg(r"\sqrt{L_1 L_2}"));
        assert!(needs_structural_math_svg(r"\int_0^1 x\,dx"));

        // Italic span containing inline math should split math cleanly instead of leaking `$`
        let spans = parse_rich_spans(r"*Bind-Energy -> $5.57\times10^{-13}$ m.*");
        assert!(spans.iter().any(|s| matches!(s, RichSpan::InlineMath(t) if t == r"5.57\times10^{-13}")));

        // Verify exact screenshot equations compile cleanly via Typst+MiTeX (zero fallback)
        for expr in [
            r"\frac{dy}{y} = 2x\,dx",
            r"y = C e^{x^2}",
            r"x(t) = \int_{-\infty}^{\infty} \text{rect}(f/B) e^{j 2\pi f t}\, df = B\,\text{sinc}(Bt)",
            r"u_t = a^2 u_{xx}, \quad a^2 = \frac{k}{\rho c}",
        ] {
            let inline_svg = compile_typst_inline_math_svg(expr, 11.0, "#00FF41");
            assert!(inline_svg.is_some(), "Inline Typst failed for: {expr}");
            let display_svg = compile_typst_math_svg(expr, 15.0, "#00FF41");
            assert!(display_svg.is_some(), "Display Typst failed for: {expr}");
        }
    }
}
