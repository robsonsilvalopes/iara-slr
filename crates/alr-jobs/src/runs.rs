//! Tarefas da extração de dados e da avaliação de qualidade por IA: um estudo numa extração
//! (`ProcessExtractionOpenRouterStudy`, `ProcessExtractionOllamaStudy`) ou numa avaliação
//! (`ProcessQualityAssessmentStudy`). O prompt leva o texto completo do estudo e os campos ou as
//! questões atuais; a resposta, os trechos e os valores ou as notas vão para o banco.

use std::sync::Arc;
use std::time::Duration;

use alr_domain::extraction::OLLAMA_CONTEXT;
use alr_domain::llm::Provider;
use alr_llm::{ChatRequest, LlmClient};
use alr_store::{NewTask, RunJobs, RunOutcome, RunPhase, RunPrepared, StoreError, Task};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{BoxFuture, EndpointResolver, Failure, Runner};

pub const EXTRACTION_KIND: &str = "extraction";
pub const QUALITY_KIND: &str = "qualityAssessment";

/// Espera por PDFs ainda em conversão para Markdown.
const TEXT_PENDING_WAIT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunPayload {
    pub run: String,
    pub study: String,
}

/// A tarefa de um estudo numa extração ou avaliação por IA. O grupo é a execução.
pub fn run_task(phase: RunPhase, run: &str, study: &str, provider: &str) -> NewTask {
    let kind = match phase {
        RunPhase::Extraction => EXTRACTION_KIND,
        RunPhase::Quality => QUALITY_KIND,
    };
    NewTask {
        group_uuid: run.to_string(),
        kind: kind.to_string(),
        provider: provider.to_string(),
        target: Some(study.to_string()),
        payload: json!(RunPayload {
            run: run.to_string(),
            study: study.to_string(),
        }),
    }
}

pub struct RunRunner {
    client: LlmClient,
    endpoints: EndpointResolver,
    jobs: RunJobs,
}

impl RunRunner {
    pub fn new(client: LlmClient, endpoints: EndpointResolver, jobs: RunJobs) -> Self {
        Self {
            client,
            endpoints,
            jobs,
        }
    }
}

fn payload(task: &Task) -> Result<RunPayload, Failure> {
    serde_json::from_value(task.payload.clone())
        .map_err(|e| Failure::permanent(format!("tarefa inválida: {e}")))
}

fn store_failure(err: StoreError) -> Failure {
    match err {
        // Execução ou estudo apagados: não há o que tentar de novo.
        StoreError::NotFound | StoreError::Screening(_) | StoreError::Corrupt(_) => {
            Failure::permanent(err.to_string())
        }
        other => Failure::temporary(other.to_string(), None),
    }
}

impl Runner for RunRunner {
    fn run(&self, task: Task) -> BoxFuture<Result<Value, Failure>> {
        let client = self.client.clone();
        let endpoints = Arc::clone(&self.endpoints);
        let jobs = self.jobs.clone();
        Box::pin(async move {
            let p = payload(&task)?;
            let work = match jobs
                .prepare(&p.run, &p.study)
                .await
                .map_err(store_failure)?
            {
                RunPrepared::Ready(work) => work,
                RunPrepared::NoFullText { reason } => {
                    jobs.save_no_text(&p.run, &p.study)
                        .await
                        .map_err(store_failure)?;
                    return Ok(json!({ "noText": reason }));
                }
                RunPrepared::TextPending => {
                    return Err(Failure::temporary(
                        "o texto do PDF ainda está sendo extraído",
                        Some(TEXT_PENDING_WAIT),
                    ))
                }
            };
            let provider = work
                .kind
                .provider()
                .ok_or_else(|| Failure::permanent("execução humana não roda por IA"))?;
            let endpoint = endpoints(provider)?;
            let request = ChatRequest {
                model: work.model_id.clone(),
                prompt: work.prompt.clone(),
                temperature: work.temperature,
                effort: None,
                context_window: (provider == Provider::Ollama).then_some(OLLAMA_CONTEXT),
            };
            let response = client.chat(&endpoint, &request).await?;
            let as_i64 = |v: Option<u64>| v.and_then(|n| i64::try_from(n).ok());
            let outcome = RunOutcome {
                input_ai: Some(work.prompt),
                output_ai: Some(response.raw.clone()),
                content: response.content.clone(),
                duration_ms: i64::try_from(response.duration_ms).ok(),
                input_tokens: as_i64(response.input_tokens),
                output_tokens: as_i64(response.output_tokens),
                reasoning_tokens: as_i64(response.reasoning_tokens),
                total_tokens: as_i64(response.total_tokens),
                cost: if provider == Provider::Ollama {
                    Some(0.0)
                } else {
                    response.cost
                },
            };
            let answered = jobs
                .save(&p.run, &p.study, &outcome)
                .await
                .map_err(store_failure)?;
            Ok(json!({ "answered": answered }))
        })
    }

    fn failed(&self, task: Task, message: String) -> BoxFuture<()> {
        let jobs = self.jobs.clone();
        Box::pin(async move {
            let Ok(p) = payload(&task) else {
                return;
            };
            let prompt = jobs.prompt(&p.run, &p.study).await;
            let outcome = RunOutcome::failure(prompt, &message);
            if let Err(e) = jobs.save_failure(&p.run, &p.study, &outcome).await {
                tracing::warn!(error = %e, "erro da execução não gravado no estudo");
            }
        })
    }
}
