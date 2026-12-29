use crate::config::{AiProvider, ConfigStore};
use crate::db::DbWorker;
use crate::images::ImageIndex;
use crate::tos::all_tos_subtopics;
use reqwest::header::HeaderMap;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const GROQ_ENDPOINT: &str = "https://api.groq.com/openai/v1/chat/completions";
const OPENAI_ENDPOINT: &str = "https://api.openai.com/v1/chat/completions";
const OPENROUTER_ENDPOINT: &str = "https://openrouter.ai/api/v1/chat/completions";
const ANTHROPIC_ENDPOINT: &str = "https://api.anthropic.com/v1/messages";
const GEMINI_DECISIONS_ENDPOINT: &str = "https://generativelanguage.googleapis.com/v1beta/decisions";
pub const GEMINI_DECISION_MODEL: &str = "gemini-decision-2";
pub const TOS_CONFIDENCE_THRESHOLD: f64 = 0.40;
pub const TOS_TEXT_BATCH_SIZE: usize = 25;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BulkTosMode {
    UnclassifiedOnly,
    ReclassifyAll,
}

#[derive(Debug, Clone)]
pub struct BulkTosOptions {
    pub mode: BulkTosMode,
    pub free_tier_pacing: bool,
    pub confidence_threshold: f64,
}

