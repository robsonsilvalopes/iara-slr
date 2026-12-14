//! Sincronização com a versão web (Fase 8): servidores e contas (Configurações → Servidor web),
//! vínculo do projeto, sincronizar agora/automática, conflitos e histórico.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use alr_config::{
    sync_token_account, KeyringStore, SecretStore, ServerAccount, ServerConfig, SyncDefaults,
};
use alr_store::{
    ProjectStore, Resolution, SyncConflict, SyncHistoryEntry, SyncMode, SyncPreferences, SyncState,
};
use alr_sync::{ProjectSummary, Stage, SyncClient, SyncReport, TokenStore};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::commands::{replace_open_project, ProjectView};
use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

pub const SYNC_EVENT: &str = "sync-changed";
pub const SYNC_PROGRESS_EVENT: &str = "sync-progress";

/// Quanto o navegador tem para voltar do login.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

/// Token de renovação de um servidor no cofre do sistema.
struct KeyringTokens {
    account: String,
}

impl TokenStore for KeyringTokens {
    fn refresh_token(&self) -> Option<String> {
        match KeyringStore.get_named(&self.account) {
            Ok(v) => v,
            Err(e) => {
                tracing::warn!(error = %e, "token da sincronização não lido do cofre");
                None
            }
        }
    }

    fn save_refresh_token(&self, token: &str) {
        if let Err(e) = KeyringStore.set_named(&self.account, token) {
            tracing::warn!(error = %e, "token da sincronização não gravado no cofre");
        }
    }

    fn clear(&self) {
        if let Err(e) = KeyringStore.delete_named(&self.account) {
            tracing::warn!(error = %e, "token da sincronização não apagado do cofre");
        }
    }
}

fn tokens_for(server: &ServerConfig) -> Arc<KeyringTokens> {
    Arc::new(KeyringTokens {
        account: sync_token_account(&server.id),
    })
}

fn client_for(state: &AppState, server: &ServerConfig) -> CommandResult<SyncClient> {
    let installation = state.config().installation_id();
    Ok(SyncClient::new(
        &server.url,
        &installation,
        tokens_for(server),
    )?)
}

fn server(state: &AppState, id: &str) -> CommandResult<ServerConfig> {
    state
        .config()
        .server(id)
        .cloned()
        .ok_or_else(|| CommandError::new("serverNotFound", "servidor não encontrado"))
}

// ---------------------------------------------------------------- servidores

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerView {
    id: String,
    name: String,
    url: String,
    account: Option<ServerAccount>,
    /// Há um token de renovação no cofre.
    connected: bool,
}

