//! Conversão dos PDFs em Markdown em segundo plano (Fase 2c), como o job `GenerateStudyMarkdown`
//! da web.
//!
//! Uma tarefa só percorre a fila do projeto aberto, um PDF por vez. O projeto não fica travado
//! durante a conversão: o resultado só é gravado se o mesmo projeto continuar aberto e o PDF não
//! tiver mudado. Cada passo avisa a interface pelo evento [`STATUS_EVENT`].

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

/// Fila de conversão: o sinal para acordar a tarefa e o que ela está fazendo.
#[derive(Default)]
pub struct MarkdownQueue {
    wake: Notify,
    /// Código do estudo em conversão.
    current: Mutex<Option<String>>,
    /// O PDFium não carregou: a conversão fica parada.
    unavailable: OnceLock<String>,
}

impl MarkdownQueue {
    /// Avisa que pode haver PDF novo para converter.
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
    /// Código do estudo em conversão.
    current: Option<String>,
    /// O conversor não está disponível (biblioteca do PDFium ausente).
    unavailable: bool,
}

async fn status_of(queue: &MarkdownQueue, store: Option<&ProjectStore>) -> MarkdownStatus {
    let counts = match store {
        Some(store) => store.markdown_counts().await.unwrap_or_else(|e| {
            tracing::warn!(error = %e, "não foi possível contar os PDFs convertidos");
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
        tracing::warn!(error = %e, "evento de conversão não enviado");
    }
}

/// Onde procurar a biblioteca do PDFium: `ALR_PDFIUM`, os recursos do instalador, a pasta do
/// executável e, em desenvolvimento, a pasta baixada por `scripts/fetch-pdfium.sh`.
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
            "biblioteca do PDFium não encontrada em: {}",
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

/// Inicia a tarefa da fila. Ela dorme até [`MarkdownQueue::wake`].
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

/// Converte tudo o que estiver na fila do projeto aberto.
async fn run_pending(app: &AppHandle, converter: &mut Option<Arc<PdfConverter>>) {
    let state = app.state::<AppState>();
    loop {
        let next = {
            let guard = state.project.lock().await;
            match guard.as_ref() {
                Some(store) => match store.next_markdown_job().await {
                    Ok(job) => job.map(|job| (store.root().to_path_buf(), job)),
                    Err(e) => {
                        tracing::warn!(error = %e, "fila de conversão indisponível");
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
                        tracing::error!(error = %message, "PDFium indisponível: conversão parada");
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
            // O projeto foi fechado ou trocado durante a conversão.
            continue;
        };
        let outcome = match &result {
            Ok(markdown) => store.save_markdown(&job, markdown).await.map(|_| ()),
            Err((failure, detail)) => {
                tracing::warn!(study = %job.custom_id, reason = failure.as_str(), "PDF sem Markdown");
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
                "conversão do PDF"
            ),
            Err(e) => {
                // Sem conseguir gravar, a fila andaria em círculo: para até o próximo aviso.
                tracing::error!(error = %e, "resultado da conversão não gravado");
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

/// O texto (Markdown) do PDF do estudo.
#[tauri::command]
pub async fn study_markdown(state: State<'_, AppState>, uuid: String) -> CommandResult<String> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.study_markdown(&uuid).await?)
}

/// Descarta o Markdown (ou a falha) do estudo e converte o PDF de novo.
#[tauri::command]
pub async fn regenerate_markdown(state: State<'_, AppState>, uuid: String) -> CommandResult<Study> {
    let study = {
        let guard = state.project.lock().await;
        store_of(&guard)?.reset_markdown(&uuid).await?
    };
    state.markdown.wake();
    Ok(study)
}

/// Põe de volta na fila os PDFs que falharam.
#[tauri::command]
pub async fn retry_markdown_failures(state: State<'_, AppState>) -> CommandResult<MarkdownStatus> {
    let guard = state.project.lock().await;
    store_of(&guard)?.retry_markdown_failures().await?;
    let status = status_of(&state.markdown, guard.as_ref()).await;
    drop(guard);
    state.markdown.wake();
    Ok(status)
}
