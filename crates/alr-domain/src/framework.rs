//! Frameworks de perguntas de pesquisa (PICO e variantes, PCC, SPIDER, PEO, personalizado),
//! o texto da variável `[[pico]]` e os rascunhos de string de busca.
//! Porta de `app/Services/QuestionFramework.php`: os textos que vão para prompts e strings
//! ficam em inglês, iguais aos da web.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::php;

pub struct FrameworkDef {
    pub key: &'static str,
    pub name: &'static str,
    pub typical_use: &'static str,
    /// (chave, nome) dos elementos; vazio no personalizado.
    pub elements: &'static [(&'static str, &'static str)],
    /// Elementos que entram na busca por padrão.
    pub searched_by_default: &'static [&'static str],
}

pub const FRAMEWORKS: &[FrameworkDef] = &[
    FrameworkDef {
        key: "pico",
        name: "PICO",
        typical_use: "Health, interventions",
        elements: &[
            ("P", "Population / Problem"),
            ("I", "Intervention"),
            ("C", "Comparison"),
            ("O", "Outcome"),
        ],
        searched_by_default: &["P", "I"],
    },
    FrameworkDef {
        key: "picos",
        name: "PICOS",
        typical_use: "Health, interventions with study design",
        elements: &[
            ("P", "Population / Problem"),
            ("I", "Intervention"),
            ("C", "Comparison"),
            ("O", "Outcome"),
            ("S", "Study design"),
        ],
        searched_by_default: &["P", "I"],
    },
    FrameworkDef {
        key: "picot",
        name: "PICOT",
        typical_use: "Health, interventions over time",
        elements: &[
            ("P", "Population / Problem"),
            ("I", "Intervention"),
            ("C", "Comparison"),
            ("O", "Outcome"),
            ("T", "Time"),
        ],
        searched_by_default: &["P", "I"],
    },
    FrameworkDef {
        key: "picoc",
        name: "PICOC",
        typical_use: "Software engineering (Kitchenham)",
        elements: &[
            ("P", "Population"),
            ("I", "Intervention"),
            ("C", "Comparison"),
            ("O", "Outcome"),
            ("Co", "Context"),
        ],
        searched_by_default: &["P", "I"],
    },
    FrameworkDef {
        key: "pcc",
        name: "PCC",
        typical_use: "Scoping reviews (JBI)",
        elements: &[("P", "Population"), ("C", "Concept"), ("Co", "Context")],
        searched_by_default: &["P", "C"],
    },
    FrameworkDef {
        key: "spider",
        name: "SPIDER",
        typical_use: "Qualitative and mixed-methods studies",
        elements: &[
            ("S", "Sample"),
            ("PI", "Phenomenon of Interest"),
            ("D", "Design"),
            ("E", "Evaluation"),
            ("R", "Research type"),
        ],
        searched_by_default: &["S", "PI"],
    },
    FrameworkDef {
        key: "peo",
        name: "PEO",
        typical_use: "Observational studies",
        elements: &[("P", "Population"), ("E", "Exposure"), ("O", "Outcome")],
        searched_by_default: &["P", "E"],
    },
    FrameworkDef {
        key: "custom",
        name: "Custom",
        typical_use: "Your own elements",
        elements: &[],
        searched_by_default: &[],
    },
];

pub const MAX_ELEMENTS: usize = 12;
pub const MAX_KEYWORDS: usize = 60;

pub fn definition(key: &str) -> Option<&'static FrameworkDef> {
    FRAMEWORKS.iter().find(|f| f.key == key)
}

/// Um elemento do framework, como guardado em `question_framework_elements` (mesmo JSON da web).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Element {
    pub key: String,
    pub label: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub not_applicable: bool,
    pub search: bool,
}

/// Definição para a interface: elementos com a marcação "usar na busca" padrão.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionView {
    pub key: &'static str,
    pub name: &'static str,
    pub typical_use: &'static str,
    pub elements: Vec<DefinitionElement>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DefinitionElement {
    pub key: &'static str,
    pub label: &'static str,
    pub search: bool,
}

pub fn definitions() -> Vec<DefinitionView> {
    FRAMEWORKS
        .iter()
        .map(|f| DefinitionView {
            key: f.key,
            name: f.name,
            typical_use: f.typical_use,
            elements: f
                .elements
                .iter()
                .map(|&(key, label)| DefinitionElement {
                    key,
                    label,
                    search: f.searched_by_default.contains(&key),
                })
                .collect(),
        })
        .collect()
}

