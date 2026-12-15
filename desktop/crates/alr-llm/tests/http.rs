//! Requests and responses against a mock server (wiremock).

use alr_domain::llm::{Provider, ReasoningEffort};
use alr_llm::{ChatRequest, Endpoint, LlmClient, LlmError};
use serde_json::json;
use wiremock::matchers::{body_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.into(),
        prompt: "Is this study about screening?".into(),
        temperature: Some(0.0),
        effort: Some(ReasoningEffort::Medium),
        context_window: None,
    }
}

#[tokio::test]
async fn openrouter_chat_sends_key_and_parameters() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .and(header("authorization", "Bearer sk-test"))
        .and(header("x-title", "AI LitReview Desktop"))
        .and(body_json(json!({
            "model": "openai/gpt-5-mini",
            "messages": [{"role": "user", "content": "Is this study about screening?"}],
            "temperature": 0.0,
            "reasoning": {"effort": "medium"}
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "openai/gpt-5-mini",
            "choices": [{"message": {"role": "assistant", "content": "{\"status\": 1}"}}],
            "usage": {"prompt_tokens": 50, "completion_tokens": 10, "total_tokens": 60, "cost": 0.0001}
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = LlmClient::with_openrouter_url(&server.uri()).expect("cliente");
    let endpoint = Endpoint::OpenRouter {
        api_key: "sk-test".into(),
    };
    let r = client
        .chat(&endpoint, &request("openai/gpt-5-mini"))
        .await
        .expect("response");
    assert_eq!(r.content.as_deref(), Some("{\"status\": 1}"));
    assert_eq!(r.total_tokens, Some(60));
    assert_eq!(r.cost, Some(0.0001));
}

#[tokio::test]
async fn openrouter_errors_keep_status_detail_and_retry_after() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/chat/completions"))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("retry-after", "7")
                .set_body_json(json!({"error": {"code": 429, "message": "Rate limit exceeded"}})),
        )
        .mount(&server)
        .await;
    let client = LlmClient::with_openrouter_url(&server.uri()).expect("cliente");
    let err = client
        .chat(
            &Endpoint::OpenRouter {
                api_key: "sk-test".into(),
            },
            &request("x/y"),
        )
        .await
        .expect_err("429");
    assert_eq!(
        err,
        LlmError::Refused {
            provider: Provider::OpenRouter,
            status: 429,
            detail: Some("Rate limit exceeded".into()),
            retry_after: Some(7)
        }
    );
    assert!(err.retryable());
    assert_eq!(err.retry_after(), Some(std::time::Duration::from_secs(7)));
    // The message never carries the key.
    assert!(!err.to_string().contains("sk-test"));
}

#[tokio::test]
async fn openrouter_without_key_does_not_call() {
    let client = LlmClient::with_openrouter_url("http://127.0.0.1:9").expect("cliente");
    let err = client
        .chat(
            &Endpoint::OpenRouter {
                api_key: "  ".into(),
            },
            &request("x/y"),
        )
        .await
        .expect_err("no key");
    assert_eq!(err, LlmError::KeyRequired);
}

#[tokio::test]
async fn openrouter_catalog_follows_pages() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{"id": "a/one", "name": "One", "pricing": {"prompt": "0.000001", "completion": "0.000002"}}],
            "links": {"next": "/models2"}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/models2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [{"id": "b/two", "reasoning": {"supported_efforts": null}}]
        })))
        .mount(&server)
        .await;
    let client = LlmClient::with_openrouter_url(&server.uri()).expect("cliente");
    let models = client.openrouter_models().await.expect("catalog");
    let ids: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["a/one", "b/two"]);
    assert_eq!(models[1].effort.levels.len(), 5);
}

#[tokio::test]
async fn ollama_models_and_chat() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/tags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "models": [{"name": "llama3.1:8b", "size": 4920753328u64, "details": {"parameter_size": "8.0B"}}]
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_json(json!({
            "model": "llama3.1:8b",
            "messages": [{"role": "user", "content": "Is this study about screening?"}],
            "stream": false,
            "options": {"temperature": 0.0}
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "model": "llama3.1:8b", "message": {"role": "assistant", "content": "yes"},
            "done": true, "prompt_eval_count": 30, "eval_count": 2
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(
            ResponseTemplate::new(404).set_body_json(json!({"error": "model 'nope' not found"})),
        )
        .mount(&server)
        .await;

    let client = LlmClient::new().expect("cliente");
    let models = client
        .ollama_models(&format!("{}/", server.uri()))
        .await
        .expect("modelos");
    assert_eq!(models[0].name, "llama3.1:8b");

    let endpoint = Endpoint::Ollama { url: server.uri() };
    let mut req = request("llama3.1:8b");
    req.effort = None;
    let r = client.chat(&endpoint, &req).await.expect("response");
    assert_eq!(r.content.as_deref(), Some("yes"));
    assert_eq!(r.total_tokens, Some(32));

    let err = client
        .chat(&endpoint, &request("nope"))
        .await
        .expect_err("modelo ausente");
    assert!(matches!(
        &err,
        LlmError::Refused { status: 404, detail: Some(d), .. } if d.contains("not found")
    ));
    assert!(!err.retryable());
}

#[tokio::test]
async fn ollama_not_running_is_a_network_error() {
    let client = LlmClient::new().expect("cliente");
    // Port 9 (discard): nothing listens there.
    let err = client
        .ollama_models("http://127.0.0.1:9")
        .await
        .expect_err("no Ollama");
    assert!(matches!(err, LlmError::Network { .. }), "{err:?}");
    assert!(err.retryable());
}
