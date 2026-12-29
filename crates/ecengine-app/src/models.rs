use ecengine_core::db::{normalize_subject, CardWithProgress};
use ecengine_core::decks::{CardRow, TopicWithCount};
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct DeckItem {
    pub id: String,
    pub name: String,
    pub subject: String,
    pub subject_code: String,
    pub description: String,
    pub folder_id: Option<String>,
    pub folder_name: String,
    pub tags: Vec<String>,
    pub is_favorite: bool,
    pub created_at: Option<i64>,
    pub card_count: i64,
    pub types: Vec<String>,
    pub mastery: f64,
    pub bookmark_count: i64,
}

impl DeckItem {
    pub fn from_row(r: TopicWithCount, mastery: f64, bookmark_count: i64) -> Self {
        let tags: Vec<String> = r
            .tags
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        let types: Vec<String> = r
            .types
            .as_deref()
            .map(|s| {
                s.split(',')
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let subject_code = normalize_subject(Some(&r.subject));
        Self {
            id: r.id,
            name: r.name,
            subject: r.subject,
            subject_code,
            description: r.description.unwrap_or_default(),
            folder_id: r.folder_id.filter(|s| !s.trim().is_empty()),
            folder_name: r
                .folder_name
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Uncategorized".into()),
            tags,
            is_favorite: r.is_favorite.unwrap_or(0) != 0,
            created_at: r.created_at,
            card_count: r.card_count,
            types,
            mastery,
            bookmark_count,
        }
    }

    pub fn has_mcq(&self) -> bool {
        self.types.iter().any(|t| t == "mcq")
    }

    pub fn is_formula_only(&self) -> bool {
        !self.types.is_empty() && self.types.iter().all(|t| t == "formula")
    }

    pub fn has_flashcard_or_formula(&self) -> bool {
        self.types
            .iter()
            .any(|t| matches!(t.as_str(), "flashcard" | "formula" | "concept"))
    }
}

#[derive(Debug, Clone)]
pub struct ParsedMcq {
    pub id: String,
    pub subject: String,
    pub tos_topic_id: Option<String>,
    pub question: String,
    pub choices: Vec<String>,
    pub answer_index: usize,
    pub explanation: String,
    pub image_path: Option<String>,
    pub solution_image_path: Option<String>,
}

impl ParsedMcq {
    pub fn from_card_row(r: &CardRow) -> Option<Self> {
        if r.card_type != "mcq" {
            return None;
        }
        let v: Value = serde_json::from_str(&r.data).ok()?;
        let obj = v.as_object()?;
        let question = obj
            .get("question")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let choices: Vec<String> = obj
            .get("choices")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|c| match c {
                        Value::String(s) => s.clone(),
                        Value::Object(m) => m
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        other => other.to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        if question.is_empty() || choices.is_empty() {
            return None;
        }
        let answer_index = match obj.get("answer") {
            Some(Value::Number(n)) => n.as_u64().unwrap_or(0) as usize,
            Some(Value::String(s)) => {
                let up = s.trim().to_uppercase();
                match up.as_str() {
                    "A" => 0,
                    "B" => 1,
                    "C" => 2,
                    "D" => 3,
                    "E" => 4,
                    "F" => 5,
                    _ => choices
                        .iter()
                        .position(|c| c.trim() == s.trim())
                        .unwrap_or(0),
                }
            }
            _ => 0,
        }
        .min(choices.len().saturating_sub(1));

        let explanation = obj
            .get("explanation")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let image_path = obj
            .get("imagePath")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let solution_image_path = obj
            .get("solutionImagePath")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let tos_topic_id = r
            .tos_topic_id
            .clone()
            .filter(|s| !s.trim().is_empty());
        let subject = tos_topic_id
            .as_deref()
            .and_then(|t| t.split('-').next())
            .filter(|s| matches!(*s, "MATH" | "GEAS" | "ELECS" | "EST" | "ECT"))
            .unwrap_or("ECE")
            .to_string();

        Some(Self {
            id: r.id.clone(),
            subject,
            tos_topic_id,
            question,
            choices,
            answer_index,
            explanation,
            image_path,
            solution_image_path,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ParsedStudyCard {
    pub id: String,
    pub card_type: String,
    pub front: String,
    pub back: String,
    pub latex: Option<String>,
    pub variables: String,
    pub back_is_plain_text: bool,
    pub explanation: String,
    pub image_front: Option<String>,
    pub image_back: Option<String>,
    pub images_front: Vec<String>,
    pub images_back: Vec<String>,
    pub audio_front: Vec<String>,
    pub audio_back: Vec<String>,
    pub ease_factor: f64,
    pub repetitions: i64,
    pub interval: i64,
    pub next_review: Option<String>,
}

impl ParsedStudyCard {
    pub fn from_progress_row(r: &CardWithProgress) -> Option<Self> {
        let v: Value = serde_json::from_str(&r.data).ok()?;
        let obj = v.as_object()?;

        let (front, back, latex, variables, back_is_plain_text, explanation, image_front, image_back) =
            match r.card_type.as_str() {
                "formula" => {
                    let name = obj
                        .get("name")
                        .or_else(|| obj.get("title"))
                        .and_then(Value::as_str)
                        .unwrap_or("Formula")
                        .to_string();
                    let latex_str = obj
                        .get("latex")
                        .or_else(|| obj.get("formula"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let desc = obj
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let vars = obj
                        .get("variables")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let back_plain = obj
                        .get("backIsPlainText")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let expl = obj
                        .get("explanation")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let img_f = obj
                        .get("imagePath")
                        .or_else(|| obj.get("imagePathFront"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let img_b = obj
                        .get("explanationImagePath")
                        .or_else(|| obj.get("imageBack"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    (
                        name,
                        desc,
                        if latex_str.is_empty() {
                            None
                        } else {
                            Some(latex_str)
                        },
                        vars,
                        back_plain,
                        expl,
                        img_f,
                        img_b,
                    )
                }
                "mcq" => {
                    let q = obj
                        .get("question")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let choices: Vec<String> = obj
                        .get("choices")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .map(|c| {
                                    c.as_str()
                                        .or_else(|| c.get("text").and_then(Value::as_str))
                                        .unwrap_or("")
                                        .to_string()
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let ans_idx = match obj.get("answer") {
                        Some(Value::Number(n)) => n.as_u64().unwrap_or(0) as usize,
                        Some(Value::String(s)) => {
                            let t = s.trim();
                            match t.to_ascii_uppercase().as_str() {
                                "A" => 0,
                                "B" => 1,
                                "C" => 2,
                                "D" => 3,
                                "E" => 4,
                                "F" => 5,
                                _ => t
                                    .parse::<usize>()
                                    .ok()
                                    .or_else(|| {
                                        choices
                                            .iter()
                                            .position(|c| c.trim().eq_ignore_ascii_case(t))
                                    })
                                    .unwrap_or(0),
                            }
                        }
                        _ => 0,
                    };
                    let ans_text = choices.get(ans_idx).cloned().unwrap_or_default();
                    let expl = obj
                        .get("explanation")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let img_f = obj
                        .get("imagePath")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let img_b = obj
                        .get("solutionImagePath")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    (q, ans_text, None, String::new(), false, expl, img_f, img_b)
                }
                _ => {
                    let front = obj
                        .get("front")
                        .or_else(|| obj.get("term"))
                        .or_else(|| obj.get("title"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let back = obj
                        .get("back")
                        .or_else(|| obj.get("definition"))
                        .or_else(|| obj.get("body"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let expl = obj
                        .get("explanation")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let img_f = obj
                        .get("imagePathFront")
                        .or_else(|| obj.get("imageFront"))
                        .or_else(|| obj.get("imagePath"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    let img_b = obj
                        .get("imageBack")
                        .or_else(|| obj.get("imagePathBack"))
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    (front, back, None, String::new(), false, expl, img_f, img_b)
                }
            };

        let extract_str_list = |key: &str| -> Vec<String> {
            obj.get(key)
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        };

        let mut images_front = extract_str_list("imagesFront");
        if images_front.is_empty() {
            if let Some(ref f) = image_front {
                images_front.push(f.clone());
            }
        }
        let mut images_back = extract_str_list("imagesBack");
        if images_back.is_empty() {
            if let Some(ref b) = image_back {
                images_back.push(b.clone());
            }
        }
        let audio_front = extract_str_list("audioFront");
        let audio_back = extract_str_list("audioBack");

        Some(Self {
            id: r.id.clone(),
            card_type: r.card_type.clone(),
            front,
            back,
            latex,
            variables,
            back_is_plain_text,
            explanation,
            image_front,
            image_back,
            images_front,
            images_back,
            audio_front,
            audio_back,
            ease_factor: r.ease_factor,
            repetitions: r.repetitions,
            interval: r.interval,
            next_review: r.next_review.clone(),
        })
    }
}
