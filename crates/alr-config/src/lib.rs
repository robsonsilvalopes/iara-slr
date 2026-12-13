//! Configurações do app (não do projeto): perfil do revisor, endereço do Ollama,
//! e-mail de contato, idioma e projetos recentes, num `settings.json` no diretório de
//! configuração do usuário, e os modelos de IA escolhidos (`models.json`). Chaves de API
//! ficam no cofre do sistema (`secrets`).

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
