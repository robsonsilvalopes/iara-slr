//! Modelos de IA (Fase 3): catálogo do OpenRouter (com cache de 6 h), modelos locais do Ollama,
//! "Meus modelos" e a chamada de teste, como a tela AI Models da web.

use std::time::Duration;

use alr_config::{AvailableModel, SecretKey};
use alr_domain::llm::{EffortLevels, Provider, ReasoningEffort};
use alr_llm::{CatalogModel, ChatRequest, ChatResponse, Endpoint, LlmError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

/// O catálogo muda pouco; a web guarda os níveis de raciocínio por 6 h.
const CATALOG_MAX_AGE: Duration = Duration::from_secs(6 * 3600);
const CATALOG_FILE: &str = "openrouter-models.json";
/// Descrições longas não ajudam na lista.
const MAX_DESCRIPTION: usize = 400;

impl From<LlmError> for CommandError {
    /// A mensagem leva só o detalhe; a frase vem da tradução.
    fn from(err: LlmError) -> Self {
        tracing::warn!(error = %err, "erro na chamada de IA");
        let (code, detail) = match &err {
            LlmError::KeyRequired => ("llmKeyRequired", String::new()),
            LlmError::ModelRequired => ("llmModelRequired", String::new()),
            LlmError::EmptyPrompt => ("llmEmptyPrompt", String::new()),
            LlmError::Refused {
                provider,
                status,
                detail,
                ..
            } => (
                "llmRefused",
                match detail {
                    Some(d) => format!("{} (HTTP {status}): {d}", provider.label()),
                    None => format!("{} (HTTP {status})", provider.label()),
                },
            ),
            LlmError::Network { host, .. } => ("llmNetwork", host.clone()),
            LlmError::Timeout { provider } => ("llmTimeout", provider.label().to_string()),
            LlmError::Unreadable { provider } => ("llmUnreadable", provider.label().to_string()),
            LlmError::Client(e) => ("llmClient", e.clone()),
        };
        Self::new(code, detail)
    }
}

/// Catálogo do OpenRouter lido por último (memória e disco).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    /// RFC 3339.
    fetched_at: String,
    models: Vec<CatalogModel>,
}

impl Catalog {
    fn age(&self) -> Option<Duration> {
        let fetched = chrono::DateTime::parse_from_rfc3339(&self.fetched_at).ok()?;
        (chrono::Utc::now() - fetched.with_timezone(&chrono::Utc))
            .to_std()
            .ok()
    }

    fn fresh(&self) -> bool {
        self.age().is_some_and(|age| age < CATALOG_MAX_AGE)
    }
}

/// Um modelo do catálogo, como a tela mostra (sem o JSON bruto).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogEntry {
    id: String,
    name: String,
    description: String,
    context_length: Option<u64>,
    price_input: Option<f64>,
    price_output: Option<f64>,
    effort: EffortLevels,
    created: Option<i64>,
}

