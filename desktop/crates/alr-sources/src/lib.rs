//! Busca nas APIs das bases bibliográficas (IEEE Xplore, Scopus, OpenAlex, PubMed).
//!
//! Porta do `App\Services\DatabaseSearch` da versão web: mesmos tamanhos de página, mesmos
//! limites de paginação e o mesmo mapeamento de campos para os estudos. A leitura das
//! respostas fica em [`parse`], sem rede, para ser testada com respostas gravadas.

mod client;
pub mod open_access;
pub mod parse;

use std::sync::LazyLock;

use alr_domain::planning::ApiSource;
use regex::Regex;
use serde::{Deserialize, Serialize};

pub use client::SearchClient;
pub use open_access::{
    normalize_doi, NotFound, OaCredentials, OaEndpoints, OaLink, OaOutcome, OaPdf, OpenAccessClient,
};

/// Resultados que vêm numa página de cada API (a visão COMPLETE do Scopus aceita 25).
pub fn page_size(source: ApiSource) -> u32 {
    match source {
        ApiSource::Scopus => 25,
        ApiSource::Ieee | ApiSource::Openalex | ApiSource::Pubmed => 100,
    }
}

/// Até onde cada API pagina com a paginação simples.
pub fn max_results(source: ApiSource) -> u32 {
    match source {
        ApiSource::Ieee | ApiSource::Openalex => 10_000,
        ApiSource::Scopus => 5_000,
        ApiSource::Pubmed => 9_999,
    }
}

/// Chaves lidas do cofre na hora da busca.
#[derive(Debug, Clone, Default)]
pub struct ApiKeys {
    pub ieee: Option<String>,
    pub scopus: Option<String>,
    pub scopus_insttoken: Option<String>,
    pub pubmed: Option<String>,
}

/// Um resultado, com os campos que o BibTeX/RIS também preenchem.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchItem {
    pub name: Option<String>,
    pub authors: Option<String>,
    pub year: Option<i64>,
    pub doi: Option<String>,
    pub keywords: Option<String>,
    #[serde(rename = "abstract")]
    pub abstract_text: Option<String>,
    pub link: Option<String>,
    pub journal_conference: Option<String>,
    pub document_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub total: u64,
    pub page: u32,
    pub per_page: u32,
    pub has_more: bool,
    pub items: Vec<SearchItem>,
}

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error("a string de busca está vazia")]
    EmptyQuery,
    #[error("esta API só pagina os primeiros {max} resultados; refine a string")]
    PastLimit { max: u32 },
    #[error("{} precisa de uma chave de API", .0.label())]
    KeyRequired(ApiSource),
    #[error("{}: a API recusou a busca (HTTP {status}){}", api.label(), detail.as_deref().map(|d| format!(": {d}")).unwrap_or_default())]
    Refused {
        api: ApiSource,
        status: u16,
        detail: Option<String>,
    },
    #[error("não foi possível falar com {host} (tempo esgotado ou erro de rede)")]
    Network { host: String },
    #[error("{}: resposta ilegível", .0.label())]
    Unreadable(ApiSource),
    #[error("não foi possível preparar o cliente HTTP: {0}")]
    Client(String),
}

static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]*>").expect("regex"));
static DOI_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(https?://(dx\.)?doi\.org/|doi:\s*)").expect("regex"));

/// `trim` do PHP: só espaço, tab, quebras, NUL e tab vertical.
fn php_trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
}

/// Tira marcação e entidades HTML; vazio vira `None` (o `study()` da web).
pub(crate) fn clean(value: Option<String>) -> Option<String> {
    let value = value?;
    let stripped = TAGS.replace_all(&value, "");
    let decoded = html_escape::decode_html_entities(&stripped);
    let trimmed = php_trim(&decoded);
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn limit(value: Option<String>, max: usize) -> Option<String> {
    value.map(|v| match v.char_indices().nth(max) {
        Some((end, _)) => v[..end].to_string(),
        None => v,
    })
}

impl SearchItem {
    /// Normaliza como a web: texto limpo, DOI sem prefixo, ano plausível e os limites de
    /// tamanho das colunas da tabela de estudos.
    pub fn normalized(self) -> Self {
        let doi = clean(self.doi).map(|d| DOI_PREFIX.replace(&d, "").into_owned());
        Self {
            name: limit(clean(self.name), 255),
            authors: clean(self.authors),
            year: self.year.filter(|y| (1900..=2100).contains(y)),
            doi: limit(doi.filter(|d| !d.is_empty()), 255),
            keywords: clean(self.keywords),
            abstract_text: clean(self.abstract_text),
            link: limit(clean(self.link), 255),
            journal_conference: limit(clean(self.journal_conference), 255),
            document_type: limit(clean(self.document_type), 255),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_like_the_web() {
        let item = SearchItem {
            name: Some("  <i>Deep</i> learning &amp; LLMs ".into()),
            authors: Some("".into()),
            year: Some(1850),
            doi: Some("https://doi.org/10.1/ABC".into()),
            abstract_text: Some("<p>Text &eacute;</p>".into()),
            link: Some("x".repeat(300)),
            ..Default::default()
        }
        .normalized();
        assert_eq!(item.name.as_deref(), Some("Deep learning & LLMs"));
        assert_eq!(item.authors, None);
        assert_eq!(item.year, None);
        assert_eq!(item.doi.as_deref(), Some("10.1/ABC"));
        assert_eq!(item.abstract_text.as_deref(), Some("Text é"));
        assert_eq!(item.link.map(|l| l.chars().count()), Some(255));
    }

    #[test]
    fn doi_prefixes() {
        for raw in ["doi: 10.5/x", "http://dx.doi.org/10.5/x", "DOI:10.5/x"] {
            let item = SearchItem {
                doi: Some(raw.into()),
                ..Default::default()
            }
            .normalized();
            assert_eq!(item.doi.as_deref(), Some("10.5/x"), "{raw}");
        }
    }
}
