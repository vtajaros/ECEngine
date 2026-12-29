//! Pure-Rust port of Electron's `src/lib/parser.ts` and `src/lib/quizletParser.ts`
//! for bulk MCQ & Flashcard text import, Auto-Fix, and Quizlet format conversion.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportedMcqCard {
    pub question: String,
    pub choices: Vec<String>,
    pub answer: usize,
    pub explanation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportedFlashcard {
    pub front: String,
    pub back: String,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedMcqImport {
    pub cards: Vec<ImportedMcqCard>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedFlashcardImport {
    pub cards: Vec<ImportedFlashcard>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuizletFormat {
    Mcq,
    Flashcard,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct QuizletConversion {
    pub ec_engine_text: String,
    pub format: QuizletFormat,
    pub converted: usize,
    pub symbol_fixes: usize,
    pub spelling_fixes: usize,
}

struct ParsedLine<'a> {
    text: &'a str,
    line_num: usize,
}

struct RawBlock<'a> {
    index: usize,
    lines: Vec<ParsedLine<'a>>,
    start_line: usize,
}

fn split_into_numbered_blocks(raw_text: &str) -> Vec<RawBlock<'_>> {
    let mut blocks = Vec::new();
    let mut current: Vec<ParsedLine<'_>> = Vec::new();
    let mut start_line = 0;

    for (idx, raw_line) in raw_text.lines().enumerate() {
        let trimmed = raw_line.trim();
        let line_num = idx + 1;
        if trimmed.is_empty() {
            if !current.is_empty() {
                blocks.push(RawBlock {
                    index: blocks.len(),
                    lines: std::mem::take(&mut current),
                    start_line,
                });
            }
        } else {
            if current.is_empty() {
                start_line = line_num;
            }
            current.push(ParsedLine {
                text: trimmed,
                line_num,
            });
        }
    }

    if !current.is_empty() {
        blocks.push(RawBlock {
            index: blocks.len(),
            lines: current,
            start_line,
        });
    }
    blocks
}

fn parse_choice_line(line: &str) -> Option<(char, &str)> {
    let bytes = line.as_bytes();
    if bytes.len() < 3 {
        return None;
    }
    let ch = bytes[0] as char;
    if !matches!(ch, 'A'..='E' | 'a'..='e') || bytes[1] != b':' {
        return None;
    }
    let rest = line[2..].trim_start();
    if rest.is_empty() {
        return None;
    }
    Some((ch.to_ascii_uppercase(), rest))
}

fn strip_ci_prefix<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    line.get(..prefix.len())
        .filter(|head| head.eq_ignore_ascii_case(prefix))
        .map(|_| line[prefix.len()..].trim_start())
}

fn answer_letter_to_index(letter: char) -> Option<usize> {
    match letter.to_ascii_uppercase() {
        'A' => Some(0),
        'B' => Some(1),
        'C' => Some(2),
        'D' => Some(3),
        'E' => Some(4),
        _ => None,
    }
}

