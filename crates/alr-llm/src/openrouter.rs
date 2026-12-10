//! OpenRouter: catálogo (`GET /models`) e chat (`POST /chat/completions`).

use std::time::{Duration, Instant};

use alr_domain::llm::{effort_levels, price_per_million, reasoning_tokens, Provider};
use serde_json::{json, Map, Value};

use crate::{
    as_f64, as_u64, error_message, refused, send_error, CatalogModel, ChatRequest, ChatResponse,
    LlmClient, LlmError,
};

pub const OPENROUTER_URL: &str = "https://openrouter.ai/api/v1";
/// O site do projeto e o nome do app, que o OpenRouter mostra nas estatísticas de uso.
const REFERER: &str = "https://github.com/robsonsilvalopes/AI_LitReview";
const TITLE: &str = "AI LitReview Desktop";
/// Temperatura quando a triagem não define uma (a mesma da web).
pub(crate) const DEFAULT_TEMPERATURE: f64 = 0.7;
const MODELS_TIMEOUT: Duration = Duration::from_secs(30);
/// Um modelo com raciocínio longo pode levar minutos (o job da web espera até 600 s).
const CHAT_TIMEOUT: Duration = Duration::from_secs(600);
/// A lista pode vir em páginas (`links.next`); poucas, no máximo.
const MAX_PAGES: usize = 10;
const P: Provider = Provider::OpenRouter;

impl LlmClient {
    /// Os modelos do OpenRouter (lista pública, sem chave).
    pub async fn openrouter_models(&self) -> Result<Vec<CatalogModel>, LlmError> {
        let mut models = Vec::new();
        let mut url = Some(format!("{}/models", self.openrouter_url));
        let mut pages = 0;
        while let Some(current) = url.take() {
            pages += 1;
            let response = self
                .http
                .get(&current)
                .header(reqwest::header::ACCEPT, "application/json")
                .timeout(MODELS_TIMEOUT)
                .send()
                .await
                .map_err(|e| send_error(P, &current, e))?;
            if !response.status().is_success() {
                return Err(refused(P, response).await);
            }
            let body: Value = response
                .json()
                .await
                .map_err(|_| LlmError::Unreadable { provider: P })?;
            let data = body
                .get("data")
                .and_then(Value::as_array)
                .ok_or(LlmError::Unreadable { provider: P })?;
            models.extend(data.iter().filter_map(catalog_model));

            let next = body
                .get("links")
                .and_then(|l| l.get("next"))
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty());
            if pages < MAX_PAGES {
                url = next.map(|n| {
                    if n.starts_with("http") {
                        n.to_string()
                    } else {
                        format!("{}{n}", origin(&self.openrouter_url))
                    }
                });
            }
        }
        Ok(models)
    }

    pub(crate) async fn openrouter_chat(
        &self,
        api_key: &str,
        request: &ChatRequest,
    ) -> Result<ChatResponse, LlmError> {
        let api_key = api_key.trim();
        if api_key.is_empty() {
            return Err(LlmError::KeyRequired);
        }
        let url = format!("{}/chat/completions", self.openrouter_url);
        let started = Instant::now();
        let response = self
            .http
            .post(&url)
            .bearer_auth(api_key)
            .header("HTTP-Referer", REFERER)
            .header("X-Title", TITLE)
            .json(&chat_body(request))
            .timeout(CHAT_TIMEOUT)
            .send()
            .await
            .map_err(|e| send_error(P, &url, e))?;
        if !response.status().is_success() {
            return Err(refused(P, response).await);
        }
        let raw = response.text().await.map_err(|e| send_error(P, &url, e))?;
        let duration_ms = started.elapsed().as_millis() as u64;
        parse_chat(&raw, duration_ms)
    }
}

/// `https://openrouter.ai/api/v1` → `https://openrouter.ai`.
fn origin(url: &str) -> &str {
    match url.find("://") {
        Some(i) => match url[i + 3..].find('/') {
            Some(j) => &url[..i + 3 + j],
            None => url,
        },
        None => url,
    }
}

fn chat_body(request: &ChatRequest) -> Value {
    let mut body = Map::new();
    body.insert("model".into(), json!(request.model.trim()));
    body.insert(
        "messages".into(),
        json!([{ "role": "user", "content": request.prompt }]),
    );
    body.insert(
        "temperature".into(),
        json!(request.temperature.unwrap_or(DEFAULT_TEMPERATURE)),
    );
    if let Some(reasoning) = alr_domain::llm::ReasoningEffort::request_parameters(request.effort) {
        body.insert("reasoning".into(), reasoning);
    }
    Value::Object(body)
}

fn parse_chat(raw: &str, duration_ms: u64) -> Result<ChatResponse, LlmError> {
    let body: Value =
        serde_json::from_str(raw).map_err(|_| LlmError::Unreadable { provider: P })?;
    let choices = body.get("choices").and_then(Value::as_array);
    // O OpenRouter às vezes responde 200 com um erro do provedor no corpo.
    if choices.is_none_or(|c| c.is_empty()) {
        if let Some(error) = body.get("error") {
            let status = as_u64(error.get("code"))
                .filter(|c| (400..600).contains(c))
                .unwrap_or(502) as u16;
            return Err(LlmError::Refused {
                provider: P,
                status,
                detail: error_message(raw),
                retry_after: None,
            });
        }
    }
    let content = choices
        .and_then(|c| c.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(content_text);

    let usage = body.get("usage");
    let input_tokens = as_u64(usage.and_then(|u| u.get("prompt_tokens")));
    let output_tokens = as_u64(usage.and_then(|u| u.get("completion_tokens")));
    let total_tokens =
        as_u64(usage.and_then(|u| u.get("total_tokens"))).or(match (input_tokens, output_tokens) {
            (Some(i), Some(o)) => Some(i + o),
            _ => None,
        });
    Ok(ChatResponse {
        content,
        input_tokens,
        output_tokens,
        reasoning_tokens: reasoning_tokens(usage),
        total_tokens,
        cost: as_f64(usage.and_then(|u| u.get("cost"))),
        duration_ms,
        model: body.get("model").and_then(Value::as_str).map(String::from),
        raw: raw.to_string(),
    })
}

/// O conteúdo pode vir como texto ou como lista de partes (`[{type: "text", text}]`).
fn content_text(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => {
            let text: String = parts
                .iter()
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect();
            (!text.is_empty()).then_some(text)
        }
        _ => None,
    }
}

