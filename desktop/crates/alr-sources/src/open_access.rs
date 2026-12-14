//! PDFs de acesso aberto pelo DOI: porta do `App\Services\OpenAccessPdf` da web.
//!
//! Fontes: OpenAlex (e Europe PMC para os trabalhos no PubMed Central), Unpaywall (e-mail de
//! contato), Crossref (links de texto completo do editor), CORE (chave de API) e a página do
//! DOI. Literatura cinzenta fica de fora: o trabalho precisa ser de um tipo publicado e revisado
//! por pares (não preprint, tese, relatório, dataset...), cada PDF indexado precisa ser a versão
//! publicada ou aceita, e as fontes que não rotulam versões (Crossref, CORE, a página do DOI) só
//! são tentadas depois que o OpenAlex ou o Unpaywall confirmaram uma versão aberta revisada.
//!
//! A leitura das respostas fica em funções sem rede ([`openalex_urls`], [`unpaywall_urls`],
//! [`crossref_urls`], [`core_candidates`], [`citation_pdf_url`]), testadas com JSON gravado.

use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use reqwest::header::{ACCEPT, AUTHORIZATION};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::SearchError;

/// 50 MB, o mesmo limite dos envios manuais da web.
pub const MAX_PDF_BYTES: usize = 52_428_800;

const USER_AGENT: &str = "Mozilla/5.0 (compatible; OpenAccessPdfFetcher/1.0)";
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(20);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// Tipos do OpenAlex que são literatura publicada e revisada por pares.
const OPENALEX_TYPES: &[&str] = &["article", "review", "book-chapter", "book", "letter"];

/// Tipos do Unpaywall e do Crossref que são literatura publicada e revisada por pares.
const CROSSREF_TYPES: &[&str] = &[
    "journal-article",
    "proceedings-article",
    "book-chapter",
    "book",
    "monograph",
    "edited-book",
    "book-part",
    "book-section",
];

/// Tipos do Crossref que são literatura cinzenta: um DOI deles nunca é baixado.
const CROSSREF_GREY_TYPES: &[&str] = &[
    "posted-content",
    "dissertation",
    "report",
    "report-component",
    "report-series",
    "dataset",
    "standard",
    "peer-review",
    "other",
];

/// Tipos de documento do CORE que são literatura cinzenta.
const CORE_GREY_TYPES: &[&str] = &[
    "thesis",
    "preprint",
    "report",
    "dissertation",
    "presentation",
    "working paper",
    "poster",
];

/// Versões de PDF que passaram pela revisão por pares (OpenAlex/Unpaywall).
const PEER_REVIEWED_VERSIONS: &[&str] = &["publishedVersion", "acceptedVersion"];
/// As mesmas no Crossref.
const CROSSREF_VERSIONS: &[&str] = &["vor", "am"];

static PMCID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(PMC)?\d+$").expect("regex do PMCID"));
static CORE_OUTPUT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/outputs/(\d+)$").expect("regex da saída do CORE"));
static CORE_DOWNLOAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https://api\.core\.ac\.uk/v3/outputs/(\d+)/download$")
        .expect("regex do download do CORE")
});
static CITATION_PDF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)<meta[^>]+name=["']citation_pdf_url["'][^>]+content=["']([^"']+)["']"#)
        .expect("regex do citation_pdf_url")
});

pub use alr_domain::studies::bare_doi as normalize_doi;

/// Onde ficam as APIs (os testes apontam para um servidor local).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OaEndpoints {
    pub openalex: String,
    pub unpaywall: String,
    pub crossref: String,
    pub core: String,
    pub doi: String,
}

impl Default for OaEndpoints {
    fn default() -> Self {
        Self {
            openalex: "https://api.openalex.org".into(),
            unpaywall: "https://api.unpaywall.org".into(),
            crossref: "https://api.crossref.org".into(),
            core: "https://api.core.ac.uk".into(),
            doi: "https://doi.org".into(),
        }
    }
}

/// E-mail de contato (Unpaywall, Crossref) e chave do CORE, lidos quando a busca roda.
#[derive(Debug, Clone, Default)]
pub struct OaCredentials {
    pub email: Option<String>,
    pub core_key: Option<String>,
}

