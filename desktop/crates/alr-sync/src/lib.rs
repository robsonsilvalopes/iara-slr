//! Sync with the web version (Phase 8, section 3.7 of the plan).
//!
//! The API contract is in `sync-api/` at the repository root (OpenAPI, JSON Schemas, and examples).
//! This crate has:
//! - `oauth`: browser sign-in (Authorization Code with PKCE, redirect to `127.0.0.1`);
//! - `client`: the calls to `/api/sync/v1`, with automatic token renewal;
//! - `engine`: linking, downloading, and syncing a project (uploads, push, pull, downloads).
//!
//! The database side (outbox compaction, application of the pull, conflicts) is in `alr-store`.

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

/// Version of the entity schema this client speaks (`sync-api/entities.json`), sent in the
/// `ALR-Schema-Version` header.
pub const SCHEMA_VERSION: u32 = 1;

/// API version (`/api/sync/v1`).
pub const API_PATH: &str = "/api/sync/v1";

/// The desktop's OAuth client on the web (public, no secret; `sync-api/README.md`, section 2).
pub const OAUTH_CLIENT_ID: &str = "0193a0f0-a1d0-7000-8000-00000000de5c";

const USER_AGENT: &str = concat!("AI-LitReview-Desktop/", env!("CARGO_PKG_VERSION"));

/// HTTP client with rustls over ring (without aws-lc, OpenSSL license).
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
