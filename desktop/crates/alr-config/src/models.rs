//! "Meus modelos": os modelos de IA escolhidos para usar nas triagens e extrações, num
//! `models.json` ao lado do `settings.json` (na web, a tabela `available_models` do usuário).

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
    /// Identificador no provedor (`openai/gpt-5-mini`, `llama3.1:8b`).
    pub model_id: String,
    pub name: String,
    /// Dólares por milhão de tokens.
    pub price_input: Option<f64>,
    pub price_output: Option<f64>,
    pub context_length: Option<u64>,
    /// Níveis de esforço de raciocínio que o modelo aceita (só OpenRouter).
    #[serde(default)]
    pub effort: EffortLevels,
    /// O objeto do modelo como veio do provedor (`model_json` da web).
    #[serde(default)]
    pub model_json: Value,
    pub added_at: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelsFile {
    models: Vec<AvailableModel>,
}

/// Lê e grava o `models.json`.
#[derive(Debug)]
pub struct ModelsStore {
    path: PathBuf,
    models: Vec<AvailableModel>,
}

impl ModelsStore {
    /// Carrega de `dir`. Arquivo ausente: lista vazia. Ilegível: guarda uma cópia `.bak` e
    /// recomeça vazio.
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

    /// Acrescenta o modelo ou atualiza o que já existe (mesmo provedor e identificador),
    /// mantendo a data em que entrou.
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
            .expect("grava");
        store
            .upsert(model(Provider::Ollama, "llama3.1:8b", "llama3.1:8b", "d2"))
            .expect("grava");
        // O mesmo identificador em outro provedor é outro modelo; no mesmo, atualiza.
        let models = store
            .upsert(model(
                Provider::OpenRouter,
                " openai/gpt-5-mini ",
                "GPT-5 Mini",
                "d3",
            ))
            .expect("grava")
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
        fs::write(dir.path().join(FILE), "{ quebrado").expect("grava");
        let store = ModelsStore::load(dir.path()).expect("carrega");
        assert!(store.models().is_empty());
        assert!(dir.path().join("models.json.bak").is_file());
    }
}
