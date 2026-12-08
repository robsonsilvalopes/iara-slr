use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use alr_config::{ConfigStore, SecretStore};
use alr_sources::{SearchClient, SearchError};
use alr_store::{Actor, ProjectStore};

use crate::markdown::MarkdownQueue;

pub struct Paths {
    pub config_dir: PathBuf,
    pub log_dir: PathBuf,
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
}

impl AppState {
    pub fn new(paths: Paths, config: ConfigStore, secrets: Box<dyn SecretStore>) -> Self {
        Self {
            paths,
            config: Mutex::new(config),
            secrets,
            project: tokio::sync::Mutex::new(None),
            search: OnceLock::new(),
            markdown: MarkdownQueue::default(),
        }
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

    pub async fn close_project(&self) {
        if let Some(store) = self.project.lock().await.take() {
            store.close().await;
        }
    }
}