/// Parses ECEngine bulk MCQ text (`Q: ... / A: ... / B: ... / ANS: B`) with line-level warnings.
pub fn parse_imported_mcqs(raw_text: &str) -> ParsedMcqImport {
    let mut out = ParsedMcqImport::default();
    let normalized = raw_text.replace("\r\n", "\n").replace('\r', "\n");
    let blocks = split_into_numbered_blocks(&normalized);

    for block in blocks {
        let lines = &block.lines;
        let first_choice_idx = lines.iter().position(|l| parse_choice_line(l.text).is_some());
        let ans_line_idx = lines
            .iter()
            .position(|l| strip_ci_prefix(l.text, "ANS:").is_some());

        let Some(fc_idx) = first_choice_idx else {
            out.warnings.push(format!(
                "Block {} (Line {}): No choice lines (A:/B:/...) found",
                block.index + 1,
                block.start_line
            ));
            continue;
        };
        let Some(ans_idx) = ans_line_idx else {
            out.warnings.push(format!(
                "Block {} (Line {}): Missing ANS: field",
                block.index + 1,
                block.start_line
            ));
            continue;
        };
        if ans_idx <= fc_idx {
            out.warnings.push(format!(
                "Block {} (Line {}): ANS: must come after choices",
                block.index + 1,
                lines[ans_idx].line_num
            ));
            continue;
        }

        // Extract multi-line question before first choice
        let q_lines = &lines[..fc_idx];
        let mut q_parts = Vec::with_capacity(q_lines.len());
        for (i, l) in q_lines.iter().enumerate() {
            if i == 0 {
                let cleaned = strip_ci_prefix(l.text, "Q:").unwrap_or(l.text);
                q_parts.push(cleaned);
            } else {
                q_parts.push(l.text);
            }
        }
        let question = q_parts.join("\n").trim().to_string();
        if question.is_empty() {
            out.warnings.push(format!(
                "Block {} (Line {}): Question text is empty",
                block.index + 1,
                block.start_line
            ));
            continue;
        }

        // Extract choices between first_choice_idx and ans_idx
        let mut choices = Vec::new();
        for l in &lines[fc_idx..ans_idx] {
            if let Some((_, txt)) = parse_choice_line(l.text) {
                choices.push(txt.trim().to_string());
            }
        }
        let choice_start_line = lines.get(fc_idx).map(|l| l.line_num).unwrap_or(block.start_line);
        if choices.len() < 2 {
            out.warnings.push(format!(
                "Block {} (Line {}): Expected at least 2 choices, found {}",
                block.index + 1,
                choice_start_line,
                choices.len()
            ));
            continue;
        }

        let ans_raw = strip_ci_prefix(lines[ans_idx].text, "ANS:")
            .unwrap_or("")
            .trim();
        let trimmed_ans = ans_raw.trim_start_matches(['(', '[', ' ']);
        let letter_opt = trimmed_ans
            .chars()
            .next()
            .filter(|c| matches!(c, 'A'..='E' | 'a'..='e'));
        let Some(letter) = letter_opt else {
            out.warnings.push(format!(
                "Block {} (Line {}): ANS must be A–E. Got: {}",
                block.index + 1,
                lines[ans_idx].line_num,
                ans_raw
            ));
            continue;
        };
        let Some(answer) = answer_letter_to_index(letter) else {
            continue;
        };
        if answer >= choices.len() {
            out.warnings.push(format!(
                "Block {} (Line {}): ANS \"{}\" is out of range for {} choices",
                block.index + 1,
                lines[ans_idx].line_num,
                letter.to_ascii_uppercase(),
                choices.len()
            ));
            continue;
        }

        out.cards.push(ImportedMcqCard {
            question,
            choices,
            answer,
            explanation: String::new(),
        });
    }

    out
}

/// Parses ECEngine bulk Flashcard text (`Q: term\nA: definition`) with line-level warnings.
pub fn parse_imported_flashcards(raw_text: &str) -> ParsedFlashcardImport {
    let mut out = ParsedFlashcardImport::default();
    let normalized = raw_text.replace("\r\n", "\n").replace('\r', "\n");
    let blocks = split_into_numbered_blocks(&normalized);

    for block in blocks {
        let lines = &block.lines;
        let q_idx = lines.iter().position(|l| strip_ci_prefix(l.text, "Q:").is_some());
        let a_idx = lines.iter().position(|l| strip_ci_prefix(l.text, "A:").is_some());

        let Some(qi) = q_idx else {
            out.warnings.push(format!(
                "Block {} (Line {}): Missing Q: field",
                block.index + 1,
                block.start_line
            ));
            continue;
        };
        let Some(ai) = a_idx else {
            out.warnings.push(format!(
                "Block {} (Line {}): Missing A: field",
                block.index + 1,
                block.start_line
            ));
            continue;
        };
        if ai <= qi {
            out.warnings.push(format!(
                "Block {} (Line {}): A: must come after Q:",
                block.index + 1,
                lines[ai].line_num
            ));
            continue;
        }

        let mut term_parts = Vec::new();
        for (idx, l) in lines[qi..ai].iter().enumerate() {
            if idx == 0 {
                term_parts.push(strip_ci_prefix(l.text, "Q:").unwrap_or(l.text));
            } else {
                term_parts.push(l.text);
            }
        }
        let front = term_parts.join("\n").trim().to_string();

        let mut def_parts = Vec::new();
        for (idx, l) in lines[ai..].iter().enumerate() {
            if idx == 0 {
                def_parts.push(strip_ci_prefix(l.text, "A:").unwrap_or(l.text));
            } else {
                def_parts.push(l.text);
            }
        }
        let back = def_parts.join("\n").trim().to_string();

        if front.is_empty() {
            out.warnings.push(format!(
                "Block {} (Line {}): Term is empty",
                block.index + 1,
                lines[qi].line_num
            ));
            continue;
        }
        if back.is_empty() {
            out.warnings.push(format!(
                "Block {} (Line {}): Definition is empty",
                block.index + 1,
                lines[ai].line_num
            ));
            continue;
        }

        out.cards.push(ImportedFlashcard { front, back });
    }

    out
}