/// Valida e normaliza os elementos vindos da tela ou de um arquivo importado
/// (`QuestionFramework::sanitize`).
pub fn sanitize(framework: &str, elements: &[Value]) -> Vec<Element> {
    let def = definition(framework);
    let mut clean: Vec<Element> = Vec::new();
    for element in elements {
        let Value::Object(e) = element else { continue };
        let mut key = php::truncate(&php::text(e.get("key")), 10);
        let mut label = php::truncate(&php::text(e.get("label")), 100);
        if framework != "custom" {
            let standard = def.and_then(|d| d.elements.iter().find(|(k, _)| *k == key));
            match standard {
                Some((_, std_label)) => label = (*std_label).to_string(),
                None => continue,
            }
        } else if label.is_empty() {
            continue;
        }
        if key.is_empty() {
            let letters: String = label
                .chars()
                .filter(|c| c.is_ascii_alphabetic())
                .take(3)
                .collect();
            key = if letters.is_empty() {
                format!("E{}", clean.len() + 1)
            } else {
                letters
            };
        }
        clean.push(Element {
            key,
            label,
            description: php::truncate(&php::text(e.get("description")), 5000),
            keywords: keywords(e.get("keywords")),
            not_applicable: php::truthy(e.get("not_applicable")),
            search: php::truthy(e.get("search")),
        });
        if clean.len() >= MAX_ELEMENTS {
            break;
        }
    }
    clean
}

