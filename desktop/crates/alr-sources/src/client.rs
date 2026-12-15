//! HTTP calls to the APIs. The URL never goes into error messages or the log, because IEEE's
//! carries the key.

use std::time::Duration;

use alr_domain::planning::ApiSource;
use reqwest::{Response, StatusCode};
use serde_json::Value;

use crate::{max_results, page_size, parse, ApiKeys, SearchError, SearchItem, SearchPage};

const USER_AGENT: &str = concat!(
    "Mozilla/5.0 (compatible; AI-LitReview-Desktop/",
    env!("CARGO_PKG_VERSION"),
    ")"
);
const TIMEOUT: Duration = Duration::from_secs(60);
/// New attempts when the API responds 429 (PubMed without a key accepts 3 requests/s).
const RATE_LIMIT_RETRIES: u32 = 2;
/// Longest wait requested by a `Retry-After`.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(10);

const IEEE_URL: &str = "https://ieeexploreapi.ieee.org/api/v1/search/articles";
const SCOPUS_URL: &str = "https://api.elsevier.com/content/search/scopus";
const OPENALEX_URL: &str = "https://api.openalex.org/works";
const ESEARCH_URL: &str = "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi";
const EFETCH_URL: &str = "https://eutils.ncbi.nlm.nih.gov/entrez/eutils/efetch.fcgi";

