//! Calls to `/api/sync/v1` (`sync-api/openapi.yaml`), with the access token renewed automatically
//! by the refresh token kept in the system vault.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tokio::io::AsyncWriteExt;

use crate::oauth::{self, normalize_server_url};
use crate::{SyncError, API_PATH, SCHEMA_VERSION};

/// Where the refresh token is kept (the app uses the system vault). The server changes the refresh
/// token on each use, so the new one must be saved.
pub trait TokenStore: Send + Sync {
    fn refresh_token(&self) -> Option<String>;
    fn save_refresh_token(&self, token: &str);
    /// The connection is over (token revoked or expired).
    fn clear(&self);
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub uuid: String,
    pub name: String,
    #[serde(default)]
    pub initials: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub name: String,
    pub version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub max_batch_changes: usize,
    pub max_batch_bytes: usize,
    pub max_page_size: usize,
    pub max_file_bytes: u64,
    pub chunk_bytes: u64,
}

/// `GET /meta`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub api_version: String,
    pub schema_versions: Vec<u32>,
    pub server: ServerInfo,
    pub limits: Limits,
    pub user: User,
}

impl Meta {
    pub fn compatible(&self) -> bool {
        self.schema_versions.contains(&SCHEMA_VERSION)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub uuid: String,
    pub name: String,
    /// `owner` or `collaborator`.
    pub role: String,
    pub owner: User,
    pub rev: i64,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CreatedProject {
    pub project: ProjectSummary,
    pub cursor: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangesPage {
    pub changes: Vec<Value>,
    pub cursor: String,
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushResponse {
    pub batch_id: String,
    pub results: Vec<Value>,
}

/// State of an upload.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Upload {
    pub upload_id: Option<String>,
    pub sha256: String,
    pub size: u64,
    pub received: u64,
    pub chunk_bytes: Option<u64>,
    pub complete: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Problem {
    #[serde(default)]
    title: String,
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    code: String,
    #[serde(default)]
    schema_versions: Option<Vec<u32>>,
    #[serde(default)]
    received: Option<u64>,
}

/// Client of a server, for one account (the token's) and this installation.
pub struct SyncClient {
    http: reqwest::Client,
    server: String,
    installation: String,
    tokens: Arc<dyn TokenStore>,
    access: tokio::sync::Mutex<Option<(String, Instant)>>,
}

impl std::fmt::Debug for SyncClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SyncClient")
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
}

impl SyncClient {
    pub fn new(
        server: &str,
        installation: &str,
        tokens: Arc<dyn TokenStore>,
    ) -> Result<Self, SyncError> {
        Ok(Self {
            http: crate::http_client()?,
            server: normalize_server_url(server)?,
            installation: installation.to_string(),
            tokens,
            access: tokio::sync::Mutex::new(None),
        })
    }

    /// With an access token already obtained (right after signing in).
    pub async fn with_access_token(self, token: &str, expires_in: Option<u64>) -> Self {
        let until = Instant::now() + Duration::from_secs(expires_in.unwrap_or(3600));
        *self.access.lock().await = Some((token.to_string(), until));
        self
    }

    pub fn server(&self) -> &str {
        &self.server
    }

    fn url(&self, path: &str) -> String {
        format!("{}{API_PATH}{path}", self.server)
    }

    /// Valid access token, renewed if less than a minute is left.
    async fn token(&self, force_refresh: bool) -> Result<String, SyncError> {
        let mut access = self.access.lock().await;
        if !force_refresh {
            if let Some((token, until)) = access.as_ref() {
                if *until > Instant::now() + Duration::from_secs(60) {
                    return Ok(token.clone());
                }
            }
        }
        let refresh = self.tokens.refresh_token().ok_or(SyncError::Unauthorized)?;
        let tokens = match oauth::refresh(&self.http, &self.server, &refresh).await {
            Ok(t) => t,
            Err(SyncError::Unauthorized) => {
                self.tokens.clear();
                *access = None;
                return Err(SyncError::Unauthorized);
            }
            Err(e) => return Err(e),
        };
        if let Some(new_refresh) = &tokens.refresh_token {
            self.tokens.save_refresh_token(new_refresh);
        }
        let until = Instant::now() + Duration::from_secs(tokens.expires_in.unwrap_or(3600));
        *access = Some((tokens.access_token.clone(), until));
        Ok(tokens.access_token)
    }

    /// Sends with the contract's headers; a 401 renews the token and tries once more.
    async fn send(&self, build: impl Fn() -> RequestBuilder) -> Result<Response, SyncError> {
        let mut refreshed = false;
        loop {
            let token = self.token(refreshed).await?;
            let response = build()
                .bearer_auth(&token)
                .header("ALR-Client-Id", &self.installation)
                .header("ALR-Schema-Version", SCHEMA_VERSION.to_string())
                .header("Accept", "application/json")
                .send()
                .await
                .map_err(|e| SyncError::Network(e.without_url().to_string()))?;
            if response.status() == StatusCode::UNAUTHORIZED && !refreshed {
                refreshed = true;
                continue;
            }
            if response.status() == StatusCode::UNAUTHORIZED {
                return Err(SyncError::Unauthorized);
            }
            return Ok(response);
        }
    }

    async fn json<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, SyncError> {
        let url = self.url(path);
        let response = self
            .send(|| {
                let req = self.http.request(method.clone(), &url);
                match body {
                    Some(b) => req.json(b),
                    None => req,
                }
            })
            .await?;
        let response = check(response).await?;
        let text = response
            .text()
            .await
            .map_err(|e| SyncError::Network(e.without_url().to_string()))?;
        serde_json::from_str(&text).map_err(|e| SyncError::BadResponse(format!("{path}: {e}")))
    }

    pub async fn meta(&self) -> Result<Meta, SyncError> {
        self.json(Method::GET, "/meta", None).await
    }

    pub async fn projects(&self) -> Result<Vec<ProjectSummary>, SyncError> {
        #[derive(Deserialize)]
        struct List {
            projects: Vec<ProjectSummary>,
        }
        let list: List = self.json(Method::GET, "/projects", None).await?;
        Ok(list.projects)
    }

    pub async fn create_project(
        &self,
        uuid: &str,
        fields: &Map<String, Value>,
        reviewers: &[String],
    ) -> Result<CreatedProject, SyncError> {
        let body = json!({ "uuid": uuid, "fields": fields, "reviewers": reviewers });
        self.json(Method::POST, "/projects", Some(&body)).await
    }

    /// Links local reviewers to the token's account; returns the reviewers' records.
    pub async fn claim_reviewers(
        &self,
        project: &str,
        reviewers: &[String],
    ) -> Result<Vec<Value>, SyncError> {
        #[derive(Deserialize)]
        struct Claimed {
            reviewers: Vec<Value>,
        }
        let body = json!({ "reviewers": reviewers });
        let claimed: Claimed = self
            .json(
                Method::POST,
                &format!("/projects/{project}/reviewers/claim"),
                Some(&body),
            )
            .await?;
        Ok(claimed.reviewers)
    }

    pub async fn pull(
        &self,
        project: &str,
        since: Option<&str>,
        limit: usize,
        omit_ai_io: bool,
    ) -> Result<ChangesPage, SyncError> {
        // The `Serializer` is not `Send`: it stays outside the `await`.
        let query = {
            let mut query = url::form_urlencoded::Serializer::new(String::new());
            if let Some(since) = since {
                query.append_pair("since", since);
            }
            query.append_pair("limit", &limit.to_string());
            if omit_ai_io {
                query.append_pair("omit", "aiIo");
            }
            query.finish()
        };
        let path = format!("/projects/{project}/changes?{query}");
        self.json(Method::GET, &path, None).await
    }

    pub async fn push(&self, project: &str, request: &Value) -> Result<PushResponse, SyncError> {
        self.json(
            Method::POST,
            &format!("/projects/{project}/changes"),
            Some(request),
        )
        .await
    }

    /// Current state of a record; `None` if the server does not have it.
    pub async fn record(
        &self,
        project: &str,
        entity: &str,
        uuid: &str,
    ) -> Result<Option<Value>, SyncError> {
        match self
            .json(
                Method::GET,
                &format!("/projects/{project}/records/{entity}/{uuid}"),
                None,
            )
            .await
        {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.status() == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub async fn start_upload(
        &self,
        project: &str,
        sha256: &str,
        size: u64,
    ) -> Result<Upload, SyncError> {
        let body = json!({ "sha256": sha256, "size": size, "contentType": "application/pdf" });
        self.json(
            Method::POST,
            &format!("/projects/{project}/uploads"),
            Some(&body),
        )
        .await
    }

    pub async fn put_chunk(
        &self,
        project: &str,
        upload: &str,
        offset: u64,
        bytes: Vec<u8>,
        total: u64,
    ) -> Result<Upload, SyncError> {
        let url = self.url(&format!("/projects/{project}/uploads/{upload}"));
        let end = offset + bytes.len() as u64 - 1;
        let range = format!("bytes {offset}-{end}/{total}");
        let response = self
            .send(|| {
                self.http
                    .put(&url)
                    .header("Content-Range", &range)
                    .header("Content-Type", "application/octet-stream")
                    .body(bytes.clone())
            })
            .await?;
        let response = check(response).await?;
        response
            .json()
            .await
            .map_err(|e| SyncError::BadResponse(format!("upload: {e}")))
    }

    pub async fn complete_upload(&self, project: &str, upload: &str) -> Result<Upload, SyncError> {
        self.json(
            Method::POST,
            &format!("/projects/{project}/uploads/{upload}/complete"),
            Some(&json!({})),
        )
        .await
    }

    /// Downloads a file to `part`, continuing from where it stopped. `false` if the server does not
    /// have it.
    pub async fn download(
        &self,
        project: &str,
        sha256: &str,
        part: &Path,
    ) -> Result<bool, SyncError> {
        let url = self.url(&format!("/projects/{project}/files/{sha256}"));
        let have = tokio::fs::metadata(part)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        let response = self
            .send(|| {
                let req = self.http.get(&url);
                if have > 0 {
                    req.header("Range", format!("bytes={have}-"))
                } else {
                    req
                }
            })
            .await?;
        let status = response.status();
        if status == StatusCode::NOT_FOUND {
            return Ok(false);
        }
        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            // The partial file is already complete (or went over the size): the caller checks the
            // hash.
            return Ok(true);
        }
        let mut response = check(response).await?;
        let append = status == StatusCode::PARTIAL_CONTENT;
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(part)
            .await?;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| SyncError::Network(e.without_url().to_string()))?
        {
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(true)
    }
}

/// Errors in the RFC 9457 format become `SyncError::Problem` (or `Incompatible`).
async fn check(response: Response) -> Result<Response, SyncError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let text = response.text().await.unwrap_or_default();
    let problem: Option<Problem> = serde_json::from_str(&text).ok();
    match problem {
        Some(p) if p.code == "incompatibleVersion" => Err(SyncError::Incompatible(
            p.schema_versions.unwrap_or_default(),
            SCHEMA_VERSION,
        )),
        Some(p) if p.code == "unauthorized" => Err(SyncError::Unauthorized),
        Some(p) if !p.code.is_empty() => Err(SyncError::Problem {
            status: status.as_u16(),
            code: p.code,
            message: p.detail.unwrap_or(p.title),
            received: p.received,
        }),
        _ => Err(SyncError::Problem {
            status: status.as_u16(),
            code: if status.is_server_error() {
                "serverError".into()
            } else {
                "http".into()
            },
            message: text.chars().take(300).collect(),
            received: None,
        }),
    }
}

/// `GET /meta` without a token: confirms that the address has the sync API (it answers 401 in the
/// contract's format). Returns the HTTP status.
pub async fn probe_api(server: &str) -> Result<u16, SyncError> {
    let server = normalize_server_url(server)?;
    let response = crate::http_client()?
        .get(format!("{server}{API_PATH}/meta"))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| SyncError::Network(e.without_url().to_string()))?;
    Ok(response.status().as_u16())
}