/// Palavras-chave: uma lista, ou um texto com uma por linha ou separadas por `;` ou `,`.
/// Sem repetições (ignorando maiúsculas), até 60 de até 200 caracteres.
pub fn keywords(input: Option<&Value>) -> Vec<String> {
    let parts: Vec<String> = match input {
        Some(Value::Array(items)) => items.iter().filter_map(php::scalar_string).collect(),
        Some(v) => php::scalar_string(v)
            .map(|s| {
                s.split(['\r', '\n', ';', ','])
                    .filter(|p| !p.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let mut out: Vec<String> = Vec::new();
    for part in parts {
        let part = php::collapse_ws(&part);
        let part = part.trim_matches([' ', '\t', '"', '\'']);
        let lower = part.to_lowercase();
        if !part.is_empty() && !out.iter().any(|o| o.to_lowercase() == lower) {
            out.push(php::truncate(part, 200));
        }
    }
    out.truncate(MAX_KEYWORDS);
    out
}

/// O framework do projeto: chave, elementos e o intervalo de datas da busca.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFramework {
    pub framework: Option<String>,
    pub elements: Vec<Element>,
    pub date_limit: bool,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
}

impl ProjectFramework {
    pub fn name(&self) -> Option<&'static str> {
        self.framework
            .as_deref()
            .and_then(definition)
            .map(|d| d.name)
    }

    /// Elementos com conteúdo (descrição, palavras-chave ou "não se aplica").
    pub fn filled_elements(&self) -> Vec<&Element> {
        if self.name().is_none() {
            return Vec::new();
        }
        self.elements
            .iter()
            .filter(|e| {
                e.not_applicable || !php::trim(&e.description).is_empty() || !e.keywords.is_empty()
            })
            .collect()
    }

    /// Elementos sem descrição e sem "não se aplica" (a etapa ainda não está completa).
    pub fn pending_elements(&self) -> usize {
        self.elements
            .iter()
            .filter(|e| !e.not_applicable && php::trim(&e.description).is_empty())
            .count()
    }

    /// A variável `[[pico]]` dos templates.
    pub fn text(&self) -> String {
        let elements = self.filled_elements();
        let Some(name) = self.name() else {
            return String::new();
        };
        if elements.is_empty() {
            return String::new();
        }
        let mut lines = vec![format!("Research question framework ({name}):")];
        for e in elements {
            let mut line = format!("- {} ({}): ", e.label, e.key);
            if e.not_applicable {
                line.push_str("not applicable to this review.");
            } else {
                let description = php::trim(&e.description);
                if description.is_empty() {
                    line.push_str("(no description)");
                } else {
                    line.push_str(description.trim_end_matches('.'));
                    line.push('.');
                }
                if !e.keywords.is_empty() {
                    line.push_str(&format!(" Keywords: {}.", e.keywords.join("; ")));
                }
            }
            lines.push(line);
        }
        lines.join("\n")
    }

    /// O intervalo de datas, quando o projeto limita a busca e as duas datas são válidas.
    pub fn date_range(&self) -> Option<(NaiveDate, NaiveDate)> {
        if !self.date_limit {
            return None;
        }
        let from = parse_date(self.date_from.as_deref()?)?;
        let to = parse_date(self.date_to.as_deref()?)?;
        Some((from, to))
    }

    /// Rascunhos de string de busca, um por sintaxe.
    pub fn search_drafts(&self) -> SearchDrafts {
        let mut blocks: Vec<&[String]> = Vec::new();
        let mut used = Vec::new();
        let mut skipped = Vec::new();
        for e in &self.elements {
            if e.not_applicable || !e.search {
                continue;
            }
            if e.keywords.is_empty() {
                skipped.push(e.label.clone());
                continue;
            }
            blocks.push(&e.keywords);
            used.push(e.label.clone());
        }

        let range = self.date_range();
        let mut drafts = Vec::new();
        if !blocks.is_empty() {
            for syntax in Syntax::ALL {
                let mut text = draft(&blocks, syntax);
                let mut note = None;
                if let Some((from, to)) = range {
                    let (clause, n) = date_limit(syntax, from, to);
                    if let Some(clause) = clause {
                        text.push_str(" AND ");
                        text.push_str(&clause);
                    }
                    note = Some(n);
                }
                drafts.push(Draft {
                    syntax,
                    text,
                    date_note: note,
                });
            }
        }
        SearchDrafts {
            drafts,
            used,
            skipped,
            date_range: range.map(|(f, t)| DateRange {
                from: f.format("%Y-%m-%d").to_string(),
                to: t.format("%Y-%m-%d").to_string(),
            }),
        }
    }
}

/// O que a tela do framework envia ao salvar.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameworkInput {
    pub framework: Option<String>,
    #[serde(default)]
    pub elements: Vec<Value>,
    #[serde(default)]
    pub date_limit: bool,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FrameworkError {
    #[error("framework desconhecido")]
    UnknownFramework,
    #[error("o framework aceita no máximo 12 elementos")]
    TooManyElements,
    #[error("data inválida (use AAAA-MM-DD)")]
    InvalidDate,
    #[error("informe a data inicial do intervalo da busca")]
    DateFromRequired,
    #[error("informe a data final do intervalo da busca")]
    DateToRequired,
    #[error("a data final deve ser igual ou posterior à inicial")]
    DateOrder,
}

impl FrameworkInput {
    /// Valida como `QuestionFrameworkController::update`. As datas ficam guardadas mesmo com o
    /// limite desligado, para voltarem quando ele for religado.
    pub fn validated(self) -> Result<ProjectFramework, FrameworkError> {
        let framework = self
            .framework
            .map(|f| php::trim(&f).to_string())
            .filter(|f| !f.is_empty());
        if framework
            .as_deref()
            .is_some_and(|f| definition(f).is_none())
        {
            return Err(FrameworkError::UnknownFramework);
        }
        if self.elements.len() > MAX_ELEMENTS {
            return Err(FrameworkError::TooManyElements);
        }
        let date = |d: Option<String>| -> Result<Option<String>, FrameworkError> {
            match d
                .map(|s| php::trim(&s).to_string())
                .filter(|s| !s.is_empty())
            {
                None => Ok(None),
                Some(s) if parse_date(&s).is_some() => Ok(Some(s)),
                Some(_) => Err(FrameworkError::InvalidDate),
            }
        };
        let date_from = date(self.date_from)?;
        let date_to = date(self.date_to)?;
        if self.date_limit && date_from.is_none() {
            return Err(FrameworkError::DateFromRequired);
        }
        if self.date_limit && date_to.is_none() {
            return Err(FrameworkError::DateToRequired);
        }
        if let (Some(f), Some(t)) = (&date_from, &date_to) {
            if t < f {
                return Err(FrameworkError::DateOrder);
            }
        }
        let elements = match &framework {
            Some(f) => sanitize(f, &self.elements),
            None => Vec::new(),
        };
        Ok(ProjectFramework {
            framework,
            elements,
            date_limit: self.date_limit,
            date_from,
            date_to,
        })
    }
}

/// `YYYY-MM-DD` válido.
pub fn parse_date(s: &str) -> Option<NaiveDate> {
    let b = s.as_bytes();
    let shape = b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    if !shape {
        return None;
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Syntax {
    Generic,
    Scopus,
    Ieee,
    Pubmed,
    Openalex,
}

impl Syntax {
    pub const ALL: [Syntax; 5] = [
        Syntax::Generic,
        Syntax::Scopus,
        Syntax::Ieee,
        Syntax::Pubmed,
        Syntax::Openalex,
    ];

    /// Base de API correspondente (`search_strings.api_source`), se houver.
    pub fn api_source(self) -> Option<&'static str> {
        match self {
            Syntax::Generic => None,
            Syntax::Scopus => Some("scopus"),
            Syntax::Ieee => Some("ieee"),
            Syntax::Pubmed => Some("pubmed"),
            Syntax::Openalex => Some("openalex"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchDrafts {
    pub drafts: Vec<Draft>,
    /// Elementos cujas palavras-chave entraram.
    pub used: Vec<String>,
    /// Elementos marcados para a busca, mas sem palavras-chave.
    pub skipped: Vec<String>,
    pub date_range: Option<DateRange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub syntax: Syntax,
    pub text: String,
    pub date_note: Option<DateNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DateRange {
    pub from: String,
    pub to: String,
}

/// Como o intervalo de datas foi aplicado em cada sintaxe (a interface traduz).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DateNote {
    /// `PUBYEAR` na string; `whole_years` falso avisa que dia e mês não se aplicam.
    #[serde(rename_all = "camelCase")]
    ScopusYears {
        years: String,
        whole_years: bool,
    },
    PubmedRange,
    #[serde(rename_all = "camelCase")]
    IeeeFilter {
        years: String,
        whole_years: bool,
    },
    OpenalexFilter {
        from: String,
        to: String,
    },
    Generic {
        from: String,
        to: String,
    },
}

fn date_limit(syntax: Syntax, from: NaiveDate, to: NaiveDate) -> (Option<String>, DateNote) {
    let (fy, ty) = (from.year(), to.year());
    let years = if fy == ty {
        fy.to_string()
    } else {
        format!("{fy}–{ty}")
    };
    let whole_years = (from.month(), from.day()) == (1, 1) && (to.month(), to.day()) == (12, 31);
    let iso = |d: NaiveDate| d.format("%Y-%m-%d").to_string();
    match syntax {
        Syntax::Scopus => (
            Some(format!("PUBYEAR > {} AND PUBYEAR < {}", fy - 1, ty + 1)),
            DateNote::ScopusYears { years, whole_years },
        ),
        Syntax::Pubmed => (
            Some(format!(
                "(\"{}\"[dp] : \"{}\"[dp])",
                from.format("%Y/%m/%d"),
                to.format("%Y/%m/%d")
            )),
            DateNote::PubmedRange,
        ),
        Syntax::Ieee => (None, DateNote::IeeeFilter { years, whole_years }),
        Syntax::Openalex => (
            None,
            DateNote::OpenalexFilter {
                from: iso(from),
                to: iso(to),
            },
        ),
        Syntax::Generic => (
            None,
            DateNote::Generic {
                from: iso(from),
                to: iso(to),
            },
        ),
    }
}

/// Palavra-chave escrita entre parênteses: uma expressão booleana mantida como está.
pub fn is_expression(keyword: &str) -> bool {
    keyword.starts_with('(') && keyword.ends_with(')')
}

fn quote(term: &str) -> String {
    if term.contains(' ') || term.contains('-') {
        format!("\"{}\"", term.replace('"', ""))
    } else {
        term.to_string()
    }
}

/// PubMed marca cada termo, também dentro de expressões:
/// `("heart failure" OR HF)` vira `("heart failure"[tiab] OR HF[tiab])`.
/// Equivale a `preg_replace_callback('/"[^"]*"|[^\s()"]+/', ...)`.
fn tag_terms(expression: &str) -> String {
    let chars: Vec<char> = expression.chars().collect();
    let mut out = String::with_capacity(expression.len() + 16);
    let mut i = 0;
    let push_token = |out: &mut String, token: &str| {
        out.push_str(token);
        if !matches!(token.to_ascii_uppercase().as_str(), "AND" | "OR" | "NOT") {
            out.push_str("[tiab]");
        }
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            if let Some(end) = chars[i + 1..].iter().position(|&x| x == '"') {
                let token: String = chars[i..=i + 1 + end].iter().collect();
                push_token(&mut out, &token);
                i += end + 2;
            } else {
                out.push(c);
                i += 1;
            }
        } else if c.is_ascii_whitespace() || c == '(' || c == ')' || c == '\x0B' {
            out.push(c);
            i += 1;
        } else {
            let start = i;
            while i < chars.len()
                && !(chars[i].is_ascii_whitespace() || matches!(chars[i], '(' | ')' | '"' | '\x0B'))
            {
                i += 1;
            }
            let token: String = chars[start..i].iter().collect();
            push_token(&mut out, &token);
        }
    }
    out
}

fn draft(blocks: &[&[String]], syntax: Syntax) -> String {
    let term = |t: &String| -> String {
        if is_expression(t) {
            if syntax == Syntax::Pubmed {
                tag_terms(t)
            } else {
                t.clone()
            }
        } else if syntax == Syntax::Pubmed {
            format!("{}[tiab]", quote(t))
        } else {
            quote(t)
        }
    };
    let parts: Vec<String> = blocks
        .iter()
        .map(|kw| format!("({})", kw.iter().map(term).collect::<Vec<_>>().join(" OR ")))
        .collect();
    let joined = parts.join(" AND ");
    match syntax {
        Syntax::Scopus => format!("TITLE-ABS-KEY({joined})"),
        _ => joined,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn framework_input_validation() {
        let input = |limit: bool, from: Option<&str>, to: Option<&str>| FrameworkInput {
            framework: Some("pico".into()),
            elements: vec![json!({"key": "P", "description": "Adults"})],
            date_limit: limit,
            date_from: from.map(str::to_string),
            date_to: to.map(str::to_string),
        };
        let ok = input(false, Some("2020-01-01"), None)
            .validated()
            .expect("válido");
        assert_eq!(
            ok.date_from.as_deref(),
            Some("2020-01-01"),
            "datas ficam guardadas"
        );
        assert_eq!(ok.elements[0].label, "Population / Problem");
        assert_eq!(
            input(true, Some("2020-01-01"), None).validated(),
            Err(FrameworkError::DateToRequired)
        );
        assert_eq!(
            input(false, Some("2021-01-01"), Some("2020-01-01")).validated(),
            Err(FrameworkError::DateOrder)
        );
        assert_eq!(
            input(false, Some("2021-13-01"), None).validated(),
            Err(FrameworkError::InvalidDate)
        );
        let none = FrameworkInput {
            framework: Some(" ".into()),
            ..input(false, None, None)
        }
        .validated()
        .expect("sem framework");
        assert!(none.framework.is_none() && none.elements.is_empty());
        assert_eq!(
            FrameworkInput {
                framework: Some("xyz".into()),
                ..Default::default()
            }
            .validated(),
            Err(FrameworkError::UnknownFramework)
        );
    }

    fn element(key: &str, keywords: &[&str], search: bool) -> Element {
        Element {
            key: key.into(),
            label: key.into(),
            description: String::new(),
            keywords: keywords.iter().map(|s| s.to_string()).collect(),
            not_applicable: false,
            search,
        }
    }

    fn picoc() -> ProjectFramework {
        ProjectFramework {
            framework: Some("picoc".into()),
            elements: vec![
                element("P", &["software testing", "test-case generation"], true),
                element("I", &["LLM", "(GPT* OR \"large language model\")"], true),
                element("O", &["coverage"], false),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn sanitize_standard_framework_uses_standard_labels_and_drops_unknown_keys() {
        let input = vec![
            json!({"key": "P", "label": "anything", "description": " people ", "keywords": "a; b,\nA", "search": "1"}),
            json!({"key": "X", "label": "unknown"}),
            json!("not an object"),
        ];
        let out = sanitize("pico", &input);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].label, "Population / Problem");
        assert_eq!(out[0].description, "people");
        assert_eq!(out[0].keywords, vec!["a", "b"]);
        assert!(out[0].search);
        assert!(!out[0].not_applicable);
    }

    #[test]
    fn sanitize_custom_makes_keys_from_labels() {
        let input = vec![
            json!({"label": "Tools used"}),
            json!({"label": "123"}),
            json!({"key": "", "label": ""}),
        ];
        let out = sanitize("custom", &input);
        assert_eq!(
            out.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(),
            vec!["Too", "E2"]
        );
    }

    #[test]
    fn sanitize_limits_to_twelve_elements() {
        let input: Vec<_> = (0..20).map(|i| json!({"label": format!("E{i}")})).collect();
        assert_eq!(sanitize("custom", &input).len(), MAX_ELEMENTS);
    }

    #[test]
    fn keywords_trim_quotes_and_dedupe() {
        assert_eq!(
            keywords(Some(&json!(" \"large  language model\" ;'LLM'; llm "))),
            vec!["large language model", "LLM"]
        );
        assert_eq!(keywords(Some(&json!(["x", 2, ["no"]]))), vec!["x", "2"]);
    }

    #[test]
    fn pico_text_matches_web_format() {
        let mut fw = picoc();
        fw.elements[0].description = "Software testers.".into();
        fw.elements[2].not_applicable = true;
        assert_eq!(
            fw.text(),
            "Research question framework (PICOC):\n\
             - P (P): Software testers. Keywords: software testing; test-case generation.\n\
             - I (I): (no description) Keywords: LLM; (GPT* OR \"large language model\").\n\
             - O (O): not applicable to this review."
        );
        assert_eq!(ProjectFramework::default().text(), "");
    }

    #[test]
    fn drafts_in_every_syntax() {
        let d = picoc().search_drafts();
        let get = |s: Syntax| {
            d.drafts
                .iter()
                .find(|x| x.syntax == s)
                .map(|x| x.text.clone())
        };
        assert_eq!(
            get(Syntax::Generic).as_deref(),
            Some("(\"software testing\" OR \"test-case generation\") AND (LLM OR (GPT* OR \"large language model\"))")
        );
        assert_eq!(
            get(Syntax::Scopus).as_deref(),
            Some("TITLE-ABS-KEY((\"software testing\" OR \"test-case generation\") AND (LLM OR (GPT* OR \"large language model\")))")
        );
        assert_eq!(
            get(Syntax::Pubmed).as_deref(),
            Some("(\"software testing\"[tiab] OR \"test-case generation\"[tiab]) AND (LLM[tiab] OR (GPT*[tiab] OR \"large language model\"[tiab]))")
        );
        assert_eq!(d.used, vec!["P", "I"]);
        assert!(d.skipped.is_empty());
    }

    #[test]
    fn elements_marked_for_search_without_keywords_are_skipped() {
        let mut fw = picoc();
        fw.elements[1].keywords.clear();
        let d = fw.search_drafts();
        assert_eq!(d.used, vec!["P"]);
        assert_eq!(d.skipped, vec!["I"]);
        fw.elements[0].keywords.clear();
        assert!(fw.search_drafts().drafts.is_empty());
    }

    #[test]
    fn date_range_in_each_syntax() {
        let mut fw = picoc();
        fw.date_limit = true;
        fw.date_from = Some("2015-03-01".into());
        fw.date_to = Some("2025-12-31".into());
        let d = fw.search_drafts();
        let get = |s: Syntax| {
            d.drafts
                .iter()
                .find(|x| x.syntax == s)
                .cloned()
                .expect("rascunho")
        };
        assert!(get(Syntax::Scopus)
            .text
            .ends_with(" AND PUBYEAR > 2014 AND PUBYEAR < 2026"));
        assert_eq!(
            get(Syntax::Scopus).date_note,
            Some(DateNote::ScopusYears {
                years: "2015–2025".into(),
                whole_years: false
            })
        );
        assert!(get(Syntax::Pubmed)
            .text
            .ends_with(" AND (\"2015/03/01\"[dp] : \"2025/12/31\"[dp])"));
        assert!(!get(Syntax::Ieee).text.contains("2015"));
        assert_eq!(
            get(Syntax::Openalex).date_note,
            Some(DateNote::OpenalexFilter {
                from: "2015-03-01".into(),
                to: "2025-12-31".into()
            })
        );

        fw.date_to = None;
        assert!(fw.search_drafts().date_range.is_none());
    }

    #[test]
    fn tag_terms_handles_quotes_and_operators() {
        assert_eq!(
            tag_terms("(a OR \"b c\" not d)"),
            "(a[tiab] OR \"b c\"[tiab] not d[tiab])"
        );
        assert_eq!(tag_terms("(a \"open)"), "(a[tiab] \"open[tiab])");
    }

    #[test]
    fn date_validation() {
        assert!(parse_date("2024-02-29").is_some());
        assert!(parse_date("2023-02-29").is_none());
        assert!(parse_date("2024-2-1").is_none());
    }

    #[test]
    fn pending_elements_count() {
        let mut fw = picoc();
        assert_eq!(fw.pending_elements(), 3);
        fw.elements[0].description = "x".into();
        fw.elements[1].not_applicable = true;
        assert_eq!(fw.pending_elements(), 1);
    }
}
