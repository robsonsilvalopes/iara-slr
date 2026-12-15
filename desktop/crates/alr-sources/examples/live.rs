//! Manual test against the real APIs: `cargo run -p alr-sources --example live -- openalex "llm AND
//! screening"`.

use alr_domain::planning::ApiSource;
use alr_sources::{ApiKeys, SearchClient};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let source = args
        .next()
        .and_then(|s| ApiSource::parse(&s))
        .expect("base: ieee|scopus|openalex|pubmed");
    let query = args.next().expect("search string");
    let page: u32 = args.next().and_then(|p| p.parse().ok()).unwrap_or(1);
    let client = SearchClient::new().expect("cliente");
    match client
        .search(source, &query, page, &ApiKeys::default())
        .await
    {
        Ok(p) => {
            println!(
                "total={} page={} per_page={} has_more={} items={}",
                p.total,
                p.page,
                p.per_page,
                p.has_more,
                p.items.len()
            );
            for i in p.items.iter().take(3) {
                println!(
                    "- {:?} | {:?} | {:?} | {:?}",
                    i.name, i.year, i.doi, i.journal_conference
                );
                println!(
                    "  authors={:?}",
                    i.authors
                        .as_deref()
                        .map(|a| a.chars().take(80).collect::<String>())
                );
                println!(
                    "  abstract={:?}",
                    i.abstract_text
                        .as_deref()
                        .map(|a| a.chars().take(100).collect::<String>())
                );
            }
        }
        Err(e) => println!("error: {e}"),
    }
}
