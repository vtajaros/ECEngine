use crate::config::ConfigStore;
use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const GROQ_MODEL: &str = "openai/gpt-oss-120b";
const GROQ_ENDPOINT: &str = "https://api.groq.com/openai/v1/chat/completions";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLimits {
    pub limit_requests: i64,
    pub remaining_requests: i64,
    pub reset_requests: String,
    pub limit_tokens: i64,
    pub remaining_tokens: i64,
    pub reset_tokens: String,
    pub last_updated: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplainQuestionPayload {
    pub question: String,
    pub choices: Vec<String>,
    pub correct_answer_index: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExplainFlashcardPayload {
    pub term: String,
    pub definition: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummarizeDeckPayload {
    pub title: Option<String>,
    pub subject: Option<String>,
    #[serde(default)]
    pub card_items: Vec<String>,
    #[serde(default)]
    pub total_cards: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiTextResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLimitsResponse {
    pub success: bool,
    pub is_configured: bool,
    pub usage: Option<UsageLimits>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct GroqClient {
    http: reqwest::Client,
    config: ConfigStore,
    cached_limits: Arc<Mutex<Option<UsageLimits>>>,
}

impl GroqClient {
    pub fn new(config: ConfigStore) -> Self {
        let http = reqwest::Client::builder()
            .user_agent("ECEngine-Rust")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            config,
            cached_limits: Arc::new(Mutex::new(None)),
        }
    }

    fn capture_rate_limits(&self, headers: &HeaderMap) {
        let get_str = |name: &str| -> Option<String> {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        let (Some(limit_req), Some(rem_req)) = (
            get_str("x-ratelimit-limit-requests"),
            get_str("x-ratelimit-remaining-requests"),
        ) else {
            return;
        };

        let limits = UsageLimits {
            limit_requests: limit_req.parse().unwrap_or(0),
            remaining_requests: rem_req.parse().unwrap_or(0),
            reset_requests: get_str("x-ratelimit-reset-requests").unwrap_or_default(),
            limit_tokens: get_str("x-ratelimit-limit-tokens")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            remaining_tokens: get_str("x-ratelimit-remaining-tokens")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            reset_tokens: get_str("x-ratelimit-reset-tokens").unwrap_or_default(),
            last_updated: chrono::Utc::now().timestamp_millis(),
        };
        if let Ok(mut guard) = self.cached_limits.lock() {
            *guard = Some(limits);
        }
    }

    async fn post_groq(&self, api_key: &str, body: Value, timeout_secs: u64) -> AiTextResponse {
        let req = self
            .http
            .post(GROQ_ENDPOINT)
            .timeout(Duration::from_secs(timeout_secs))
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {api_key}"))
            .json(&body)
            .send()
            .await;

        let resp = match req {
            Ok(r) => r,
            Err(e) => {
                if e.is_timeout() {
                    return AiTextResponse {
                        text: None,
                        error: Some("TIMEOUT".into()),
                        status: None,
                        detail: None,
                    };
                }
                return AiTextResponse {
                    text: None,
                    error: Some("NETWORK_ERROR".into()),
                    status: None,
                    detail: Some(e.to_string()),
                };
            }
        };

        self.capture_rate_limits(resp.headers());
        let status = resp.status();
        if !status.is_success() {
            if status.as_u16() == 401 {
                return AiTextResponse {
                    text: None,
                    error: Some("INVALID_KEY".into()),
                    status: None,
                    detail: None,
                };
            }
            if status.as_u16() == 429 {
                return AiTextResponse {
                    text: None,
                    error: Some("RATE_LIMITED".into()),
                    status: None,
                    detail: None,
                };
            }
            let detail = resp.text().await.unwrap_or_default();
            return AiTextResponse {
                text: None,
                error: Some("API_ERROR".into()),
                status: Some(status.as_u16()),
                detail: Some(detail),
            };
        }

        let json_val: Value = match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                return AiTextResponse {
                    text: None,
                    error: Some("API_ERROR".into()),
                    status: Some(200),
                    detail: Some(e.to_string()),
                }
            }
        };

        let content = json_val
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        match content {
            Some(text) => AiTextResponse {
                text: Some(text.to_string()),
                error: None,
                status: None,
                detail: None,
            },
            None => AiTextResponse {
                text: None,
                error: Some("API_ERROR".into()),
                status: Some(200),
                detail: Some("Empty response from model".into()),
            },
        }
    }

    pub async fn explain_question(&self, payload: &ExplainQuestionPayload) -> AiTextResponse {
        let Some(api_key) = self.config.resolve_groq_api_key() else {
            return AiTextResponse {
                text: None,
                error: Some("NO_KEY".into()),
                status: None,
                detail: None,
            };
        };

        let correct_text = payload
            .choices
            .get(payload.correct_answer_index)
            .map(String::as_str)
            .unwrap_or("");
        let correct_letter = (b'A' + (payload.correct_answer_index as u8).min(25)) as char;
        let choices_text = payload
            .choices
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{}. {c}", (b'A' + (i as u8).min(25)) as char))
            .collect::<Vec<_>>()
            .join("\n");

        let user_prompt = format!(
            "QUESTION:\n{}\n\nCHOICES:\n{}\n\nCORRECT ANSWER: {}. {}\n\n\
Please provide a concise, professional explanation for an ECE board exam student.\n\n\
STRICT FORMATTING RULES:\n\
1. STRUCTURE:\n\
   - **Explanation:** Always start with this header.\n\
     - Direct Answer Justification: The first sentence MUST explicitly mention the correct answer's text and explain its specific role or why it is correct (e.g., \"Hans Christian Oersted is correct because his 1820 experiment was the first to prove...\"). Do NOT just say \"The answer is D\".\n\
     - Ban Generic Filler: Strictly prohibit sentences like \"This is essential for ECE students\" or \"Marking a significant milestone.\" If a sentence doesn't contain a technical fact, delete it.\n\
     - Enumerated Lists: If the Explanation body lists multiple items (e.g. the five forces, steps, components), place EACH numbered item on its OWN LINE using the format \"1. item\\n2. item\\n3. item\". Do NOT write them inline as \"(1) item, (2) item, (3) item\".\n\
   - **Key Formula:** Include this section ONLY if a mathematical calculation or specific formula is required. If conceptual, skip entirely. Do not write \"N/A\".\n\
   - **Memory Tip:** Always end with this header. Provide a Mnemonic or Mental Hook (e.g., \"Oersted = Observed magnetism first\"). If a specific mnemonic isn't possible, provide a \"Quick Fact\" instead of generic advice.\n\
2. LATEX: Wrap ALL mathematical formulas, equations, variables (like $V_{{gs}}$, $I_d$, or $\\mu$), and units in standard LaTeX delimiters ($ ... $ or $$ ... $$). ALWAYS use curly braces {{}} for multi-character subscripts and superscripts (e.g. write $H_{{products}}$ or $H_{{\\text{{products}}}}$, $V_{{gs}}$, $r^{{3}}$, NEVER $H_products$ or $V_gs$).\n\
3. SEPARATION: Use exactly two newlines (\\n\\n) between sections.\n\
4. CONSTRAINTS: Max 150 words. Ensure exponents ($r^3$) and subscripts ($V_{{gs}}$, $H_{{products}}$) render properly by enclosing multi-character subscripts/superscripts in braces {{}}.\n\
5. LATEX REFERENCE:\n\
   - JFET: $g_m = \\frac{{\\Delta I_d}}{{\\Delta V_{{gs}}}}$\n\
   - Reluctance: $S = \\frac{{l}}{{\\mu \\cdot A}}$\n\
   - APF: $APF = \\frac{{n \\cdot \\frac{{4}}{{3}} \\pi r^3}}{{a^3}}$",
            payload.question, choices_text, correct_letter, correct_text
        );

        let body = json!({
            "model": GROQ_MODEL,
            "messages": [
                {
                    "role": "system",
                    "content": "You are a professional ECE (Electronics and Communications Engineering) tutor helping Filipino students prepare for the PRC board exam. Be concise, accurate, and practical."
                },
                {
                    "role": "user",
                    "content": user_prompt
                }
            ]
        });

        self.post_groq(&api_key, body, 15).await
    }

    pub async fn explain_flashcard(&self, payload: &ExplainFlashcardPayload) -> AiTextResponse {
        let Some(api_key) = self.config.resolve_groq_api_key() else {
            return AiTextResponse {
                text: None,
                error: Some("NO_KEY".into()),
                status: None,
                detail: None,
            };
        };

        let user_prompt = format!(
            "FLASHCARD:\nTerm: {}\nDefinition: {}\n\n\
You are an ECE board exam tutor. Provide a concise explanation to help the student deeply understand and remember this concept.\n\n\
STRICT FORMATTING RULES:\n\
1. STRUCTURE:\n\
   - **Explanation:** Start with one sentence stating what the term IS and why it matters in ECE. Be specific — no filler.\n\
   - **Key Formula or Example:** Include ONLY if a formula or concrete example clarifies the concept. Skip entirely if purely definitional.\n\
   - **Memory Tip:** Always end with this. One mnemonic, analogy, or quick fact. Not generic advice.\n\
2. LATEX: Wrap all math, variables, and units in $ ... $ delimiters. ALWAYS use curly braces {{}} for multi-character subscripts and superscripts (e.g. $H_{{products}}$, $V_{{gs}}$).\n\
3. SEPARATION: Use exactly two newlines between sections.\n\
4. CONSTRAINTS: Max 120 words. No filler sentences.",
            payload.term, payload.definition
        );

        let body = json!({
            "model": GROQ_MODEL,
            "messages": [{ "role": "user", "content": user_prompt }],
            "max_tokens": 800,
            "temperature": 0.4
        });

        self.post_groq(&api_key, body, 25).await
    }

    pub async fn summarize_deck(&self, payload: &SummarizeDeckPayload) -> AiTextResponse {
        let Some(api_key) = self.config.resolve_groq_api_key() else {
            return AiTextResponse {
                text: None,
                error: Some("NO_KEY".into()),
                status: None,
                detail: None,
            };
        };
        if payload.card_items.is_empty() {
            return AiTextResponse {
                text: None,
                error: Some("NO_CONTENT".into()),
                status: None,
                detail: Some("No card content provided to summarize".into()),
            };
        }

        let title = payload.title.as_deref().filter(|s| !s.is_empty()).unwrap_or("Untitled Deck");
        let subject = payload.subject.as_deref().filter(|s| !s.is_empty()).unwrap_or("General");
        let total = if payload.total_cards > 0 {
            payload.total_cards
        } else {
            payload.card_items.len()
        };
        let cards_text = payload.card_items.join("\n");

        let user_prompt = format!(
            "DECK TITLE: {title}\nSUBJECT: {subject}\nTOTAL CARDS: {total}\n\nCARD SAMPLES:\n{cards_text}\n\n\
RULES:\n\
1. Identify the top 2 to 4 most prominent topics in the deck.\n\
2. Output ONLY the topics as a clean, concise phrase or comma-separated list (maximum 4 topics).\n\
3. Strictly DO NOT include any introductory phrases, headers, or lead-ins (e.g., 'Key concepts in...', 'Overview of...', 'Covers...', 'Topics include:'). Get straight to the topics.\n\
4. Keep it very short (strictly under 12 words).\n\
5. Return ONLY the plain text description without quotes."
        );

        let body = json!({
            "model": GROQ_MODEL,
            "messages": [
                {
                    "role": "system",
                    "content": "You generate ultra-short, direct topic summaries for flashcard decks (maximum 4 topics, strictly under 12 words). You NEVER use introductory phrases or headers. You get straight to the topics."
                },
                {
                    "role": "user",
                    "content": user_prompt
                }
            ],
            "max_tokens": 600,
            "temperature": 0.1
        });

        let mut resp = self.post_groq(&api_key, body, 30).await;
        if let Some(ref mut text) = resp.text {
            let trimmed = text.trim_matches(|c| matches!(c, '"' | '\'' | '`')).trim();
            let lower = trimmed.to_lowercase();
            let stripped = [
                "topics include",
                "topics covered",
                "overview of",
                "deck covers",
                "main topics",
                "covers",
            ]
            .iter()
            .find_map(|prefix| {
                lower.strip_prefix(prefix).map(|_| {
                    trimmed[prefix.len()..]
                        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '-' | '–' | '—'))
                })
            })
            .unwrap_or(trimmed);
            *text = stripped.trim().to_string();
        }
        resp
    }

    async fn fetch_fresh_limits(&self, api_key: &str) -> Option<UsageLimits> {
        let body = json!({
            "model": GROQ_MODEL,
            "messages": [{ "role": "user", "content": "hi" }],
            "max_tokens": 1
        });
        if let Ok(resp) = self
            .http
            .post(GROQ_ENDPOINT)
            .timeout(Duration::from_secs(10))
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {api_key}"))
            .json(&body)
            .send()
            .await
        {
            self.capture_rate_limits(resp.headers());
        }
        self.cached_limits.lock().ok().and_then(|g| g.clone())
    }

    pub async fn get_usage_limits(&self) -> UsageLimitsResponse {
        let Some(api_key) = self.config.resolve_groq_api_key() else {
            return UsageLimitsResponse {
                success: true,
                is_configured: false,
                usage: None,
                error: None,
            };
        };
        if let Some(cached) = self.cached_limits.lock().ok().and_then(|g| g.clone()) {
            return UsageLimitsResponse {
                success: true,
                is_configured: true,
                usage: Some(cached),
                error: None,
            };
        }
        let usage = self.fetch_fresh_limits(&api_key).await;
        UsageLimitsResponse {
            success: true,
            is_configured: true,
            usage,
            error: None,
        }
    }

    pub async fn refresh_usage_limits(&self) -> UsageLimitsResponse {
        let Some(api_key) = self.config.resolve_groq_api_key() else {
            return UsageLimitsResponse {
                success: false,
                is_configured: false,
                usage: None,
                error: Some("NO_KEY".into()),
            };
        };
        let usage = self.fetch_fresh_limits(&api_key).await;
        UsageLimitsResponse {
            success: usage.is_some(),
            is_configured: true,
            usage,
            error: None,
        }
    }
}
