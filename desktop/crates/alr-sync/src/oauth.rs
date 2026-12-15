//! Browser sign-in: Authorization Code with PKCE (S256), public client, redirect to
//! `http://127.0.0.1:<port>/callback` (RFC 8252). The app listens on a free port only until the
//! browser comes back with the code.

use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::{SyncError, OAUTH_CLIENT_ID};

/// Tokens returned by the OAuth server.
#[derive(Debug, Clone, Deserialize)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    /// Seconds until the access token expires.
    pub expires_in: Option<u64>,
}

/// Server address without a trailing slash. HTTPS required, except on `localhost`.
pub fn normalize_server_url(url: &str) -> Result<String, SyncError> {
    let trimmed = url.trim().trim_end_matches('/');
    let parsed =
        url::Url::parse(trimmed).map_err(|_| SyncError::Other("invalid server address".into()))?;
    let local = matches!(
        parsed.host_str(),
        Some("localhost" | "127.0.0.1" | "[::1]" | "::1")
    );
    match parsed.scheme() {
        "https" => {}
        "http" if local => {}
        "http" => {
            return Err(SyncError::Other(
                "use https:// (only localhost can use http://)".into(),
            ))
        }
        _ => return Err(SyncError::Other("invalid server address".into())),
    }
    if parsed.host_str().is_none() {
        return Err(SyncError::Other("invalid server address".into()));
    }
    Ok(trimmed.to_string())
}

/// A sign-in in progress: the address to open in the browser and the port that waits for the
/// return.
#[derive(Debug)]
pub struct PendingLogin {
    pub authorize_url: String,
    server: String,
    listener: TcpListener,
    redirect_uri: String,
    verifier: String,
    state: String,
}

/// Opens the local port and builds the authorization address.
pub async fn start_login(server: &str) -> Result<PendingLogin, SyncError> {
    let server = normalize_server_url(server)?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");
    let verifier = random_token(3);
    let state = random_token(1);
    let challenge = base64url(&Sha256::digest(verifier.as_bytes()));
    let mut url = url::Url::parse(&format!("{server}/oauth/authorize"))
        .map_err(|e| SyncError::Other(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("client_id", OAUTH_CLIENT_ID)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", "sync")
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(PendingLogin {
        authorize_url: url.to_string(),
        server,
        listener,
        redirect_uri,
        verifier,
        state,
    })
}

impl PendingLogin {
    /// Waits for the browser to come back (up to `timeout`) and exchanges the code for the tokens.
    pub async fn finish(self, timeout: Duration) -> Result<Tokens, SyncError> {
        let code = tokio::time::timeout(timeout, self.wait_code())
            .await
            .map_err(|_| {
                SyncError::OAuth("the browser did not return in time; try again".into())
            })??;
        let http = crate::http_client()?;
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "authorization_code")
            .append_pair("client_id", OAUTH_CLIENT_ID)
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("code_verifier", &self.verifier)
            .append_pair("code", &code)
            .finish();
        token_request(&http, &self.server, body).await
    }

    async fn wait_code(&self) -> Result<String, SyncError> {
        loop {
            let (mut socket, _) = self.listener.accept().await?;
            let mut buf = vec![0u8; 8192];
            let mut len = 0;
            while len < buf.len() {
                let n = socket.read(&mut buf[len..]).await?;
                if n == 0 {
                    break;
                }
                len += n;
                if buf[..len].windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let request = String::from_utf8_lossy(&buf[..len]);
            let target = request
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let Ok(url) = url::Url::parse(&format!("http://127.0.0.1{target}")) else {
                respond(&mut socket, 400, "Invalid request.").await;
                continue;
            };
            if url.path() != "/callback" {
                respond(&mut socket, 404, "").await;
                continue;
            }
            let param = |name: &str| {
                url.query_pairs()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.into_owned())
            };
            if param("state").as_deref() != Some(self.state.as_str()) {
                respond(
                    &mut socket,
                    400,
                    "Response from another sign-in. Go back to IARA-SLR and try again.",
                )
                .await;
                continue;
            }
            if let Some(error) = param("error") {
                respond(
                    &mut socket,
                    400,
                    "Access was not authorized. You can close this window.",
                )
                .await;
                let detail = param("error_description").unwrap_or_default();
                return Err(SyncError::OAuth(if error == "access_denied" {
                    "access was denied in the browser".into()
                } else {
                    format!("{error} {detail}").trim().to_string()
                }));
            }
            let Some(code) = param("code") else {
                respond(&mut socket, 400, "Response without a code.").await;
                continue;
            };
            respond(
                &mut socket,
                200,
                "Account connected to IARA-SLR. You can close this window and go back to the app.",
            )
            .await;
            return Ok(code);
        }
    }
}

/// Renews the tokens with the refresh token (the server changes both).
pub(crate) async fn refresh(
    http: &reqwest::Client,
    server: &str,
    refresh_token: &str,
) -> Result<Tokens, SyncError> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "refresh_token")
        .append_pair("client_id", OAUTH_CLIENT_ID)
        .append_pair("refresh_token", refresh_token)
        .append_pair("scope", "sync")
        .finish();
    token_request(http, server, body).await
}