impl From<&CatalogModel> for CatalogEntry {
    fn from(m: &CatalogModel) -> Self {
        let description = match m.description.char_indices().nth(MAX_DESCRIPTION) {
            Some((end, _)) => format!("{}…", m.description[..end].trim_end()),
            None => m.description.clone(),
        };
        Self {
            id: m.id.clone(),
            name: m.name.clone(),
            description,
            context_length: m.context_length,
            price_input: m.price_input,
            price_output: m.price_output,
            effort: m.effort.clone(),
            created: m.created,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogView {
    fetched_at: String,
    models: Vec<CatalogEntry>,
    /// A atualização falhou e o catálogo mostrado é o guardado (código de erro traduzível).
    refresh_error: Option<CommandError>,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn read_cached(state: &AppState) -> Option<Catalog> {
    let text = std::fs::read_to_string(state.paths.cache_dir.join(CATALOG_FILE)).ok()?;
    serde_json::from_str(&text)
        .inspect_err(|e| tracing::warn!(error = %e, "cache do catálogo ilegível"))
        .ok()
}

fn write_cached(state: &AppState, catalog: &Catalog) {
    let dir = &state.paths.cache_dir;
    let result = std::fs::create_dir_all(dir).and_then(|()| {
        let text = serde_json::to_vec(catalog).map_err(std::io::Error::other)?;
        let tmp = dir.join(format!("{CATALOG_FILE}.tmp"));
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, dir.join(CATALOG_FILE))
    });
    if let Err(e) = result {
        tracing::warn!(error = %e, "cache do catálogo não gravado");
    }
}

/// O catálogo: o da memória ou do disco se tiver menos de 6 h, senão baixado de novo. Se a
/// atualização falhar e houver um guardado, devolve o guardado com o erro.
async fn catalog(
    state: &AppState,
    refresh: bool,
) -> CommandResult<(Catalog, Option<CommandError>)> {
    let mut cached = state.catalog.lock().await;
    if cached.is_none() {
        *cached = read_cached(state);
    }
    if !refresh {
        if let Some(c) = cached.as_ref().filter(|c| c.fresh()) {
            return Ok((c.clone(), None));
        }
    }
    match state.llm_client()?.openrouter_models().await {
        Ok(models) => {
            let fresh = Catalog {
                fetched_at: now(),
                models,
            };
            write_cached(state, &fresh);
            tracing::info!(
                models = fresh.models.len(),
                "catálogo do OpenRouter atualizado"
            );
            *cached = Some(fresh.clone());
            Ok((fresh, None))
        }
        Err(err) => match cached.as_ref() {
            Some(old) => Ok((old.clone(), Some(err.into()))),
            None => Err(err.into()),
        },
    }
}

#[tauri::command]
pub async fn openrouter_catalog(
    state: State<'_, AppState>,
    refresh: bool,
) -> CommandResult<CatalogView> {
    let (catalog, refresh_error) = catalog(&state, refresh).await?;
    Ok(CatalogView {
        fetched_at: catalog.fetched_at,
        models: catalog.models.iter().map(CatalogEntry::from).collect(),
        refresh_error,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelEntry {
    name: String,
    size: Option<u64>,
    modified_at: Option<String>,
    parameter_size: Option<String>,
    quantization: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaView {
    url: String,
    models: Vec<LocalModelEntry>,
}

fn ollama_url(state: &AppState) -> String {
    state.config().settings().ollama_url.clone()
}

#[tauri::command]
pub async fn ollama_models(state: State<'_, AppState>) -> CommandResult<OllamaView> {
    let url = ollama_url(&state);
    let models = state.llm_client()?.ollama_models(&url).await?;
    Ok(OllamaView {
        url,
        models: models
            .into_iter()
            .map(|m| LocalModelEntry {
                name: m.name,
                size: m.size,
                modified_at: m.modified_at,
                parameter_size: m.parameter_size,
                quantization: m.quantization,
            })
            .collect(),
    })
}

#[tauri::command]
pub fn available_models(state: State<'_, AppState>) -> Vec<AvailableModel> {
    state.models().models().to_vec()
}

fn model_not_found(provider: Provider, model_id: &str) -> CommandError {
    CommandError::new("modelNotFound", format!("{}: {model_id}", provider.label()))
}

/// Põe o modelo em "Meus modelos", com os dados do provedor.
#[tauri::command]
pub async fn add_available_model(
    state: State<'_, AppState>,
    provider: Provider,
    model_id: String,
) -> CommandResult<Vec<AvailableModel>> {
    let model_id = model_id.trim().to_string();
    let model = match provider {
        Provider::OpenRouter => {
            let (catalog, _) = catalog(&state, false).await?;
            let m = catalog
                .models
                .iter()
                .find(|m| m.id == model_id)
                .ok_or_else(|| model_not_found(provider, &model_id))?;
            AvailableModel {
                provider,
                model_id: m.id.clone(),
                name: m.name.clone(),
                price_input: m.price_input,
                price_output: m.price_output,
                context_length: m.context_length,
                effort: m.effort.clone(),
                model_json: m.raw.clone(),
                added_at: now(),
            }
        }
        Provider::Ollama => {
            let models = state
                .llm_client()?
                .ollama_models(&ollama_url(&state))
                .await?;
            let m = models
                .into_iter()
                .find(|m| m.name == model_id)
                .ok_or_else(|| model_not_found(provider, &model_id))?;
            AvailableModel {
                provider,
                model_id: m.name.clone(),
                name: m.name,
                price_input: None,
                price_output: None,
                context_length: None,
                effort: EffortLevels::default(),
                model_json: m.raw,
                added_at: now(),
            }
        }
    };
    tracing::info!(provider = provider.as_str(), model = %model.model_id, "modelo adicionado");
    Ok(state.models().upsert(model)?.to_vec())
}

#[tauri::command]
pub fn remove_available_model(
    state: State<'_, AppState>,
    provider: Provider,
    model_id: String,
) -> CommandResult<Vec<AvailableModel>> {
    Ok(state.models().remove(provider, &model_id)?.to_vec())
}

/// Onde chamar o provedor agora: a chave do cofre ou o endereço das Configurações.
pub fn endpoint_for(state: &AppState, provider: Provider) -> Result<Endpoint, LlmError> {
    match provider {
        Provider::OpenRouter => {
            let key = state
                .secrets
                .get(SecretKey::OpenRouterApiKey)
                .map_err(|e| {
                    tracing::warn!(error = %e, "cofre de senhas indisponível");
                    LlmError::KeyRequired
                })?
                .filter(|k| !k.trim().is_empty())
                .ok_or(LlmError::KeyRequired)?;
            Ok(Endpoint::OpenRouter { api_key: key })
        }
        Provider::Ollama => Ok(Endpoint::Ollama {
            url: ollama_url(state),
        }),
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTest {
    provider: Provider,
    model_id: String,
    prompt: String,
    temperature: Option<f64>,
    effort: Option<ReasoningEffort>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTestResult {
    #[serde(flatten)]
    response: ChatResponse,
    /// O corpo da resposta, formatado para leitura.
    pretty: String,
}

/// Uma chamada de teste, direta (fora da fila), para conferir chave, modelo e custo.
#[tauri::command]
pub async fn test_model(
    state: State<'_, AppState>,
    test: ModelTest,
) -> CommandResult<ModelTestResult> {
    if let Some(t) = test.temperature {
        if !(0.0..=2.0).contains(&t) {
            return Err(CommandError::new("invalidTemperature", t.to_string()));
        }
    }
    let endpoint = endpoint_for(&state, test.provider)?;
    let request = ChatRequest {
        model: test.model_id,
        prompt: test.prompt,
        temperature: test.temperature,
        effort: test
            .effort
            .filter(|_| test.provider == Provider::OpenRouter),
        context_window: None,
    };
    let response = state.llm_client()?.chat(&endpoint, &request).await?;
    tracing::info!(
        provider = test.provider.as_str(),
        model = %request.model,
        ms = response.duration_ms,
        tokens = response.total_tokens,
        "chamada de teste"
    );
    let pretty = serde_json::from_str::<Value>(&response.raw)
        .ok()
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .unwrap_or_else(|| response.raw.clone());
    Ok(ModelTestResult { response, pretty })
}
