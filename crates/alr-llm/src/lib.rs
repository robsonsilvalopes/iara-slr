//! Clientes de IA (plano, Fase 3): OpenRouter e Ollama.
//!
//! - catálogo de modelos do OpenRouter (preços, contexto, níveis de raciocínio) e modelos locais
//!   do Ollama (`/api/tags`);
//! - uma chamada de chat com o prompt já montado, devolvendo o texto, os tokens (inclusive os de
//!   raciocínio) e o custo em dólares.
//!
//! Os pedidos são iguais aos dos jobs da web (`ProcessOpenRouterStudy`, `ProcessOllamaStudy`).
//! Novas tentativas ficam com quem chama (a fila de tarefas): [`LlmError::retryable`] e
//! [`LlmError::retry_after`] dizem quando e quanto esperar.
//!
//! A chave de API nunca entra em mensagens de erro nem no log.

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
/// Tamanho máximo do detalhe de um erro vindo da API.
const MAX_DETAIL: usize = 400;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LlmError {
    #[error("chave de API do OpenRouter não configurada")]
    KeyRequired,
    #[error("o modelo é obrigatório")]
    ModelRequired,
    #[error("o prompt está vazio")]
    EmptyPrompt,
    /// A API respondeu com erro (HTTP ou um `error` no corpo).
    #[error("{} recusou o pedido (HTTP {status}){}", provider.label(), detail.as_deref().map(|d| format!(": {d}")).unwrap_or_default())]
    Refused {
        provider: Provider,
        status: u16,
        detail: Option<String>,
        /// `Retry-After` em segundos, quando veio.
        retry_after: Option<u64>,
    },
    #[error("sem conexão com {host}")]
    Network { provider: Provider, host: String },
    #[error("{} não respondeu a tempo", provider.label())]
    Timeout { provider: Provider },
    #[error("resposta de {} em formato inesperado", provider.label())]
    Unreadable { provider: Provider },
    #[error("erro ao preparar o cliente HTTP: {0}")]
    Client(String),
}

impl LlmError {
    /// Vale tentar de novo mais tarde: limite de pedidos, falha temporária do servidor, rede.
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

    /// Espera pedida pela API (`Retry-After`).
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

/// Uma chamada de chat: o prompt já montado (uma mensagem do usuário, como na web).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRequest {
    pub model: String,
    pub prompt: String,
    /// `None`: o OpenRouter usa 0,7 (padrão da web) e o Ollama, o padrão do modelo.
    pub temperature: Option<f64>,
    /// Só no OpenRouter; `None` não manda o parâmetro (comportamento do próprio modelo).
    pub effort: Option<ReasoningEffort>,
    /// Só no Ollama: tamanho do contexto (`options.num_ctx`). A seleção final manda 32768, como
    /// a web, para o texto completo caber; `None` usa o padrão do modelo.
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

/// Resposta de uma chamada de chat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatResponse {
    /// Texto da resposta; `None` quando a API respondeu sem conteúdo.
    pub content: Option<String>,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    /// Já incluídos em `output_tokens` (OpenRouter).
    pub reasoning_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    /// Custo em dólares informado pelo OpenRouter; o Ollama não tem custo.
    pub cost: Option<f64>,
    pub duration_ms: u64,
    /// Modelo que respondeu, quando a API diz (o OpenRouter pode rotear).
    pub model: Option<String>,
    /// Corpo da resposta, guardado como a web guarda (`output_ai`).
    pub raw: String,
}

/// Um modelo do catálogo do OpenRouter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogModel {
    pub id: String,
    pub name: String,
    pub description: String,
    pub context_length: Option<u64>,
    /// Dólares por milhão de tokens; `None` quando variável ou ausente.
    pub price_input: Option<f64>,
    pub price_output: Option<f64>,
    pub effort: EffortLevels,
    /// Data de criação (segundos Unix), para ordenar pelos mais novos.
    pub created: Option<i64>,
    /// O objeto como veio da API (a web guarda em `available_models.model_json`).
    pub raw: Value,
}

/// Um modelo instalado no Ollama.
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

/// Onde mandar a chamada.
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

/// Cliente HTTP dos dois provedores. Barato de clonar; crie um e reaproveite.
#[derive(Debug, Clone)]
pub struct LlmClient {
    http: reqwest::Client,
    openrouter_url: String,
}

impl LlmClient {
    pub fn new() -> Result<Self, LlmError> {
        Self::with_openrouter_url(OPENROUTER_URL)
    }

    /// Outro endereço para a API do OpenRouter (testes).
    pub fn with_openrouter_url(url: &str) -> Result<Self, LlmError> {
        // O ring fica no lugar do aws-lc-rs (licença OpenSSL). Outro trecho do processo pode
        // já ter instalado um provedor: tudo bem.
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

    /// Uma chamada de chat no provedor indicado.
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
    tracing::warn!(host = %host(url), error = %err.without_url(), "falha de rede na chamada de IA");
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

/// A mensagem de erro de um corpo JSON (`{"error": {"message": ...}}` ou `{"error": "..."}`).
fn error_message(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let error = value.get("error")?;
    let text = match error {
        Value::String(s) => s.clone(),
        Value::Object(o) => {
            let message = o.get("message").and_then(Value::as_str).unwrap_or_default();
            // O OpenRouter põe o erro do provedor em metadata.raw.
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
        // Uma página HTML de erro não ajuda ninguém.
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
