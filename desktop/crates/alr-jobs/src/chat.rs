//! Chat task: sends an already built prompt to a model and stores the response (text, tokens,
//! cost). The AI screenings and extractions of the following phases are tasks of this type, with
//! the prompt built from the study.

use std::sync::Arc;

use alr_domain::llm::Provider;
use alr_llm::{ChatRequest, Endpoint, LlmClient, LlmError};
use alr_store::{NewTask, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{BoxFuture, Failure, Runner};

pub const CHAT_KIND: &str = "chat";

/// The `payload` of a chat task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatPayload {
    pub provider: Provider,
    #[serde(flatten)]
    pub request: ChatRequest,
}

/// A chat task for the queue.
pub fn chat_task(group_uuid: &str, target: Option<&str>, payload: &ChatPayload) -> NewTask {
    NewTask {
        group_uuid: group_uuid.to_string(),
        kind: CHAT_KIND.to_string(),
        provider: payload.provider.as_str().to_string(),
        target: target.map(String::from),
        payload: serde_json::to_value(payload).unwrap_or(Value::Null),
    }
}

/// Where to call each provider, read when the task runs (the key or the Ollama address may have
/// changed since the task entered the queue).
pub type EndpointResolver = Arc<dyn Fn(Provider) -> Result<Endpoint, Failure> + Send + Sync>;

pub struct ChatRunner {
    client: LlmClient,
    endpoints: EndpointResolver,
}

impl ChatRunner {
    pub fn new(client: LlmClient, endpoints: EndpointResolver) -> Self {
        Self { client, endpoints }
    }
}

impl From<LlmError> for Failure {
    fn from(err: LlmError) -> Self {
        Failure {
            message: err.to_string(),
            retryable: err.retryable(),
            retry_after: err.retry_after(),
        }
    }
}

impl Runner for ChatRunner {
    fn run(&self, task: Task) -> BoxFuture<Result<Value, Failure>> {
        let client = self.client.clone();
        let endpoints = Arc::clone(&self.endpoints);
        Box::pin(async move {
            let payload: ChatPayload = serde_json::from_value(task.payload)
                .map_err(|e| Failure::permanent(format!("invalid chat task: {e}")))?;
            let endpoint = endpoints(payload.provider)?;
            let response = client.chat(&endpoint, &payload.request).await?;
            serde_json::to_value(&response).map_err(|e| Failure::permanent(e.to_string()))
        })
    }
}