impl Default for BulkTosOptions {
    fn default() -> Self {
        Self {
            mode: BulkTosMode::UnclassifiedOnly,
            free_tier_pacing: false,
            confidence_threshold: TOS_CONFIDENCE_THRESHOLD,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BulkTosProgress {
    pub running: bool,
    pub paused: bool,
    pub done: bool,
    pub cancelled: bool,
    pub total: usize,
    pub processed: usize,
    pub applied: usize,
    pub flagged_low_conf: usize,
    pub multimodal_processed: usize,
    pub errors: usize,
    pub current_subject: String,
    pub status_message: String,
}

#[derive(Clone, Default)]
pub struct BulkTosControl {
    pub paused: Arc<AtomicBool>,
    pub cancelled: Arc<AtomicBool>,
}

impl BulkTosControl {
    pub fn set_paused(&self, p: bool) {
        self.paused.store(p, Ordering::SeqCst);
    }
    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// Sanitizes occasional LLM formatting artifacts in AI explanations:
/// - Converts stray literal `\n` sequences (e.g. `Key Formula:\n` or `...\n2. `) into real newlines
///   while preserving real LaTeX commands starting with `\n` (`\nabla`, `\neq`, `\nu`, `\natural`, `\not`).
/// - Restores accidentally JSON-unescaped formfeed (`\x0c` -> `\f`) before `rac{` (`\frac{`).
pub fn sanitize_ai_explanation_text(raw: &str) -> String {
    let fixed_ff = raw.replace("\x0crac", r"\frac");
    let chars: Vec<char> = fixed_ff.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(fixed_ff.len());
    let mut i = 0;
    while i < n {
        // Consume escaped LaTeX line-breaks `\\` first so `\\n` is never misparsed as `\n`.
        if chars[i] == '\\' && i + 1 < n && chars[i + 1] == '\\' {
            out.push('\\');
            out.push('\\');
            i += 2;
            continue;
        }
        if chars[i] == '\\' && i + 1 < n && chars[i + 1] == 'n' {
            let next = chars.get(i + 2).copied();
            // If followed by an ASCII letter (like `\nabla`, `\neq`, `\nu`, `\newline`), keep as LaTeX!
            let is_latex_cmd = next.is_some_and(|c| c.is_ascii_alphabetic());
            if !is_latex_cmd {
                out.push('\n');
                i += 2;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[derive(Clone)]
pub struct AiClient {
    http: reqwest::Client,
    config: ConfigStore,
    cached_limits: Arc<Mutex<Option<UsageLimits>>>,
}

/// Backward-compatible alias so existing screens (`gauntlet`, `looksfam`, `editor`, `flashcards`)
/// automatically inherit multi-provider BYOK routing without churn.
pub type GroqClient = AiClient;

impl AiClient {
    pub fn new(config: ConfigStore) -> Self {
        let http = reqwest::Client::builder()
            .user_agent("ECEngine-Rust")
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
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

    fn map_http_error(status: u16, detail: String) -> AiTextResponse {
        if status == 401 || status == 403 {
            return AiTextResponse {
                text: None,
                error: Some("INVALID_KEY".into()),
                status: Some(status),
                detail: Some(detail),
            };
        }
        if status == 429 {
            return AiTextResponse {
                text: None,
                error: Some("RATE_LIMITED".into()),
                status: Some(429),
                detail: Some(detail),
            };
        }
        AiTextResponse {
            text: None,
            error: Some("API_ERROR".into()),
            status: Some(status),
            detail: Some(detail),
        }
    }

    fn map_reqwest_error(e: reqwest::Error) -> AiTextResponse {
        if e.is_timeout() {
            AiTextResponse {
                text: None,
                error: Some("TIMEOUT".into()),
                status: None,
                detail: None,
            }
        } else {
            AiTextResponse {
                text: None,
                error: Some("NETWORK_ERROR".into()),
                status: None,
                detail: Some(e.to_string()),
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn post_openai_compatible(
        &self,
        provider: AiProvider,
        endpoint: &str,
        api_key: &str,
        system_prompt: Option<&str>,
        user_prompt: &str,
        max_tokens: Option<u32>,
        temperature: Option<f32>,
        timeout_secs: u64,
    ) -> AiTextResponse {
        let mut messages = Vec::new();
        if let Some(sys) = system_prompt {
            messages.push(json!({ "role": "system", "content": sys }));
        }
        messages.push(json!({ "role": "user", "content": user_prompt }));

        let mut body = json!({
            "model": provider.default_tutor_model(),
            "messages": messages,
        });
        if let Some(mt) = max_tokens {
            body["max_tokens"] = json!(mt);
        }
        if let Some(t) = temperature {
            body["temperature"] = json!(t);
        }

        let mut req = self
            .http
            .post(endpoint)
            .timeout(Duration::from_secs(timeout_secs))
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {api_key}"));

        if provider == AiProvider::OpenRouter {
            req = req
                .header("HTTP-Referer", "https://github.com/vtajaros/ECEngine")
                .header("X-Title", "ECEngine");
        }

        let resp = match req.json(&body).send().await {
            Ok(r) => r,
            Err(e) => return Self::map_reqwest_error(e),
        };

        if provider == AiProvider::Groq {
            self.capture_rate_limits(resp.headers());
        }

        let status = resp.status();
        if !status.is_success() {
            let detail = resp.text().await.unwrap_or_default();
            return Self::map_http_error(status.as_u16(), detail);
        }

        let json_val: Value = match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                return AiTextResponse {
                    text: None,
                    error: Some("API_ERROR".into()),
                    status: Some(200),
                    detail: Some(e.to_string()),
                };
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

    async fn post_gemini_chat(
        &self,
        api_key: &str,
        system_prompt: Option<&str>,
        user_prompt: &str,
        max_tokens: Option<u32>,
        temperature: Option<f32>,
        timeout_secs: u64,
    ) -> AiTextResponse {
        let model = AiProvider::Gemini.default_tutor_model();
        let endpoint = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
        );
        let mut body = json!({
            "contents": [{ "role": "user", "parts": [{ "text": user_prompt }] }]
        });
        if let Some(sys) = system_prompt {
            body["systemInstruction"] = json!({ "parts": [{ "text": sys }] });
        }
        let mut gen_cfg = Map::new();
        if let Some(mt) = max_tokens {
            gen_cfg.insert("maxOutputTokens".into(), json!(mt));
        }
        if let Some(t) = temperature {
            gen_cfg.insert("temperature".into(), json!(t));
        }
        if !gen_cfg.is_empty() {
            body["generationConfig"] = Value::Object(gen_cfg);
        }

        let resp = match self
            .http
            .post(&endpoint)
            .timeout(Duration::from_secs(timeout_secs))
            .header("Content-Type", "application/json")
            .header("x-goog-api-key", api_key)
            .json(&body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => return Self::map_reqwest_error(e),
        };

        let status = resp.status();
        if !status.is_success() {
            let detail = resp.text().await.unwrap_or_default();
            return Self::map_http_error(status.as_u16(), detail);
        }

        let json_val: Value = match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                return AiTextResponse {
                    text: None,
                    error: Some("API_ERROR".into()),
                    status: Some(200),
                    detail: Some(e.to_string()),
                };
            }
        };

        let content = json_val
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter(|p| !p.get("thought").and_then(Value::as_bool).unwrap_or(false))
                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                    .collect::<String>()
            })
            .map(|s| s.trim().to_string())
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
                detail: Some("Empty response from Gemini".into()),
            },
        }
    }

    async fn post_anthropic_chat(
        &self,
        api_key: &str,
        system_prompt: Option<&str>,
        user_prompt: &str,
        max_tokens: Option<u32>,
        temperature: Option<f32>,
        timeout_secs: u64,
    ) -> AiTextResponse {
        let mut body = json!({
            "model": AiProvider::Anthropic.default_tutor_model(),
            "max_tokens": max_tokens.unwrap_or(1024),
            "messages": [{ "role": "user", "content": user_prompt }],
        });
        if let Some(sys) = system_prompt {
            body["system"] = json!(sys);
        }
        if let Some(t) = temperature {
            body["temperature"] = json!(t);
        }

        let resp = match self
            .http
            .post(ANTHROPIC_ENDPOINT)
            .timeout(Duration::from_secs(timeout_secs))
            .header("Content-Type", "application/json")
            .header("x-api-key", api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => return Self::map_reqwest_error(e),
        };

        let status = resp.status();
        if !status.is_success() {
            let detail = resp.text().await.unwrap_or_default();
            return Self::map_http_error(status.as_u16(), detail);
        }

        let json_val: Value = match resp.json().await {
            Ok(v) => v,
            Err(e) => {
                return AiTextResponse {
                    text: None,
                    error: Some("API_ERROR".into()),
                    status: Some(200),
                    detail: Some(e.to_string()),
                };
            }
        };

        let content = json_val
            .pointer("/content/0/text")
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
                detail: Some("Empty response from Anthropic".into()),
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn complete_with_provider(
        &self,
        provider: AiProvider,
        api_key: &str,
        system_prompt: Option<&str>,
        user_prompt: &str,
        max_tokens: Option<u32>,
        temperature: Option<f32>,
        timeout_secs: u64,
    ) -> AiTextResponse {
        match provider {
            AiProvider::Groq => {
                self.post_openai_compatible(
                    provider,
                    GROQ_ENDPOINT,
                    api_key,
                    system_prompt,
                    user_prompt,
                    max_tokens,
                    temperature,
                    timeout_secs,
                )
                .await
            }
            AiProvider::OpenAi => {
                self.post_openai_compatible(
                    provider,
                    OPENAI_ENDPOINT,
                    api_key,
                    system_prompt,
                    user_prompt,
                    max_tokens,
                    temperature,
                    timeout_secs,
                )
                .await
            }
            AiProvider::OpenRouter => {
                self.post_openai_compatible(
                    provider,
                    OPENROUTER_ENDPOINT,
                    api_key,
                    system_prompt,
                    user_prompt,
                    max_tokens,
                    temperature,
                    timeout_secs,
                )
                .await
            }
            AiProvider::Gemini => {
                self.post_gemini_chat(
                    api_key,
                    system_prompt,
                    user_prompt,
                    max_tokens,
                    temperature,
                    timeout_secs,
                )
                .await
            }
            AiProvider::Anthropic => {
                self.post_anthropic_chat(
                    api_key,
                    system_prompt,
                    user_prompt,
                    max_tokens,
                    temperature,
                    timeout_secs,
                )
                .await
            }
        }
    }

    async fn complete_tutor(
        &self,
        system_prompt: Option<&str>,
        user_prompt: &str,
        max_tokens: Option<u32>,
        temperature: Option<f32>,
        timeout_secs: u64,
    ) -> AiTextResponse {
        let Some((provider, api_key)) = self.config.resolve_tutor_provider() else {
            return AiTextResponse {
                text: None,
                error: Some("NO_KEY".into()),
                status: None,
                detail: None,
            };
        };
        self.complete_with_provider(
            provider,
            &api_key,
            system_prompt,
            user_prompt,
            max_tokens,
            temperature,
            timeout_secs,
        )
        .await
    }

    pub async fn test_provider(&self, provider: AiProvider) -> AiTextResponse {
        let Some(api_key) = self.config.resolve_provider_api_key(provider) else {
            return AiTextResponse {
                text: None,
                error: Some("NO_KEY".into()),
                status: None,
                detail: None,
            };
        };
        self.complete_with_provider(provider, &api_key, None, "Reply with OK.", Some(8), Some(0.0), 15)
            .await
    }

    pub async fn explain_question(&self, payload: &ExplainQuestionPayload) -> AiTextResponse {
        let correct_text = payload
            .choices
            .get(payload.correct_answer_index)
            .map(String::as_str)
            .unwrap_or("");
        let correct_letter = (b'A' + (payload.correct_answer_index.min(25) as u8)) as char;
        let choices_text = payload
            .choices
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{}. {c}", (b'A' + (i.min(25) as u8)) as char))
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
     - Enumerated Lists: If the Explanation body lists multiple items (e.g. the five forces, steps, components), place EACH numbered item on its OWN LINE (1. item, then a real line break, then 2. item). Do NOT write them inline as \"(1) item, (2) item\" and NEVER emit literal backslash-n characters.\n\
   - **Key Formula:** Include this section ONLY if a mathematical calculation or specific formula is required. If conceptual, skip entirely. Do not write \"N/A\".\n\
   - **Memory Tip:** Always end with this header. Provide a Mnemonic or Mental Hook (e.g., \"Oersted = Observed magnetism first\"). If a specific mnemonic isn't possible, provide a \"Quick Fact\" instead of generic advice.\n\
2. LATEX: Wrap ALL mathematical formulas, equations, variables (like $V_{{gs}}$, $I_d$, or $\\mu$), and units in standard LaTeX delimiters ($ ... $ or $$ ... $$). ALWAYS use curly braces {{}} for multi-character subscripts and superscripts (e.g. write $H_{{products}}$ or $H_{{\\text{{products}}}}$, $V_{{gs}}$, $r^{{3}}$, NEVER $H_products$ or $V_gs$).\n\
3. SEPARATION: Put one blank line between sections.\n\
4. CONSTRAINTS: Max 150 words. Ensure exponents ($r^3$) and subscripts ($V_{{gs}}$, $H_{{products}}$) render properly by enclosing multi-character subscripts/superscripts in braces {{}}.\n\
5. LATEX REFERENCE:\n\
   - JFET: $g_m = \\frac{{\\Delta I_d}}{{\\Delta V_{{gs}}}}$\n\
   - Reluctance: $S = \\frac{{l}}{{\\mu \\cdot A}}$\n\
   - APF: $APF = \\frac{{n \\cdot \\frac{{4}}{{3}} \\pi r^3}}{{a^3}}$",
            payload.question, choices_text, correct_letter, correct_text
        );

        let system_prompt = "You are a professional ECE (Electronics and Communications Engineering) tutor helping Filipino students prepare for the PRC board exam. Be concise, accurate, and practical.";
        let mut resp = self
            .complete_tutor(Some(system_prompt), &user_prompt, None, None, 20)
            .await;
        if let Some(ref mut t) = resp.text {
            *t = sanitize_ai_explanation_text(t);
        }
        resp
    }

    pub async fn explain_flashcard(&self, payload: &ExplainFlashcardPayload) -> AiTextResponse {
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

        let mut resp = self
            .complete_tutor(None, &user_prompt, Some(800), Some(0.4), 25)
            .await;
        if let Some(ref mut t) = resp.text {
            *t = sanitize_ai_explanation_text(t);
        }
        resp
    }

    pub async fn summarize_deck(&self, payload: &SummarizeDeckPayload) -> AiTextResponse {
        if payload.card_items.is_empty() {
            return AiTextResponse {
                text: None,
                error: Some("NO_CONTENT".into()),
                status: None,
                detail: Some("No card content provided to summarize".into()),
            };
        }

        let title = payload
            .title
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled Deck");
        let subject = payload
            .subject
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("General");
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

        let system_prompt = "You generate ultra-short, direct topic summaries for flashcard decks (maximum 4 topics, strictly under 12 words). You NEVER use introductory phrases or headers. You get straight to the topics.";

        let mut resp = self
            .complete_tutor(Some(system_prompt), &user_prompt, Some(600), Some(0.1), 30)
            .await;
        if let Some(ref mut text) = resp.text {
            let trimmed = text.trim_matches(|c| matches!(c, '"' | '\'' | '`')).trim();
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
                trimmed
                    .get(..prefix.len())
                    .filter(|head| head.eq_ignore_ascii_case(prefix))
                    .map(|_| {
                        trimmed[prefix.len()..].trim_start_matches(|c: char| {
                            c.is_whitespace() || matches!(c, ':' | '-' | '–' | '—')
                        })
                    })
            })
            .unwrap_or(trimmed);
            *text = stripped.trim().to_string();
        }
        resp
    }

    async fn fetch_fresh_limits(&self, api_key: &str) -> Option<UsageLimits> {
        let body = json!({
            "model": AiProvider::Groq.default_tutor_model(),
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

    // ─────────────────────────────────────────────────────────────────────────
    // Gemini Decision 2 Bulk ToS Classification
    // ─────────────────────────────────────────────────────────────────────────

    pub fn has_gemini_decision_access(&self) -> bool {
        self.config
            .resolve_provider_api_key(AiProvider::Gemini)
            .is_some()
    }

    async fn post_gemini_decisions_with_backoff(
        &self,
        api_key: &str,
        body: &Value,
        control: &BulkTosControl,
    ) -> std::result::Result<(Value, u64), String> {
        let mut backoff_secs = 15u64;
        for attempt in 0..5 {
            if control.is_cancelled() {
                return Err("Cancelled".into());
            }
            let resp = self
                .http
                .post(GEMINI_DECISIONS_ENDPOINT)
                .timeout(Duration::from_secs(60))
                .header("Content-Type", "application/json")
                .header("x-goog-api-key", api_key)
                .json(body)
                .send()
                .await;

            match resp {
                Ok(r) => {
                    let status = r.status();
                    if status.as_u16() == 429 {
                        let retry_after = r
                            .headers()
                            .get("retry-after")
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(backoff_secs)
                            .clamp(5, 90);
                        if sleep_cancelable(Duration::from_secs(retry_after), control).await {
                            return Err("Cancelled".into());
                        }
                        backoff_secs = (backoff_secs * 2).min(90);
                        continue;
                    }
                    if status.as_u16() == 401 || status.as_u16() == 403 {
                        let txt = r.text().await.unwrap_or_default();
                        return Err(format!("Gemini API key rejected (HTTP {}): {}", status.as_u16(), txt));
                    }
                    if !status.is_success() {
                        let txt = r.text().await.unwrap_or_default();
                        if attempt < 4 && status.is_server_error() {
                            if sleep_cancelable(Duration::from_secs(5), control).await {
                                return Err("Cancelled".into());
                            }
                            continue;
                        }
                        return Err(format!("Gemini Decisions HTTP {}: {}", status.as_u16(), txt));
                    }
                    let val: Value = r
                        .json()
                        .await
                        .map_err(|e| format!("Invalid JSON from Gemini Decisions: {e}"))?;
                    let input_tokens = val
                        .pointer("/usage/total_input_tokens")
                        .or_else(|| val.pointer("/usage/total_tokens"))
                        .and_then(Value::as_u64)
                        .unwrap_or(12_000);
                    return Ok((val, input_tokens));
                }
                Err(e) => {
                    if attempt < 4 {
                        if sleep_cancelable(Duration::from_secs(4), control).await {
                            return Err("Cancelled".into());
                        }
                        continue;
                    }
                    return Err(format!("Network error: {e}"));
                }
            }
        }
        Err("Rate limited after max retries".into())
    }

    /// Runs resumable, SQLite-checkpointed bulk ToS classification via `gemini-decision-2`.
    pub async fn run_bulk_tos_classification<F>(
        &self,
        db: &DbWorker,
        images_dir: &Path,
        images_index: &ImageIndex,
        options: BulkTosOptions,
        control: BulkTosControl,
        mut on_progress: F,
    ) -> std::result::Result<BulkTosProgress, String>
    where
        F: FnMut(BulkTosProgress),
    {
        let api_key = self
            .config
            .resolve_provider_api_key(AiProvider::Gemini)
            .ok_or_else(|| "No Gemini API key configured".to_string())?;

        // Load candidate cards via DbWorker (WAL + busy_timeout, off Tokio worker thread)
        let mode = options.mode;
        let cards = db
            .call(move |conn| load_cards_for_tos_classification(conn, mode))
            .await
            .map_err(|e| format!("Failed to load cards from SQLite: {e}"))?;
        let total = cards.len();
        let mut progress = BulkTosProgress {
            running: true,
            total,
            status_message: if total == 0 {
                "All cards are already classified.".into()
            } else {
                format!("Preparing {total} cards for Gemini Decision 2...")
            },
            ..Default::default()
        };
        on_progress(progress.clone());

        if total == 0 {
            progress.running = false;
            progress.done = true;
            on_progress(progress.clone());
            return Ok(progress);
        }

        // Split into subject-grouped text cards and multimodal image cards
        let mut text_by_subject: BTreeMap<&'static str, Vec<TosCandidateCard>> = BTreeMap::new();
        let mut image_cards: Vec<(TosCandidateCard, std::path::PathBuf)> = Vec::new();

        for card in cards {
            if let Some(ref img_name) = card.image_path {
                if let Ok(Some(resolved)) = images_index.resolve_safe_path(images_dir, img_name) {
                    image_cards.push((card, resolved));
                    continue;
                }
            }
            text_by_subject.entry(card.subject).or_default().push(card);
        }

        let criteria_cache: HashMap<&'static str, Value> = ["MATH", "ELECS", "GEAS", "EST"]
            .into_iter()
            .map(|s| (s, build_subject_criteria(s)))
            .collect();
        let valid_choices_cache: HashMap<&'static str, HashSet<String>> = criteria_cache
            .iter()
            .map(|(&s, val)| {
                let set = val
                    .as_object()
                    .map(|m| m.keys().cloned().collect())
                    .unwrap_or_default();
                (s, set)
            })
            .collect();

        // 1. Process text cards in subject-scoped batches of 25
        for (subject, subject_cards) in text_by_subject {
            let criteria = criteria_cache
                .get(subject)
                .cloned()
                .unwrap_or_else(|| json!({}));
            let valid_choices = valid_choices_cache
                .get(subject)
                .cloned()
                .unwrap_or_default();

            for chunk in subject_cards.chunks(TOS_TEXT_BATCH_SIZE) {
                if control.is_paused() && !control.is_cancelled() {
                    progress.paused = true;
                    progress.status_message = "Paused — click Resume to continue.".into();
                    on_progress(progress.clone());
                    while control.is_paused() && !control.is_cancelled() {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                }
                if control.is_cancelled() {
                    progress.running = false;
                    progress.paused = false;
                    progress.cancelled = true;
                    progress.status_message = format!(
                        "Stopped at {}/{} cards (already saved to SQLite).",
                        progress.processed, progress.total
                    );
                    on_progress(progress.clone());
                    return Ok(progress);
                }
                progress.paused = false;
                progress.current_subject = subject.to_string();
                progress.status_message = format!(
                    "Classifying {subject} ({}/{})...",
                    progress.processed, progress.total
                );
                on_progress(progress.clone());

                let started = Instant::now();
                let mut input_buf = format!(
                    "Classify each Philippine PRC ECE Licensure Exam card below into its single best {subject} Table of Specifications (ToS) subtopic.\n\n"
                );
                let mut questions_map = Map::new();
                for (idx, card) in chunk.iter().enumerate() {
                    let num = idx + 1;
                    input_buf.push_str(&format!(
                        "[C{num}] Deck: {} | {}\n",
                        card.deck_name, card.text
                    ));
                    questions_map.insert(
                        card.id.clone(),
                        json!({
                            "type": "choice",
                            "instructions": format!("Select the exact PRC ECE {subject} ToS subtopic for card [C{num}]."),
                            "criteria": criteria,
                        }),
                    );
                }

                let body = json!({
                    "model": GEMINI_DECISION_MODEL,
                    "input": input_buf,
                    "questions": Value::Object(questions_map),
                });

                match self
                    .post_gemini_decisions_with_backoff(&api_key, &body, &control)
                    .await
                {
                    Ok((resp_val, tokens_used)) => {
                        let parsed = parse_decision_answers(&resp_val);
                        let card_ids: Vec<String> = chunk.iter().map(|c| c.id.clone()).collect();
                        let valid_set = valid_choices.clone();
                        let threshold = options.confidence_threshold;
                        let (applied, flagged) = db
                            .call(move |conn| {
                                commit_tos_batch_to_sqlite(
                                    conn,
                                    &card_ids,
                                    &parsed,
                                    &valid_set,
                                    threshold,
                                )
                            })
                            .await
                            .map_err(|e| format!("SQLite commit error: {e}"))?;
                        progress.processed += chunk.len();
                        progress.applied += applied;
                        progress.flagged_low_conf += flagged;
                        on_progress(progress.clone());

                        if options.free_tier_pacing {
                            // 50,000 TPM => ~833 tokens/sec. Pace cleanly with a live 1s countdown.
                            let target_ms = ((tokens_used as f64 / 50_000.0) * 60_000.0).ceil() as u64;
                            let elapsed_ms = started.elapsed().as_millis() as u64;
                            if target_ms > elapsed_ms {
                                let wait_secs = (target_ms - elapsed_ms).min(45_000).div_ceil(1000);
                                for rem in (1..=wait_secs).rev() {
                                    if control.is_cancelled() {
                                        break;
                                    }
                                    progress.status_message = format!(
                                        "Free Tier pacing (50k TPM): next batch in {rem}s ({}/{})...",
                                        progress.processed, progress.total
                                    );
                                    on_progress(progress.clone());
                                    if sleep_cancelable(Duration::from_secs(1), &control).await {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    Err(err_msg) => {
                        if control.is_cancelled() {
                            progress.running = false;
                            progress.cancelled = true;
                            progress.status_message = "Classification cancelled.".into();
                            on_progress(progress.clone());
                            return Ok(progress);
                        }
                        if err_msg.contains("rejected") {
                            progress.running = false;
                            progress.status_message = err_msg.clone();
                            on_progress(progress.clone());
                            return Err(err_msg);
                        }
                        progress.errors += chunk.len();
                        progress.processed += chunk.len();
                        progress.status_message = format!("Batch error: {err_msg}");
                        on_progress(progress.clone());
                    }
                }
            }
        }

        // 2. Process multimodal image cards individually with inline image data
        for (card, img_path) in image_cards {
            if control.is_paused() && !control.is_cancelled() {
                progress.paused = true;
                progress.status_message = "Paused — click Resume to continue.".into();
                on_progress(progress.clone());
                while control.is_paused() && !control.is_cancelled() {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
            }
            if control.is_cancelled() {
                progress.running = false;
                progress.paused = false;
                progress.cancelled = true;
                progress.status_message = format!(
                    "Stopped at {}/{} cards (already saved to SQLite).",
                    progress.processed, progress.total
                );
                on_progress(progress.clone());
                return Ok(progress);
            }
            progress.paused = false;
            progress.current_subject = format!("{} (Image)", card.subject);
            progress.status_message = format!(
                "Classifying image card ({}/{})...",
                progress.processed, progress.total
            );
            on_progress(progress.clone());

            let started = Instant::now();
            let criteria = criteria_cache
                .get(card.subject)
                .cloned()
                .unwrap_or_else(|| json!({}));
            let valid_choices = valid_choices_cache
                .get(card.subject)
                .cloned()
                .unwrap_or_default();

            let input_val = match tokio::fs::read(&img_path).await {
                Ok(bytes) if !bytes.is_empty() && bytes.len() <= 8 * 1024 * 1024 => {
                    let mime = guess_image_mime(&img_path);
                    let b64 = base64_encode(&bytes);
                    json!([
                        { "inline_data": { "mime_type": mime, "data": b64 } },
                        { "text": format!("PRC ECE {} card from deck '{}':\n{}", card.subject, card.deck_name, card.text) }
                    ])
                }
                _ => json!(format!(
                    "PRC ECE {} card from deck '{}':\n{}",
                    card.subject, card.deck_name, card.text
                )),
            };

            let mut questions_map = Map::new();
            questions_map.insert(
                card.id.clone(),
                json!({
                    "type": "choice",
                    "instructions": format!("Select the exact PRC ECE {} ToS subtopic for this question and its diagram/image.", card.subject),
                    "criteria": criteria,
                }),
            );

            let body = json!({
                "model": GEMINI_DECISION_MODEL,
                "input": input_val,
                "questions": Value::Object(questions_map),
            });

            match self
                .post_gemini_decisions_with_backoff(&api_key, &body, &control)
                .await
            {
                Ok((resp_val, tokens_used)) => {
                    let parsed = parse_decision_answers(&resp_val);
                    let card_ids = vec![card.id];
                    let threshold = options.confidence_threshold;
                    let (applied, flagged) = db
                        .call(move |conn| {
                            commit_tos_batch_to_sqlite(
                                conn,
                                &card_ids,
                                &parsed,
                                &valid_choices,
                                threshold,
                            )
                        })
                        .await
                        .map_err(|e| format!("SQLite commit error: {e}"))?;
                    progress.processed += 1;
                    progress.multimodal_processed += 1;
                    progress.applied += applied;
                    progress.flagged_low_conf += flagged;
                    on_progress(progress.clone());

                    if options.free_tier_pacing {
                        let target_ms = ((tokens_used as f64 / 50_000.0) * 60_000.0).ceil() as u64;
                        let elapsed_ms = started.elapsed().as_millis() as u64;
                        if target_ms > elapsed_ms {
                            let wait_ms = (target_ms - elapsed_ms).min(15_000);
                            let _ = sleep_cancelable(Duration::from_millis(wait_ms), &control).await;
                        }
                    }
                }
                Err(err_msg) => {
                    if control.is_cancelled() {
                        progress.running = false;
                        progress.paused = false;
                        progress.cancelled = true;
                        progress.status_message = "Classification cancelled.".into();
                        on_progress(progress.clone());
                        return Ok(progress);
                    }
                    if err_msg.contains("rejected") {
                        progress.running = false;
                        progress.status_message = err_msg.clone();
                        on_progress(progress.clone());
                        return Err(err_msg);
                    }
                    progress.errors += 1;
                    progress.processed += 1;
                    progress.status_message = format!("Image card error: {err_msg}");
                    on_progress(progress.clone());
                }
            }
        }

        progress.running = false;
        progress.paused = false;
        progress.done = true;
        progress.status_message = format!(
            "Done: {} classified, {} flagged for review (< {:.0}% conf), {} errors.",
            progress.applied,
            progress.flagged_low_conf,
            options.confidence_threshold * 100.0,
            progress.errors
        );
        on_progress(progress.clone());
        Ok(progress)
    }
}

async fn sleep_cancelable(total: Duration, control: &BulkTosControl) -> bool {
    let mut remaining = total;
    let tick = Duration::from_millis(250);
    while !remaining.is_zero() {
        if control.is_cancelled() {
            return true;
        }
        let step = remaining.min(tick);
        tokio::time::sleep(step).await;
        remaining = remaining.saturating_sub(step);
    }
    control.is_cancelled()
}

#[derive(Debug, Clone)]
struct TosCandidateCard {
    id: String,
    subject: &'static str,
    deck_name: String,
    text: String,
    image_path: Option<String>,
}

pub fn normalize_subject_code(raw: &str) -> Option<&'static str> {
    let u = raw.trim().to_uppercase();
    if u.is_empty() {
        return None;
    }
    if u == "MATH" || u.contains("MATHEMATIC") {
        Some("MATH")
    } else if u == "EST" || u.contains("SYSTEMS") || u.contains("COMM") {
        Some("EST")
    } else if u == "ELECS" || u.contains("ELECTRONICS") {
        Some("ELECS")
    } else if u == "GEAS" || u.contains("GENERAL") || u.contains("APPLIED") {
        Some("GEAS")
    } else {
        None
    }
}

fn extract_card_text_and_image(data_raw: &str, card_type: &str) -> (String, Option<String>) {
    let Ok(v) = serde_json::from_str::<Value>(data_raw) else {
        return (truncate_chars(data_raw, 400), None);
    };
    let image_path = v
        .get("imagePath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut parts = Vec::new();
    match card_type {
        "flashcard" => {
            if let Some(t) = v.get("term").or_else(|| v.get("front")).and_then(Value::as_str) {
                parts.push(format!("Term: {}", t.trim()));
            }
            if let Some(d) = v
                .get("definition")
                .or_else(|| v.get("back"))
                .and_then(Value::as_str)
            {
                parts.push(format!("Def: {}", truncate_chars(d.trim(), 260)));
            }
        }
        "formula" => {
            if let Some(n) = v.get("name").or_else(|| v.get("title")).and_then(Value::as_str) {
                parts.push(format!("Formula: {}", n.trim()));
            }
            if let Some(f) = v.get("formula").and_then(Value::as_str) {
                parts.push(f.trim().to_string());
            }
            if let Some(d) = v.get("description").and_then(Value::as_str) {
                parts.push(truncate_chars(d.trim(), 200));
            }
        }
        _ => {
            if let Some(q) = v.get("question").and_then(Value::as_str) {
                parts.push(format!("Q: {}", truncate_chars(q.trim(), 350)));
            }
            if let Some(choices) = v.get("choices").and_then(Value::as_array) {
                let c_str: Vec<String> = choices
                    .iter()
                    .take(4)
                    .enumerate()
                    .filter_map(|(i, c)| {
                        c.as_str()
                            .map(|s| format!("{}. {}", (b'A' + i as u8) as char, truncate_chars(s.trim(), 60)))
                    })
                    .collect();
                if !c_str.is_empty() {
                    parts.push(format!("Choices: {}", c_str.join(" | ")));
                }
            }
        }
    }

    let joined = if parts.is_empty() {
        truncate_chars(data_raw, 300)
    } else {
        parts.join(" ")
    };
    (joined, image_path)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn build_subject_criteria(subject: &str) -> Value {
    let mut map = Map::new();
    for sub in all_tos_subtopics() {
        if sub.subject == subject {
            map.insert(
                sub.id,
                Value::String(format!("{} ({})", sub.name, sub.parent_topic_name)),
            );
        }
    }
    Value::Object(map)
}

fn parse_decision_answers(resp: &Value) -> HashMap<String, (String, f64)> {
    let mut out = HashMap::new();
    let Some(obj) = resp
        .get("answers")
        .or_else(|| resp.get("results"))
        .and_then(Value::as_object)
    else {
        return out;
    };
    for (card_id, ans) in obj {
        if let Some(choice) = ans.get("choice").and_then(Value::as_str) {
            let conf = ans
                .get("confidence")
                .and_then(Value::as_f64)
                .unwrap_or_else(|| {
                    ans.get("probabilities")
                        .and_then(Value::as_array)
                        .and_then(|arr| {
                            arr.iter().find_map(|p| {
                                if p.get("value").and_then(Value::as_str) == Some(choice) {
                                    p.get("probability").and_then(Value::as_f64)
                                } else {
                                    None
                                }
                            })
                        })
                        .unwrap_or(1.0)
                });
            out.insert(card_id.clone(), (choice.to_string(), conf));
        }
    }
    out
}

fn load_cards_for_tos_classification(
    conn: &Connection,
    mode: BulkTosMode,
) -> crate::error::Result<Vec<TosCandidateCard>> {
    let sql = match mode {
        BulkTosMode::UnclassifiedOnly => {
            "SELECT c.id, t.subject, t.name, c.type, c.data
             FROM cards c
             JOIN topics t ON c.topic_id = t.id
             WHERE c.tos_topic_id IS NULL OR c.tos_topic_id = ''
             ORDER BY t.subject, t.id, c.order_index"
        }
        BulkTosMode::ReclassifyAll => {
            "SELECT c.id, t.subject, t.name, c.type, c.data
             FROM cards c
             JOIN topics t ON c.topic_id = t.id
             ORDER BY t.subject, t.id, c.order_index"
        }
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1).unwrap_or_default(),
            r.get::<_, String>(2).unwrap_or_default(),
            r.get::<_, String>(3).unwrap_or_else(|_| "mcq".into()),
            r.get::<_, String>(4).unwrap_or_default(),
        ))
    })?;

    let mut out = Vec::new();
    for row in rows {
        let (id, subj_raw, deck_name, card_type, data_raw) = row?;
        let Some(subject) = normalize_subject_code(&subj_raw) else {
            continue;
        };
        let (text, image_path) = extract_card_text_and_image(&data_raw, &card_type);
        out.push(TosCandidateCard {
            id,
            subject,
            deck_name,
            text,
            image_path,
        });
    }
    Ok(out)
}

pub(crate) fn commit_tos_batch_to_sqlite(
    conn: &mut Connection,
    card_ids: &[String],
    answers: &HashMap<String, (String, f64)>,
    valid_choices: &HashSet<String>,
    threshold: f64,
) -> crate::error::Result<(usize, usize)> {
    let tx = conn.transaction()?;
    let mut applied = 0usize;
    let mut flagged = 0usize;

    for card_id in card_ids {
        let Some((choice, conf)) = answers.get(card_id) else {
            continue;
        };
        // Re-read current tags inside the transaction so concurrent edits are preserved
        let Some(current_tags_raw) = tx
            .query_row(
                "SELECT tags FROM cards WHERE id = ?1",
                params![card_id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
        else {
            continue;
        };
        let mut tags = parse_tags(current_tags_raw.as_deref());
        let is_valid_choice = valid_choices.contains(choice.as_str());
        if is_valid_choice && *conf >= threshold {
            tags.retain(|t| t != "needs-tos-review" && t != "needs-image-review");
            let tags_json = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into());
            tx.execute(
                "UPDATE cards SET tos_topic_id = ?1, tags = ?2 WHERE id = ?3",
                params![choice, tags_json, card_id],
            )?;
            applied += 1;
        } else {
            if !tags.iter().any(|t| t == "needs-tos-review") {
                tags.push("needs-tos-review".into());
            }
            let tags_json = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into());
            tx.execute(
                "UPDATE cards SET tags = ?1 WHERE id = ?2",
                params![tags_json, card_id],
            )?;
            flagged += 1;
        }
    }

    tx.commit()?;
    Ok((applied, flagged))
}

fn parse_tags(raw: Option<&str>) -> Vec<String> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<String>>(s).unwrap_or_else(|_| vec![s.to_string()])
}

fn guess_image_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "image/png",
    }
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_prefix_detection_works() {
        assert_eq!(AiProvider::detect_from_key("gsk_abc123"), Some(AiProvider::Groq));
        assert_eq!(AiProvider::detect_from_key("AIzaSyD123"), Some(AiProvider::Gemini));
        assert_eq!(AiProvider::detect_from_key("sk-or-v1-abc"), Some(AiProvider::OpenRouter));
        assert_eq!(AiProvider::detect_from_key("sk-ant-api03-xyz"), Some(AiProvider::Anthropic));
        assert_eq!(AiProvider::detect_from_key("sk-proj-123"), Some(AiProvider::OpenAi));
        assert_eq!(AiProvider::detect_from_key("random-unknown"), None);
    }

    #[test]
    fn base64_encodes_correctly() {
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert_eq!(base64_encode(b"M"), "TQ==");
    }

    #[test]
    fn subject_criteria_within_decision_2_limit() {
        for subj in ["MATH", "ELECS", "GEAS", "EST"] {
            let criteria = build_subject_criteria(subj);
            let map = criteria.as_object().expect("criteria must be object");
            assert!(!map.is_empty(), "{subj} criteria should not be empty");
            assert!(map.len() <= 255, "{subj} exceeds 255 option limit: {}", map.len());
        }
    }

    #[test]
    fn parse_decision_answers_extracts_choice_and_confidence() {
        let resp = json!({
            "answers": {
                "card_1": {
                    "type": "choice",
                    "choice": "MATH-1.2",
                    "confidence": 0.94
                },
                "card_2": {
                    "type": "choice",
                    "choice": "MATH-2.1",
                    "probabilities": [
                        { "value": "MATH-2.1", "probability": 0.52 },
                        { "value": "MATH-2.2", "probability": 0.48 }
                    ]
                }
            }
        });
        let parsed = parse_decision_answers(&resp);
        assert_eq!(parsed.get("card_1"), Some(&("MATH-1.2".to_string(), 0.94)));
        assert_eq!(parsed.get("card_2"), Some(&("MATH-2.1".to_string(), 0.52)));
    }

    #[test]
    fn commit_tos_batch_preserves_live_tags_and_rejects_invalid_choices() {
        let mut conn = crate::db::open_in_memory().unwrap();
        conn.execute(
            "INSERT INTO topics (id, name, subject) VALUES ('t1', 'Calc', 'MATH')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cards (id, topic_id, type, data, tags) VALUES ('c1', 't1', 'mcq', '{}', '[\"user-tag\",\"needs-tos-review\"]')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cards (id, topic_id, type, data, tags) VALUES ('c2', 't1', 'mcq', '{}', '[\"keep-me\"]')",
            [],
        )
        .unwrap();

        let mut answers = HashMap::new();
        answers.insert("c1".to_string(), ("MATH-1.1".to_string(), 0.90));
        answers.insert("c2".to_string(), ("HALLUCINATED-99".to_string(), 0.99));

        let mut valid_choices = HashSet::new();
        valid_choices.insert("MATH-1.1".to_string());

        let (applied, flagged) = commit_tos_batch_to_sqlite(
            &mut conn,
            &["c1".to_string(), "c2".to_string()],
            &answers,
            &valid_choices,
            0.40,
        )
        .unwrap();
        assert_eq!((applied, flagged), (1, 1));

        let (tos1, tags1): (Option<String>, String) = conn
            .query_row(
                "SELECT tos_topic_id, tags FROM cards WHERE id = 'c1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(tos1.as_deref(), Some("MATH-1.1"));
        assert!(tags1.contains("user-tag"));
        assert!(!tags1.contains("needs-tos-review"));

        let (tos2, tags2): (Option<String>, String) = conn
            .query_row(
                "SELECT tos_topic_id, tags FROM cards WHERE id = 'c2'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(tos2, None);
        assert!(tags2.contains("keep-me"));
        assert!(tags2.contains("needs-tos-review"));
    }
}