/// Um endereço de PDF a tentar, com a fonte que o indicou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub url: String,
    pub via: String,
    /// Só os downloads da API do CORE levam a chave.
    pub needs_core_key: bool,
}

impl Candidate {
    fn new(url: impl Into<String>, via: &str) -> Self {
        Self {
            url: url.into(),
            via: via.into(),
            needs_core_key: false,
        }
    }
}

/// Um link de acesso aberto para abrir no navegador quando o editor bloqueia o download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OaLink {
    pub url: String,
    pub via: String,
}

/// Por que nenhum PDF foi gravado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum NotFound {
    InvalidDoi,
    /// Sem versão aberta revisada por pares (acesso fechado ou literatura cinzenta).
    NotOpenAccess,
    /// Os links foram tentados, mas o download foi bloqueado ou não era PDF.
    #[serde(rename_all = "camelCase")]
    Blocked {
        tried: u32,
    },
}

/// O PDF baixado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OaPdf {
    pub bytes: Vec<u8>,
    /// Endereço de onde o PDF veio de fato (o `citation_pdf_url` de uma página).
    pub url: String,
    pub via: String,
    pub tried: u32,
}

/// Resultado de uma busca: o PDF, ou o motivo e os links abertos encontrados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OaOutcome {
    Found(OaPdf),
    Missing {
        reason: NotFound,
        links: Vec<OaLink>,
    },
}

// ---------------------------------------------------------------- leitura das respostas

fn str_in(value: Option<&Value>, list: &[&str]) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|v| list.contains(&v))
}

fn peer_reviewed(location: &Value) -> bool {
    !location.is_null() && str_in(location.get("version"), PEER_REVIEWED_VERSIONS)
}

/// `best_oa_location` seguido das outras localizações.
fn locations<'a>(record: &'a Value, others: &str) -> Vec<&'a Value> {
    let mut out = Vec::new();
    if let Some(best) = record.get("best_oa_location") {
        out.push(best);
    }
    if let Some(list) = record.get(others).and_then(Value::as_array) {
        out.extend(list);
    }
    out
}

/// PDFs revisados por pares do OpenAlex (mais o Europe PMC dos trabalhos no PubMed Central) e
/// se o OpenAlex conhece o DOI como literatura aberta e revisada por pares.
pub fn openalex_urls(work: Option<&Value>) -> (Vec<String>, bool) {
    let Some(work) = work else {
        return (Vec::new(), false);
    };
    let is_oa = work
        .pointer("/open_access/is_oa")
        .is_some_and(|v| v.as_bool().unwrap_or(false));
    if !str_in(work.get("type"), OPENALEX_TYPES) || !is_oa {
        return (Vec::new(), false);
    }
    let reviewed: Vec<&Value> = locations(work, "locations")
        .into_iter()
        .filter(|l| peer_reviewed(l))
        .collect();
    let mut urls: Vec<String> = reviewed
        .iter()
        .filter_map(|l| l.get("pdf_url").and_then(Value::as_str))
        .filter(|u| !u.is_empty())
        .map(String::from)
        .collect();
    // PDFs do PubMed Central ficam atrás de um desafio contra robôs; o Europe PMC serve o mesmo.
    let pmcid = work
        .pointer("/ids/pmcid")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let pmcid = pmcid.rsplit('/').next().unwrap_or_default();
    if PMCID.is_match(pmcid) {
        let digits = pmcid.trim_start_matches(['P', 'M', 'C', 'p', 'm', 'c']);
        urls.push(format!(
            "https://europepmc.org/articles/PMC{digits}?pdf=render"
        ));
    }
    (urls, !reviewed.is_empty())
}

/// PDFs revisados por pares do Unpaywall e se ele lista uma versão aberta revisada.
pub fn unpaywall_urls(record: Option<&Value>) -> (Vec<String>, bool) {
    let Some(record) = record else {
        return (Vec::new(), false);
    };
    if !str_in(record.get("genre"), CROSSREF_TYPES) {
        return (Vec::new(), false);
    }
    let reviewed: Vec<&Value> = locations(record, "oa_locations")
        .into_iter()
        .filter(|l| peer_reviewed(l))
        .collect();
    let urls = reviewed
        .iter()
        .filter_map(|l| l.get("url_for_pdf").and_then(Value::as_str))
        .filter(|u| !u.is_empty())
        .map(String::from)
        .collect();
    (urls, !reviewed.is_empty())
}