async fn token_request(
    http: &reqwest::Client,
    server: &str,
    body: String,
) -> Result<Tokens, SyncError> {
    let response = http
        .post(format!("{server}/oauth/token"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("Accept", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| SyncError::Network(e.without_url().to_string()))?;
    let status = response.status();
    let text = response
        .text()
        .await
        .map_err(|e| SyncError::Network(e.without_url().to_string()))?;
    if status.is_success() {
        return serde_json::from_str(&text)
            .map_err(|e| SyncError::BadResponse(format!("token: {e}")));
    }
    #[derive(Deserialize)]
    struct OAuthError {
        error: Option<String>,
        error_description: Option<String>,
    }
    let err: Option<OAuthError> = serde_json::from_str(&text).ok();
    match err.as_ref().and_then(|e| e.error.as_deref()) {
        Some("invalid_grant") | Some("invalid_request") if status.as_u16() < 500 => {
            Err(SyncError::Unauthorized)
        }
        _ => Err(SyncError::OAuth(format!(
            "{} {}",
            status.as_u16(),
            err.and_then(|e| e.error_description.or(e.error))
                .unwrap_or_default()
        ))),
    }
}

async fn respond(socket: &mut tokio::net::TcpStream, status: u16, message: &str) {
    let reason = match status {
        200 => "OK",
        404 => "Not Found",
        _ => "Bad Request",
    };
    let body = format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>IARA-SLR</title>\
         </head><body style=\"font-family:sans-serif;margin:3rem\"><p>{}</p></body></html>",
        message.replace('<', "&lt;")
    );
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = socket.write_all(response.as_bytes()).await;
    let _ = socket.shutdown().await;
}

/// `n` v4 uuids (system CSPRNG) in hexadecimal: 122 random bits each.
fn random_token(n: usize) -> String {
    (0..n)
        .map(|_| uuid::Uuid::new_v4().simple().to_string())
        .collect()
}

fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let chars = chunk.len() + 1;
        for i in 0..chars {
            out.push(char::from(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize]));
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_rfc7636() {
        // Example from appendix B of RFC 7636.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            base64url(&Sha256::digest(verifier.as_bytes())),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn server_urls() {
        assert_eq!(
            normalize_server_url(" http://localhost:8081/ ").unwrap(),
            "http://localhost:8081"
        );
        assert!(normalize_server_url("http://example.org").is_err());
        assert!(normalize_server_url("https://example.org/alr").is_ok());
        assert!(normalize_server_url("ftp://x").is_err());
    }

    #[tokio::test]
    async fn callback_returns_the_code() {
        let login = start_login("http://localhost:1").await.unwrap();
        let url = url::Url::parse(&login.authorize_url).unwrap();
        let get = |k: &str| {
            url.query_pairs()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.into_owned())
                .unwrap()
        };
        assert_eq!(get("code_challenge_method"), "S256");
        assert_eq!(get("client_id"), OAUTH_CLIENT_ID);
        let redirect = get("redirect_uri");
        let state = get("state");
        let target = format!("{redirect}?code=abc&state={state}");
        let browser = tokio::spawn(async move {
            let addr = target.trim_start_matches("http://");
            let (host, path) = addr.split_once('/').unwrap();
            let mut s = tokio::net::TcpStream::connect(host).await.unwrap();
            // First an arbitrary request (the browser asks for the favicon).
            s.write_all(b"GET /favicon.ico HTTP/1.1\r\n\r\n")
                .await
                .unwrap();
            let mut sink = Vec::new();
            let _ = s.read_to_end(&mut sink).await;
            let mut s = tokio::net::TcpStream::connect(host).await.unwrap();
            s.write_all(format!("GET /{path} HTTP/1.1\r\nHost: x\r\n\r\n").as_bytes())
                .await
                .unwrap();
            let mut reply = String::new();
            s.read_to_string(&mut reply).await.unwrap();
            reply
        });
        let code = login.wait_code().await.unwrap();
        assert_eq!(code, "abc");
        assert!(browser.await.unwrap().starts_with("HTTP/1.1 200"));
    }
}
