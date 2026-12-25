use serde_json::Value;

const CHOICE_LETTERS: [&str; 6] = ["A", "B", "C", "D", "E", "F"];

/// Serializes a single MCQ card's raw JSON data string into export text format.
/// Returns `None` if the card should be skipped.
pub fn serialize_mcq_card(raw_data: &str) -> Option<String> {
    if raw_data.trim().is_empty() {
        return None;
    }
    let parsed: Value = serde_json::from_str(raw_data).ok()?;
    let obj = parsed.as_object()?;

    let question = match obj.get("question") {
        Some(Value::Null) | None => String::new(),
        Some(Value::String(s)) => s.trim().to_string(),
        Some(v) => v.to_string().trim().to_string(),
    };
    if question.is_empty() {
        return None;
    }

    let raw_choices = obj.get("choices")?.as_array()?;
    if raw_choices.is_empty() {
        return None;
    }

    let choices: Vec<String> = raw_choices
        .iter()
        .map(|c| match c {
            Value::Null => String::new(),
            Value::String(s) => s.trim().to_string(),
            other => other.to_string().trim().to_string(),
        })
        .collect();

    let mut ans_letter = "A";
    match obj.get("answer") {
        Some(Value::Number(n)) => {
            if let Some(idx) = n.as_u64().or_else(|| n.as_f64().and_then(|f| {
                if f.is_finite() && f >= 0.0 && f.fract() == 0.0 {
                    Some(f as u64)
                } else {
                    None
                }
            })) {
                if let Some(&letter) = CHOICE_LETTERS.get(idx as usize) {
                    ans_letter = letter;
                }
            }
        }
        Some(Value::String(s)) => {
            let clean = s.trim().to_uppercase();
            if let Some(&letter) = CHOICE_LETTERS.iter().find(|&&l| l == clean) {
                ans_letter = letter;
            } else if let Some(idx) = choices.iter().position(|c| c.trim() == s.trim()) {
                if let Some(&letter) = CHOICE_LETTERS.get(idx) {
                    ans_letter = letter;
                }
            }
        }
        _ => {}
    }

    let choice_lines: Vec<String> = choices
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let label = CHOICE_LETTERS.get(i).copied().unwrap_or("?");
            format!("{label}: {c}")
        })
        .collect();

    Some(format!(
        "Q: {question}\n{}\nANS: {ans_letter}",
        choice_lines.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_numeric_letter_and_text_answers() {
        let s = serialize_mcq_card(r#"{"question":"2+2?","choices":["3","4","5"],"answer":1}"#).unwrap();
        assert_eq!(s, "Q: 2+2?\nA: 3\nB: 4\nC: 5\nANS: B");

        let s2 = serialize_mcq_card(r#"{"question":"Unit?","choices":["V","A"],"answer":"b"}"#).unwrap();
        assert_eq!(s2, "Q: Unit?\nA: V\nB: A\nANS: B");

        let s3 = serialize_mcq_card(r#"{"question":"Unit?","choices":["Volt","Amp"],"answer":"Amp"}"#).unwrap();
        assert_eq!(s3, "Q: Unit?\nA: Volt\nB: Amp\nANS: B");

        assert!(serialize_mcq_card("").is_none());
        assert!(serialize_mcq_card("{}").is_none());
    }
}