type Params = Vec<(&'static str, String)>;

#[derive(Debug, Clone)]
pub struct SearchClient {
    http: reqwest::Client,
}

fn host(url: &str) -> String {
    url.split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or(url)
        .to_string()
}

impl SearchClient {
    pub fn new() -> Result<Self, SearchError> {
        // ring takes the place of aws-lc-rs, which brings the OpenSSL license. The deprecation
        // notice is only about the lack of post-quantum key exchange. Another part of the process
        // may have already installed a provider: that is fine.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| SearchError::Client(e.without_url().to_string()))?;
        Ok(Self { http })
    }

    /// A page of results of `query` in the `source` database (the first is 1).
    pub async fn search(
        &self,
        source: ApiSource,
        query: &str,
        page: u32,
        keys: &ApiKeys,
    ) -> Result<SearchPage, SearchError> {
        let query = query.trim();
        if query.is_empty() {
            return Err(SearchError::EmptyQuery);
        }
        let per_page = page_size(source);
        let page = page.max(1);
        let offset = (page - 1).saturating_mul(per_page);
        let max = max_results(source);
        if offset >= max {
            return Err(SearchError::PastLimit { max });
        }

        let (total, items) = match source {
            ApiSource::Ieee => self.ieee(query, offset, per_page, keys).await?,
            ApiSource::Scopus => self.scopus(query, offset, per_page, keys).await?,
            ApiSource::Openalex => self.openalex(query, page, per_page).await?,
            ApiSource::Pubmed => self.pubmed(query, offset, per_page, keys).await?,
        };

        let reachable = total.min(u64::from(max));
        let has_more = !items.is_empty() && u64::from(offset) + (items.len() as u64) < reachable;
        Ok(SearchPage {
            total,
            page,
            per_page,
            has_more,
            items: items.into_iter().map(SearchItem::normalized).collect(),
        })
    }

    async fn send(
        &self,
        url: &str,
        build: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder,
    ) -> Result<Response, SearchError> {
        let mut attempt = 0;
        loop {
            let response = build(&self.http).send().await.map_err(|e| {
                tracing::warn!(host = %host(url), error = %e.without_url(), "network failure in the search");
                SearchError::Network { host: host(url) }
            })?;
            if response.status() != StatusCode::TOO_MANY_REQUESTS || attempt >= RATE_LIMIT_RETRIES {
                return Ok(response);
            }
            attempt += 1;
            let wait = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(Duration::from_secs)
                .unwrap_or(Duration::from_secs(2))
                .min(MAX_RETRY_WAIT);
            tracing::info!(host = %host(url), ?wait, "API rate limit; trying again");
            tokio::time::sleep(wait).await;
        }
    }

    async fn get(
        &self,
        url: &str,
        params: &Params,
        headers: &[(&'static str, String)],
    ) -> Result<Response, SearchError> {
        self.send(url, |http| {
            let mut req = http
                .get(url)
                .query(params)
                .header(reqwest::header::ACCEPT, "application/json");
            for (name, value) in headers {
                req = req.header(*name, value);
            }
            req
        })
        .await
    }

    async fn refused(source: ApiSource, response: Response) -> SearchError {
        let status = response.status().as_u16();
        let body = response.text().await.unwrap_or_default();
        let detail = parse::api_error_message(&body).map(|m| {
            let m = crate::clean(Some(m)).unwrap_or_default();
            match m.char_indices().nth(300) {
                Some((end, _)) => format!("{}...", &m[..end]),
                None => m,
            }
        });
        SearchError::Refused {
            api: source,
            status,
            detail: detail.filter(|d| !d.is_empty()),
        }
    }

    async fn json(source: ApiSource, response: Response) -> Result<Value, SearchError> {
        let body = response
            .bytes()
            .await
            .map_err(|_| SearchError::Unreadable(source))?;
        serde_json::from_slice(&body).map_err(|_| SearchError::Unreadable(source))
    }

    async fn ieee(
        &self,
        query: &str,
        offset: u32,
        per_page: u32,
        keys: &ApiKeys,
    ) -> Result<(u64, Vec<SearchItem>), SearchError> {
        let key = keys
            .ieee
            .as_deref()
            .ok_or(SearchError::KeyRequired(ApiSource::Ieee))?;
        let params: Params = vec![
            ("apikey", key.to_string()),
            ("querytext", query.to_string()),
            ("start_record", (offset + 1).to_string()),
            ("max_records", per_page.to_string()),
            ("format", "json".into()),
        ];
        let response = self.get(IEEE_URL, &params, &[]).await?;
        if !response.status().is_success() {
            return Err(Self::refused(ApiSource::Ieee, response).await);
        }
        Ok(parse::ieee(&Self::json(ApiSource::Ieee, response).await?))
    }

    async fn scopus(
        &self,
        query: &str,
        offset: u32,
        per_page: u32,
        keys: &ApiKeys,
    ) -> Result<(u64, Vec<SearchItem>), SearchError> {
        let key = keys
            .scopus
            .as_deref()
            .ok_or(SearchError::KeyRequired(ApiSource::Scopus))?;
        let mut headers = vec![("X-ELS-APIKey", key.to_string())];
        if let Some(token) = keys.scopus_insttoken.as_deref() {
            headers.push(("X-ELS-Insttoken", token.to_string()));
        }
        let params = |view: &str| -> Params {
            vec![
                ("query", query.to_string()),
                ("start", offset.to_string()),
                ("count", per_page.to_string()),
                ("view", view.to_string()),
            ]
        };
        // The COMPLETE view (abstracts, all authors, keywords) requires institutional access;
        // without it Scopus responds 401/403 and STANDARD still lists.
        let mut response = self.get(SCOPUS_URL, &params("COMPLETE"), &headers).await?;
        if matches!(response.status().as_u16(), 401 | 403) {
            response = self.get(SCOPUS_URL, &params("STANDARD"), &headers).await?;
        }
        if !response.status().is_success() {
            return Err(Self::refused(ApiSource::Scopus, response).await);
        }
        Ok(parse::scopus(
            &Self::json(ApiSource::Scopus, response).await?,
        ))
    }

    async fn openalex(
        &self,
        query: &str,
        page: u32,
        per_page: u32,
    ) -> Result<(u64, Vec<SearchItem>), SearchError> {
        // Search in title and abstract with AND/OR/NOT, quotes, and parentheses; a comma would end
        // the filter's value, so it becomes a space.
        let params: Params = vec![
            (
                "filter",
                format!("title_and_abstract.search:{}", query.replace(',', " ")),
            ),
            ("per-page", per_page.to_string()),
            ("page", page.to_string()),
        ];
        let response = self.get(OPENALEX_URL, &params, &[]).await?;
        if !response.status().is_success() {
            return Err(Self::refused(ApiSource::Openalex, response).await);
        }
        Ok(parse::openalex(
            &Self::json(ApiSource::Openalex, response).await?,
        ))
    }

    async fn pubmed(
        &self,
        query: &str,
        offset: u32,
        per_page: u32,
        keys: &ApiKeys,
    ) -> Result<(u64, Vec<SearchItem>), SearchError> {
        let auth: Params = keys
            .pubmed
            .as_ref()
            .map(|k| vec![("api_key", k.clone())])
            .unwrap_or_default();

        let mut params: Params = vec![
            ("db", "pubmed".into()),
            ("term", query.to_string()),
            ("retstart", offset.to_string()),
            ("retmax", per_page.to_string()),
            ("retmode", "json".into()),
        ];
        params.extend(auth.iter().cloned());
        let response = self.get(ESEARCH_URL, &params, &[]).await?;
        if !response.status().is_success() {
            return Err(Self::refused(ApiSource::Pubmed, response).await);
        }
        let ids = parse::pubmed_search(&Self::json(ApiSource::Pubmed, response).await?);
        if let Some(error) = ids.error {
            return Err(SearchError::Refused {
                api: ApiSource::Pubmed,
                status: 200,
                detail: Some(error),
            });
        }
        if ids.ids.is_empty() {
            return Ok((ids.count, Vec::new()));
        }

        let mut form: Params = vec![
            ("db", "pubmed".into()),
            ("id", ids.ids.join(",")),
            ("retmode", "xml".into()),
        ];
        form.extend(auth);
        let response = self
            .send(EFETCH_URL, |http| http.post(EFETCH_URL).form(&form))
            .await?;
        if !response.status().is_success() {
            return Err(Self::refused(ApiSource::Pubmed, response).await);
        }
        let xml = response
            .text()
            .await
            .map_err(|_| SearchError::Unreadable(ApiSource::Pubmed))?;
        let items =
            parse::pubmed_articles(&xml).ok_or(SearchError::Unreadable(ApiSource::Pubmed))?;
        Ok((ids.count, items))
    }
}
