//! "My models": the AI models chosen for the screenings and extractions, in a `models.json` next to
//! `settings.json` (on the web, the user's `available_models` table).

use std::fs;
use std::path::{Path, PathBuf};

use alr_domain::llm::{EffortLevels, Provider};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ConfigError;

const FILE: &str = "models.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableModel {
    pub provider: Provider,
    /// Identifier at the provider (`openai/gpt-5-mini`, `llama3.1:8b`).
    pub model_id: String,
    pub name: String,
    /// Dollars per million tokens.
    pub price_input: Option<f64>,
    pub price_output: Option<f64>,
    pub context_length: Option<u64>,
    /// Reasoning effort levels the model accepts (OpenRouter only).
    #[serde(default)]
    pub effort: EffortLevels,
    /// The model object as it came from the provider (the web's `model_json`).
    #[serde(default)]
    pub model_json: Value,
    pub added_at: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelsFile {
    models: Vec<AvailableModel>,
}

/// Reads and writes `models.json`.
#[derive(Debug)]
pub struct ModelsStore {
    path: PathBuf,
    models: Vec<AvailableModel>,
}

impl ModelsStore {
    /// Loads from `dir`. Missing file: empty list. Unreadable: keeps a `.bak` copy and starts
    /// empty.
    pub fn load(dir: &Path) -> Result<Self, ConfigError> {
        fs::create_dir_all(dir)?;
        let path = dir.join(FILE);
        let models = match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<ModelsFile>(&text) {
                Ok(file) => file.models,
                Err(e) => {
                    tracing::warn!(error = %e, "unreadable models.json; starting empty");
                    fs::copy(&path, dir.join(format!("{FILE}.bak")))?;
                    Vec::new()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self { path, models })
    }

    pub fn models(&self) -> &[AvailableModel] {
        &self.models
    }

    pub fn find(&self, provider: Provider, model_id: &str) -> Option<&AvailableModel> {
        self.models
            .iter()
            .find(|m| m.provider == provider && m.model_id == model_id)
    }

    /// Adds the model or updates the existing one (same provider and identifier), keeping the date
    /// it was added.
    pub fn upsert(&mut self, mut model: AvailableModel) -> Result<&[AvailableModel], ConfigError> {
        model.model_id = model.model_id.trim().to_string();
        let mut next = self.models.clone();
        match next
            .iter_mut()
            .find(|m| m.provider == model.provider && m.model_id == model.model_id)
        {
            Some(existing) => {
                model.added_at = std::mem::take(&mut existing.added_at);
                *existing = model;
            }
            None => next.push(model),
        }
        self.replace(next)
    }

    pub fn remove(
        &mut self,
        provider: Provider,
        model_id: &str,
    ) -> Result<&[AvailableModel], ConfigError> {
        let mut next = self.models.clone();
        next.retain(|m| !(m.provider == provider && m.model_id == model_id));
        self.replace(next)
    }

    fn replace(&mut self, next: Vec<AvailableModel>) -> Result<&[AvailableModel], ConfigError> {
        crate::files::write_json_atomic(
            &self.path,
            &ModelsFile {
                models: next.clone(),
            },
        )?;
        self.models = next;
        Ok(&self.models)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(provider: Provider, id: &str, name: &str, added: &str) -> AvailableModel {
        AvailableModel {
            provider,
            model_id: id.into(),
            name: name.into(),
            price_input: Some(0.25),
            price_output: Some(2.0),
            context_length: Some(400_000),
            effort: EffortLevels::default(),
            model_json: Value::Null,
            added_at: added.into(),
        }
    }

    #[test]
    fn add_update_remove_and_reload() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = ModelsStore::load(dir.path()).expect("carrega");
        assert!(store.models().is_empty());

        store
            .upsert(model(
                Provider::OpenRouter,
                "openai/gpt-5-mini",
                "GPT-5 mini",
                "d1",
            ))
            .expect("writes");
        store
            .upsert(model(Provider::Ollama, "llama3.1:8b", "llama3.1:8b", "d2"))
            .expect("writes");
        // The same identifier at another provider is another model; at the same one, it updates.
        let models = store
            .upsert(model(
                Provider::OpenRouter,
                " openai/gpt-5-mini ",
                "GPT-5 Mini",
                "d3",
            ))
            .expect("writes")
            .to_vec();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].name, "GPT-5 Mini");
        assert_eq!(models[0].added_at, "d1");

        let again = ModelsStore::load(dir.path()).expect("recarrega");
        assert_eq!(again.models(), models.as_slice());
        assert!(again.find(Provider::Ollama, "llama3.1:8b").is_some());

        store
            .remove(Provider::OpenRouter, "openai/gpt-5-mini")
            .expect("remove");
        let again = ModelsStore::load(dir.path()).expect("recarrega");
        assert_eq!(again.models().len(), 1);
    }

    #[test]
    fn unreadable_file_is_kept_as_backup() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::write(dir.path().join(FILE), "{ quebrado").expect("writes");
        let store = ModelsStore::load(dir.path()).expect("carrega");
        assert!(store.models().is_empty());
        assert!(dir.path().join("models.json.bak").is_file());
    }
}
