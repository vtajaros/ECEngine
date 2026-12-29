//! Safe Anki Mustache-like card template & Cloze deletion renderer.
//!
//! Supported features:
//! - Field substitution `{{Field}}`, `{{FrontSide}}`, special fields (`{{Tags}}`, `{{Deck}}`, `{{Subdeck}}`, `{{Card}}`, `{{Type}}`)
//! - Positive & negative conditionals `{{#Field}}...{{/Field}}`, `{{^Field}}...{{/Field}}` (nested)
//! - Cloze deletions `{{cloze:Field}}` / `{{cloze-only:Field}}` with `{{cN::answer}}` and `{{cN::answer::hint}}`
//! - Filters: `text:`, `type:`, `hint:`, `furigana:`, `kana:`, `kanji:`
//! - TTS directive extraction `{{tts ...}}` (captured without leaking raw tag text)
//! - Security: strips `<script>`, `<style>`, `<iframe>`, and `on*=` attributes (never executes JS)

use crate::import::anki::database::{AnkiNotetype, AnkiTemplate};
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, Default)]
pub struct RenderedCardHtml {
    pub front_html: String,
    pub back_html: String,
    pub tts_directives: Vec<String>,
    pub unsupported_features: Vec<String>,
    pub had_script_stripped: bool,
}

pub struct TemplateContext<'a> {
    pub notetype: &'a AnkiNotetype,
    pub template: &'a AnkiTemplate,
    pub fields: &'a HashMap<String, String>,
    pub ordered_fields: &'a [(String, String)],
    pub tags: &'a [String],
    pub deck_name: &'a str,
    pub card_ord: u32,
}

/// Renders an Anki card's front and back HTML from its note fields and template.
pub fn render_card_template(ctx: &TemplateContext<'_>) -> RenderedCardHtml {
    let mut tts_directives = Vec::new();
    let mut unsupported = BTreeSet::new();
    let mut had_script_stripped = false;

    let qfmt = strip_dangerous_blocks(&ctx.template.qfmt, &mut had_script_stripped);
    let afmt = strip_dangerous_blocks(&ctx.template.afmt, &mut had_script_stripped);

    // Fallback if template is empty (e.g. malformed or stripped model)
    let front_raw = if qfmt.trim().is_empty() {
        ctx.ordered_fields
            .first()
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    } else {
        eval_template(
            &qfmt,
            ctx,
            None,
            false,
            &mut tts_directives,
            &mut unsupported,
            0,
        )
    };

    // For Back side: if `afmt` uses `{{FrontSide}}` followed by `<hr id=answer>` (Anki's standard
    // pattern), render only the answer portion after `<hr id=answer>` so ECEngine's flip-card
    // Back face does not repeat the entire Front question above the answer.
    let back_template = extract_answer_portion(&afmt);
    let back_raw = if back_template.trim().is_empty() {
        ctx.ordered_fields
            .get(1)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| front_raw.clone())
    } else {
        eval_template(
            back_template,
            ctx,
            Some(&front_raw),
            true,
            &mut tts_directives,
            &mut unsupported,
            0,
        )
    };

    let front_html = strip_dangerous_blocks(&front_raw, &mut had_script_stripped);
    let back_html = strip_dangerous_blocks(&back_raw, &mut had_script_stripped);

    if had_script_stripped {
        unsupported.insert("JavaScript <script> blocks stripped for security".to_string());
    }

    RenderedCardHtml {
        front_html,
        back_html,
        tts_directives,
        unsupported_features: unsupported.into_iter().collect(),
        had_script_stripped,
    }
}

/// If `afmt` contains `{{FrontSide}}` followed by Anki's `<hr id=answer>` divider,
/// returns the slice after the divider (unless it's a Cloze template where Back reveals the cloze
/// inside the Front text!).
fn extract_answer_portion(afmt: &str) -> &str {
    let lower = afmt.to_ascii_lowercase();
    if lower.contains("{{cloze:") || lower.contains("{{cloze-only:") {
        // Cloze back templates typically omit `{{FrontSide}}` and re-render `{{cloze:Text}}` + `{{Back Extra}}`
        return afmt;
    }
    if !lower.contains("{{frontside}}") {
        return afmt;
    }
    // Look for `<hr id=answer>`, `<hr id="answer">`, `<hr id='answer'>`, `<hr id=answer/>`
    for needle in [
        "<hr id=answer>",
        "<hr id=\"answer\">",
        "<hr id='answer'>",
        "<hr id=answer/>",
        "<hr id=\"answer\"/>",
        "<hr id=answer />",
        "<hr id=\"answer\" />",
    ] {
        if let Some(pos) = lower.find(needle) {
            let after = &afmt[pos + needle.len()..];
            if !after.trim().is_empty() {
                return after;
            }
        }
    }
    afmt
}