/// Auto-fixes common formatting glitches in pasted MCQ text (casing of `q:`, `a:`–`e:`, `ans:`,
/// missing `Q:` prefixes before `A:`, and missing blank lines after `ANS:`).
pub fn auto_fix_mcq_text(raw_text: &str) -> String {
    let normalized = raw_text.replace("\r\n", "\n").replace('\r', "\n");
    let mut cleaned_lines: Vec<String> = normalized
        .lines()
        .map(|line| {
            let trimmed = line.trim_end();
            if let Some(rest) = strip_ci_prefix(trimmed, "q:") {
                return format!("Q: {rest}");
            }
            if let Some(rest) = strip_ci_prefix(trimmed, "ans:") {
                let cleaned_ans = rest.trim_start_matches(['(', '[', ' ']);
                if let Some(ch) = cleaned_ans
                    .chars()
                    .next()
                    .filter(|c| matches!(c, 'A'..='E' | 'a'..='e'))
                {
                    return format!("ANS: {}", ch.to_ascii_uppercase());
                }
                return format!("ANS: {rest}");
            }
            if let Some((letter, rest)) = parse_choice_line(trimmed) {
                return format!("{letter}: {rest}");
            }
            trimmed.to_string()
        })
        .collect();

    // Restore missing `Q:` before a choice `A:`
    let mut restored = Vec::with_capacity(cleaned_lines.len());
    for i in 0..cleaned_lines.len() {
        let line = &cleaned_lines[i];
        let next = cleaned_lines.get(i + 1).map(String::as_str).unwrap_or("");
        let has_label = line
            .split_once(':')
            .map(|(l, _)| !l.is_empty() && l.chars().all(|c| c.is_ascii_uppercase()))
            .unwrap_or(false);
        if !line.trim().is_empty() && !has_label && next.starts_with("A:") {
            if line.trim_start().starts_with(':') {
                restored.push(format!("Q{}", line.trim_start()));
            } else {
                restored.push(format!("Q: {}", line.trim()));
            }
        } else {
            restored.push(line.clone());
        }
    }
    cleaned_lines = restored;

    // Ensure blank line after `ANS: X` before the next block
    let mut final_lines = Vec::with_capacity(cleaned_lines.len() + 8);
    for (i, line) in cleaned_lines.iter().enumerate() {
        final_lines.push(line.clone());
        if line.starts_with("ANS:") {
            if let Some(next) = cleaned_lines.get(i + 1) {
                if !next.trim().is_empty() {
                    final_lines.push(String::new());
                }
            }
        }
    }
    final_lines.join("\n")
}

// ── Quizlet Format Detection & Conversion ────────────────────────────────────

