//! Comandos chamados pela interface. Camada fina: valida a entrada, chama os crates e
//! devolve visões serializáveis. As regras ficam em `alr-domain`, `alr-store` e `alr-config`.

use std::path::{Path, PathBuf};

use alr_config::{ReviewerProfile, SecretKey, SettingsUpdate};
use alr_domain::{ProjectInfo, ProjectInfoUpdate, StepStatus};
use alr_store::{ProjectStore, StoreError};
use serde::Serialize;
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

// ---------------------------------------------------------------- visões

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: &'static str,
    config_dir: String,
    log_dir: String,
    project_format: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretStatus {
    key: SecretKey,
    saved: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    reviewer: ReviewerProfile,
    ollama_url: String,
    contact_email: Option<String>,
    language: Option<String>,
    /// Só se cada chave está salva; o valor nunca vai para a interface.
    secrets: Vec<SecretStatus>,
    /// Erro do cofre do sistema, se ele não puder ser lido.
    secret_store_error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentView {
    path: String,
    name: String,
    last_opened: String,
    /// A pasta ainda existe e parece um projeto.
    available: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    path: String,
    info: ProjectInfo,
    pending_changes: i64,
    /// Etapas visíveis, com o estado de cada uma.
    steps: Vec<StepStatus>,
}

pub(crate) async fn project_view(store: &ProjectStore) -> CommandResult<ProjectView> {
    let info = store.info().await?;
    Ok(ProjectView {
        path: store.root().display().to_string(),
        steps: store.step_statuses().await?,
        pending_changes: store.pending_changes().await?,
        info,
    })
}

fn settings_view(state: &AppState) -> SettingsView {
    let mut secret_store_error = None;
    let secrets = SecretKey::ALL
        .iter()
        .map(|&key| SecretStatus {
            key,
            saved: match state.secrets.has(key) {
                Ok(saved) => saved,
                Err(e) => {
                    secret_store_error.get_or_insert_with(|| e.to_string());
                    false
                }
            },
        })
        .collect();

    let config = state.config();
    let s = config.settings();
    SettingsView {
        reviewer: s.reviewer.clone(),
        ollama_url: s.ollama_url.clone(),
        contact_email: s.contact_email.clone(),
        language: s.language.clone(),
        secrets,
        secret_store_error,
    }
}

// ---------------------------------------------------------------- app e configurações

#[tauri::command]
pub fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        config_dir: state.paths.config_dir.display().to_string(),
        log_dir: state.paths.log_dir.display().to_string(),
        project_format: alr_store::FORMAT,
    }
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> SettingsView {
    settings_view(&state)
}

#[tauri::command]
pub fn save_settings(
    state: State<'_, AppState>,
    update: SettingsUpdate,
) -> CommandResult<SettingsView> {
    state.config().update(update)?;
    Ok(settings_view(&state))
}

#[tauri::command]
pub fn set_secret(
    state: State<'_, AppState>,
    key: SecretKey,
    value: String,
) -> CommandResult<SettingsView> {
    state.secrets.set(key, &value)?;
    tracing::info!(key = key.account(), "chave salva");
    Ok(settings_view(&state))
}

#[tauri::command]
pub fn delete_secret(state: State<'_, AppState>, key: SecretKey) -> CommandResult<SettingsView> {
    state.secrets.delete(key)?;
    tracing::info!(key = key.account(), "chave removida");
    Ok(settings_view(&state))
}

// ---------------------------------------------------------------- projetos recentes

#[tauri::command]
pub fn list_recent(state: State<'_, AppState>) -> Vec<RecentView> {
    state
        .config()
        .settings()
        .recent_projects
        .iter()
        .map(|r| RecentView {
            path: r.path.display().to_string(),
            name: r.name.clone(),
            last_opened: r.last_opened.clone(),
            available: alr_store::is_project_folder(&r.path),
        })
        .collect()
}

#[tauri::command]
pub fn forget_recent(state: State<'_, AppState>, path: String) -> CommandResult<Vec<RecentView>> {
    state.config().forget_recent(Path::new(&path))?;
    Ok(list_recent(state))
}

// ---------------------------------------------------------------- projeto

#[tauri::command]
pub async fn create_project(
    state: State<'_, AppState>,
    parent: String,
    name: String,
) -> CommandResult<ProjectView> {
    let parent = PathBuf::from(parent);
    if !parent.is_dir() {
        return Err(CommandError::new(
            "parentMissing",
            "a pasta escolhida não existe",
        ));
    }
    let store = ProjectStore::create(&parent, &name, state.actor()).await?;
    replace_open_project(&state, store).await
}

#[tauri::command]
pub async fn open_project(state: State<'_, AppState>, path: String) -> CommandResult<ProjectView> {
    let path = PathBuf::from(path);
    {
        let current = state.project.lock().await;
        if let Some(store) = current.as_ref() {
            if same_folder(store.root(), &path) {
                return project_view(store).await;
            }
        }
    }
    let store = match ProjectStore::open(&path, state.actor()).await {
        Ok(store) => store,
        Err(err @ StoreError::NotAProject(_)) => {
            // Uma pasta de recentes que sumiu ou mudou: tira da lista.
            if let Err(e) = state.config().forget_recent(&path) {
                tracing::warn!(error = %e, "não foi possível atualizar os recentes");
            }
            return Err(err.into());
        }
        Err(err) => return Err(err.into()),
    };
    replace_open_project(&state, store).await
}

/// Põe o projeto recém-aberto no lugar do atual (fechando-o) e o registra nos recentes.
pub(crate) async fn replace_open_project(
    state: &AppState,
    mut store: ProjectStore,
) -> CommandResult<ProjectView> {
    let installation = state.config().installation_id();
    store.set_installation(&installation).await?;
    let view = project_view(&store).await?;
    let tasks = store.tasks();
    let jobs = store.screening_jobs();
    let pdf_jobs = store.pdf_jobs();
    let run_jobs = store.run_jobs();
    // O executor usa o banco do projeto anterior: para antes de fechá-lo.
    state.stop_executor().await;
    let previous = state.project.lock().await.replace(store);
    if let Some(previous) = previous {
        previous.close().await;
    }
    crate::tasks::start_executor(state, tasks, jobs, pdf_jobs, run_jobs).await;
    // PDFs sem Markdown (de outra versão ou de uma conversão interrompida) entram na fila.
    state.markdown.wake();
    if let Err(e) = state
        .config()
        .touch_recent(Path::new(&view.path), &view.info.name)
    {
        tracing::warn!(error = %e, "não foi possível atualizar os recentes");
    }
    Ok(view)
}

#[tauri::command]
pub async fn close_project(state: State<'_, AppState>) -> CommandResult<()> {
    crate::sync::sync_before_close(&state).await;
    state.close_project().await;
    Ok(())
}

#[tauri::command]
pub async fn current_project(state: State<'_, AppState>) -> CommandResult<Option<ProjectView>> {
    match state.project.lock().await.as_ref() {
        Some(store) => Ok(Some(project_view(store).await?)),
        None => Ok(None),
    }
}

#[tauri::command]
pub async fn update_project_info(
    state: State<'_, AppState>,
    update: ProjectInfoUpdate,
) -> CommandResult<ProjectView> {
    let guard = state.project.lock().await;
    let store = guard.as_ref().ok_or_else(CommandError::no_project)?;
    store.update_info(update).await?;
    let view = project_view(store).await?;
    drop(guard);
    if let Err(e) = state
        .config()
        .touch_recent(Path::new(&view.path), &view.info.name)
    {
        tracing::warn!(error = %e, "não foi possível atualizar os recentes");
    }
    Ok(view)
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}