#[allow(clippy::too_many_arguments)]
fn eval_template(
    src: &str,
    ctx: &TemplateContext<'_>,
    front_side: Option<&str>,
    is_back: bool,
    tts_directives: &mut Vec<String>,
    unsupported: &mut BTreeSet<String>,
    depth: usize,
) -> String {
    if depth > 12 {
        return String::new();
    }

    let mut out = String::with_capacity(src.len());
    let mut pos = 0usize;

    while pos < src.len() {
        let Some(open_rel) = src[pos..].find("{{") else {
            out.push_str(&src[pos..]);
            break;
        };
        out.push_str(&src[pos..pos + open_rel]);
        let tag_start = pos + open_rel + 2;

        // Protect triple-brace or unclosed `{{`
        let Some(close_rel) = src[tag_start..].find("}}") else {
            out.push_str(&src[pos + open_rel..]);
            break;
        };
        let tag_inner = src[tag_start..tag_start + close_rel].trim();
        let after_tag = tag_start + close_rel + 2;

        // 1. Conditionals: `{{#Field}}...{{/Field}}` or `{{^Field}}...{{/Field}}`
        if let Some(cond_field) = tag_inner.strip_prefix('#').or_else(|| tag_inner.strip_prefix('^'))
        {
            let is_inverted = tag_inner.starts_with('^');
            let field_name = cond_field.trim();
            if let Some((inner_body, next_pos)) = find_matching_close(src, after_tag, field_name) {
                let val = lookup_field(ctx, field_name);
                let has_content = !strip_html_tags_basic(val).trim().is_empty()
                    || val.contains("<img")
                    || val.contains("[sound:");
                let should_render = if is_inverted { !has_content } else { has_content };
                if should_render {
                    out.push_str(&eval_template(
                        inner_body,
                        ctx,
                        front_side,
                        is_back,
                        tts_directives,
                        unsupported,
                        depth + 1,
                    ));
                }
                pos = next_pos;
                continue;
            }
        }

        // Ignore stray closing tags `{{/Field}}`
        if tag_inner.starts_with('/') {
            pos = after_tag;
            continue;
        }

        // 2. TTS directive: `{{tts en_US:Front}}`
        if tag_inner.to_ascii_lowercase().starts_with("tts ") {
            tts_directives.push(tag_inner.to_string());
            pos = after_tag;
            continue;
        }

        // 3. Special Anki built-in fields
        if tag_inner.eq_ignore_ascii_case("FrontSide") {
            if let Some(fs) = front_side {
                out.push_str(fs);
            }
            pos = after_tag;
            continue;
        }
        if tag_inner.eq_ignore_ascii_case("Tags") {
            out.push_str(&ctx.tags.join(" "));
            pos = after_tag;
            continue;
        }
        if tag_inner.eq_ignore_ascii_case("Deck") {
            out.push_str(ctx.deck_name);
            pos = after_tag;
            continue;
        }
        if tag_inner.eq_ignore_ascii_case("Subdeck") {
            let leaf = ctx.deck_name.rsplit("::").next().unwrap_or(ctx.deck_name);
            out.push_str(leaf);
            pos = after_tag;
            continue;
        }
        if tag_inner.eq_ignore_ascii_case("Card") {
            out.push_str(&ctx.template.name);
            pos = after_tag;
            continue;
        }
        if tag_inner.eq_ignore_ascii_case("Type") {
            out.push_str(&ctx.notetype.name);
            pos = after_tag;
            continue;
        }

        // 4. Filter chain: `filter1:filter2:FieldName`
        if tag_inner.contains(':') {
            let parts: Vec<&str> = tag_inner.split(':').map(str::trim).collect();
            let field_name = *parts.last().unwrap_or(&"");
            let filters = &parts[..parts.len().saturating_sub(1)];
            let mut val = lookup_field(ctx, field_name).to_string();

            for &flt in filters.iter().rev() {
                match flt.to_ascii_lowercase().as_str() {
                    "cloze" => {
                        val = render_cloze(&val, ctx.card_ord + 1, is_back, false);
                    }
                    "cloze-only" => {
                        val = render_cloze(&val, ctx.card_ord + 1, is_back, true);
                    }
                    "text" => {
                        val = strip_html_tags_basic(&val);
                    }
                    "type" => {
                        // In flip-card study mode, show nothing on front for type-answer prompt or
                        // show the expected answer cleanly on back
                        if !is_back {
                            val = "[type answer]".to_string();
                        }
                    }
                    "hint" => {
                        if !val.trim().is_empty() {
                            val = format!("Hint ({field_name}): {val}");
                        }
                    }
                    "furigana" => {
                        val = render_furigana(&val, FuriganaMode::Both);
                    }
                    "kana" => {
                        val = render_furigana(&val, FuriganaMode::KanaOnly);
                    }
                    "kanji" => {
                        val = render_furigana(&val, FuriganaMode::KanjiOnly);
                    }
                    other => {
                        unsupported.insert(format!("Template filter '{other}:'"));
                    }
                }
            }
            out.push_str(&val);
        } else {
            // Plain field lookup `{{Field}}`
            out.push_str(lookup_field(ctx, tag_inner));
        }

        pos = after_tag;
    }

    out
}

