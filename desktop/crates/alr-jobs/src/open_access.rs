//! Open-access PDF search task (the web's `DownloadStudyPdf`): one study per task. The group is the
//! search; the result of each study (found, not found, skipped, the links) goes into the task's
//! `result` column, which the search window shows.
//!
//! A single attempt, as on the web: the reasons for not finding are answers, not failures. The
//! contact e-mail and the CORE key are read when the task runs, so that the key never goes into the
//! queue.

use std::sync::Arc;

use alr_sources::{OaCredentials, OaLink, OaOutcome, OpenAccessClient};
use alr_store::{NewTask, PdfJobs, StoreError, Task};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{BoxFuture, Failure, Runner};

pub const OPEN_ACCESS_KIND: &str = "openAccessPdf";
/// Provider of the download tasks (its own limit of simultaneous tasks).
pub const OPEN_ACCESS_PROVIDER: &str = "openAccess";

/// Credentials read at search time.
pub type CredentialsResolver = Arc<dyn Fn() -> OaCredentials + Send + Sync>;
/// Called when a new PDF has been saved (the conversion to Markdown starts).
pub type PdfAdded = Arc<dyn Fn() + Send + Sync>;

/// Result of a study in the search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum PdfSearchResult {
    #[serde(rename_all = "camelCase")]
    Found {
        /// Domain the PDF came from.
        source: String,
        via: String,
        size: usize,
    },
    NotFound {
        reason: alr_sources::NotFound,
        links: Vec<OaLink>,
    },
    /// `alreadyHasPdf`, `uploadedMeanwhile`, or `studyDeleted`.
    Skipped { reason: String },
}

/// The task of a study in a search. The group is the search; the target, the study.
pub fn open_access_task(search: &str, study: &str) -> NewTask {
    NewTask {
        group_uuid: search.to_string(),
        kind: OPEN_ACCESS_KIND.to_string(),
        provider: OPEN_ACCESS_PROVIDER.to_string(),
        target: Some(study.to_string()),
        payload: json!({ "study": study }),
    }
}

pub struct OpenAccessRunner {
    client: OpenAccessClient,
    jobs: PdfJobs,
    credentials: CredentialsResolver,
    on_added: PdfAdded,
}

impl OpenAccessRunner {
    pub fn new(
        client: OpenAccessClient,
        jobs: PdfJobs,
        credentials: CredentialsResolver,
        on_added: PdfAdded,
    ) -> Self {
        Self {
            client,
            jobs,
            credentials,
            on_added,
        }
    }
}

fn host(url: &str) -> String {
    url.split("://")
        .nth(1)
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .unwrap_or(url)
        .to_string()
}

fn store_failure(err: StoreError) -> Failure {
    Failure::permanent(err.to_string())
}

fn result(r: &PdfSearchResult) -> Result<Value, Failure> {
    serde_json::to_value(r).map_err(|e| Failure::permanent(e.to_string()))
}

impl Runner for OpenAccessRunner {
    fn run(&self, task: Task) -> BoxFuture<Result<Value, Failure>> {
        let client = self.client.clone();
        let jobs = self.jobs.clone();
        let credentials = (self.credentials)();
        let on_added = Arc::clone(&self.on_added);
        Box::pin(async move {
            let study = task
                .target
                .clone()
                .ok_or_else(|| Failure::permanent("PDF task without a study"))?;
            let skipped = |reason: &str| {
                result(&PdfSearchResult::Skipped {
                    reason: reason.into(),
                })
            };
            let Some(info) = jobs.target(&study).await.map_err(store_failure)? else {
                return skipped("studyDeleted");
            };
            if info.has_pdf {
                return skipped("alreadyHasPdf");
            }
            match client.fetch(info.doi.as_deref(), &credentials).await {
                OaOutcome::Found(pdf) => {
                    let size = pdf.bytes.len();
                    match jobs.attach(&study, &pdf.bytes).await {
                        Ok(Some(_)) => {
                            on_added();
                            result(&PdfSearchResult::Found {
                                source: host(&pdf.url),
                                via: pdf.via,
                                size,
                            })
                        }
                        Ok(None) => skipped("uploadedMeanwhile"),
                        Err(StoreError::NotFound) => skipped("studyDeleted"),
                        Err(e) => Err(store_failure(e)),
                    }
                }
                OaOutcome::Missing { reason, links } => {
                    result(&PdfSearchResult::NotFound { reason, links })
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        assert_eq!(
            host("https://europepmc.org/articles/PMC1?pdf=render"),
            "europepmc.org"
        );
        assert_eq!(host("http://a.b:8080"), "a.b:8080");
    }

    #[test]
    fn results_as_the_window_reads_them() {
        let found = PdfSearchResult::Found {
            source: "x.org".into(),
            via: "OpenAlex".into(),
            size: 10,
        };
        assert_eq!(
            serde_json::to_value(&found).unwrap_or_default(),
            json!({"status": "found", "source": "x.org", "via": "OpenAlex", "size": 10})
        );
        let missing = PdfSearchResult::NotFound {
            reason: alr_sources::NotFound::Blocked { tried: 2 },
            links: vec![],
        };
        assert_eq!(
            serde_json::to_value(&missing).unwrap_or_default(),
            json!({"status": "notFound", "reason": {"code": "blocked", "tried": 2}, "links": []})
        );
    }
}
