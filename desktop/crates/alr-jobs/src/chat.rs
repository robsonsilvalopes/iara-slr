//! Tarefa de chat: manda um prompt já montado a um modelo e guarda a resposta (texto, tokens,
//! custo). As triagens e extrações por IA das fases seguintes são tarefas deste tipo, com o
//! prompt montado a partir do estudo.

use std::sync::Arc;

use alr_domain::llm::Provider;
use alr_llm::{ChatRequest, Endpoint, LlmClient, LlmError};
use alr_store::{NewTask, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{BoxFuture, Failure, Runner};

pub const CHAT_KIND: &str = "chat";

/// O `payload` de uma tarefa de chat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatPayload {
    pub provider: Provider,
    #[serde(flatten)]
    pub request: ChatRequest,
}

/// Uma tarefa de chat para a fila.
pub fn chat_task(group_uuid: &str, target: Option<&str>, payload: &ChatPayload) -> NewTask {
    NewTask {
        group_uuid: group_uuid.to_string(),
        kind: CHAT_KIND.to_string(),
        provider: payload.provider.as_str().to_string(),
        target: target.map(String::from),
        payload: serde_json::to_value(payload).unwrap_or(Value::Null),
    }
}

/// Onde chamar cada provedor, lido na hora de executar (a chave ou o endereço do Ollama podem
/// ter mudado desde que a tarefa entrou na fila).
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
                .map_err(|e| Failure::permanent(format!("tarefa de chat inválida: {e}")))?;
            let endpoint = endpoints(payload.provider)?;
            let response = client.chat(&endpoint, &payload.request).await?;
            serde_json::to_value(&response).map_err(|e| Failure::permanent(e.to_string()))
        })
    }
}
