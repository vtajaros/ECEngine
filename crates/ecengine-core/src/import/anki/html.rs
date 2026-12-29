//! Anki HTML, Media Reference, and MathJax/LaTeX converter into ECEngine's
//! native rich-text + `$` / `$$` math format.

#[derive(Debug, Clone, Default)]
pub struct ConvertedSide {
    /// Clean rich-text / Markdown + `$...$` / `$$...$$` string ready for ECEngine's native renderer.
    pub text: String,
    /// Original Anki media filenames referenced via `<img src="...">` (in document order, deduped).
    pub image_refs: Vec<String>,
    /// Original Anki audio filenames referenced via `[sound:...]` (in document order, deduped).
    pub audio_refs: Vec<String>,
}

/// Extracts `<img src="...">` and `[sound:...]` references, converts Anki MathJax/LaTeX
/// (`\(...\)`, `\[...\]`, `[latex]`, `[$]`, `[$$]`) into `$...$` / `$$...$$`, and turns HTML
/// formatting into ECEngine-friendly rich text.
pub fn convert_anki_html(raw_html: &str) -> ConvertedSide {
    let mut image_refs = Vec::new();
    let mut audio_refs = Vec::new();

    // 1. Strip HTML comments `<!-- ... -->`
    let no_comments = strip_html_comments(raw_html);

    // 2. Extract `[sound:filename.mp3]` references
    let without_sound = extract_sound_tags(&no_comments, &mut audio_refs);

    // 3. Normalize Anki LaTeX / MathJax delimiters to `$` / `$$` before tag processing
    let math_normalized = normalize_anki_latex_delimiters(&without_sound);

    // 4. Walk HTML tags: collect `<img src=...>`, convert structural/inline tags to Markdown/text
    let text = html_to_ecengine_richtext(&math_normalized, &mut image_refs);

    ConvertedSide {
        text,
        image_refs,
        audio_refs,
    }
}

/// Scans raw HTML or CSS for `<img src="...">` and `[sound:...]` references (including `_static`
/// template media).
pub fn extract_all_media_refs(raw: &str) -> (Vec<String>, Vec<String>) {
    let converted = convert_anki_html(raw);
    (converted.image_refs, converted.audio_refs)
}

fn strip_html_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pos = 0;
    while pos < s.len() {
        if let Some(rel) = s[pos..].find("<!--") {
            out.push_str(&s[pos..pos + rel]);
            let after = pos + rel + 4;
            if let Some(end_rel) = s[after..].find("-->") {
                pos = after + end_rel + 3;
            } else {
                break;
            }
        } else {
            out.push_str(&s[pos..]);
            break;
        }
    }
    out
}

fn extract_sound_tags(s: &str, out_refs: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut pos = 0;
    let lower = s.to_ascii_lowercase();
    while pos < s.len() {
        if let Some(rel) = lower[pos..].find("[sound:") {
            out.push_str(&s[pos..pos + rel]);
            let name_start = pos + rel + 7;
            if let Some(end_rel) = s[name_start..].find(']') {
                let fname = decode_url_filename(s[name_start..name_start + end_rel].trim());
                if !fname.is_empty() && !out_refs.contains(&fname) {
                    out_refs.push(fname);
                }
                pos = name_start + end_rel + 1;
                continue;
            }
        }
        out.push_str(&s[pos..]);
        break;
    }
    out
}

