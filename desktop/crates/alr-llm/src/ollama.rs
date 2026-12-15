//! Ollama: installed models (`GET /api/tags`) and chat (`POST /api/chat`, without streaming).

use std::time::{Duration, Instant};

use alr_domain::llm::Provider;
use serde_json::{json, Map, Value};

use crate::{
    as_u64, refused, send_error, ChatRequest, ChatResponse, LlmClient, LlmError, LocalModel,
};

pub const DEFAULT_OLLAMA_URL: &str = "http://localhost:11434";
/// A local Ollama answers right away or is not running.
const TAGS_TIMEOUT: Duration = Duration::from_secs(5);
/// Same as the web's job: a large local model can take minutes per study.
const CHAT_TIMEOUT: Duration = Duration::from_secs(300);
const P: Provider = Provider::Ollama;

fn base(url: &str) -> &str {
    let url = url.trim().trim_end_matches('/');
    if url.is_empty() {
        DEFAULT_OLLAMA_URL
    } else {
        url
    }
}

impl LlmClient {
    /// The models installed in the Ollama at `url`.
    pub async fn ollama_models(&self, url: &str) -> Result<Vec<LocalModel>, LlmError> {
        let url = format!("{}/api/tags", base(url));
        let response = self
            .http
            .get(&url)
            .timeout(TAGS_TIMEOUT)
            .send()
            .await
            .map_err(|e| send_error(P, &url, e))?;
        if !response.status().is_success() {
            return Err(refused(P, response).await);
        }
        let body: Value = response
            .json()
            .await
            .map_err(|_| LlmError::Unreadable { provider: P })?;
        let models = body
            .get("models")
            .and_then(Value::as_array)
            .ok_or(LlmError::Unreadable { provider: P })?;
        Ok(models.iter().filter_map(local_model).collect())
    }

    pub(crate) async fn ollama_chat(
        &self,
        url: &str,
        request: &ChatRequest,
    ) -> Result<ChatResponse, LlmError> {
        let url = format!("{}/api/chat", base(url));
        let started = Instant::now();
        let response = self
            .http
            .post(&url)
            .json(&chat_body(request))
            .timeout(CHAT_TIMEOUT)
            .send()
            .await
            .map_err(|e| send_error(P, &url, e))?;
        if !response.status().is_success() {
            return Err(refused(P, response).await);
        }
        let raw = response.text().await.map_err(|e| send_error(P, &url, e))?;
        parse_chat(&raw, started.elapsed().as_millis() as u64)
    }
}

fn chat_body(request: &ChatRequest) -> Value {
    let mut body = Map::new();
    body.insert("model".into(), json!(request.model.trim()));
    body.insert(
        "messages".into(),
        json!([{ "role": "user", "content": request.prompt }]),
    );
    body.insert("stream".into(), json!(false));
    // Without a temperature, the model's applies (like the web's old screenings).
    let mut options = Map::new();
    if let Some(n) = request.context_window {
        options.insert("num_ctx".into(), json!(n));
    }
    if let Some(t) = request.temperature {
        options.insert("temperature".into(), json!(t));
    }
    if !options.is_empty() {
        body.insert("options".into(), Value::Object(options));
    }
    Value::Object(body)
}

fn parse_chat(raw: &str, duration_ms: u64) -> Result<ChatResponse, LlmError> {
    let body: Value =
        serde_json::from_str(raw).map_err(|_| LlmError::Unreadable { provider: P })?;
    if let Some(error) = body.get("error").and_then(Value::as_str) {
        return Err(LlmError::Refused {
            provider: P,
            status: 500,
            detail: Some(error.to_string()),
            retry_after: None,
        });
    }
    let content = body
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .map(String::from);
    let input_tokens = as_u64(body.get("prompt_eval_count"));
    let output_tokens = as_u64(body.get("eval_count"));
    let total_tokens = match (input_tokens, output_tokens) {
        (Some(i), Some(o)) => Some(i + o),
        _ => None,
    };
    Ok(ChatResponse {
        content,
        input_tokens,
        output_tokens,
        reasoning_tokens: None,
        total_tokens,
        cost: None,
        duration_ms,
        model: body.get("model").and_then(Value::as_str).map(String::from),
        raw: raw.to_string(),
    })
}

fn local_model(model: &Value) -> Option<LocalModel> {
    let name = model
        .get("name")
        .or_else(|| model.get("model"))?
        .as_str()?
        .trim();
    if name.is_empty() {
        return None;
    }
    let details = model.get("details");
    let detail = |key: &str| {
        details
            .and_then(|d| d.get(key))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    Some(LocalModel {
        name: name.to_string(),
        size: as_u64(model.get("size")),
        modified_at: model
            .get("modified_at")
            .and_then(Value::as_str)
            .map(String::from),
        parameter_size: detail("parameter_size"),
        quantization: detail("quantization_level"),
        raw: model.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_like_the_web_job() {
        let mut request = ChatRequest {
            model: "llama3.1:8b".into(),
            prompt: "Classify".into(),
            temperature: Some(0.2),
            effort: None,
            context_window: None,
        };
        assert_eq!(
            chat_body(&request),
            json!({
                "model": "llama3.1:8b",
                "messages": [{"role": "user", "content": "Classify"}],
                "stream": false,
                "options": {"temperature": 0.2}
            })
        );
        request.temperature = None;
        assert!(chat_body(&request).get("options").is_none());
        // Final selection (`ProcessFinalOllamaStudy`): context of 32768 and the temperature.
        request.temperature = Some(0.1);
        request.context_window = Some(32768);
        assert_eq!(
            chat_body(&request)["options"],
            json!({"num_ctx": 32768, "temperature": 0.1})
        );
    }

    #[test]
    fn parses_tokens() {
        let raw = r#"{"model":"llama3.1:8b","message":{"role":"assistant","content":"ok"},
            "done":true,"prompt_eval_count":80,"eval_count":20}"#;
        let r = parse_chat(raw, 5).expect("ok");
        assert_eq!(r.content.as_deref(), Some("ok"));
        assert_eq!(
            (r.input_tokens, r.output_tokens, r.total_tokens),
            (Some(80), Some(20), Some(100))
        );
        assert_eq!(r.cost, None);
        assert!(matches!(
            parse_chat(r#"{"error":"model not found"}"#, 1),
            Err(LlmError::Refused { status: 500, .. })
        ));
    }

    #[test]
    fn local_models() {
        let m = local_model(&json!({
            "name": "qwen3:8b", "size": 5225388164u64, "modified_at": "2026-11-02T10:00:00Z",
            "details": {"parameter_size": "8.2B", "quantization_level": "Q4_K_M"}
        }))
        .expect("modelo");
        assert_eq!(m.name, "qwen3:8b");
        assert_eq!(m.size, Some(5_225_388_164));
        assert_eq!(m.parameter_size.as_deref(), Some("8.2B"));
        assert!(local_model(&json!({"size": 1})).is_none());
    }

    #[test]
    fn default_base_url() {
        assert_eq!(base(""), DEFAULT_OLLAMA_URL);
        assert_eq!(base("http://10.0.0.2:11434/ "), "http://10.0.0.2:11434");
    }
}
