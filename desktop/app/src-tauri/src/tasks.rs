//! Fila de tarefas do projeto aberto (Fase 3): o executor nasce quando o projeto abre e para
//! antes de ele fechar. As triagens e extrações por IA (Fases 4 a 6) põem tarefas aqui; a
//! interface acompanha pelo evento [`TASKS_EVENT`].

use std::sync::Arc;

use alr_config::SecretKey;
use alr_jobs::{
    ChatRunner, Executor, ExecutorConfig, Failure, KindRouter, OpenAccessRunner, RunRunner, Runner,
    ScreeningRunner, CHAT_KIND, EXTRACTION_KIND, FINAL_SCREENING_KIND, OPEN_ACCESS_KIND,
    QUALITY_KIND, SCREENING_KIND,
};
use alr_sources::{OaCredentials, OpenAccessClient};
use alr_store::{PdfJobs, RunJobs, ScreeningJobs, TaskGroup, TaskStore};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::error::{CommandError, CommandResult};
use crate::models::endpoint_for;
use crate::state::AppState;

pub const TASKS_EVENT: &str = "tasks-changed";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TasksChanged<'a> {
    group_uuid: &'a str,
}

/// E-mail de contato e chave do CORE, lidos quando cada busca de PDF roda.
pub(crate) fn open_access_credentials(state: &AppState) -> OaCredentials {
    let email = state
        .config()
        .settings()
        .contact_email
        .clone()
        .filter(|e| !e.trim().is_empty());
    let core_key = match state.secrets.get(SecretKey::CoreApiKey) {
        Ok(key) => key,
        Err(e) => {
            tracing::warn!(error = %e, "chave do CORE não lida do cofre");
            None
        }
    };
    OaCredentials { email, core_key }
}

fn runner(
    app: &AppHandle,
    state: &AppState,
    jobs: ScreeningJobs,
    pdf_jobs: PdfJobs,
    run_jobs: RunJobs,
) -> CommandResult<Arc<dyn Runner>> {
    let client = state.llm_client()?.clone();
    let handle = app.clone();
    let endpoints: alr_jobs::EndpointResolver = Arc::new(move |provider| {
        endpoint_for(&handle.state::<AppState>(), provider).map_err(Failure::from)
    });
    let chat = ChatRunner::new(client.clone(), Arc::clone(&endpoints));
    let screening: Arc<dyn Runner> = Arc::new(ScreeningRunner::new(
        client.clone(),
        Arc::clone(&endpoints),
        jobs,
    ));
    let runs: Arc<dyn Runner> = Arc::new(RunRunner::new(client, endpoints, run_jobs));
    let oa_client = OpenAccessClient::new().map_err(|e| CommandError::new("io", e.to_string()))?;
    let handle = app.clone();
    let credentials: alr_jobs::CredentialsResolver =
        Arc::new(move || open_access_credentials(&handle.state::<AppState>()));
    let handle = app.clone();
    // Um PDF novo entra na conversão para Markdown.
    let on_added: alr_jobs::PdfAdded = Arc::new(move || handle.state::<AppState>().markdown.wake());
    let open_access = OpenAccessRunner::new(oa_client, pdf_jobs, credentials, on_added);
    Ok(Arc::new(
        KindRouter::new()
            .with(CHAT_KIND, Arc::new(chat))
            .with(SCREENING_KIND, Arc::clone(&screening))
            .with(FINAL_SCREENING_KIND, screening)
            .with(EXTRACTION_KIND, Arc::clone(&runs))
            .with(QUALITY_KIND, runs)
            .with(OPEN_ACCESS_KIND, Arc::new(open_access)),
    ))
}

/// Inicia o executor da fila do projeto (as tarefas interrompidas voltam a rodar).
pub async fn start_executor(
    state: &AppState,
    tasks: TaskStore,
    jobs: ScreeningJobs,
    pdf_jobs: PdfJobs,
    run_jobs: RunJobs,
) {
    let Some(app) = state.handle.get().cloned() else {
        tracing::error!("executor de tarefas sem acesso à janela");
        return;
    };
    let runner = match runner(&app, state, jobs, pdf_jobs, run_jobs) {
        Ok(r) => r,
        Err(e) => {
            tracing::error!(error = %e.message, "executor de tarefas não iniciado");
            return;
        }
    };
    let events = app.clone();
    let on_change = move |group: &str| {
        if let Err(e) = events.emit(TASKS_EVENT, TasksChanged { group_uuid: group }) {
            tracing::warn!(error = %e, "evento da fila não enviado");
        }
    };
    match Executor::start(tasks, runner, ExecutorConfig::default(), on_change).await {
        Ok(executor) => {
            let previous = state.executor.lock().await.replace(executor);
            if let Some(previous) = previous {
                previous.shutdown().await;
            }
        }
        Err(e) => tracing::error!(error = %e, "executor de tarefas não iniciado"),
    }
}

pub(crate) async fn with_executor<T>(
    state: &AppState,
    f: impl AsyncFnOnce(&Executor) -> CommandResult<T>,
) -> CommandResult<T> {
    let guard = state.executor.lock().await;
    let executor = guard.as_ref().ok_or_else(CommandError::no_project)?;
    f(executor).await
}

/// Os grupos de tarefas do projeto, com as contagens.
#[tauri::command]
pub async fn task_groups(state: State<'_, AppState>) -> CommandResult<Vec<TaskGroup>> {
    with_executor(&state, async |e| Ok(e.store().groups().await?)).await
}

/// Cancela as tarefas do grupo (as que rodam são interrompidas).
#[tauri::command]
pub async fn cancel_task_group(
    state: State<'_, AppState>,
    group_uuid: String,
) -> CommandResult<u64> {
    with_executor(&state, async |e| Ok(e.cancel_group(&group_uuid).await?)).await
}

/// Põe de volta na fila as tarefas do grupo que falharam ou foram canceladas.
#[tauri::command]
pub async fn retry_task_group(
    state: State<'_, AppState>,
    group_uuid: String,
) -> CommandResult<u64> {
    with_executor(&state, async |e| Ok(e.retry_group(&group_uuid).await?)).await
}
