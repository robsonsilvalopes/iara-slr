//! Reading of each API's responses, without network. Each function returns the total reported by
//! the API and the results of the page, still without the normalization of
//! [`SearchItem::normalized`].

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::SearchItem;

static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("regex"));
static FOUR_DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]{4}").expect("regex"));

/// Value at the path; `null` and absent count as nothing (PHP's `??`).
fn at<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter()
        .try_fold(v, |cur, key| cur.get(key))
        .filter(|v| !v.is_null())
}

/// Text at the path; numbers become text, as in PHP.
fn text(v: &Value, path: &[&str]) -> Option<String> {
    match at(v, path)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(true) => Some("1".into()),
        _ => None,
    }
}

/// PHP's `(int)`: a number, or the digits at the start of the text.
fn int(v: &Value, path: &[&str]) -> Option<i64> {
    match at(v, path)? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => Some(leading_int(s)),
        _ => None,
    }
}

fn leading_int(s: &str) -> i64 {
    let s = s.trim_start();
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, s.strip_prefix('+').unwrap_or(s)),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    digits[..end].parse::<i64>().map(|n| sign * n).unwrap_or(0)
}

fn array<'a>(v: &'a Value, path: &[&str]) -> &'a [Value] {
    at(v, path)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// PHP's `array_filter` over texts: removes empty ones and "0".
fn truthy(s: &str) -> bool {
    !s.is_empty() && s != "0"
}

/// `array_unique`: keeps the first occurrence.
fn unique(items: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    items
        .into_iter()
        .filter(|s| seen.insert(s.clone()))
        .collect()
}

fn join(items: Vec<String>) -> Option<String> {
    Some(items.join("; "))
}

// ---------------------------------------------------------------- IEEE Xplore

pub fn ieee(data: &Value) -> (u64, Vec<SearchItem>) {
    let items = array(data, &["articles"])
        .iter()
        .map(|a| {
            let terms: Vec<String> = array(a, &["index_terms", "author_terms", "terms"])
                .iter()
                .chain(array(a, &["index_terms", "ieee_terms", "terms"]))
                .filter_map(|t| text(t, &[]))
                .collect();
            let authors: Vec<String> = array(a, &["authors", "authors"])
                .iter()
                .filter_map(|x| text(x, &["full_name"]))
                .collect();
            let link = text(a, &["html_url"]).or_else(|| {
                text(a, &["article_number"])
                    .filter(|n| truthy(n))
                    .map(|n| format!("https://ieeexplore.ieee.org/document/{n}"))
            });
            SearchItem {
                name: text(a, &["title"]),
                authors: join(authors),
                year: int(a, &["publication_year"]),
                doi: text(a, &["doi"]),
                keywords: join(unique(terms)),
                abstract_text: text(a, &["abstract"]),
                link,
                journal_conference: text(a, &["publication_title"]),
                document_type: text(a, &["content_type"]),
            }
        })
        .collect();
    (total(data, &["total_records"]), items)
}

fn total(data: &Value, path: &[&str]) -> u64 {
    int(data, path).unwrap_or(0).max(0) as u64
}

// ---------------------------------------------------------------- Scopus

