//! Open-access PDFs by DOI: port of the web's `App\Services\OpenAccessPdf`.
//!
//! Sources: OpenAlex (and Europe PMC for works in PubMed Central), Unpaywall (contact e-mail),
//! Crossref (the publisher's full-text links), CORE (API key), and the DOI page. Gray literature is
//! left out: the work must be of a published, peer-reviewed type (not a preprint, thesis, report,
//! dataset...), each indexed PDF must be the published or accepted version, and the sources that do
//! not label versions (Crossref, CORE, the DOI page) are only tried after OpenAlex or Unpaywall has
//! confirmed an open peer-reviewed version.
//!
//! The reading of the responses is in functions without network ([`openalex_urls`],
//! [`unpaywall_urls`], [`crossref_urls`], [`core_candidates`], [`citation_pdf_url`]), tested with
//! recorded JSON.

use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use reqwest::header::{ACCEPT, AUTHORIZATION};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::SearchError;

/// 50 MB, the same limit as the web's manual uploads.
pub const MAX_PDF_BYTES: usize = 52_428_800;

const USER_AGENT: &str = "Mozilla/5.0 (compatible; OpenAccessPdfFetcher/1.0)";
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(20);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// OpenAlex types that are published, peer-reviewed literature.
const OPENALEX_TYPES: &[&str] = &["article", "review", "book-chapter", "book", "letter"];

/// Unpaywall and Crossref types that are published, peer-reviewed literature.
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

/// Crossref types that are gray literature: a DOI of these is never downloaded.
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

/// CORE document types that are gray literature.
const CORE_GREY_TYPES: &[&str] = &[
    "thesis",
    "preprint",
    "report",
    "dissertation",
    "presentation",
    "working paper",
    "poster",
];

/// PDF versions that went through peer review (OpenAlex/Unpaywall).
const PEER_REVIEWED_VERSIONS: &[&str] = &["publishedVersion", "acceptedVersion"];
/// The same ones in Crossref.
const CROSSREF_VERSIONS: &[&str] = &["vor", "am"];

static PMCID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(PMC)?\d+$").expect("PMCID regex"));
static CORE_OUTPUT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/outputs/(\d+)$").expect("CORE output regex"));
static CORE_DOWNLOAD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https://api\.core\.ac\.uk/v3/outputs/(\d+)/download$")
        .expect("CORE download regex")
});
static CITATION_PDF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)<meta[^>]+name=["']citation_pdf_url["'][^>]+content=["']([^"']+)["']"#)
        .expect("citation_pdf_url regex")
});

pub use alr_domain::studies::bare_doi as normalize_doi;

/// Where the APIs are (the tests point to a local server).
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

/// Contact e-mail (Unpaywall, Crossref) and CORE key, read when the search runs.
#[derive(Debug, Clone, Default)]
pub struct OaCredentials {
    pub email: Option<String>,
    pub core_key: Option<String>,
}

/// A PDF address to try, with the source that gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub url: String,
    pub via: String,
    /// Only downloads from the CORE API carry the key.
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

/// An open-access link to open in the browser when the publisher blocks the download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OaLink {
    pub url: String,
    pub via: String,
}

/// Why no PDF was saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum NotFound {
    InvalidDoi,
    /// No open peer-reviewed version (closed access or gray literature).
    NotOpenAccess,
    /// The links were tried, but the download was blocked or was not a PDF.
    #[serde(rename_all = "camelCase")]
    Blocked {
        tried: u32,
    },
}

/// The downloaded PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OaPdf {
    pub bytes: Vec<u8>,
    /// Address the PDF actually came from (the `citation_pdf_url` of a page).
    pub url: String,
    pub via: String,
    pub tried: u32,
}

/// Result of a search: the PDF, or the reason and the open links found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OaOutcome {
    Found(OaPdf),
    Missing {
        reason: NotFound,
        links: Vec<OaLink>,
    },
}

// ---------------------------------------------------------------- reading of the responses

fn str_in(value: Option<&Value>, list: &[&str]) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|v| list.contains(&v))
}

fn peer_reviewed(location: &Value) -> bool {
    !location.is_null() && str_in(location.get("version"), PEER_REVIEWED_VERSIONS)
}

/// `best_oa_location` followed by the other locations.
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

/// Peer-reviewed PDFs from OpenAlex (plus Europe PMC for works in PubMed Central) and whether
/// OpenAlex knows the DOI as open, peer-reviewed literature.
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
    // PubMed Central PDFs are behind a challenge against bots; Europe PMC serves the same ones.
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

/// Peer-reviewed PDFs from Unpaywall and whether it lists an open peer-reviewed version.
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

/// The DOI is of gray literature according to Crossref.
pub fn crossref_is_grey(work: Option<&Value>) -> bool {
    work.is_some_and(|w| str_in(w.get("type"), CROSSREF_GREY_TYPES))
}

/// The publisher's PDF links to the published version or the accepted manuscript.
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

/// CORE repository copies with the same DOI, without the gray literature types (at most 5). `base`
/// is the address of the CORE API.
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

/// The PDF that an article page gives in the `citation_pdf_url` meta tag.
pub fn citation_pdf_url(html: &str) -> Option<String> {
    CITATION_PDF
        .captures(html)
        .map(|m| html_escape::decode_html_entities(&m[1]).into_owned())
}

/// The candidates as links that a browser opens: downloads from the CORE API need the key, so they
/// become CORE's public download address.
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

/// Sources queried with these credentials, in the web's order (`openAccessSources`).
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

// ---------------------------------------------------------------- network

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
                tracing::warn!(error = %e.without_url(), "open-access query failed");
                None
            }
        }
    }

    /// PDF addresses for the DOI, the best ones first, without repetitions.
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
        // Last resort: the DOI page is the published version; the download follows its
        // `citation_pdf_url` (publishers whose PDF links are not indexed).
        all.push(Candidate::new(format!("{}/{doi}", e.doi), "DOI page"));
        let mut unique: Vec<Candidate> = Vec::new();
        for c in all {
            if !unique.iter().any(|u| u.url == c.url) {
                unique.push(c);
            }
        }
        unique
    }

    /// The file at the address, when it is a PDF of an acceptable size; publishers often respond
    /// with an HTML page or a sign-in request, which are ignored. Also returns the address the PDF
    /// came from.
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
                tracing::info!(error = %e.without_url(), "PDF download failed");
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
            // A large HTML does not matter; a PDF over the limit is discarded.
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

    /// Looks for and downloads an open-access PDF for the DOI (`OpenAccessPdf::fetch`).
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
            "an accepted version without a PDF still confirms the open access"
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
        // In the browser, the API download becomes the public link (and is not repeated).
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