const SYMBOL_FIXES: &[(&str, &str)] = &[
    ("\u{00b2}", "^2"),
    ("\u{00b3}", "^3"),
    ("\u{00b9}", "^1"),
    ("\u{2070}", "^0"),
    ("\u{2074}", "^4"),
    ("\u{2075}", "^5"),
    ("\u{2076}", "^6"),
    ("\u{2077}", "^7"),
    ("\u{2078}", "^8"),
    ("\u{2079}", "^9"),
    ("\u{2080}", "_0"),
    ("\u{2081}", "_1"),
    ("\u{2082}", "_2"),
    ("\u{2083}", "_3"),
    ("\u{2084}", "_4"),
    ("\u{2085}", "_5"),
    ("\u{2086}", "_6"),
    ("\u{2087}", "_7"),
    ("\u{2088}", "_8"),
    ("\u{2089}", "_9"),
    ("\u{2212}", "-"),
    ("&deg;", "°"),
    ("\u{2018}", "'"),
    ("\u{2019}", "'"),
    ("\u{201c}", "\""),
    ("\u{201d}", "\""),
    ("\u{2013}", "-"),
    ("\u{2014}", "-"),
    ("\u{00a0}", " "),
    ("&#945;", "α"),
    ("&#946;", "β"),
    ("&#947;", "γ"),
    ("&#960;", "π"),
    ("&#969;", "ω"),
    ("&#937;", "Ω"),
];

