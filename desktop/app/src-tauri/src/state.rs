use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use alr_config::{ConfigStore, ModelsStore, SecretStore};
use alr_jobs::Executor;
use alr_llm::{LlmClient, LlmError};
use alr_sources::{SearchClient, SearchError};
use alr_store::{Actor, ProjectStore};
use tauri::AppHandle;

use crate::markdown::MarkdownQueue;
use crate::models::Catalog;

pub struct Paths {
    pub config_dir: PathBuf,
    pub log_dir: PathBuf,
    /// Cache que pode ser apagado (catálogo de modelos do OpenRouter).
    pub cache_dir: PathBuf,
}

pub struct AppState {
    pub paths: Paths,
    config: Mutex<ConfigStore>,
    pub secrets: Box<dyn SecretStore>,
    /// Projeto aberto nesta janela. O `tokio::Mutex` serializa abrir, fechar e alterar.
    pub project: tokio::sync::Mutex<Option<ProjectStore>>,
    /// Cliente HTTP da busca nas bases, criado no primeiro uso.
    search: OnceLock<SearchClient>,
    /// Conversão dos PDFs em Markdown, em segundo plano.
    pub markdown: MarkdownQueue,
    /// "Meus modelos" (`models.json`).
    models: Mutex<ModelsStore>,
    /// Cliente do OpenRouter e do Ollama, criado no primeiro uso.
    llm: OnceLock<LlmClient>,
    /// Catálogo do OpenRouter lido por último.
    pub catalog: tokio::sync::Mutex<Option<Catalog>>,
    /// Executor da fila de tarefas do projeto aberto.
    pub executor: tokio::sync::Mutex<Option<Executor>>,
    /// Para os eventos enviados de fora dos comandos (executor de tarefas).
    pub handle: OnceLock<AppHandle>,
    /// Uma sincronização por vez (manual, automática ou ao fechar).
    pub sync_running: tokio::sync::Mutex<()>,
    /// Cancela o login pelo navegador em andamento.
    pub login_cancel: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl AppState {
    pub fn new(
        paths: Paths,
        config: ConfigStore,
        models: ModelsStore,
        secrets: Box<dyn SecretStore>,
    ) -> Self {
        Self {
            paths,
            config: Mutex::new(config),
            secrets,
            project: tokio::sync::Mutex::new(None),
            search: OnceLock::new(),
            markdown: MarkdownQueue::default(),
            models: Mutex::new(models),
            llm: OnceLock::new(),
            catalog: tokio::sync::Mutex::new(None),
            executor: tokio::sync::Mutex::new(None),
            handle: OnceLock::new(),
            sync_running: tokio::sync::Mutex::new(()),
            login_cancel: Mutex::new(None),
        }
    }

    pub fn llm_client(&self) -> Result<&LlmClient, LlmError> {
        if let Some(client) = self.llm.get() {
            return Ok(client);
        }
        let client = LlmClient::new()?;
        Ok(self.llm.get_or_init(|| client))
    }

    pub fn models(&self) -> MutexGuard<'_, ModelsStore> {
        self.models
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn search_client(&self) -> Result<&SearchClient, SearchError> {
        if let Some(client) = self.search.get() {
            return Ok(client);
        }
        let client = SearchClient::new()?;
        Ok(self.search.get_or_init(|| client))
    }

    pub fn config(&self) -> MutexGuard<'_, ConfigStore> {
        self.config
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// O revisor local, como os projetos o gravam.
    pub fn actor(&self) -> Actor {
        let config = self.config();
        let r = &config.settings().reviewer;
        Actor {
            uuid: r.uuid.clone(),
            name: r.name.clone(),
            initials: r.initials.clone(),
        }
    }

    /// Para o executor de tarefas: as que estavam rodando voltam para a fila do projeto.
    pub async fn stop_executor(&self) {
        if let Some(executor) = self.executor.lock().await.take() {
            executor.shutdown().await;
        }
    }

    pub async fn close_project(&self) {
        self.stop_executor().await;
        if let Some(store) = self.project.lock().await.take() {
            store.close().await;
        }
    }
}
