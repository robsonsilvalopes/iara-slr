//! Converts the PDFs to Markdown in the background (Phase 2c), like the web's
//! `GenerateStudyMarkdown` job.
//!
//! A single task goes through the open project's queue, one PDF at a time. The project is not
//! locked during the conversion: the result is only saved if the same project is still open and the
//! PDF has not changed. Each step notifies the interface through the [`STATUS_EVENT`] event.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use alr_domain::studies::Study;
use alr_pdf::{PdfConverter, PdfError};
use alr_store::{MarkdownCounts, MarkdownFailure, ProjectStore};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Notify;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

pub const STATUS_EVENT: &str = "markdown-status";

/// Conversion queue: the signal that wakes the task and what it is doing.
#[derive(Default)]
pub struct MarkdownQueue {
    wake: Notify,
    /// Code of the study being converted.
    current: Mutex<Option<String>>,
    /// PDFium did not load: the conversion is stopped.
    unavailable: OnceLock<String>,
}

impl MarkdownQueue {
    /// Tells the task that there may be a new PDF to convert.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    fn set_current(&self, custom_id: Option<String>) {
        *self
            .current
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = custom_id;
    }

    fn current(&self) -> Option<String> {
        self.current
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownStatus {
    #[serde(flatten)]
    counts: MarkdownCounts,
    /// Code of the study being converted.
    current: Option<String>,
    /// The converter is not available (PDFium library missing).
    unavailable: bool,
}

async fn status_of(queue: &MarkdownQueue, store: Option<&ProjectStore>) -> MarkdownStatus {
    let counts = match store {
        Some(store) => store.markdown_counts().await.unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not count the converted PDFs");
            MarkdownCounts::default()
        }),
        None => MarkdownCounts::default(),
    };
    MarkdownStatus {
        counts,
        current: queue.current(),
        unavailable: queue.unavailable.get().is_some(),
    }
}

async fn emit_status(app: &AppHandle) {
    let state = app.state::<AppState>();
    let status = {
        let guard = state.project.lock().await;
        status_of(&state.markdown, guard.as_ref()).await
    };
    if let Err(e) = app.emit(STATUS_EVENT, status) {
        tracing::warn!(error = %e, "conversion event not sent");
    }
}

/// Where to look for the PDFium library: `ALR_PDFIUM`, the installer's resources, the executable's
/// folder, and, in development, the folder downloaded by `scripts/fetch-pdfium.sh`.
fn library_candidates(app: &AppHandle) -> Vec<PathBuf> {
    let name = PdfConverter::library_file_name();
    let mut out = Vec::new();
    if let Some(path) = std::env::var_os("ALR_PDFIUM") {
        out.push(PathBuf::from(path));
    }
    if let Ok(dir) = app.path().resource_dir() {
        out.push(dir.join("pdfium").join(&name));
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
    {
        out.push(dir.join("pdfium").join(&name));
        out.push(dir.join(&name));
    }
    if cfg!(debug_assertions) {
        out.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("pdfium")
                .join(&name),
        );
    }
    out
}

fn load_converter(app: &AppHandle) -> Result<PdfConverter, String> {
    let candidates = library_candidates(app);
    let Some(path) = candidates.iter().find(|p| p.is_file()) else {
        return Err(format!(
            "PDFium library not found in: {}",
            candidates
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    };
    let converter = PdfConverter::load(path).map_err(|e| e.to_string())?;
    tracing::info!(path = %path.display(), "PDFium carregado");
    Ok(converter)
}

/// Starts the queue's task. It sleeps until [`MarkdownQueue::wake`].
pub fn spawn(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut converter: Option<Arc<PdfConverter>> = None;
        loop {
            run_pending(&app, &mut converter).await;
            emit_status(&app).await;
            app.state::<AppState>().markdown.wake.notified().await;
        }
    });
}

