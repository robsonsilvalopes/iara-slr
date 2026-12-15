//! Search in the APIs of the bibliographic databases (IEEE Xplore, Scopus, OpenAlex, PubMed).
//!
//! Port of the web version's `App\Services\DatabaseSearch`: same page sizes, same pagination
//! limits, and the same mapping of fields to the studies. The reading of the responses is in
//! [`parse`], without network, so that it can be tested with recorded responses.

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

/// Results that come in a page of each API (Scopus's COMPLETE view accepts 25).
pub fn page_size(source: ApiSource) -> u32 {
    match source {
        ApiSource::Scopus => 25,
        ApiSource::Ieee | ApiSource::Openalex | ApiSource::Pubmed => 100,
    }
}

/// How far each API goes with simple pagination.
pub fn max_results(source: ApiSource) -> u32 {
    match source {
        ApiSource::Ieee | ApiSource::Openalex => 10_000,
        ApiSource::Scopus => 5_000,
        ApiSource::Pubmed => 9_999,
    }
}

/// Keys read from the vault at search time.
#[derive(Debug, Clone, Default)]
pub struct ApiKeys {
    pub ieee: Option<String>,
    pub scopus: Option<String>,
    pub scopus_insttoken: Option<String>,
    pub pubmed: Option<String>,
}

/// A result, with the fields that BibTeX/RIS also fill in.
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
    #[error("the search string is empty")]
    EmptyQuery,
    #[error("this API only pages through the first {max} results; refine the string")]
    PastLimit { max: u32 },
    #[error("{} needs an API key", .0.label())]
    KeyRequired(ApiSource),
    #[error("{}: the API refused the search (HTTP {status}){}", api.label(), detail.as_deref().map(|d| format!(": {d}")).unwrap_or_default())]
    Refused {
        api: ApiSource,
        status: u16,
        detail: Option<String>,
    },
    #[error("could not reach {host} (timeout or network error)")]
    Network { host: String },
    #[error("{}: unreadable answer", .0.label())]
    Unreadable(ApiSource),
    #[error("could not prepare the HTTP client: {0}")]
    Client(String),
}

static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]*>").expect("regex"));
static DOI_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(https?://(dx\.)?doi\.org/|doi:\s*)").expect("regex"));

/// PHP's `trim`: only space, tab, line breaks, NUL, and vertical tab.
fn php_trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
}

/// Removes HTML markup and entities; empty becomes `None` (the web's `study()`).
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
    /// Normalizes like the web: clean text, DOI without a prefix, plausible year, and the size
    /// limits of the studies table columns.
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