/// O DOI é de literatura cinzenta segundo o Crossref.
pub fn crossref_is_grey(work: Option<&Value>) -> bool {
    work.is_some_and(|w| str_in(w.get("type"), CROSSREF_GREY_TYPES))
}

/// Links de PDF do editor para a versão publicada ou o manuscrito aceito.
pub fn crossref_urls(work: Option<&Value>) -> Vec<String> {
    let Some(work) = work else {
        return Vec::new();
    };
    if !str_in(work.get("type"), CROSSREF_TYPES) {
        return Vec::new();
    }
    work.get("link")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|l| {
            l.get("content-type").and_then(Value::as_str) == Some("application/pdf")
                && str_in(l.get("content-version"), CROSSREF_VERSIONS)
        })
        .filter_map(|l| l.get("URL").and_then(Value::as_str))
        .filter(|u| !u.is_empty())
        .map(String::from)
        .collect()
}

/// Cópias de repositório do CORE com o mesmo DOI, sem os tipos de literatura cinzenta (no
/// máximo 5). `base` é o endereço da API do CORE.
pub fn core_candidates(results: Option<&Value>, doi: &str, base: &str) -> Vec<Candidate> {
    let mut out = Vec::new();
    let works = results
        .and_then(|r| r.get("results"))
        .and_then(Value::as_array);
    for work in works.into_iter().flatten() {
        let same = work
            .get("doi")
            .and_then(Value::as_str)
            .is_some_and(|d| d.eq_ignore_ascii_case(doi));
        if !same {
            continue;
        }
        let kind = work
            .get("documentType")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_lowercase();
        if CORE_GREY_TYPES.contains(&kind.as_str()) {
            continue;
        }
        for output in work
            .get("outputs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(m) = output.as_str().and_then(|o| CORE_OUTPUT.captures(o)) {
                out.push(Candidate {
                    url: format!("{base}/v3/outputs/{}/download", &m[1]),
                    via: "CORE".into(),
                    needs_core_key: true,
                });
            }
        }
        if let Some(url) = work
            .get("downloadUrl")
            .and_then(Value::as_str)
            .filter(|u| !u.is_empty())
        {
            out.push(Candidate {
                url: url.into(),
                via: "CORE".into(),
                needs_core_key: true,
            });
        }
    }
    out.truncate(5);
    out
}

/// O PDF que uma página de artigo indica na meta tag `citation_pdf_url`.
pub fn citation_pdf_url(html: &str) -> Option<String> {
    CITATION_PDF
        .captures(html)
        .map(|m| html_escape::decode_html_entities(&m[1]).into_owned())
}

/// Os candidatos como links que um navegador abre: os downloads da API do CORE precisam da
/// chave, então viram o endereço público de download do CORE.
pub fn browser_links(candidates: &[Candidate]) -> Vec<OaLink> {
    let mut out: Vec<OaLink> = Vec::new();
    for c in candidates {
        let url = CORE_DOWNLOAD
            .replace(&c.url, "https://core.ac.uk/download/$1.pdf")
            .into_owned();
        if !out.iter().any(|l| l.url == url) {
            out.push(OaLink {
                url,
                via: c.via.clone(),
            });
        }
    }
    out
}

/// Fontes consultadas com estas credenciais, na ordem da web (`openAccessSources`).
pub fn sources(credentials: &OaCredentials) -> Vec<&'static str> {
    let mut out = vec!["OpenAlex", "Crossref", "Europe PMC", "DOI page"];
    if credentials.email.is_some() {
        out.insert(1, "Unpaywall");
    }
    if credentials.core_key.is_some() {
        out.insert(out.len() - 1, "CORE");
    }
    out
}

// ---------------------------------------------------------------- rede

#[derive(Debug, Clone)]
pub struct OpenAccessClient {
    http: reqwest::Client,
    endpoints: OaEndpoints,
}

