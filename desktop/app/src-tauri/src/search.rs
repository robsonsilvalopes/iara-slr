//! Busca nas bases (Fase 2b): roda a string de busca ligada a uma API e adiciona ao projeto
//! os resultados escolhidos, como o `DatabaseSearchController` da web.

use alr_config::SecretKey;
use alr_domain::planning::ApiSource;
use alr_domain::studies::{method, StudyInput};
use alr_sources::{max_results, page_size, ApiKeys, SearchError, SearchItem};
use alr_store::{ProjectStore, StudyImport};
use serde::Serialize;
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

impl From<SearchError> for CommandError {
    /// A mensagem leva só o detalhe (base, HTTP, texto da API); a frase vem da tradução.
    fn from(err: SearchError) -> Self {
        tracing::warn!(error = %err, "erro na busca nas bases");
        let (code, detail) = match &err {
            SearchError::EmptyQuery => ("searchEmptyQuery", String::new()),
            SearchError::PastLimit { max } => ("searchPastLimit", max.to_string()),
            SearchError::KeyRequired(api) => ("searchKeyRequired", api.label().to_string()),
            SearchError::Refused {
                api,
                status,
                detail,
            } => (
                "searchRefused",
                match detail {
                    Some(d) => format!("{} (HTTP {status}): {d}", api.label()),
                    None => format!("{} (HTTP {status})", api.label()),
                },
            ),
            SearchError::Network { host } => ("searchNetwork", host.clone()),
            SearchError::Unreadable(api) => ("searchUnreadable", api.label().to_string()),
            SearchError::Client(e) => ("searchClient", e.clone()),
        };
        Self::new(code, detail)
    }
}

fn store_of(guard: &Option<ProjectStore>) -> CommandResult<&ProjectStore> {
    guard.as_ref().ok_or_else(CommandError::no_project)
}

/// A base de API da string de busca (só strings ligadas a uma API são executadas).
async fn api_of(state: &AppState, search_string_uuid: &str) -> CommandResult<ApiSource> {
    let guard = state.project.lock().await;
    store_of(&guard)?
        .search_strings()
        .await?
        .into_iter()
        .find(|s| s.uuid == search_string_uuid)
        .ok_or_else(|| CommandError::new("notFound", "string de busca não encontrada"))?
        .api_source
        .ok_or_else(|| {
            CommandError::new("searchNoApi", "a string de busca não está ligada a uma API")
        })
}

fn secret(state: &AppState, key: SecretKey) -> CommandResult<Option<String>> {
    Ok(state.secrets.get(key)?)
}

fn keys_for(state: &AppState, api: ApiSource) -> CommandResult<ApiKeys> {
    Ok(match api {
        ApiSource::Ieee => ApiKeys {
            ieee: secret(state, SecretKey::IeeeApiKey)?,
            ..Default::default()
        },
        ApiSource::Scopus => ApiKeys {
            scopus: secret(state, SecretKey::ScopusApiKey)?,
            scopus_insttoken: secret(state, SecretKey::ScopusInstToken)?,
            ..Default::default()
        },
        ApiSource::Pubmed => ApiKeys {
            pubmed: secret(state, SecretKey::PubmedApiKey)?,
            ..Default::default()
        },
        ApiSource::Openalex => ApiKeys::default(),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundStudy {
    #[serde(flatten)]
    item: SearchItem,
    in_project: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResultPage {
    total: u64,
    page: u32,
    per_page: u32,
    max_results: u32,
    has_more: bool,
    items: Vec<FoundStudy>,
}

/// Uma página de resultados; cada um vem marcado quando o projeto já tem o DOI ou o título.
/// `query` é o texto da tela, que pode ter sido ajustado em relação à string salva.
#[tauri::command]
pub async fn search_database(
    state: State<'_, AppState>,
    search_string_uuid: String,
    query: String,
    page: u32,
) -> CommandResult<SearchResultPage> {
    let api = api_of(&state, &search_string_uuid).await?;
    let keys = keys_for(&state, api)?;
    // O projeto não fica travado enquanto a API responde.
    let result = state
        .search_client()?
        .search(api, &query, page, &keys)
        .await?;

    let guard = state.project.lock().await;
    let known = store_of(&guard)?.project_keys().await?;
    let items = result
        .items
        .into_iter()
        .map(|item| FoundStudy {
            in_project: known.contains(item.doi.as_deref(), item.name.as_deref()),
            item,
        })
        .collect();
    Ok(SearchResultPage {
        total: result.total,
        page: result.page,
        per_page: page_size(api),
        max_results: max_results(api),
        has_more: result.has_more,
        items,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchImportResult {
    imported: u32,
    /// Resultados sem título, que não viram estudo.
    skipped: usize,
}

/// Cria estudos a partir dos resultados escolhidos, ligados à string de busca.
#[tauri::command]
pub async fn import_search_results(
    state: State<'_, AppState>,
    search_string_uuid: String,
    items: Vec<SearchItem>,
) -> CommandResult<SearchImportResult> {
    let api = api_of(&state, &search_string_uuid).await?;
    let total = items.len();
    let studies: Vec<StudyInput> = items
        .into_iter()
        .map(SearchItem::normalized)
        .filter_map(|item| {
            StudyInput {
                name: item.name?,
                year: item.year,
                authors: item.authors,
                document_type: item.document_type,
                journal_conference: item.journal_conference,
                doi: item.doi,
                keywords: item.keywords,
                abstract_text: item.abstract_text,
                link: item.link,
                ..Default::default()
            }
            .normalized()
            .ok()
        })
        .collect();
    let skipped = total - studies.len();

    let guard = state.project.lock().await;
    let imported = store_of(&guard)?
        .import_studies(StudyImport {
            studies,
            search_string_uuid: Some(search_string_uuid),
            registration_method: method::api(api.label()),
        })
        .await?;
    tracing::info!(
        api = api.as_str(),
        imported,
        skipped,
        "estudos adicionados da busca"
    );
    Ok(SearchImportResult { imported, skipped })
}