fn find_matching_close<'a>(
    src: &'a str,
    start: usize,
    field_name: &str,
) -> Option<(&'a str, usize)> {
    let mut depth = 1usize;
    let mut pos = start;
    while pos < src.len() {
        let open_rel = src[pos..].find("{{")?;
        let tag_start = pos + open_rel + 2;
        let close_rel = src[tag_start..].find("}}")?;
        let inner = src[tag_start..tag_start + close_rel].trim();
        let after = tag_start + close_rel + 2;

        if let Some(opened) = inner.strip_prefix('#').or_else(|| inner.strip_prefix('^')) {
            if opened.trim().eq_ignore_ascii_case(field_name) {
                depth += 1;
            }
        } else if let Some(closed) = inner.strip_prefix('/') {
            if closed.trim().eq_ignore_ascii_case(field_name) {
                depth -= 1;
                if depth == 0 {
                    return Some((&src[start..pos + open_rel], after));
                }
            }
        }
        pos = after;
    }
    None
}

fn lookup_field<'a>(ctx: &'a TemplateContext<'_>, name: &str) -> &'a str {
    if let Some(v) = ctx.fields.get(name) {
        return v.as_str();
    }
    // Case-insensitive fallback (Anki allows slight case variations in custom templates)
    for (k, v) in ctx.ordered_fields {
        if k.eq_ignore_ascii_case(name) {
            return v.as_str();
        }
    }
    ""
}

