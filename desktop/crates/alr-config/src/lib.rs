//! App settings (not the project's): reviewer profile, Ollama address, contact e-mail, language,
//! and recent projects, in a `settings.json` in the user's configuration directory, and the chosen
//! AI models (`models.json`). API keys stay in the system vault (`secrets`).

mod files;
mod models;
mod secrets;
mod settings;

pub use models::{AvailableModel, ModelsStore};
pub use secrets::{
    sync_token_account, KeyringStore, MemoryStore, SecretError, SecretKey, SecretStore,
};
pub use settings::{
    ConfigError, ConfigStore, RecentProject, ReviewerProfile, ServerAccount, ServerConfig,
    Settings, SettingsUpdate, SyncDefaults, DEFAULT_OLLAMA_URL, MAX_RECENT,
};