fn catalog_model(model: &Value) -> Option<CatalogModel> {
    let id = model.get("id")?.as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    let text = |key: &str| {
        model
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    };
    let name = Some(text("name"))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| id.to_string());
    let pricing = model.get("pricing");
    Some(CatalogModel {
        id: id.to_string(),
        name,
        description: text("description"),
        context_length: as_u64(model.get("context_length")),
        price_input: price_per_million(pricing.and_then(|p| p.get("prompt"))),
        price_output: price_per_million(pricing.and_then(|p| p.get("completion"))),
        effort: effort_levels(model.get("reasoning")),
        created: model.get("created").and_then(Value::as_i64),
        raw: model.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alr_domain::llm::ReasoningEffort;

    #[test]
    fn body_like_the_web_job() {
        let request = ChatRequest {
            model: " openai/gpt-5-mini ".into(),
            prompt: "Classify".into(),
            temperature: None,
            effort: Some(ReasoningEffort::Low),
            context_window: None,
        };
        assert_eq!(
            chat_body(&request),
            json!({
                "model": "openai/gpt-5-mini",
                "messages": [{"role": "user", "content": "Classify"}],
                "temperature": 0.7,
                "reasoning": {"effort": "low"}
            })
        );
        let request = ChatRequest {
            temperature: Some(0.0),
            effort: None,
            context_window: None,
            ..request
        };
        let body = chat_body(&request);
        assert_eq!(body["temperature"], json!(0.0));
        assert!(body.get("reasoning").is_none());
    }

    #[test]
    fn parses_usage_and_cost() {
        let raw = r#"{"model":"openai/gpt-5-mini","choices":[{"message":{"content":"{\"status\": 1}"}}],
            "usage":{"prompt_tokens":120,"completion_tokens":30,"total_tokens":150,"cost":0.00042,
            "completion_tokens_details":{"reasoning_tokens":12}}}"#;
        let r = parse_chat(raw, 900).expect("resposta");
        assert_eq!(r.content.as_deref(), Some("{\"status\": 1}"));
        assert_eq!(
            (
                r.input_tokens,
                r.output_tokens,
                r.total_tokens,
                r.reasoning_tokens
            ),
            (Some(120), Some(30), Some(150), Some(12))
        );
        assert_eq!(r.cost, Some(0.00042));
        assert_eq!(r.model.as_deref(), Some("openai/gpt-5-mini"));
        assert_eq!(r.duration_ms, 900);
    }

    #[test]
    fn error_inside_a_200_response() {
        let raw = r#"{"error":{"code":429,"message":"Rate limit exceeded"}}"#;
        assert_eq!(
            parse_chat(raw, 1),
            Err(LlmError::Refused {
                provider: P,
                status: 429,
                detail: Some("Rate limit exceeded".into()),
                retry_after: None
            })
        );
        assert!(matches!(
            parse_chat("not json", 1),
            Err(LlmError::Unreadable { .. })
        ));
    }

    #[test]
    fn content_parts_and_missing_content() {
        let raw = r#"{"choices":[{"message":{"content":[{"type":"text","text":"a"},{"type":"text","text":"b"}]}}]}"#;
        assert_eq!(
            parse_chat(raw, 1).expect("ok").content.as_deref(),
            Some("ab")
        );
        let raw = r#"{"choices":[{"message":{"content":null}}]}"#;
        let r = parse_chat(raw, 1).expect("ok");
        assert_eq!(r.content, None);
        assert_eq!(r.total_tokens, None);
    }

    #[test]
    fn catalog_entries() {
        let m = catalog_model(&json!({
            "id": "anthropic/claude-sonnet-5.5", "name": "Anthropic: Claude Sonnet 5.5",
            "description": "x", "context_length": 1000000, "created": 1780000000,
            "pricing": {"prompt": "0.000003", "completion": "0.000015"},
            "reasoning": {"supported_efforts": ["low", "medium", "high"], "default_effort": "high"}
        }))
        .expect("modelo");
        assert_eq!(m.name, "Anthropic: Claude Sonnet 5.5");
        assert_eq!(m.context_length, Some(1_000_000));
        assert!((m.price_input.unwrap_or_default() - 3.0).abs() < 1e-9);
        assert!((m.price_output.unwrap_or_default() - 15.0).abs() < 1e-9);
        assert_eq!(m.effort.default, Some(ReasoningEffort::Medium));
        assert!(catalog_model(&json!({"name": "sem id"})).is_none());
        assert_eq!(
            catalog_model(&json!({"id": "x/y"})).map(|m| m.name),
            Some("x/y".into())
        );
    }

    #[test]
    fn origins() {
        assert_eq!(
            origin("https://openrouter.ai/api/v1"),
            "https://openrouter.ai"
        );
        assert_eq!(origin("http://127.0.0.1:9999"), "http://127.0.0.1:9999");
    }
}