pub fn scopus(data: &Value) -> (u64, Vec<SearchItem>) {
    let results = at(data, &["search-results"]).unwrap_or(&Value::Null);
    let items = array(results, &["entry"])
        .iter()
        // "Result set was empty" comes as an entry with `error`.
        .filter(|e| e.get("error").is_none())
        .map(|e| {
            let authors: Vec<String> = array(e, &["author"])
                .iter()
                .filter_map(|a| text(a, &["authname"]))
                .filter(|s| truthy(s))
                .collect();
            let authors = if authors.is_empty() {
                text(e, &["dc:creator"])
            } else {
                join(unique(authors))
            };
            let link = array(e, &["link"])
                .iter()
                .filter(|l| text(l, &["@ref"]).as_deref() == Some("scopus"))
                .filter_map(|l| text(l, &["@href"]))
                .next_back();
            SearchItem {
                name: text(e, &["dc:title"]),
                authors,
                year: text(e, &["prism:coverDate"])
                    .map(|d| leading_int(&d.chars().take(4).collect::<String>())),
                doi: text(e, &["prism:doi"]),
                keywords: text(e, &["authkeywords"]).map(|k| {
                    k.split('|')
                        .map(|p| p.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B']))
                        .collect::<Vec<_>>()
                        .join("; ")
                }),
                abstract_text: text(e, &["dc:description"]),
                link,
                journal_conference: text(e, &["prism:publicationName"]),
                document_type: text(e, &["subtypeDescription"]),
            }
        })
        .collect();
    (total(results, &["opensearch:totalResults"]), items)
}

// ---------------------------------------------------------------- OpenAlex

pub fn openalex(data: &Value) -> (u64, Vec<SearchItem>) {
    let items = array(data, &["results"])
        .iter()
        .map(|w| {
            let authors: Vec<String> = array(w, &["authorships"])
                .iter()
                .filter_map(|a| text(a, &["author", "display_name"]))
                .filter(|s| truthy(s))
                .collect();
            let keywords: Vec<String> = array(w, &["keywords"])
                .iter()
                .filter_map(|k| text(k, &["display_name"]))
                .filter(|s| truthy(s))
                .collect();
            SearchItem {
                name: text(w, &["title"]).or_else(|| text(w, &["display_name"])),
                authors: join(authors),
                year: int(w, &["publication_year"]),
                doi: text(w, &["doi"]),
                keywords: join(keywords),
                abstract_text: at(w, &["abstract_inverted_index"]).and_then(inverted_index),
                link: text(w, &["primary_location", "landing_page_url"])
                    .or_else(|| text(w, &["doi"]))
                    .or_else(|| text(w, &["id"])),
                journal_conference: text(w, &["primary_location", "source", "display_name"]),
                document_type: text(w, &["type"]),
            }
        })
        .collect();
    (total(data, &["meta", "count"]), items)
}

/// OpenAlex sends the abstract as `{word: [positions]}`.
fn inverted_index(index: &Value) -> Option<String> {
    let map = index.as_object().filter(|m| !m.is_empty())?;
    let mut words = BTreeMap::new();
    for (word, positions) in map {
        for p in positions.as_array().map(Vec::as_slice).unwrap_or_default() {
            if let Some(p) = p.as_u64() {
                words.insert(p, word.as_str());
            }
        }
    }
    Some(words.into_values().collect::<Vec<_>>().join(" "))
}

// ---------------------------------------------------------------- PubMed

/// Response of `esearch`: total, PMIDs of the page, and the syntax error, if any.
pub struct PubmedIds {
    pub count: u64,
    pub ids: Vec<String>,
    pub error: Option<String>,
}

pub fn pubmed_search(data: &Value) -> PubmedIds {
    let result = at(data, &["esearchresult"]).unwrap_or(&Value::Null);
    PubmedIds {
        count: total(result, &["count"]),
        ids: array(result, &["idlist"])
            .iter()
            .filter_map(|v| text(v, &[]))
            .collect(),
        error: text(result, &["ERROR"]).filter(|e| !e.is_empty()),
    }
}

/// Every node the path reaches from `node` (an XPath with names only).
fn find<'a, 'i>(node: roxmltree::Node<'a, 'i>, path: &str) -> Vec<roxmltree::Node<'a, 'i>> {
    path.split('/').fold(vec![node], |nodes, name| {
        nodes
            .into_iter()
            .flat_map(|n| n.children().filter(move |c| c.has_tag_name(name)))
            .collect()
    })
}

/// The DOM's `textContent`: the text of all descendants.
fn deep_text(node: roxmltree::Node) -> String {
    node.descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect()
}

fn collapsed(node: roxmltree::Node) -> String {
    SPACES.replace_all(&deep_text(node), " ").trim().to_string()
}

/// Text of the first node of the path, with the spaces collapsed.
fn first_text(node: roxmltree::Node, path: &str) -> Option<String> {
    find(node, path).first().map(|n| collapsed(*n))
}

/// Reads the XML of `efetch`. `None` when the XML is unreadable.
pub fn pubmed_articles(xml: &str) -> Option<Vec<SearchItem>> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let doc = roxmltree::Document::parse_with_options(xml, options).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name("PubmedArticleSet") {
        return Some(Vec::new());
    }
    let items = find(root, "PubmedArticle")
        .into_iter()
        .map(|article| {
            let authors: Vec<String> = find(article, "MedlineCitation/Article/AuthorList/Author")
                .into_iter()
                .filter_map(|author| {
                    let name = first_text(author, "CollectiveName").unwrap_or_else(|| {
                        let last = first_text(author, "LastName").unwrap_or_default();
                        let fore = first_text(author, "ForeName")
                            .or_else(|| first_text(author, "Initials"))
                            .unwrap_or_default();
                        format!("{last}, {fore}")
                            .trim_matches([',', ' '])
                            .to_string()
                    });
                    truthy(&name).then_some(name)
                })
                .collect();

            let abstract_parts: Vec<String> =
                find(article, "MedlineCitation/Article/Abstract/AbstractText")
                    .into_iter()
                    .map(|part| {
                        let label = part.attribute("Label").unwrap_or_default();
                        let body = collapsed(part);
                        if label.is_empty() {
                            body
                        } else {
                            format!("{label}: {body}")
                        }
                    })
                    .collect();

            let keywords: Vec<String> = find(article, "MedlineCitation/KeywordList/Keyword")
                .into_iter()
                .map(|k| deep_text(k).trim().to_string())
                .collect();

            let year = first_text(
                article,
                "MedlineCitation/Article/Journal/JournalIssue/PubDate/Year",
            )
            .or_else(|| {
                first_text(
                    article,
                    "MedlineCitation/Article/Journal/JournalIssue/PubDate/MedlineDate",
                )
            })
            .and_then(|y| FOUR_DIGITS.find(&y).and_then(|m| m.as_str().parse().ok()));

            let doi = find(article, "PubmedData/ArticleIdList/ArticleId")
                .into_iter()
                .find(|n| n.attribute("IdType") == Some("doi"))
                .map(collapsed);

            let pmid = first_text(article, "MedlineCitation/PMID").filter(|p| truthy(p));

            SearchItem {
                name: first_text(article, "MedlineCitation/Article/ArticleTitle"),
                authors: join(authors),
                year,
                doi,
                keywords: join(keywords),
                abstract_text: Some(abstract_parts.join("\n")),
                link: pmid.map(|p| format!("https://pubmed.ncbi.nlm.nih.gov/{p}/")),
                journal_conference: first_text(article, "MedlineCitation/Article/Journal/Title"),
                document_type: find(
                    article,
                    "MedlineCitation/Article/PublicationTypeList/PublicationType",
                )
                .first()
                .map(|t| deep_text(*t).trim().to_string()),
            }
        })
        .collect();
    Some(items)
}

/// Error text sent by the API itself, if any (the web's `errorMessage`).
pub fn api_error_message(body: &str) -> Option<String> {
    let json: Value = serde_json::from_str(body).ok()?;
    let candidates = [
        text(&json, &["service-error", "status", "statusText"]),
        text(&json, &["error", "message"]),
        text(&json, &["error"]),
        text(&json, &["message"]),
    ];
    candidates.into_iter().flatten().find(|m| !m.is_empty())
}
