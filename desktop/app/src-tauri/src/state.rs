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
    /// Cache that can be deleted (OpenRouter model catalog).
    pub cache_dir: PathBuf,
}

pub struct AppState {
    pub paths: Paths,
    config: Mutex<ConfigStore>,
    pub secrets: Box<dyn SecretStore>,
    /// Project open in this window. The `tokio::Mutex` serializes opening, closing, and changing
    /// it.
    pub project: tokio::sync::Mutex<Option<ProjectStore>>,
    /// HTTP client of the database search, created on first use.
    search: OnceLock<SearchClient>,
    /// Conversion of the PDFs to Markdown, in the background.
    pub markdown: MarkdownQueue,
    /// "My models" (`models.json`).
    models: Mutex<ModelsStore>,
    /// OpenRouter and Ollama client, created on first use.
    llm: OnceLock<LlmClient>,
    /// OpenRouter catalog read most recently.
    pub catalog: tokio::sync::Mutex<Option<Catalog>>,
    /// Executor of the open project's task queue.
    pub executor: tokio::sync::Mutex<Option<Executor>>,
    /// For events sent from outside the commands (task executor).
    pub handle: OnceLock<AppHandle>,
    /// One sync at a time (manual, automatic, or on closing).
    pub sync_running: tokio::sync::Mutex<()>,
    /// Cancels the browser sign-in in progress.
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

    /// The local reviewer, as projects record it.
    pub fn actor(&self) -> Actor {
        let config = self.config();
        let r = &config.settings().reviewer;
        Actor {
            uuid: r.uuid.clone(),
            name: r.name.clone(),
            initials: r.initials.clone(),
        }
    }

    /// Stops the task executor: the tasks that were running go back to the project's queue.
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
