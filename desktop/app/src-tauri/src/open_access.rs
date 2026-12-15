//! Open-access PDF search for the final selection (Phase 5) and the study's PDF for the reader.
//!
//! Each search is a group of tasks in the project's queue, one per study (the web's
//! `DownloadStudyPdf`). The search window reads the progress and the result of each study from
//! those tasks; the most recent one is kept until the next one starts.

use alr_jobs::{open_access_task, OPEN_ACCESS_KIND};
use alr_store::{now_ms, OpenAccessCounts, ProjectStore, TaskCounts, TaskState};
use serde::Serialize;
use serde_json::Value;
use tauri::ipc::Response;
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;
use crate::tasks::{open_access_credentials, with_executor};

fn store_of(guard: &Option<ProjectStore>) -> CommandResult<&ProjectStore> {
    guard.as_ref().ok_or_else(CommandError::no_project)
}

/// A study of the most recent search.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchItem {
    pub study: String,
    pub custom_id: String,
    pub name: String,
    pub doi: Option<String>,
    pub state: TaskState,
    /// `PdfSearchResult` of the finished task.
    pub result: Option<Value>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchProgress {
    pub group_uuid: String,
    pub counts: TaskCounts,
    pub started_at: Option<String>,
    pub items: Vec<SearchItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenAccessStatus {
    pub counts: OpenAccessCounts,
    /// Sources that a search would query now (they depend on the e-mail and the CORE key).
    pub sources: Vec<&'static str>,
    pub has_email: bool,
    pub has_core_key: bool,
    pub search: Option<SearchProgress>,
}

async fn latest_group(state: &AppState) -> CommandResult<Option<alr_store::TaskGroup>> {
    with_executor(state, async |e| {
        Ok(e.store()
            .groups()
            .await?
            .into_iter()
            .find(|g| g.kind == OPEN_ACCESS_KIND))
    })
    .await
}

async fn progress(state: &AppState) -> CommandResult<Option<SearchProgress>> {
    let Some(group) = latest_group(state).await? else {
        return Ok(None);
    };
    let tasks = with_executor(state, async |e| {
        Ok(e.store().group_tasks(&group.group_uuid).await?)
    })
    .await?;
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    let mut items = Vec::with_capacity(tasks.len());
    for task in &tasks {
        let Some(uuid) = &task.target else { continue };
        let (custom_id, name, doi) = match store.study(uuid).await {
            Ok(s) => (s.custom_id, s.name, s.doi),
            Err(alr_store::StoreError::NotFound) => continue,
            Err(e) => return Err(e.into()),
        };
        items.push(SearchItem {
            study: uuid.clone(),
            custom_id,
            name,
            doi,
            state: task.state,
            result: task.result.clone(),
            error: task.error.clone(),
        });
    }
    Ok(Some(SearchProgress {
        started_at: tasks.iter().map(|t| t.created_at.clone()).min(),
        group_uuid: group.group_uuid,
        counts: group.counts,
        items,
    }))
}

#[tauri::command]
pub async fn open_access_status(state: State<'_, AppState>) -> CommandResult<OpenAccessStatus> {
    let credentials = open_access_credentials(&state);
    let counts = {
        let guard = state.project.lock().await;
        store_of(&guard)?.open_access_counts().await?
    };
    Ok(OpenAccessStatus {
        counts,
        sources: alr_sources::open_access::sources(&credentials),
        has_email: credentials.email.is_some(),
        has_core_key: credentials.core_key.is_some(),
        search: progress(&state).await?,
    })
}

/// Starts a search for the final selection studies with a DOI and no PDF (`fetchOpenAccessPdfs`).
/// Returns how many were queued; the previous search, if finished, leaves the list.
#[tauri::command]
pub async fn start_open_access_search(state: State<'_, AppState>) -> CommandResult<usize> {
    if let Some(group) = latest_group(&state).await? {
        if group.counts.active() {
            return Err(CommandError::new(
                "searchRunning",
                "a PDF search is already running in this project",
            ));
        }
    }
    let targets = {
        let guard = state.project.lock().await;
        store_of(&guard)?.open_access_targets().await?
    };
    if targets.is_empty() {
        return Ok(0);
    }
    let group = format!("openAccess-{}", now_ms());
    let tasks: Vec<_> = targets
        .iter()
        .map(|study| open_access_task(&group, study))
        .collect();
    with_executor(&state, async |e| {
        let old: Vec<String> = e
            .store()
            .groups()
            .await?
            .into_iter()
            .filter(|g| g.kind == OPEN_ACCESS_KIND)
            .map(|g| g.group_uuid)
            .collect();
        for g in old {
            e.store().delete_group(&g).await?;
        }
        e.enqueue(&tasks).await?;
        Ok(())
    })
    .await?;
    Ok(targets.len())
}

/// Stops the search: the studies not searched yet leave the queue.
#[tauri::command]
pub async fn cancel_open_access_search(state: State<'_, AppState>) -> CommandResult<u64> {
    let Some(group) = latest_group(&state).await? else {
        return Ok(0);
    };
    with_executor(&state, async |e| {
        Ok(e.cancel_group(&group.group_uuid).await?)
    })
    .await
}

/// The bytes of the study's PDF, for the final selection reader (pdf.js).
#[tauri::command]
pub async fn study_pdf_bytes(state: State<'_, AppState>, uuid: String) -> CommandResult<Response> {
    let path = {
        let guard = state.project.lock().await;
        store_of(&guard)?.study_pdf(&uuid).await?
    };
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|e| CommandError::new("io", e.to_string()))?;
    Ok(Response::new(bytes))
}