fn server_view(server: &ServerConfig) -> ServerView {
    let connected = tokens_for(server).refresh_token().is_some();
    ServerView {
        id: server.id.clone(),
        name: server.name.clone(),
        url: server.url.clone(),
        account: server.account.clone().filter(|_| connected),
        connected,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServersView {
    servers: Vec<ServerView>,
    defaults: SyncDefaults,
    installation_id: String,
}

fn servers_view(state: &AppState) -> ServersView {
    let config = state.config();
    let settings = config.settings();
    ServersView {
        servers: settings.servers.iter().map(server_view).collect(),
        defaults: settings.sync_defaults.clone(),
        installation_id: config.installation_id(),
    }
}

#[tauri::command]
pub fn list_servers(state: State<'_, AppState>) -> ServersView {
    servers_view(&state)
}

#[tauri::command]
pub fn add_server(
    state: State<'_, AppState>,
    name: String,
    url: String,
) -> CommandResult<ServersView> {
    state.config().add_server(&name, &url)?;
    Ok(servers_view(&state))
}

#[tauri::command]
pub fn remove_server(state: State<'_, AppState>, id: String) -> CommandResult<ServersView> {
    let server = server(&state, &id)?;
    tokens_for(&server).clear();
    state.config().remove_server(&id)?;
    Ok(servers_view(&state))
}

#[tauri::command]
pub fn save_sync_defaults(
    state: State<'_, AppState>,
    defaults: SyncDefaults,
) -> CommandResult<ServersView> {
    state.config().set_sync_defaults(defaults)?;
    Ok(servers_view(&state))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerTest {
    /// A API de sincronização respondeu.
    reachable: bool,
    /// Nome e versão do servidor (só com a conta conectada).
    server_name: Option<String>,
    server_version: Option<String>,
    api_version: Option<String>,
    compatible: Option<bool>,
    account: Option<String>,
    message: Option<String>,
}

/// Testa a conexão: com a conta conectada, `GET /meta`; sem ela, só confirma que a API existe
/// (o servidor responde 401 no formato do contrato).
#[tauri::command]
pub async fn test_server(state: State<'_, AppState>, id: String) -> CommandResult<ServerTest> {
    let server = server(&state, &id)?;
    let client = client_for(&state, &server)?;
    match client.meta().await {
        Ok(meta) => Ok(ServerTest {
            reachable: true,
            compatible: Some(meta.compatible()),
            server_name: Some(meta.server.name),
            server_version: Some(meta.server.version),
            api_version: Some(meta.api_version),
            account: Some(meta.user.name),
            message: None,
        }),
        Err(alr_sync::SyncError::Unauthorized) => {
            // Sem login: a API existe se o /meta recusa com 401 em JSON.
            let reachable = alr_sync::probe_api(&server.url).await? == 401;
            Ok(ServerTest {
                reachable,
                server_name: None,
                server_version: None,
                api_version: None,
                compatible: None,
                account: None,
                message: Some(if reachable {
                    "a API de sincronização respondeu; conecte a conta para ver a versão".into()
                } else {
                    "o endereço respondeu, mas não parece ter a API de sincronização".into()
                }),
            })
        }
        Err(e) => Err(e.into()),
    }
}

/// Conecta a conta: abre o navegador na página de autorização da web e espera a volta.
#[tauri::command]
pub async fn connect_server(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<ServersView> {
    let server = server(&state, &id)?;
    let login = alr_sync::start_login(&server.url).await?;
    let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel();
    if let Some(previous) = state
        .login_cancel
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .replace(cancel_tx)
    {
        let _ = previous.send(());
    }
    if let Err(e) = app.opener().open_url(&login.authorize_url, None::<&str>) {
        tracing::warn!(error = %e, "navegador não abriu");
        return Err(CommandError::new(
            "browserNotOpened",
            format!(
                "não foi possível abrir o navegador; abra este endereço: {}",
                login.authorize_url
            ),
        ));
    }
    let tokens = tokio::select! {
        result = login.finish(LOGIN_TIMEOUT) => result?,
        _ = cancel_rx => return Err(CommandError::new("loginCancelled", "login cancelado")),
    };
    let store = tokens_for(&server);
    let Some(refresh) = tokens.refresh_token.clone() else {
        return Err(CommandError::new(
            "syncLogin",
            "o servidor não devolveu um token de renovação",
        ));
    };
    store.save_refresh_token(&refresh);
    let installation = state.config().installation_id();
    let client = SyncClient::new(&server.url, &installation, store)?
        .with_access_token(&tokens.access_token, tokens.expires_in)
        .await;
    let meta = client.meta().await?;
    state.config().set_server_account(
        &server.id,
        Some(ServerAccount {
            user_uuid: meta.user.uuid,
            name: meta.user.name,
            connected_at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        }),
    )?;
    tracing::info!(server = %server.url, "conta conectada");
    Ok(servers_view(&state))
}

#[tauri::command]
pub fn cancel_connect(state: State<'_, AppState>) {
    if let Some(cancel) = state
        .login_cancel
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take()
    {
        let _ = cancel.send(());
    }
}

/// Desconecta: apaga o token do cofre. A web lista o dispositivo até ele ser revogado lá
/// (Configurações → Dispositivos), porque a API não tem um endpoint de revogação.
#[tauri::command]
pub fn disconnect_server(state: State<'_, AppState>, id: String) -> CommandResult<ServersView> {
    let server = server(&state, &id)?;
    tokens_for(&server).clear();
    state.config().set_server_account(&id, None)?;
    Ok(servers_view(&state))
}

#[tauri::command]
pub async fn remote_projects(
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<Vec<ProjectSummary>> {
    let server = server(&state, &id)?;
    let client = client_for(&state, &server)?;
    Ok(client.projects().await?)
}

fn default_prefs(state: &AppState) -> SyncPreferences {
    let d = state.config().settings().sync_defaults.clone();
    SyncPreferences {
        mode: match d.mode.as_str() {
            "auto" => SyncMode::Auto,
            "paused" => SyncMode::Paused,
            _ => SyncMode::Manual,
        },
        interval_minutes: d.interval_minutes,
        sync_pdfs: d.sync_pdfs,
        omit_ai_io: d.omit_ai_io,
    }
}

fn progress_emitter(app: &AppHandle) -> impl Fn(Stage) + Send + Sync + 'static {
    let app = app.clone();
    move |stage: Stage| {
        let _ = app.emit(SYNC_PROGRESS_EVENT, &stage);
    }
}

/// "Baixar projeto do servidor": cria `<pasta>/<nome>.alrproj` e abre.
#[tauri::command]
pub async fn clone_remote_project(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    project_uuid: String,
    parent: String,
) -> CommandResult<ProjectView> {
    let server = server(&state, &id)?;
    let parent = PathBuf::from(parent);
    if !parent.is_dir() {
        return Err(CommandError::new(
            "parentMissing",
            "a pasta escolhida não existe",
        ));
    }
    let client = client_for(&state, &server)?;
    let summary = client
        .projects()
        .await?
        .into_iter()
        .find(|p| p.uuid == project_uuid)
        .ok_or_else(|| CommandError::new("notFound", "o projeto não está mais no servidor"))?;
    let _running = state.sync_running.lock().await;
    let installation = state.config().installation_id();
    let progress = progress_emitter(&app);
    let root = alr_sync::clone_project(
        &parent,
        &summary,
        state.actor(),
        &installation,
        &client,
        &default_prefs(&state),
        &progress,
    )
    .await?;
    let store = ProjectStore::open(&root, state.actor()).await?;
    let view = replace_open_project(&state, store).await?;
    let _ = app.emit(SYNC_EVENT, ());
    Ok(view)
}

// ---------------------------------------------------------------- projeto

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusView {
    state: SyncState,
    /// Servidor do vínculo, se estiver nas Configurações.
    server: Option<ServerView>,
    running: bool,
    /// A sincronização mais recente (para o indicador mostrar erro).
    last: Option<SyncHistoryEntry>,
}

#[tauri::command]
pub async fn sync_status(state: State<'_, AppState>) -> CommandResult<SyncStatusView> {
    let guard = state.project.lock().await;
    let store = guard.as_ref().ok_or_else(CommandError::no_project)?;
    let sync = store.sync_state().await?;
    let last = store.sync_history(1).await?.into_iter().next();
    drop(guard);
    let server = sync
        .link
        .as_ref()
        .and_then(|l| state.config().server_by_url(&l.server_url).cloned())
        .map(|s| server_view(&s));
    Ok(SyncStatusView {
        state: sync,
        server,
        running: state.sync_running.try_lock().is_err(),
        last,
    })
}

/// "Enviar este projeto ao servidor".
#[tauri::command]
pub async fn link_project(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> CommandResult<SyncReport> {
    let server = server(&state, &id)?;
    let client = client_for(&state, &server)?;
    let store = shared_store(&state).await?;
    let _running = state.sync_running.lock().await;
    let progress = progress_emitter(&app);
    let result = alr_sync::link_project(&store, &client, &default_prefs(&state), &progress).await;
    let _ = app.emit(SYNC_EVENT, ());
    Ok(result?)
}

async fn shared_store(state: &AppState) -> CommandResult<ProjectStore> {
    let guard = state.project.lock().await;
    let store = guard.as_ref().ok_or_else(CommandError::no_project)?;
    Ok(store.shared())
}

/// Sincroniza o projeto aberto. `None` se outra sincronização já está rodando.
async fn run_sync(app: &AppHandle, state: &AppState) -> CommandResult<Option<SyncReport>> {
    let Ok(_running) = state.sync_running.try_lock() else {
        return Ok(None);
    };
    let store = shared_store(state).await?;
    let link = store.sync_link().await?.ok_or_else(|| {
        CommandError::new("notLinked", "o projeto não está vinculado a um servidor")
    })?;
    let server = state
        .config()
        .server_by_url(&link.server_url)
        .cloned()
        .ok_or_else(|| {
            CommandError::new(
                "serverNotFound",
                format!(
                    "adicione o servidor {} em Configurações → Servidor web",
                    link.server_url
                ),
            )
        })?;
    let client = client_for(state, &server)?;
    let progress = progress_emitter(app);
    let result = alr_sync::sync_project(&store, &client, &progress).await;
    let _ = app.emit(SYNC_EVENT, ());
    if result.as_ref().is_ok_and(|r| r.downloaded > 0) {
        // PDFs novos: a conversão em Markdown pega na fila.
        state.markdown.wake();
    }
    Ok(Some(result?))
}

#[tauri::command]
pub async fn sync_now(
    app: AppHandle,
    state: State<'_, AppState>,
) -> CommandResult<Option<SyncReport>> {
    run_sync(&app, &state).await
}

#[tauri::command]
pub async fn set_sync_preferences(
    app: AppHandle,
    state: State<'_, AppState>,
    prefs: SyncPreferences,
) -> CommandResult<SyncStatusView> {
    {
        let guard = state.project.lock().await;
        let store = guard.as_ref().ok_or_else(CommandError::no_project)?;
        store.set_sync_preferences(&prefs).await?;
    }
    let _ = app.emit(SYNC_EVENT, ());
    sync_status(state).await
}

#[tauri::command]
pub async fn unlink_project(app: AppHandle, state: State<'_, AppState>) -> CommandResult<()> {
    let _running = state.sync_running.lock().await;
    let guard = state.project.lock().await;
    let store = guard.as_ref().ok_or_else(CommandError::no_project)?;
    store.unlink().await?;
    let _ = app.emit(SYNC_EVENT, ());
    Ok(())
}

#[tauri::command]
pub async fn sync_conflicts(state: State<'_, AppState>) -> CommandResult<Vec<SyncConflict>> {
    let guard = state.project.lock().await;
    let store = guard.as_ref().ok_or_else(CommandError::no_project)?;
    Ok(store.sync_conflicts().await?)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveInput {
    id: i64,
    resolution: Resolution,
}

#[tauri::command]
pub async fn resolve_sync_conflict(
    app: AppHandle,
    state: State<'_, AppState>,
    input: ResolveInput,
) -> CommandResult<Vec<SyncConflict>> {
    let guard = state.project.lock().await;
    let store = guard.as_ref().ok_or_else(CommandError::no_project)?;
    store.resolve_conflict(input.id, input.resolution).await?;
    let conflicts = store.sync_conflicts().await?;
    drop(guard);
    let _ = app.emit(SYNC_EVENT, ());
    Ok(conflicts)
}

#[tauri::command]
pub async fn sync_history(state: State<'_, AppState>) -> CommandResult<Vec<SyncHistoryEntry>> {
    let guard = state.project.lock().await;
    let store = guard.as_ref().ok_or_else(CommandError::no_project)?;
    Ok(store.sync_history(100).await?)
}

// ---------------------------------------------------------------- automática

/// Projeto vinculado em modo automático e a sincronização está vencida (ou nunca rodou).
async fn auto_due(state: &AppState) -> bool {
    let guard = state.project.lock().await;
    let Some(store) = guard.as_ref() else {
        return false;
    };
    let Ok(Some(link)) = store.sync_link().await else {
        return false;
    };
    if link.mode != SyncMode::Auto {
        return false;
    }
    let Some(last) = link
        .last_sync_at
        .as_deref()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
    else {
        return true;
    };
    let elapsed = chrono::Utc::now().signed_duration_since(last);
    elapsed.num_minutes() >= link.interval_minutes
}

/// Laço da sincronização automática: confere a cada minuto. Ao abrir o projeto, a primeira
/// conferência acontece logo (`last_sync_at` antigo).
pub fn spawn_auto(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(20)).await;
            let state = app.state::<AppState>();
            if !auto_due(&state).await {
                continue;
            }
            match run_sync(&app, &state).await {
                Ok(_) => {}
                Err(e) => {
                    tracing::info!(code = e.code, error = %e.message, "sincronização automática")
                }
            }
            tokio::time::sleep(Duration::from_secs(40)).await;
        }
    });
}

/// Ao fechar o projeto em modo automático, uma última sincronização (até 20 s).
pub async fn sync_before_close(state: &AppState) {
    let auto = {
        let guard = state.project.lock().await;
        match guard.as_ref() {
            Some(store) => {
                matches!(store.sync_link().await, Ok(Some(l)) if l.mode == SyncMode::Auto)
            }
            None => false,
        }
    };
    if !auto {
        return;
    }
    let Some(app) = state.handle.get().cloned() else {
        return;
    };
    match tokio::time::timeout(Duration::from_secs(20), run_sync(&app, state)).await {
        Ok(Err(e)) => tracing::info!(error = %e.message, "sincronização ao fechar"),
        Err(_) => tracing::info!("sincronização ao fechar passou de 20 s"),
        Ok(Ok(_)) => {}
    }
}
