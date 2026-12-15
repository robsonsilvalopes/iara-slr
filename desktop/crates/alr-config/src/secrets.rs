//! API keys in the operating system vault: Credential Manager on Windows, Secret Service (GNOME
//! Keyring, KWallet) on Linux.
//!
//! As in the web version, the value of a key never goes back to the interface: the interface only
//! knows whether the key is saved. The backend reads the value when it calls the API.

use std::collections::HashMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Service name in the system vault.
const SERVICE: &str = "AI LitReview";

/// Saved keys, the same as on the web's Settings screen.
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

    /// Name of the entry in the vault.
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
    #[error("the key is empty")]
    Empty,
    #[error("the system password vault is not available: {0}")]
    Unavailable(String),
    #[error("system password vault error: {0}")]
    Other(String),
}

pub trait SecretStore: Send + Sync {
    /// Any entry of the vault, by name (e.g. sync tokens per server).
    fn get_named(&self, account: &str) -> Result<Option<String>, SecretError>;
    fn set_named(&self, account: &str, value: &str) -> Result<(), SecretError>;
    /// Deleting an entry that does not exist is not an error.
    fn delete_named(&self, account: &str) -> Result<(), SecretError>;

    fn get(&self, key: SecretKey) -> Result<Option<String>, SecretError> {
        self.get_named(key.account())
    }
    fn set(&self, key: SecretKey, value: &str) -> Result<(), SecretError> {
        self.set_named(key.account(), value)
    }
    /// Deleting a key that does not exist is not an error.
    fn delete(&self, key: SecretKey) -> Result<(), SecretError> {
        self.delete_named(key.account())
    }

    fn has(&self, key: SecretKey) -> Result<bool, SecretError> {
        Ok(self.get(key)?.is_some())
    }
}

/// Name of the entry of a server's sync refresh token.
pub fn sync_token_account(server_id: &str) -> String {
    format!("sync_refresh_token:{server_id}")
}

/// Trimmed value; an empty one is refused (on the web, an empty field keeps the saved key).
fn clean(value: &str) -> Result<&str, SecretError> {
    let value = value.trim();
    if value.is_empty() {
        Err(SecretError::Empty)
    } else {
        Ok(value)
    }
}

/// Operating system vault.
#[derive(Debug, Default)]
pub struct KeyringStore;

impl KeyringStore {
    fn entry(account: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(SERVICE, account).map_err(map_err)
    }
}

impl SecretStore for KeyringStore {
    fn get_named(&self, account: &str) -> Result<Option<String>, SecretError> {
        match Self::entry(account)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_err(e)),
        }
    }

    fn set_named(&self, account: &str, value: &str) -> Result<(), SecretError> {
        Self::entry(account)?
            .set_password(clean(value)?)
            .map_err(map_err)
    }

    fn delete_named(&self, account: &str) -> Result<(), SecretError> {
        match Self::entry(account)?.delete_credential() {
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

/// In-memory vault, for tests and for when there is no system vault.
#[derive(Debug, Default)]
pub struct MemoryStore {
    values: Mutex<HashMap<String, String>>,
}

impl MemoryStore {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.values
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl SecretStore for MemoryStore {
    fn get_named(&self, account: &str) -> Result<Option<String>, SecretError> {
        Ok(self.lock().get(account).cloned())
    }

    fn set_named(&self, account: &str, value: &str) -> Result<(), SecretError> {
        let value = clean(value)?.to_string();
        self.lock().insert(account.to_string(), value);
        Ok(())
    }

    fn delete_named(&self, account: &str) -> Result<(), SecretError> {
        self.lock().remove(account);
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
            store.get(SecretKey::IeeeApiKey).expect("reads").as_deref(),
            Some("abc")
        );
        assert!(matches!(
            store.set(SecretKey::IeeeApiKey, "   "),
            Err(SecretError::Empty)
        ));
        store.delete(SecretKey::IeeeApiKey).expect("deletes");
        store
            .delete(SecretKey::IeeeApiKey)
            .expect("deleting again is not an error");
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
