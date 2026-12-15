//! AI clients (plan, Phase 3): OpenRouter and Ollama.
//!
//! - OpenRouter model catalog (prices, context, reasoning levels) and local Ollama models
//!   (`/api/tags`);
//! - a chat call with the prompt already built, returning the text, the tokens (including
//!   reasoning), and the cost in dollars.
//!
//! The requests are the same as those of the web's jobs (`ProcessOpenRouterStudy`,
//! `ProcessOllamaStudy`). Retries are left to the caller (the task queue): [`LlmError::retryable`]
//! and [`LlmError::retry_after`] say when and how long to wait.
//!
//! The API key never goes into error messages or the log.

mod ollama;
mod openrouter;

use std::time::Duration;

use alr_domain::llm::{EffortLevels, Provider, ReasoningEffort};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use ollama::DEFAULT_OLLAMA_URL;
pub use openrouter::OPENROUTER_URL;

const USER_AGENT: &str = concat!("AI-LitReview-Desktop/", env!("CARGO_PKG_VERSION"));
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Maximum size of the detail of an error coming from the API.
const MAX_DETAIL: usize = 400;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LlmError {
    #[error("OpenRouter API key not set")]
    KeyRequired,
    #[error("the model is required")]
    ModelRequired,
    #[error("the prompt is empty")]
    EmptyPrompt,
    /// The API responded with an error (HTTP or an `error` in the body).
    #[error("{} recusou o pedido (HTTP {status}){}", provider.label(), detail.as_deref().map(|d| format!(": {d}")).unwrap_or_default())]
    Refused {
        provider: Provider,
        status: u16,
        detail: Option<String>,
        /// `Retry-After` in seconds, when present.
        retry_after: Option<u64>,
    },
    #[error("no connection to {host}")]
    Network { provider: Provider, host: String },
    #[error("{} did not answer in time", provider.label())]
    Timeout { provider: Provider },
    #[error("answer from {} in an unexpected format", provider.label())]
    Unreadable { provider: Provider },
    #[error("error preparing the HTTP client: {0}")]
    Client(String),
}

impl LlmError {
    /// Worth trying again later: rate limit, temporary server failure, network.
    pub fn retryable(&self) -> bool {
        match self {
            LlmError::Refused { status, .. } => {
                matches!(
                    status,
                    408 | 409 | 425 | 429 | 500 | 502 | 503 | 504 | 520..=529
                )
            }
            LlmError::Network { .. } | LlmError::Timeout { .. } => true,
            _ => false,
        }
    }

    /// Wait requested by the API (`Retry-After`).
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            LlmError::Refused {
                retry_after: Some(s),
                ..
            } => Some(Duration::from_secs(*s)),
            _ => None,
        }
    }
}

/// A chat call: the prompt already built (one user message, as on the web).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRequest {
    pub model: String,
    pub prompt: String,
    /// `None`: OpenRouter uses 0.7 (the web's default) and Ollama, the model's default.
    pub temperature: Option<f64>,
    /// OpenRouter only; `None` does not send the parameter (the model's own behavior).
    pub effort: Option<ReasoningEffort>,
    /// Ollama only: context size (`options.num_ctx`). The final selection sends 32768, like the
    /// web, so that the full text fits; `None` uses the model's default.
    #[serde(default)]
    pub context_window: Option<u32>,
}

impl ChatRequest {
    fn validate(&self) -> Result<(), LlmError> {
        if self.model.trim().is_empty() {
            return Err(LlmError::ModelRequired);
        }
        if self.prompt.trim().is_empty() {
            return Err(LlmError::EmptyPrompt);
        }
        Ok(())
    }
}

/// Response of a chat call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatResponse {
    /// Response text; `None` when the API responded without content.
    pub content: Option<String>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    /// Already included in `output_tokens` (OpenRouter).
    pub reasoning_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    /// Cost in dollars reported by OpenRouter; Ollama has no cost.
    pub cost: Option<f64>,
    pub duration_ms: u64,
    /// Model that answered, when the API says so (OpenRouter may route).
    pub model: Option<String>,
    /// Response body, stored as the web stores it (`output_ai`).
    pub raw: String,
}

/// A model of the OpenRouter catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogModel {
    pub id: String,
    pub name: String,
    pub description: String,
    pub context_length: Option<u64>,
    /// Dollars per million tokens; `None` when variable or absent.
    pub price_input: Option<f64>,
    pub price_output: Option<f64>,
    pub effort: EffortLevels,
    /// Creation date (Unix seconds), to sort by the newest.
    pub created: Option<i64>,
    /// The object as it came from the API (the web stores it in `available_models.model_json`).
    pub raw: Value,
}

/// A model installed in Ollama.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModel {
    pub name: String,
    pub size: Option<u64>,
    pub modified_at: Option<String>,
    pub parameter_size: Option<String>,
    pub quantization: Option<String>,
    pub raw: Value,
}

/// Where to send the call.
#[derive(Debug, Clone)]
pub enum Endpoint {
    OpenRouter { api_key: String },
    Ollama { url: String },
}

