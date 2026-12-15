//! AI screening task: a study in a screening of the initial selection (the web's
//! `ProcessOpenRouterStudy` and `ProcessOllamaStudy`) or of the final one (`ProcessFinal*Study`).
//! The prompt is built on the spot with the current template, framework, and criteria; the
//! response, the decision, and the criteria with a score of 6 or 7 go to the database.
//!
//! In the final selection the study's text is the PDF's Markdown. Without text, the study stays
//! pending without calling the AI; with the PDF still being converted, the task waits and tries
//! again.

use std::sync::Arc;

use std::time::Duration;

use alr_domain::llm::Provider;
use alr_domain::screening::{parse_criteria, parse_status, ScreeningPhase};
use alr_llm::{ChatRequest, LlmClient};
use alr_store::{NewTask, Prepared, ScreeningJobs, ScreeningOutcome, StoreError, Task};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{BoxFuture, EndpointResolver, Failure, Runner};

pub const SCREENING_KIND: &str = "initialScreening";
pub const FINAL_SCREENING_KIND: &str = "finalScreening";

/// Ollama context in the final selection (`num_ctx` of `ProcessFinalOllamaStudy`).
pub const FINAL_OLLAMA_CONTEXT: u32 = 32768;

/// Wait for PDFs still being converted to Markdown.
const TEXT_PENDING_WAIT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreeningPayload {
    pub screening: String,
    pub study: String,
}

/// The task of a study in an AI screening. The group is the screening; the target, the study.
pub fn screening_task(
    phase: ScreeningPhase,
    screening: &str,
    study: &str,
    provider: &str,
) -> NewTask {
    let kind = match phase {
        ScreeningPhase::Initial => SCREENING_KIND,
        ScreeningPhase::Final => FINAL_SCREENING_KIND,
    };
    NewTask {
        group_uuid: screening.to_string(),
        kind: kind.to_string(),
        provider: provider.to_string(),
        target: Some(study.to_string()),
        payload: json!(ScreeningPayload {
            screening: screening.to_string(),
            study: study.to_string(),
        }),
    }
}

pub struct ScreeningRunner {
    client: LlmClient,
    endpoints: EndpointResolver,
    jobs: ScreeningJobs,
}

impl ScreeningRunner {
    pub fn new(client: LlmClient, endpoints: EndpointResolver, jobs: ScreeningJobs) -> Self {
        Self {
            client,
            endpoints,
            jobs,
        }
    }
}

fn payload(task: &Task) -> Result<ScreeningPayload, Failure> {
    serde_json::from_value(task.payload.clone())
        .map_err(|e| Failure::permanent(format!("invalid screening task: {e}")))
}

fn store_failure(err: StoreError) -> Failure {
    match err {
        // Screening or study deleted: there is nothing to try again.
        StoreError::NotFound | StoreError::Screening(_) | StoreError::Corrupt(_) => {
            Failure::permanent(err.to_string())
        }
        other => Failure::temporary(other.to_string(), None),
    }
}

impl Runner for ScreeningRunner {
    fn run(&self, task: Task) -> BoxFuture<Result<Value, Failure>> {
        let client = self.client.clone();
        let endpoints = Arc::clone(&self.endpoints);
        let jobs = self.jobs.clone();
        Box::pin(async move {
            let p = payload(&task)?;
            let prepared = jobs
                .prepare(&p.screening, &p.study)
                .await
                .map_err(store_failure)?;
            let work = match prepared {
                Prepared::Ready(work) => work,
                Prepared::AlreadyDecided => return Ok(json!({ "skipped": "alreadyDecided" })),
                Prepared::NoFullText { reason } => {
                    jobs.save(&p.screening, &p.study, &ScreeningOutcome::no_text())
                        .await
                        .map_err(store_failure)?;
                    return Ok(json!({ "status": null, "noText": reason }));
                }
                Prepared::TextPending => {
                    return Err(Failure::temporary(
                        "the PDF text is still being extracted",
                        Some(TEXT_PENDING_WAIT),
                    ))
                }
            };
            let provider = work
                .kind
                .provider()
                .ok_or_else(|| Failure::permanent("a human screening is not processed by AI"))?;
            let endpoint = endpoints(provider)?;
            let request = ChatRequest {
                model: work.model_id.clone(),
                prompt: work.prompt.clone(),
                temperature: work.temperature,
                effort: work.reasoning_effort,
                context_window: (work.phase == ScreeningPhase::Final
                    && provider == Provider::Ollama)
                    .then_some(FINAL_OLLAMA_CONTEXT),
            };
            let response = client.chat(&endpoint, &request).await?;
            let status = parse_status(provider, response.content.as_deref());
            let scores = parse_criteria(Some(&response.raw));
            let as_i64 = |v: Option<u64>| v.and_then(|n| i64::try_from(n).ok());
            let outcome = ScreeningOutcome {
                status,
                input_ai: Some(work.prompt),
                output_ai: Some(response.raw.clone()),
                duration_ms: i64::try_from(response.duration_ms).ok(),
                input_tokens: as_i64(response.input_tokens),
                output_tokens: as_i64(response.output_tokens),
                reasoning_tokens: as_i64(response.reasoning_tokens),
                total_tokens: as_i64(response.total_tokens),
                cost: response.cost,
                criteria: work.criteria.applying(status, &scores),
            };
            jobs.save(&p.screening, &p.study, &outcome)
                .await
                .map_err(store_failure)?;
            Ok(json!({ "status": status }))
        })
    }

    fn failed(&self, task: Task, message: String) -> BoxFuture<()> {
        let jobs = self.jobs.clone();
        Box::pin(async move {
            let Ok(p) = payload(&task) else {
                return;
            };
            let prompt = jobs.prompt(&p.screening, &p.study).await;
            let outcome = ScreeningOutcome::failure(prompt, &message);
            if let Err(e) = jobs.save(&p.screening, &p.study, &outcome).await {
                tracing::warn!(error = %e, "screening error not saved in the study");
            }
        })
    }
}
