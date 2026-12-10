//! Busca de PDFs de acesso aberto contra um servidor local que faz o papel das APIs.

#![allow(clippy::unwrap_used)]

use alr_sources::{NotFound, OaCredentials, OaEndpoints, OaOutcome, OpenAccessClient};
use serde_json::json;
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const PDF: &[u8] = b"%PDF-1.7\n1 0 obj\n<<>>\nendobj\n%%EOF";

fn client(server: &MockServer) -> OpenAccessClient {
    let base = server.uri();
    OpenAccessClient::with_endpoints(OaEndpoints {
        openalex: format!("{base}/openalex"),
        unpaywall: format!("{base}/unpaywall"),
        crossref: format!("{base}/crossref"),
        core: format!("{base}/core"),
        doi: format!("{base}/doi"),
    })
    .unwrap()
}

async fn json_at(server: &MockServer, at: &str, body: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

#[tokio::test]
async fn follows_the_landing_page_when_indexed_links_are_blocked() {
    let server = MockServer::start().await;
    let base = server.uri();
    json_at(
        &server,
        "/crossref/works/10.1234/abc",
        json!({"message": {"type": "journal-article", "link": []}}),
    )
    .await;
    json_at(
        &server,
        "/openalex/works/doi:10.1234/abc",
        json!({
            "type": "article",
            "open_access": {"is_oa": true},
            "best_oa_location": {"version": "publishedVersion", "pdf_url": format!("{base}/blocked.pdf")}
        }),
    )
    .await;
    // O editor responde com uma página de login no lugar do PDF.
    Mock::given(method("GET"))
        .and(path("/blocked.pdf"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>login</html>"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/doi/10.1234/abc"))
        .respond_with(ResponseTemplate::new(200).set_body_string(format!(
            r#"<meta name="citation_pdf_url" content="{base}/real.pdf">"#
        )))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/real.pdf"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PDF))
        .mount(&server)
        .await;

    let outcome = client(&server)
        .fetch(
            Some("https://doi.org/10.1234/abc"),
            &OaCredentials::default(),
        )
        .await;
    let OaOutcome::Found(pdf) = outcome else {
        panic!("esperava o PDF: {outcome:?}");
    };
    assert_eq!(pdf.bytes, PDF);
    assert_eq!(pdf.via, "DOI page");
    assert_eq!(pdf.url, format!("{base}/real.pdf"));
    assert_eq!(pdf.tried, 2);
}

#[tokio::test]
async fn grey_literature_is_never_downloaded() {
    let server = MockServer::start().await;
    json_at(
        &server,
        "/crossref/works/10.5555/thesis",
        json!({"message": {"type": "dissertation"}}),
    )
    .await;
    // Mesmo com o OpenAlex dizendo que está aberto.
    json_at(
        &server,
        "/openalex/works/doi:10.5555/thesis",
        json!({"type": "article", "open_access": {"is_oa": true},
               "best_oa_location": {"version": "publishedVersion", "pdf_url": "https://x/y.pdf"}}),
    )
    .await;
    let outcome = client(&server)
        .fetch(Some("10.5555/thesis"), &OaCredentials::default())
        .await;
    assert_eq!(
        outcome,
        OaOutcome::Missing {
            reason: NotFound::NotOpenAccess,
            links: vec![]
        }
    );
}

#[tokio::test]
async fn blocked_downloads_list_links_for_the_browser() {
    let server = MockServer::start().await;
    let base = server.uri();
    // Sem registro no Crossref (DOI da DataCite, por exemplo) e fechado no OpenAlex, mas aberto
    // no Unpaywall, que exige o e-mail.
    json_at(
        &server,
        "/openalex/works/doi:10.1234/xyz",
        json!({"type": "article", "open_access": {"is_oa": false}}),
    )
    .await;
    Mock::given(method("GET"))
        .and(path("/unpaywall/v2/10.1234/xyz"))
        .and(query_param("email", "pessoa@exemplo.org"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "genre": "journal-article",
            "best_oa_location": {"version": "acceptedVersion", "url_for_pdf": format!("{base}/repo.pdf")}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/core/v3/search/works"))
        .and(header("authorization", "Bearer chave"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": [
            {"doi": "10.1234/XYZ", "outputs": ["https://api.core.ac.uk/v3/outputs/99"]}
        ]})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&server)
        .await;

    let credentials = OaCredentials {
        email: Some("pessoa@exemplo.org".into()),
        core_key: Some("chave".into()),
    };
    let outcome = client(&server)
        .fetch(Some("10.1234/xyz"), &credentials)
        .await;
    let OaOutcome::Missing { reason, links } = outcome else {
        panic!("não devia achar");
    };
    assert_eq!(reason, NotFound::Blocked { tried: 3 });
    let urls: Vec<_> = links
        .iter()
        .map(|l| (l.via.as_str(), l.url.clone()))
        .collect();
    assert_eq!(
        urls,
        vec![
            ("Unpaywall", format!("{base}/repo.pdf")),
            ("CORE", format!("{base}/core/v3/outputs/99/download")),
            ("DOI page", format!("{base}/doi/10.1234/xyz")),
        ]
    );
}

#[tokio::test]
async fn invalid_doi_does_not_call_anything() {
    let server = MockServer::start().await;
    let outcome = client(&server)
        .fetch(Some("not a doi"), &OaCredentials::default())
        .await;
    assert_eq!(
        outcome,
        OaOutcome::Missing {
            reason: NotFound::InvalidDoi,
            links: vec![]
        }
    );
    assert!(server.received_requests().await.unwrap().is_empty());
}