impl Endpoint {
    pub fn provider(&self) -> Provider {
        match self {
            Endpoint::OpenRouter { .. } => Provider::OpenRouter,
            Endpoint::Ollama { .. } => Provider::Ollama,
        }
    }
}

/// HTTP client of both providers. Cheap to clone; create one and reuse it.
#[derive(Debug, Clone)]
pub struct LlmClient {
    http: reqwest::Client,
    openrouter_url: String,
}

impl LlmClient {
    pub fn new() -> Result<Self, LlmError> {
        Self::with_openrouter_url(OPENROUTER_URL)
    }

    /// Another address for the OpenRouter API (tests).
    pub fn with_openrouter_url(url: &str) -> Result<Self, LlmError> {
        // ring takes the place of aws-lc-rs (OpenSSL license). Another part of the process may have
        // already installed a provider: that is fine.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|e| LlmError::Client(e.without_url().to_string()))?;
        Ok(Self {
            http,
            openrouter_url: url.trim_end_matches('/').to_string(),
        })
    }

    /// A chat call to the given provider.
    pub async fn chat(
        &self,
        endpoint: &Endpoint,
        request: &ChatRequest,
    ) -> Result<ChatResponse, LlmError> {
        request.validate()?;
        match endpoint {
            Endpoint::OpenRouter { api_key } => self.openrouter_chat(api_key, request).await,
            Endpoint::Ollama { url } => self.ollama_chat(url, request).await,
        }
    }
}

fn host(url: &str) -> String {
    url.split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or(url)
        .to_string()
}

fn send_error(provider: Provider, url: &str, err: reqwest::Error) -> LlmError {
    if err.is_timeout() {
        return LlmError::Timeout { provider };
    }
    tracing::warn!(host = %host(url), error = %err.without_url(), "network failure in the AI call");
    LlmError::Network {
        provider,
        host: host(url),
    }
}

fn retry_after(response: &reqwest::Response) -> Option<u64> {
    response
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|s| s.is_finite() && *s >= 0.0)
        .map(|s| s.ceil() as u64)
}

/// The error message of a JSON body (`{"error": {"message": ...}}` or `{"error": "..."}`).
fn error_message(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let error = value.get("error")?;
    let text = match error {
        Value::String(s) => s.clone(),
        Value::Object(o) => {
            let message = o.get("message").and_then(Value::as_str).unwrap_or_default();
            // OpenRouter puts the provider's error in metadata.raw.
            let raw = o
                .get("metadata")
                .and_then(|m| m.get("raw"))
                .and_then(Value::as_str);
            match raw {
                Some(raw) if !raw.is_empty() && !message.contains(raw) => {
                    format!("{message} ({raw})")
                }
                _ => message.to_string(),
            }
        }
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| truncate(text, MAX_DETAIL))
}

fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text.to_string(),
    }
}

async fn refused(provider: Provider, response: reqwest::Response) -> LlmError {
    let status = response.status().as_u16();
    let retry_after = retry_after(&response);
    let body = response.text().await.unwrap_or_default();
    let detail = error_message(&body).or_else(|| {
        let text = body.trim();
        // An HTML error page does not help anyone.
        (!text.is_empty() && !text.starts_with('<')).then(|| truncate(text, MAX_DETAIL))
    });
    LlmError::Refused {
        provider,
        status,
        detail,
        retry_after,
    }
}

fn as_u64(v: Option<&Value>) -> Option<u64> {
    match v? {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)),
        Value::String(s) => s.trim().parse::<f64>().ok().map(|f| f.max(0.0) as u64),
        _ => None,
    }
}

fn as_f64(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_messages_from_bodies() {
        assert_eq!(
            error_message(r#"{"error":{"message":"No auth credentials found","code":401}}"#)
                .as_deref(),
            Some("No auth credentials found")
        );
        assert_eq!(
            error_message(
                r#"{"error":{"message":"Provider returned error","metadata":{"raw":"rate limited"}}}"#
            )
            .as_deref(),
            Some("Provider returned error (rate limited)")
        );
        assert_eq!(
            error_message(r#"{"error":"model 'x' not found"}"#).as_deref(),
            Some("model 'x' not found")
        );
        assert_eq!(error_message("<html>"), None);
        assert_eq!(error_message(r#"{"ok":true}"#), None);
    }

    #[test]
    fn retryable_errors() {
        let refused = |status| LlmError::Refused {
            provider: Provider::OpenRouter,
            status,
            detail: None,
            retry_after: None,
        };
        assert!(refused(429).retryable());
        assert!(refused(502).retryable());
        assert!(!refused(401).retryable());
        assert!(!refused(400).retryable());
        assert!(LlmError::Timeout {
            provider: Provider::Ollama
        }
        .retryable());
        assert!(!LlmError::KeyRequired.retryable());
    }

    #[test]
    fn hosts_without_paths() {
        assert_eq!(host("https://openrouter.ai/api/v1/models"), "openrouter.ai");
        assert_eq!(host("http://localhost:11434/api/chat"), "localhost:11434");
    }
}
