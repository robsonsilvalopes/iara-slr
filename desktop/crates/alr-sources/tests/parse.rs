//! Reading of recorded responses in the format of each API.

use alr_sources::parse;
use alr_sources::SearchItem;
use serde_json::Value;

fn json(name: &str) -> Value {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json")
}

fn normalized(items: Vec<SearchItem>) -> Vec<SearchItem> {
    items.into_iter().map(SearchItem::normalized).collect()
}

#[test]
fn ieee() {
    let (total, items) = parse::ieee(&json("ieee.json"));
    let items = normalized(items);
    assert_eq!(total, 1234);
    assert_eq!(items.len(), 2);
    let a = &items[0];
    assert_eq!(a.name.as_deref(), Some("LLM-based screening of studies"));
    assert_eq!(a.authors.as_deref(), Some("Ana Silva; Bruno Lima"));
    assert_eq!(a.year, Some(2024));
    assert_eq!(a.doi.as_deref(), Some("10.1109/EDUCON.2024.1"));
    // Author terms first, then IEEE's, without repeating.
    assert_eq!(
        a.keywords.as_deref(),
        Some("LLM; Education; Large language models")
    );
    assert_eq!(
        a.abstract_text.as_deref(),
        Some("We evaluate large language models & humans.")
    );
    assert_eq!(a.document_type.as_deref(), Some("Conferences"));
    let b = &items[1];
    assert_eq!(
        b.link.as_deref(),
        Some("https://ieeexplore.ieee.org/document/999")
    );
    assert_eq!(b.year, Some(2023));
    assert_eq!(b.authors, None);
    assert_eq!(b.keywords, None);
}

#[test]
fn scopus() {
    let (total, items) = parse::scopus(&json("scopus.json"));
    let items = normalized(items);
    assert_eq!(total, 57);
    let a = &items[0];
    assert_eq!(a.authors.as_deref(), Some("Souza B.; Lima C."));
    assert_eq!(a.year, Some(2023));
    assert_eq!(a.keywords.as_deref(), Some("feedback; LLM; chatbots"));
    assert_eq!(
        a.link.as_deref(),
        Some("https://www.scopus.com/inward/record.uri?eid=2-s2.0-1")
    );
    assert_eq!(
        a.journal_conference.as_deref(),
        Some("Computers & Education")
    );
    // STANDARD view: without an author list, dc:creator is used.
    assert_eq!(items[1].authors.as_deref(), Some("Only Creator"));
    assert_eq!(items[1].abstract_text, None);

    let (total, items) = parse::scopus(&json("scopus_empty.json"));
    assert_eq!((total, items.len()), (0, 0));
}

#[test]
fn openalex() {
    let (total, items) = parse::openalex(&json("openalex.json"));
    let items = normalized(items);
    assert_eq!(total, 4321);
    let a = &items[0];
    assert_eq!(a.name.as_deref(), Some("Screening with LLMs"));
    assert_eq!(a.authors.as_deref(), Some("Carla Dias"));
    assert_eq!(a.doi.as_deref(), Some("10.48550/arxiv.2401.1"));
    assert_eq!(
        a.abstract_text.as_deref(),
        Some("Large language models help.")
    );
    // Without a landing page, the link is the DOI.
    assert_eq!(
        a.link.as_deref(),
        Some("https://doi.org/10.48550/arxiv.2401.1")
    );
    assert_eq!(a.journal_conference.as_deref(), Some("arXiv"));
    let b = &items[1];
    assert_eq!(b.link.as_deref(), Some("https://example.org/w2"));
    assert_eq!(b.journal_conference, None);
    assert_eq!(b.abstract_text, None);
}

#[test]
fn pubmed() {
    let ids = parse::pubmed_search(&json("esearch.json"));
    assert_eq!(ids.count, 250);
    assert_eq!(ids.ids, ["38000001", "38000002"]);
    assert!(ids.error.is_none());
    let err = parse::pubmed_search(&json("esearch_error.json"));
    assert_eq!(err.error.as_deref(), Some("Invalid query syntax"));

    let xml = std::fs::read_to_string(format!(
        "{}/tests/fixtures/efetch.xml",
        env!("CARGO_MANIFEST_DIR")
    ))
    .expect("fixture");
    let items = normalized(parse::pubmed_articles(&xml).expect("xml"));
    assert_eq!(items.len(), 2);
    let a = &items[0];
    assert_eq!(
        a.name.as_deref(),
        Some("Large language models for title and abstract screening.")
    );
    assert_eq!(
        a.authors.as_deref(),
        Some("Oliveira, Maria; Santos, J; LLM Review Group")
    );
    assert_eq!(
        a.abstract_text.as_deref(),
        Some("BACKGROUND: Systematic reviews are slow.\nRESULTS: GPT-4 reached high recall.")
    );
    assert_eq!(a.keywords.as_deref(), Some("LLM; screening"));
    assert_eq!(a.year, Some(2024));
    assert_eq!(a.doi.as_deref(), Some("10.2196/12345"));
    assert_eq!(
        a.link.as_deref(),
        Some("https://pubmed.ncbi.nlm.nih.gov/38000001/")
    );
    assert_eq!(a.document_type.as_deref(), Some("Journal Article"));
    let b = &items[1];
    assert_eq!(b.year, Some(2019));
    assert_eq!(b.name.as_deref(), Some("No abstract here & there"));
    assert_eq!(b.abstract_text, None);
    assert_eq!(b.doi, None);

    assert!(parse::pubmed_articles("<not xml").is_none());
}

#[test]
fn api_error_messages() {
    assert_eq!(
        parse::api_error_message(
            r#"{"service-error":{"status":{"statusCode":"AUTHENTICATION_ERROR","statusText":"Invalid API Key"}}}"#
        )
        .as_deref(),
        Some("Invalid API Key")
    );
    assert_eq!(
        parse::api_error_message(r#"{"error":"Invalid query parameters"}"#).as_deref(),
        Some("Invalid query parameters")
    );
    assert_eq!(
        parse::api_error_message(r#"{"error":{"message":"m"}}"#).as_deref(),
        Some("m")
    );
    assert_eq!(parse::api_error_message("<html>502</html>"), None);
}
