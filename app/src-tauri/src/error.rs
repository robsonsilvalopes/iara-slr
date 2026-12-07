//! Erros devolvidos à interface: um `code` estável (traduzido pela interface) e uma
//! mensagem de detalhe para quando não houver tradução.

use alr_config::{ConfigError, SecretError};
use alr_store::StoreError;
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: &'static str,
    pub message: String,
}

impl CommandError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn no_project() -> Self {
        Self::new("noProjectOpen", "nenhum projeto aberto")
    }
}

pub type CommandResult<T> = Result<T, CommandError>;

impl From<StoreError> for CommandError {
    fn from(err: StoreError) -> Self {
        let code = match &err {
            StoreError::AlreadyExists(_) => "alreadyExists",
            StoreError::NotAProject(_) => "notAProject",
            StoreError::InUse(_) => "projectInUse",
            StoreError::NewerVersion(_) => "newerVersion",
            StoreError::InvalidFolderName => "invalidFolderName",
            StoreError::Validation(alr_domain::ValidationError::NameRequired) => "nameRequired",
            StoreError::Validation(alr_domain::ValidationError::NameTooLong) => "nameTooLong",
            StoreError::Io(_) => "io",
            StoreError::Database(_) | StoreError::Migration(_) | StoreError::Corrupt(_) => {
                tracing::error!(error = %err, "erro no banco do projeto");
                "database"
            }
        };
        Self::new(code, err.to_string())
    }
}

impl From<ConfigError> for CommandError {
    fn from(err: ConfigError) -> Self {
        let code = match &err {
            ConfigError::ReviewerNameRequired => "reviewerNameRequired",
            ConfigError::InitialsTooLong => "initialsTooLong",
            ConfigError::InvalidOllamaUrl => "invalidOllamaUrl",
            ConfigError::InvalidEmail => "invalidEmail",
            ConfigError::UnsupportedLanguage(_) => "unsupportedLanguage",
            ConfigError::Io(_) => {
                tracing::error!(error = %err, "erro nas configurações");
                "io"
            }
        };
        Self::new(code, err.to_string())
    }
}

impl From<SecretError> for CommandError {
    fn from(err: SecretError) -> Self {
        let code = match &err {
            SecretError::Empty => "secretEmpty",
            SecretError::Unavailable(_) => "secretStoreUnavailable",
            SecretError::Other(_) => "secretStore",
        };
        tracing::warn!(error = %err, "erro no cofre de senhas");
        Self::new(code, err.to_string())
    }
}
