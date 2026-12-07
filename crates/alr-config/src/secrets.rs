//! Chaves de API no cofre do sistema operacional: Gerenciador de Credenciais no Windows,
//! Secret Service (GNOME Keyring, KWallet) no Linux.
//!
//! Como na versão web, o valor de uma chave nunca volta para a interface: a interface só
//! sabe se a chave está salva. Quem lê o valor é o backend, na hora de chamar a API.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Nome do serviço no cofre do sistema.
const SERVICE: &str = "AI LitReview";

/// Chaves guardadas, as mesmas da tela Settings da web.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecretKey {
    OpenRouterApiKey,
    IeeeApiKey,
    ScopusApiKey,
    ScopusInstToken,
    PubmedApiKey,
    CoreApiKey,
}

impl SecretKey {
    pub const ALL: [SecretKey; 6] = [
        SecretKey::OpenRouterApiKey,
        SecretKey::IeeeApiKey,
        SecretKey::ScopusApiKey,
        SecretKey::ScopusInstToken,
        SecretKey::PubmedApiKey,
        SecretKey::CoreApiKey,
    ];

    /// Nome da entrada no cofre.
    pub fn account(self) -> &'static str {
        match self {
            SecretKey::OpenRouterApiKey => "openrouter_api_key",
            SecretKey::IeeeApiKey => "ieee_api_key",
            SecretKey::ScopusApiKey => "scopus_api_key",
            SecretKey::ScopusInstToken => "scopus_insttoken",
            SecretKey::PubmedApiKey => "pubmed_api_key",
            SecretKey::CoreApiKey => "core_api_key",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    #[error("a chave está vazia")]
    Empty,
    #[error("o cofre de senhas do sistema não está disponível: {0}")]
    Unavailable(String),
    #[error("erro no cofre de senhas do sistema: {0}")]
    Other(String),
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key: SecretKey) -> Result<Option<String>, SecretError>;
    fn set(&self, key: SecretKey, value: &str) -> Result<(), SecretError>;
    /// Apagar uma chave que não existe não é erro.
    fn delete(&self, key: SecretKey) -> Result<(), SecretError>;

    fn has(&self, key: SecretKey) -> Result<bool, SecretError> {
        Ok(self.get(key)?.is_some())
    }
}

/// Valor aparado; vazio é recusado (na web, campo vazio mantém a chave salva).
fn clean(value: &str) -> Result<&str, SecretError> {
    let value = value.trim();
    if value.is_empty() {
        Err(SecretError::Empty)
    } else {
        Ok(value)
    }
}

/// Cofre do sistema operacional.
#[derive(Debug, Default)]
pub struct KeyringStore;

impl KeyringStore {
    fn entry(key: SecretKey) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(SERVICE, key.account()).map_err(map_err)
    }
}

impl SecretStore for KeyringStore {
    fn get(&self, key: SecretKey) -> Result<Option<String>, SecretError> {
        match Self::entry(key)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_err(e)),
        }
    }

    fn set(&self, key: SecretKey, value: &str) -> Result<(), SecretError> {
        Self::entry(key)?
            .set_password(clean(value)?)
            .map_err(map_err)
    }

    fn delete(&self, key: SecretKey) -> Result<(), SecretError> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_err(e)),
        }
    }
}

fn map_err(err: keyring::Error) -> SecretError {
    match err {
        keyring::Error::PlatformFailure(e) | keyring::Error::NoStorageAccess(e) => {
            SecretError::Unavailable(e.to_string())
        }
        other => SecretError::Other(other.to_string()),
    }
}

/// Cofre em memória, para testes e para quando o cofre do sistema não existe.
#[derive(Debug, Default)]
pub struct MemoryStore {
    values: Mutex<HashMap<SecretKey, String>>,
}

impl MemoryStore {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SecretKey, String>> {
        self.values
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, key: SecretKey) -> Result<Option<String>, SecretError> {
        Ok(self.lock().get(&key).cloned())
    }

    fn set(&self, key: SecretKey, value: &str) -> Result<(), SecretError> {
        let value = clean(value)?.to_string();
        self.lock().insert(key, value);
        Ok(())
    }

    fn delete(&self, key: SecretKey) -> Result<(), SecretError> {
        self.lock().remove(&key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_trims_and_refuses_empty() {
        let store = MemoryStore::default();
        assert!(!store.has(SecretKey::IeeeApiKey).unwrap_or(true));
        store.set(SecretKey::IeeeApiKey, "  abc  ").expect("salva");
        assert_eq!(
            store.get(SecretKey::IeeeApiKey).expect("lê").as_deref(),
            Some("abc")
        );
        assert!(matches!(
            store.set(SecretKey::IeeeApiKey, "   "),
            Err(SecretError::Empty)
        ));
        store.delete(SecretKey::IeeeApiKey).expect("apaga");
        store
            .delete(SecretKey::IeeeApiKey)
            .expect("apagar de novo não é erro");
        assert!(!store.has(SecretKey::IeeeApiKey).unwrap_or(true));
    }

    #[test]
    fn accounts_are_unique() {
        let mut names: Vec<_> = SecretKey::ALL.iter().map(|k| k.account()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SecretKey::ALL.len());
    }
}