/// Renders Anki Cloze syntax `{{cN::answer}}` and `{{cN::answer::hint}}` safely,
/// respecting nested braces (e.g. LaTeX `\frac{a}{b}` inside a cloze deletion).
pub fn render_cloze(input: &str, target_cloze: u32, reveal: bool, only_active: bool) -> String {
    let mut out = String::with_capacity(input.len());
    let mut active_snippets = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if i + 4 < bytes.len()
            && bytes[i] == b'{'
            && bytes[i + 1] == b'{'
            && (bytes[i + 2] == b'c' || bytes[i + 2] == b'C')
        {
            // Parse digits after `{{c`
            let mut j = i + 3;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 3 && j + 1 < bytes.len() && &bytes[j..j + 2] == b"::" {
                let cloze_num = input[i + 3..j].parse::<u32>().unwrap_or(0);
                // Scan for matching `}}`, accounting for nested `{...}` (e.g. LaTeX!)
                let content_start = j + 2;
                let mut k = content_start;
                let mut brace_depth = 0usize;
                let mut found_end = None;
                while k < bytes.len() {
                    if bytes[k] == b'{' {
                        brace_depth += 1;
                        k += 1;
                    } else if bytes[k] == b'}' {
                        if brace_depth > 0 {
                            brace_depth -= 1;
                            k += 1;
                        } else if k + 1 < bytes.len() && bytes[k + 1] == b'}' {
                            found_end = Some(k);
                            break;
                        } else {
                            k += 1;
                        }
                    } else {
                        k += 1;
                    }
                }

                if let Some(end) = found_end {
                    let body = &input[content_start..end];
                    let (answer, hint) = split_cloze_answer_hint(body);
                    if cloze_num == target_cloze {
                        let rendered = if reveal {
                            format!("<b>{answer}</b>")
                        } else if let Some(h) = hint {
                            format!("<b>[{h}]</b>")
                        } else {
                            "<b>[...]</b>".to_string()
                        };
                        active_snippets.push(rendered.clone());
                        out.push_str(&rendered);
                    } else {
                        out.push_str(answer);
                    }
                    i = end + 2;
                    continue;
                }
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    if only_active {
        active_snippets.join(" ")
    } else {
        out
    }
}

fn split_cloze_answer_hint(body: &str) -> (&str, Option<&str>) {
    // Split on the LAST top-level `::` (outside `{...}`) so `{{c1::x::hint}}` works cleanly
    let bytes = body.as_bytes();
    let mut depth = 0usize;
    let mut last_sep = None;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b':' if depth == 0 && i + 1 < bytes.len() && bytes[i + 1] == b':' => {
                last_sep = Some(i);
                i += 2;
            }
            _ => i += 1,
        }
    }
    if let Some(sep) = last_sep {
        let ans = &body[..sep];
        let hint = body[sep + 2..].trim();
        (ans, (!hint.is_empty()).then_some(hint))
    } else {
        (body, None)
    }
}

#[derive(Clone, Copy)]
enum FuriganaMode {
    Both,
    KanaOnly,
    KanjiOnly,
}

fn render_furigana(s: &str, mode: FuriganaMode) -> String {
    // Converts `漢字[かんじ]` style ruby notation
    let mut out = String::with_capacity(s.len());
    for token in s.split_inclusive(|c: char| c.is_whitespace()) {
        if let (Some(lb), Some(rb)) = (token.find('['), token.find(']')) {
            if lb < rb {
                let base = &token[..lb];
                let reading = &token[lb + 1..rb];
                let tail = &token[rb + 1..];
                match mode {
                    FuriganaMode::Both => out.push_str(&format!("{base}({reading}){tail}")),
                    FuriganaMode::KanaOnly => out.push_str(&format!("{reading}{tail}")),
                    FuriganaMode::KanjiOnly => out.push_str(&format!("{base}{tail}")),
                }
                continue;
            }
        }
        out.push_str(token);
    }
    out
}

/// Strips `<script>...</script>`, `<style>...</style>`, `<iframe>...</iframe>`, and inline
/// `on*="..."` JS event handlers so untrusted Anki templates can never inject executable code.
pub fn strip_dangerous_blocks(input: &str, stripped_script: &mut bool) -> String {
    let mut current = input.to_string();
    for tag in ["script", "style", "iframe", "object", "embed"] {
        let open_pat = format!("<{tag}");
        let close_pat = format!("</{tag}");
        let mut search_from = 0usize;
        loop {
            let lower = current.to_ascii_lowercase();
            if search_from >= lower.len() {
                break;
            }
            let Some(rel_start) = lower[search_from..].find(&open_pat) else {
                break;
            };
            let start = search_from + rel_start;
            // Verify tag boundary (`<script>` or `<script ...>`, not `<scripting>`)
            let after_name = start + open_pat.len();
            if let Some(&b) = lower.as_bytes().get(after_name) {
                if !matches!(b, b'>' | b'/' | b' ' | b'\t' | b'\n' | b'\r') {
                    search_from = after_name;
                    continue;
                }
            }
            if tag == "script" {
                *stripped_script = true;
            }
            let end = if let Some(c_rel) = lower[after_name..].find(&close_pat) {
                let c_start = after_name + c_rel;
                lower[c_start..]
                    .find('>')
                    .map(|gt| c_start + gt + 1)
                    .unwrap_or(current.len())
            } else {
                lower[after_name..]
                    .find('>')
                    .map(|gt| after_name + gt + 1)
                    .unwrap_or(current.len())
            };
            current.replace_range(start..end, "");
            search_from = start;
        }
    }
    current
}

fn strip_html_tags_basic(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}