pub fn detect_quizlet_format(text: &str) -> QuizletFormat {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.len() < 2 {
        return QuizletFormat::Unknown;
    }

    // Already ECEngine format?
    let ec_lines = lines
        .iter()
        .filter(|l| {
            strip_ci_prefix(l, "Q:").is_some()
                || parse_choice_line(l).is_some()
                || strip_ci_prefix(l, "ANS:").is_some()
        })
        .count();
    if ec_lines * 10 > lines.len() * 3 {
        return QuizletFormat::Unknown;
    }

    let colon_lines = lines
        .iter()
        .filter(|l| {
            l.split_once(": ")
                .map(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
                .unwrap_or(false)
        })
        .count();

    if colon_lines == 0 {
        return if lines.len() >= 5 {
            QuizletFormat::Mcq
        } else {
            QuizletFormat::Unknown
        };
    }

    let ratio = colon_lines as f64 / lines.len() as f64;
    if ratio > 0.70 {
        QuizletFormat::Flashcard
    } else if ratio < 0.50 && lines.len() >= 3 {
        QuizletFormat::Mcq
    } else {
        QuizletFormat::Unknown
    }
}

fn apply_symbol_fixes(input: &str) -> (String, usize) {
    let mut s = input.to_string();
    let mut count = 0;
    for &(from, to) in SYMBOL_FIXES {
        let hits = s.matches(from).count();
        if hits > 0 {
            count += hits;
            s = s.replace(from, to);
        }
    }
    (s, count)
}

pub fn try_convert_quizlet(raw_text: &str) -> Option<QuizletConversion> {
    let format = detect_quizlet_format(raw_text);
    if format == QuizletFormat::Unknown {
        return None;
    }
    let normalized = raw_text.replace("\r\n", "\n").replace('\r', "\n");
    let (cleaned, symbol_fixes) = apply_symbol_fixes(&normalized);

    match format {
        QuizletFormat::Flashcard => {
            let mut blocks_out = Vec::new();
            for block in cleaned.split("\n\n") {
                let blines: Vec<&str> = block
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect();
                if blines.is_empty() {
                    continue;
                }
                if let Some((term, first_def)) = blines[0].split_once(": ") {
                    let term = term.trim();
                    let mut def = first_def.trim().to_string();
                    if blines.len() > 1 {
                        if !def.is_empty() {
                            def.push('\n');
                        }
                        def.push_str(&blines[1..].join("\n"));
                    }
                    if !term.is_empty() && !def.trim().is_empty() {
                        blocks_out.push(format!("Q: {term}\nA: {}", def.trim()));
                    }
                }
            }
            if blocks_out.is_empty() {
                return None;
            }
            Some(QuizletConversion {
                converted: blocks_out.len(),
                ec_engine_text: blocks_out.join("\n\n"),
                format,
                symbol_fixes,
                spelling_fixes: 0,
            })
        }
        QuizletFormat::Mcq => {
            let lines: Vec<&str> = cleaned
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            let mut raw_blocks: Vec<Vec<&str>> = Vec::new();
            let mut current: Vec<&str> = Vec::new();
            for line in lines {
                current.push(line);
                if current.len() >= 3 && line.split_once(": ").is_some() {
                    raw_blocks.push(std::mem::take(&mut current));
                }
            }
            let labels = ['A', 'B', 'C', 'D', 'E'];
            let mut blocks_out = Vec::new();
            for blk in raw_blocks {
                if blk.len() < 3 {
                    continue;
                }
                let Some((last_choice, correct_name)) = blk[blk.len() - 1].split_once(": ") else {
                    continue;
                };
                let question = blk[0];
                let mut choices: Vec<&str> = blk[1..blk.len() - 1].to_vec();
                choices.push(last_choice.trim());
                if choices.len() < 2 || choices.len() > 5 {
                    continue;
                }
                let ans_lower = correct_name.trim().to_lowercase();
                let ans_idx = choices
                    .iter()
                    .position(|c| c.trim().to_lowercase() == ans_lower)
                    .unwrap_or(choices.len() - 1);
                let mut lines_out = vec![format!("Q: {question}")];
                for (i, c) in choices.iter().enumerate() {
                    lines_out.push(format!("{}: {}", labels[i], c.trim()));
                }
                lines_out.push(format!("ANS: {}", labels[ans_idx]));
                blocks_out.push(lines_out.join("\n"));
            }
            if blocks_out.is_empty() {
                return None;
            }
            Some(QuizletConversion {
                converted: blocks_out.len(),
                ec_engine_text: blocks_out.join("\n\n"),
                format,
                symbol_fixes,
                spelling_fixes: 0,
            })
        }
        QuizletFormat::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_and_warns_invalid_mcqs() {
        let src = "\
Q: What is Ohm's Law?
A: V = IR
B: P = IV
C: Q = CV
D: F = ma
ANS: A

Q: Incomplete question
A: Only choice";
        let res = parse_imported_mcqs(src);
        assert_eq!(res.cards.len(), 1);
        assert_eq!(res.cards[0].answer, 0);
        assert_eq!(res.cards[0].choices.len(), 4);
        assert_eq!(res.warnings.len(), 1);
        assert!(res.warnings[0].contains("Missing ANS"));
    }

    #[test]
    fn auto_fix_restores_labels_and_blank_lines() {
        let broken = "What is 2+2?\na: 3\nb: 4\nans: (b)\nWhat is 3+3?\na: 6\nb: 7\nans: a";
        let fixed = auto_fix_mcq_text(broken);
        let parsed = parse_imported_mcqs(&fixed);
        assert_eq!(parsed.cards.len(), 2);
        assert_eq!(parsed.cards[0].answer, 1);
        assert_eq!(parsed.cards[1].answer, 0);
        assert!(parsed.warnings.is_empty());
    }

    #[test]
    fn parses_flashcards_and_quizlet() {
        let fc = "Q: Impedance\nA: Opposition to AC current\n\nQ: Admittance\nA: Reciprocal of impedance";
        let res = parse_imported_flashcards(fc);
        assert_eq!(res.cards.len(), 2);
        assert_eq!(res.cards[0].front, "Impedance");

        let quizlet_mcq = "Unit of inductance?\nOhm\nFarad\nHenry: Henry\nUnit of capacitance?\nOhm\nFarad: Farad";
        let conv = try_convert_quizlet(quizlet_mcq).expect("should detect quizlet mcq");
        assert_eq!(conv.format, QuizletFormat::Mcq);
        assert_eq!(conv.converted, 2);
        let parsed = parse_imported_mcqs(&conv.ec_engine_text);
        assert_eq!(parsed.cards.len(), 2);
        assert_eq!(parsed.cards[0].answer, 2);
    }

    #[test]
    fn unicode_multibyte_prefixes_never_panic() {
        // Non-ASCII lines straddling byte indices 2 and 4 must never panic strip_ci_prefix
        let raw_bullet = "• What is 5°C in Kelvin?\n5°C\n10 Ω\n“Quote”";
        let _ = parse_imported_mcqs(raw_bullet);
        let _ = parse_imported_flashcards(raw_bullet);
        let _ = auto_fix_mcq_text(raw_bullet);

        let valid = "Q: • What is 5°C in Kelvin?\nA: 10 Ω\nB: “278.15 K”\nC: 0 K\nD: 100 K\nANS: B";
        let res = parse_imported_mcqs(valid);
        assert_eq!(res.cards.len(), 1);
        assert_eq!(res.cards[0].answer, 1);
    }
}