/// Converts Anki's MathJax (`\(...\)`, `\[...\]`) and legacy LaTeX (`[$]...[/$]`, `[$$]...[/$$]`,
/// `[latex]...[/latex]`) delimiters into ECEngine's `$` and `$$` delimiters.
fn normalize_anki_latex_delimiters(s: &str) -> String {
    // Convert MathJax `\(...\)` and `\[...\]` while preserving `\\[6pt]` LaTeX row spacing.
    let chars: Vec<char> = s.chars().collect();
    let mut cur = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            // Preserve escaped `\\` pairs (e.g. `\\[6pt]` in aligned/matrix environments)
            if chars[i + 1] == '\\' {
                cur.push('\\');
                cur.push('\\');
                i += 2;
                continue;
            }
            match chars[i + 1] {
                '(' | ')' => {
                    cur.push('$');
                    i += 2;
                    continue;
                }
                '[' => {
                    cur.push_str("\n$$");
                    i += 2;
                    continue;
                }
                ']' => {
                    cur.push_str("$$\n");
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        cur.push(chars[i]);
        i += 1;
    }

    // Case-insensitive Anki legacy `[latex]...[/latex]`, `[$$]...[/$$]`, `[$]...[/$]`
    for (open, close, repl_open, repl_close) in [
        ("[latex]", "[/latex]", "\n$$", "$$\n"),
        ("[$$]", "[/$$]", "\n$$", "$$\n"),
        ("[$]", "[/$]", "$", "$"),
    ] {
        cur = replace_ci_pair(&cur, open, close, repl_open, repl_close);
    }
    cur
}

fn replace_ci_pair(
    s: &str,
    open: &str,
    close: &str,
    repl_open: &str,
    repl_close: &str,
) -> String {
    let mut out = String::with_capacity(s.len());
    let lower = s.to_ascii_lowercase();
    let mut pos = 0;
    while pos < s.len() {
        if let Some(o_rel) = lower[pos..].find(open) {
            out.push_str(&s[pos..pos + o_rel]);
            let body_start = pos + o_rel + open.len();
            if let Some(c_rel) = lower[body_start..].find(close) {
                out.push_str(repl_open);
                out.push_str(s[body_start..body_start + c_rel].trim());
                out.push_str(repl_close);
                pos = body_start + c_rel + close.len();
                continue;
            }
        }
        out.push_str(&s[pos..]);
        break;
    }
    out
}

fn html_to_ecengine_richtext(html: &str, image_refs: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(html.len());
    let mut pos = 0usize;
    let mut in_table_row = false;
    let mut first_cell_in_row = true;
    let mut list_ol_counter: Option<usize> = None;

    while pos < html.len() {
        let Some(lt_rel) = html[pos..].find('<') else {
            out.push_str(&decode_html_entities(&html[pos..]));
            break;
        };
        if lt_rel > 0 {
            out.push_str(&decode_html_entities(&html[pos..pos + lt_rel]));
        }
        let tag_start = pos + lt_rel + 1;

        // Avoid breaking math inequalities like `a < b` when `<` is followed by space/digit/`=`
        let next_byte = html.as_bytes().get(tag_start).copied();
        if !matches!(next_byte, Some(b'a'..=b'z' | b'A'..=b'Z' | b'/' | b'!')) {
            out.push('<');
            pos = tag_start;
            continue;
        }

        let Some(gt_rel) = find_tag_end(&html[tag_start..]) else {
            out.push_str(&decode_html_entities(&html[pos + lt_rel..]));
            break;
        };
        let raw_tag = &html[tag_start..tag_start + gt_rel];
        // Avoid consuming math inequalities like `$a<b$<br>` as bogus HTML tags
        if raw_tag.contains('$') {
            out.push('<');
            pos = tag_start;
            continue;
        }
        let trimmed = raw_tag.trim();
        let is_closing = trimmed.starts_with('/');
        let name_part = trimmed.trim_start_matches('/').trim_end_matches('/');
        let tag_name = name_part
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();

        match (is_closing, tag_name.as_str()) {
            (false, "img") => {
                if let Some(src) = extract_attr(raw_tag, "src") {
                    let fname = decode_url_filename(&decode_html_entities(&src));
                    if !fname.is_empty()
                        && !fname.starts_with("http://")
                        && !fname.starts_with("https://")
                        && !fname.starts_with("data:")
                        && !image_refs.contains(&fname)
                    {
                        image_refs.push(fname);
                    }
                }
            }
            (false, "br") | (false, "hr") => {
                out.push('\n');
            }
            (false, "p" | "div" | "section" | "article" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => {
                ensure_newline(&mut out);
                if matches!(tag_name.as_str(), "h1" | "h2" | "h3") {
                    out.push_str("**");
                }
            }
            (true, "p" | "div" | "section" | "article" | "blockquote" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") => {
                if matches!(tag_name.as_str(), "h1" | "h2" | "h3") {
                    out.push_str("**");
                }
                ensure_newline(&mut out);
            }
            (false, "b" | "strong") => out.push_str("**"),
            (true, "b" | "strong") => out.push_str("**"),
            (false, "i" | "em") => out.push('*'),
            (true, "i" | "em") => out.push('*'),
            (false, "code" | "kbd" | "tt") => out.push('`'),
            (true, "code" | "kbd" | "tt") => out.push('`'),
            (false, "pre") => {
                ensure_newline(&mut out);
            }
            (true, "pre") => {
                ensure_newline(&mut out);
            }
            (false, "ol") => {
                ensure_newline(&mut out);
                list_ol_counter = Some(0);
            }
            (true, "ol") => {
                list_ol_counter = None;
                ensure_newline(&mut out);
            }
            (false, "ul") => {
                ensure_newline(&mut out);
                list_ol_counter = None;
            }
            (true, "ul") => {
                ensure_newline(&mut out);
            }
            (false, "li") => {
                ensure_newline(&mut out);
                if let Some(ref mut n) = list_ol_counter {
                    *n += 1;
                    out.push_str(&format!("{n}. "));
                } else {
                    out.push_str("• ");
                }
            }
            (true, "li") => {
                ensure_newline(&mut out);
            }
            (false, "tr") => {
                ensure_newline(&mut out);
                in_table_row = true;
                first_cell_in_row = true;
            }
            (true, "tr") => {
                in_table_row = false;
                ensure_newline(&mut out);
            }
            (false, "td" | "th") => {
                if in_table_row && !first_cell_in_row {
                    out.push_str(" | ");
                }
                first_cell_in_row = false;
                if tag_name == "th" {
                    out.push_str("**");
                }
            }
            (true, "th") => {
                out.push_str("**");
            }
            (false, "sup") => out.push_str("^{"),
            (true, "sup") => out.push('}'),
            (false, "sub") => out.push_str("_{"),
            (true, "sub") => out.push('}'),
            _ => {}
        }

        pos = tag_start + gt_rel + 1;
    }

    clean_whitespace(&out)
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
    }
    None
}

fn extract_attr(raw_tag: &str, attr_name: &str) -> Option<String> {
    let lower = raw_tag.to_ascii_lowercase();
    let needle = format!("{attr_name}=");
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find(&needle) {
        let abs = search_from + rel;
        // Ensure attribute boundary (preceded by whitespace)
        if abs > 0 && !raw_tag.as_bytes()[abs - 1].is_ascii_whitespace() {
            search_from = abs + needle.len();
            continue;
        }
        let val_start = abs + needle.len();
        let rest = raw_tag[val_start..].trim_start();
        if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').unwrap_or(quoted.len());
            return Some(quoted[..end].to_string());
        }
        if let Some(quoted) = rest.strip_prefix('\'') {
            let end = quoted.find('\'').unwrap_or(quoted.len());
            return Some(quoted[..end].to_string());
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
            .unwrap_or(rest.len());
        return Some(rest[..end].to_string());
    }
    None
}

fn ensure_newline(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn clean_whitespace(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut blank_run = 0usize;
    for line in raw.replace("\r\n", "\n").lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            blank_run += 1;
            if blank_run <= 1 && !lines.is_empty() {
                lines.push(String::new());
            }
        } else {
            blank_run = 0;
            // Clean empty bold/italic markers like `****` or `** **`
            let cleaned = trimmed
                .replace("****", "")
                .replace("** **", " ")
                .replace("  ", " ");
            lines.push(cleaned);
        }
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

/// Decodes `%XX` URL percent-encoding commonly found in Anki `<img src="my%20diagram.png">`.
pub fn decode_url_filename(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).trim().to_string()
}

pub fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    while pos < input.len() {
        let Some(amp) = input[pos..].find('&') else {
            out.push_str(&input[pos..]);
            break;
        };
        out.push_str(&input[pos..pos + amp]);
        let start = pos + amp + 1;
        if let Some(semi) = input[start..].find(';') {
            if semi <= 10 {
                let entity = &input[start..start + semi];
                if let Some(decoded) = decode_single_entity(entity) {
                    out.push_str(&decoded);
                    pos = start + semi + 1;
                    continue;
                }
            }
        }
        out.push('&');
        pos = start;
    }
    out
}

fn decode_single_entity(entity: &str) -> Option<String> {
    if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
        let cp = u32::from_str_radix(hex, 16).ok()?;
        return char::from_u32(cp).map(|c| c.to_string());
    }
    if let Some(dec) = entity.strip_prefix('#') {
        let cp = dec.parse::<u32>().ok()?;
        return char::from_u32(cp).map(|c| c.to_string());
    }
    let mapped = match entity {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "ndash" => "–",
        "mdash" => "—",
        "hellip" => "…",
        "times" => "×",
        "divide" => "÷",
        "plusmn" => "±",
        "minus" => "−",
        "le" => "≤",
        "ge" => "≥",
        "ne" => "≠",
        "asymp" => "≈",
        "infin" => "∞",
        "deg" => "°",
        "mu" => "μ",
        "pi" => "π",
        "Omega" => "Ω",
        "omega" => "ω",
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "Delta" => "Δ",
        "theta" => "θ",
        "lambda" => "λ",
        "sigma" => "σ",
        "Sigma" => "Σ",
        "phi" => "φ",
        "rarr" => "→",
        "larr" => "←",
        "harr" => "↔",
        _ => return None,
    };
    Some(mapped.to_string())
}
