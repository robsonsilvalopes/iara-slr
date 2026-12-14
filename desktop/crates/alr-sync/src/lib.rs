//! Sincronização com a versão web (Fase 8, seção 3.7 do plano).
//!
//! O contrato da API fica em `sync-api/` na raiz do repositório (OpenAPI, JSON Schemas e
//! exemplos). Este crate tem:
//! - `oauth`: login pelo navegador (Authorization Code com PKCE, redirecionamento para
//!   `127.0.0.1`);
//! - `client`: as chamadas a `/api/sync/v1`, com renovação automática do token;
//! - `engine`: vincular, baixar e sincronizar um projeto (uploads, push, pull, downloads).
//!
//! O lado do banco (compactação da outbox, aplicação do pull, conflitos) fica no `alr-store`.

mod client;
mod engine;
mod error;
mod oauth;

pub use client::{
    probe_api, ChangesPage, CreatedProject, Limits, Meta, ProjectSummary, PushResponse, ServerInfo,
    SyncClient, TokenStore, Upload, User,
};
pub use engine::{clone_project, link_project, sync_project, Stage, SyncReport};
pub use error::SyncError;
pub use oauth::{normalize_server_url, start_login, PendingLogin, Tokens};

/// Versão do esquema de entidades que este cliente fala (`sync-api/entities.json`), enviada no
/// cabeçalho `ALR-Schema-Version`.
pub const SCHEMA_VERSION: u32 = 1;

/// Versão da API (`/api/sync/v1`).
pub const API_PATH: &str = "/api/sync/v1";

/// Cliente OAuth do desktop na web (público, sem segredo; `sync-api/README.md`, seção 2).
pub const OAUTH_CLIENT_ID: &str = "0193a0f0-a1d0-7000-8000-00000000de5c";

const USER_AGENT: &str = concat!("AI-LitReview-Desktop/", env!("CARGO_PKG_VERSION"));

/// Cliente HTTP com rustls sobre o ring (sem aws-lc, licença OpenSSL).
pub(crate) fn http_client() -> Result<reqwest::Client, SyncError> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| SyncError::Network(e.without_url().to_string()))
}