impl OpenAccessClient {
    pub fn new() -> Result<Self, SearchError> {
        Self::with_endpoints(OaEndpoints::default())
    }

    pub fn with_endpoints(endpoints: OaEndpoints) -> Result<Self, SearchError> {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .build()
            .map_err(|e| SearchError::Client(e.without_url().to_string()))?;
        Ok(Self { http, endpoints })
    }

    async fn get_json(
        &self,
        url: &str,
        query: &[(&str, &str)],
        bearer: Option<&str>,
    ) -> Option<Value> {
        let mut request = self
            .http
            .get(url)
            .query(query)
            .header(ACCEPT, "application/json")
            .timeout(LOOKUP_TIMEOUT);
        if let Some(key) = bearer {
            request = request.header(AUTHORIZATION, format!("Bearer {key}"));
        }
        match request.send().await {
            Ok(r) if r.status().is_success() => r.json().await.ok(),
            Ok(_) => None,
            Err(e) => {
                tracing::warn!(error = %e.without_url(), "consulta de acesso aberto falhou");
                None
            }
        }
    }

    /// Endereços de PDF para o DOI, os melhores primeiro, sem repetição.
    pub async fn candidates(&self, doi: &str, credentials: &OaCredentials) -> Vec<Candidate> {
        let e = &self.endpoints;
        let email = credentials.email.as_deref();
        let mailto: Vec<(&str, &str)> = email.map(|m| ("mailto", m)).into_iter().collect();
        let crossref = self
            .get_json(&format!("{}/works/{doi}", e.crossref), &mailto, None)
            .await
            .and_then(|r| r.get("message").cloned());
        if crossref_is_grey(crossref.as_ref()) {
            return Vec::new();
        }
        let openalex = self
            .get_json(&format!("{}/works/doi:{doi}", e.openalex), &[], None)
            .await;
        let (openalex_list, openalex_ok) = openalex_urls(openalex.as_ref());
        let (unpaywall_list, unpaywall_ok) = match email {
            Some(m) => {
                let record = self
                    .get_json(&format!("{}/v2/{doi}", e.unpaywall), &[("email", m)], None)
                    .await;
                unpaywall_urls(record.as_ref())
            }
            None => (Vec::new(), false),
        };
        if !openalex_ok && !unpaywall_ok {
            return Vec::new();
        }
        let mut all: Vec<Candidate> = Vec::new();
        all.extend(
            openalex_list
                .into_iter()
                .map(|u| Candidate::new(u, "OpenAlex")),
        );
        all.extend(
            unpaywall_list
                .into_iter()
                .map(|u| Candidate::new(u, "Unpaywall")),
        );
        all.extend(
            crossref_urls(crossref.as_ref())
                .into_iter()
                .map(|u| Candidate::new(u, "Crossref")),
        );
        if let Some(key) = credentials.core_key.as_deref() {
            let q = format!("doi:\"{doi}\"");
            let results = self
                .get_json(
                    &format!("{}/v3/search/works", e.core),
                    &[("q", q.as_str()), ("limit", "10")],
                    Some(key),
                )
                .await;
            all.extend(core_candidates(results.as_ref(), doi, &e.core));
        }
        // Último recurso: a página do DOI é a versão publicada; o download segue o
        // `citation_pdf_url` dela (editores cujos links de PDF não estão indexados).
        all.push(Candidate::new(format!("{}/{doi}", e.doi), "DOI page"));
        let mut unique: Vec<Candidate> = Vec::new();
        for c in all {
            if !unique.iter().any(|u| u.url == c.url) {
                unique.push(c);
            }
        }
        unique
    }