/// Converts everything in the open project's queue.
async fn run_pending(app: &AppHandle, converter: &mut Option<Arc<PdfConverter>>) {
    let state = app.state::<AppState>();
    loop {
        let next = {
            let guard = state.project.lock().await;
            match guard.as_ref() {
                Some(store) => match store.next_markdown_job().await {
                    Ok(job) => job.map(|job| (store.root().to_path_buf(), job)),
                    Err(e) => {
                        tracing::warn!(error = %e, "conversion queue unavailable");
                        None
                    }
                },
                None => None,
            }
        };
        let Some((root, job)) = next else {
            return;
        };

        let conv = match converter {
            Some(c) => Arc::clone(c),
            None => {
                if state.markdown.unavailable.get().is_some() {
                    return;
                }
                let handle = app.clone();
                let loaded = tauri::async_runtime::spawn_blocking(move || load_converter(&handle))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()));
                match loaded {
                    Ok(c) => Arc::clone(converter.insert(Arc::new(c))),
                    Err(message) => {
                        tracing::error!(error = %message, "PDFium unavailable: conversion stopped");
                        let _ = state.markdown.unavailable.set(message);
                        return;
                    }
                }
            }
        };

        state.markdown.set_current(Some(job.custom_id.clone()));
        emit_status(app).await;
        let pdf = root.join(&job.pdf_path);
        let started = std::time::Instant::now();
        let result: Result<String, (MarkdownFailure, Option<String>)> = if pdf.is_file() {
            tauri::async_runtime::spawn_blocking(move || conv.to_markdown(&pdf))
                .await
                .unwrap_or_else(|e| Err(PdfError::Unreadable(e.to_string())))
                .map_err(|err| match err {
                    PdfError::NoText => (MarkdownFailure::NoText, None),
                    PdfError::Encrypted => (MarkdownFailure::Encrypted, None),
                    PdfError::Unreadable(d) | PdfError::Library(d) => {
                        (MarkdownFailure::Unreadable, Some(d))
                    }
                })
        } else {
            Err((MarkdownFailure::Missing, None))
        };
        state.markdown.set_current(None);

        let guard = state.project.lock().await;
        let Some(store) = guard.as_ref().filter(|s| s.root() == root) else {
            // The project was closed or switched during the conversion.
            continue;
        };
        let outcome = match &result {
            Ok(markdown) => store.save_markdown(&job, markdown).await.map(|_| ()),
            Err((failure, detail)) => {
                tracing::warn!(study = %job.custom_id, reason = failure.as_str(), "PDF without Markdown");
                store
                    .record_markdown_failure(&job, *failure, detail.as_deref())
                    .await
            }
        };
        drop(guard);
        match outcome {
            Ok(()) => tracing::info!(
                study = %job.custom_id,
                ms = started.elapsed().as_millis() as u64,
                ok = result.is_ok(),
                "PDF conversion"
            ),
            Err(e) => {
                // Without being able to save, the queue would go in circles: stop until the next
                // signal.
                tracing::error!(error = %e, "conversion result not saved");
                return;
            }
        }
        emit_status(app).await;
    }
}

fn store_of(guard: &Option<ProjectStore>) -> CommandResult<&ProjectStore> {
    guard.as_ref().ok_or_else(CommandError::no_project)
}

#[tauri::command]
pub async fn markdown_status(state: State<'_, AppState>) -> CommandResult<MarkdownStatus> {
    let guard = state.project.lock().await;
    Ok(status_of(&state.markdown, guard.as_ref()).await)
}

/// The text (Markdown) of the study's PDF.
#[tauri::command]
pub async fn study_markdown(state: State<'_, AppState>, uuid: String) -> CommandResult<String> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.study_markdown(&uuid).await?)
}

/// Discards the study's Markdown (or failure) and converts the PDF again.
#[tauri::command]
pub async fn regenerate_markdown(state: State<'_, AppState>, uuid: String) -> CommandResult<Study> {
    let study = {
        let guard = state.project.lock().await;
        store_of(&guard)?.reset_markdown(&uuid).await?
    };
    state.markdown.wake();
    Ok(study)
}

/// Puts the PDFs that failed back in the queue.
#[tauri::command]
pub async fn retry_markdown_failures(state: State<'_, AppState>) -> CommandResult<MarkdownStatus> {
    let guard = state.project.lock().await;
    store_of(&guard)?.retry_markdown_failures().await?;
    let status = status_of(&state.markdown, guard.as_ref()).await;
    drop(guard);
    state.markdown.wake();
    Ok(status)
}
