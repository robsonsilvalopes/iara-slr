//! Fila de tarefas do projeto aberto (Fase 3): o executor nasce quando o projeto abre e para
//! antes de ele fechar. As triagens e extrações por IA (Fases 4 a 6) põem tarefas aqui; a
//! interface acompanha pelo evento [`TASKS_EVENT`].

use std::sync::Arc;

use alr_jobs::{
    ChatRunner, Executor, ExecutorConfig, Failure, KindRouter, Runner, ScreeningRunner, CHAT_KIND,
    SCREENING_KIND,
};
use alr_store::{ScreeningJobs, TaskGroup, TaskStore};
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

fn runner(
    app: &AppHandle,
    state: &AppState,
    jobs: ScreeningJobs,
) -> CommandResult<Arc<dyn Runner>> {
    let client = state.llm_client()?.clone();
    let handle = app.clone();
    let endpoints: alr_jobs::EndpointResolver = Arc::new(move |provider| {
        endpoint_for(&handle.state::<AppState>(), provider).map_err(Failure::from)
    });
    let chat = ChatRunner::new(client.clone(), Arc::clone(&endpoints));
    let screening = ScreeningRunner::new(client, endpoints, jobs);
    Ok(Arc::new(
        KindRouter::new()
            .with(CHAT_KIND, Arc::new(chat))
            .with(SCREENING_KIND, Arc::new(screening)),
    ))
}

/// Inicia o executor da fila do projeto (as tarefas interrompidas voltam a rodar).
pub async fn start_executor(state: &AppState, tasks: TaskStore, jobs: ScreeningJobs) {
    let Some(app) = state.handle.get().cloned() else {
        tracing::error!("executor de tarefas sem acesso à janela");
        return;
    };
    let runner = match runner(&app, state, jobs) {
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