    /// O arquivo no endereço, quando é um PDF de tamanho aceitável; editores muitas vezes
    /// respondem com uma página HTML ou um pedido de login, que são ignorados. Devolve também o
    /// endereço de onde o PDF veio.
    async fn download(
        &self,
        url: &str,
        core_key: Option<&str>,
        follow_landing_page: bool,
    ) -> Option<(Vec<u8>, String)> {
        let mut request = self
            .http
            .get(url)
            .header(ACCEPT, "application/pdf,*/*;q=0.8")
            .timeout(DOWNLOAD_TIMEOUT);
        if let Some(key) = core_key {
            request = request.header(AUTHORIZATION, format!("Bearer {key}"));
        }
        let mut response = match request.send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(_) => return None,
            Err(e) => {
                tracing::info!(error = %e.without_url(), "download de PDF falhou");
                return None;
            }
        };
        if response
            .content_length()
            .is_some_and(|n| n > MAX_PDF_BYTES as u64)
        {
            return None;
        }
        let mut body: Vec<u8> = Vec::new();
        while let Ok(Some(chunk)) = response.chunk().await {
            body.extend_from_slice(&chunk);
            // Um HTML grande não importa; um PDF acima do limite é descartado.
            if body.len() > MAX_PDF_BYTES {
                return None;
            }
        }
        if body.starts_with(b"%PDF") {
            return Some((body, url.to_string()));
        }
        if follow_landing_page {
            let html = String::from_utf8_lossy(&body);
            if let Some(pdf) = citation_pdf_url(&html) {
                return Box::pin(self.download(&pdf, None, false)).await;
            }
        }
        None
    }

    /// Procura e baixa um PDF de acesso aberto para o DOI (`OpenAccessPdf::fetch`).
    pub async fn fetch(&self, doi: Option<&str>, credentials: &OaCredentials) -> OaOutcome {
        let Some(doi) = normalize_doi(doi) else {
            return OaOutcome::Missing {
                reason: NotFound::InvalidDoi,
                links: Vec::new(),
            };
        };
        let candidates = self.candidates(&doi, credentials).await;
        if candidates.is_empty() {
            return OaOutcome::Missing {
                reason: NotFound::NotOpenAccess,
                links: Vec::new(),
            };
        }
        let mut tried = 0;
        for c in &candidates {
            tried += 1;
            let key = if c.needs_core_key {
                credentials.core_key.as_deref()
            } else {
                None
            };
            if let Some((bytes, url)) = self.download(&c.url, key, true).await {
                return OaOutcome::Found(OaPdf {
                    bytes,
                    url,
                    via: c.via.clone(),
                    tried,
                });
            }
        }
        OaOutcome::Missing {
            reason: NotFound::Blocked { tried },
            links: browser_links(&candidates),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dois_like_the_web() {
        assert_eq!(
            normalize_doi(Some(" https://doi.org/10.1000/xyz.1 ")).as_deref(),
            Some("10.1000/xyz.1")
        );
        assert_eq!(
            normalize_doi(Some("doi: 10.12345/ABC")).as_deref(),
            Some("10.12345/ABC")
        );
        assert_eq!(
            normalize_doi(Some("http://dx.doi.org/10.1234/a")).as_deref(),
            Some("10.1234/a")
        );
        assert_eq!(normalize_doi(Some("10.12/abc")), None, "prefixo curto");
        assert_eq!(normalize_doi(Some("10.1234/a b")), None);
        assert_eq!(normalize_doi(Some("N/A")), None);
        assert_eq!(normalize_doi(None), None);
    }

    #[test]
    fn openalex_keeps_peer_reviewed_pdfs_and_europe_pmc() {
        let work = json!({
            "type": "article",
            "open_access": {"is_oa": true},
            "ids": {"pmcid": "https://www.ncbi.nlm.nih.gov/pmc/articles/PMC123456"},
            "best_oa_location": {"version": "publishedVersion", "pdf_url": "https://a/x.pdf"},
            "locations": [
                {"version": "submittedVersion", "pdf_url": "https://preprint/x.pdf"},
                {"version": "acceptedVersion", "pdf_url": null},
                {"version": "acceptedVersion", "pdf_url": "https://repo/x.pdf"}
            ]
        });
        let (urls, ok) = openalex_urls(Some(&work));
        assert!(ok);
        assert_eq!(
            urls,
            vec![
                "https://a/x.pdf",
                "https://repo/x.pdf",
                "https://europepmc.org/articles/PMC123456?pdf=render"
            ]
        );
        let preprint = json!({"type": "preprint", "open_access": {"is_oa": true}});
        assert_eq!(openalex_urls(Some(&preprint)), (vec![], false));
        let closed = json!({"type": "article", "open_access": {"is_oa": false}});
        assert_eq!(openalex_urls(Some(&closed)), (vec![], false));
        let only_submitted = json!({
            "type": "article", "open_access": {"is_oa": true},
            "best_oa_location": {"version": "submittedVersion", "pdf_url": "https://p.pdf"}
        });
        assert_eq!(openalex_urls(Some(&only_submitted)), (vec![], false));
    }

    #[test]
    fn unpaywall_needs_a_published_genre() {
        let record = json!({
            "genre": "journal-article",
            "best_oa_location": {"version": "publishedVersion", "url_for_pdf": "https://u.pdf"},
            "oa_locations": [{"version": "acceptedVersion", "url_for_pdf": null}]
        });
        assert_eq!(
            unpaywall_urls(Some(&record)),
            (vec!["https://u.pdf".to_string()], true),
            "versão aceita sem PDF ainda confirma o acesso aberto"
        );
        let thesis = json!({"genre": "dissertation", "best_oa_location": {"version": "publishedVersion", "url_for_pdf": "https://t.pdf"}});
        assert_eq!(unpaywall_urls(Some(&thesis)), (vec![], false));
    }

    #[test]
    fn crossref_links_and_grey_types() {
        let work = json!({
            "type": "journal-article",
            "link": [
                {"URL": "https://pub/vor.pdf", "content-type": "application/pdf", "content-version": "vor"},
                {"URL": "https://pub/tdm.xml", "content-type": "text/xml", "content-version": "vor"},
                {"URL": "https://pub/am.pdf", "content-type": "application/pdf", "content-version": "am"},
                {"URL": "https://pub/x.pdf", "content-type": "application/pdf", "content-version": "tdm"}
            ]
        });
        assert_eq!(
            crossref_urls(Some(&work)),
            vec!["https://pub/vor.pdf", "https://pub/am.pdf"]
        );
        assert!(!crossref_is_grey(Some(&work)));
        assert!(crossref_is_grey(Some(&json!({"type": "posted-content"}))));
        assert!(!crossref_is_grey(None));
    }

    #[test]
    fn core_skips_grey_literature_and_other_dois() {
        let results = json!({"results": [
            {"doi": "10.1/ABC", "documentType": "research", "outputs": ["https://api.core.ac.uk/v3/outputs/42"], "downloadUrl": "https://core.ac.uk/download/42.pdf"},
            {"doi": "10.1/abc", "documentType": "Thesis", "outputs": ["https://api.core.ac.uk/v3/outputs/7"]},
            {"doi": "10.1/other", "outputs": ["https://api.core.ac.uk/v3/outputs/8"]}
        ]});
        let list = core_candidates(Some(&results), "10.1/abc", "https://api.core.ac.uk");
        let urls: Vec<_> = list.iter().map(|c| c.url.as_str()).collect();
        assert_eq!(
            urls,
            vec![
                "https://api.core.ac.uk/v3/outputs/42/download",
                "https://core.ac.uk/download/42.pdf"
            ]
        );
        assert!(list.iter().all(|c| c.needs_core_key && c.via == "CORE"));
        // No navegador, o download da API vira o link público (e não repete).
        let links = browser_links(&list);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].url, "https://core.ac.uk/download/42.pdf");
    }

    #[test]
    fn landing_page_meta_tag() {
        let html = r#"<html><head><meta name="citation_title" content="x">
            <meta name="citation_pdf_url" content="https://pub.org/a.pdf?x=1&amp;y=2"></head>"#;
        assert_eq!(
            citation_pdf_url(html).as_deref(),
            Some("https://pub.org/a.pdf?x=1&y=2")
        );
        assert_eq!(citation_pdf_url("<meta name='other' content='x'>"), None);
    }

    #[test]
    fn sources_follow_the_credentials() {
        assert_eq!(
            sources(&OaCredentials::default()),
            vec!["OpenAlex", "Crossref", "Europe PMC", "DOI page"]
        );
        let all = OaCredentials {
            email: Some("a@b.c".into()),
            core_key: Some("k".into()),
        };
        assert_eq!(
            sources(&all),
            vec![
                "OpenAlex",
                "Unpaywall",
                "Crossref",
                "Europe PMC",
                "CORE",
                "DOI page"
            ]
        );
    }
}
