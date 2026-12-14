//! Estudos do corpus: validação do cadastro, colunas de planilha, duplicados e bases, com as
//! regras do `StudyController` e do model `Study` da web.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::php;
use crate::planning::next_custom_id;

/// Prefixo dos códigos automáticos (S1, S2...).
pub const STUDY_PREFIX: &str = "S";

/// Próximo código livre: maior `S<n>` existente + 1 (`Study::generateNextCustomId`).
pub fn next_study_id<'a>(existing: impl IntoIterator<Item = &'a str>) -> String {
    next_custom_id(STUDY_PREFIX, existing, false)
}

/// Como o estudo entrou no projeto (`registration_method`).
pub mod method {
    pub const MANUAL: &str = "Manual";
    pub const SPREADSHEET: &str = "XLS/CSV";
    pub const API: &str = "API";

    /// Estudos vindos da busca numa base, como a web grava: "IEEE Xplore API".
    pub fn api(label: &str) -> String {
        format!("{label} API")
    }
}

/// Um estudo completo, para o formulário e o painel de detalhes.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Study {
    pub uuid: String,
    pub custom_id: String,
    pub name: String,
    pub year: Option<i64>,
    pub authors: Option<String>,
    pub document_type: Option<String>,
    pub journal_conference: Option<String>,
    pub tags: Option<String>,
    pub notes: Option<String>,
    pub doi: Option<String>,
    pub keywords: Option<String>,
    pub source: Option<String>,
    pub search_string_uuid: Option<String>,
    /// Base do estudo: a da string de busca vinculada ou, sem ela, o campo `source`.
    pub database: Option<String>,
    #[serde(rename = "abstract")]
    pub abstract_text: Option<String>,
    pub link: Option<String>,
    pub registration_method: Option<String>,
    pub duplicates_status: Option<bool>,
    pub initial_status: Option<bool>,
    pub final_status: Option<bool>,
    pub extraction_status: Option<bool>,
    pub pdf_path: Option<String>,
    pub md_path: Option<String>,
    /// Por que o PDF atual não virou Markdown (`noText`, `encrypted`, `unreadable`, `missing`).
    pub markdown_error: Option<String>,
    pub created_at: String,
}

/// Linha da tabela de estudos.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyRow {
    pub uuid: String,
    pub custom_id: String,
    pub name: String,
    pub year: Option<i64>,
    pub authors: Option<String>,
    pub doi: Option<String>,
    pub link: Option<String>,
    pub database: Option<String>,
    pub duplicates_status: Option<bool>,
    pub initial_status: Option<bool>,
    pub final_status: Option<bool>,
    pub has_pdf: bool,
    /// Compartilha título, DOI ou link com outro estudo (aviso da tela da web).
    pub duplicate: bool,
    /// Origem da decisão da seleção inicial (`human`, `ai`, `review`...).
    pub initial_origin: Option<String>,
    /// Está na amostra da calibração.
    pub in_sample: bool,
    /// As duas primeiras triagens humanas da amostra divergem neste estudo.
    pub divergent: bool,
    /// Decisão da triagem escolhida na consulta.
    pub screening_status: Option<bool>,
    /// A triagem escolhida já respondeu (decisão, resposta da IA ou erro).
    pub screening_answered: bool,
}

/// Dados do formulário de estudo e de uma linha de planilha.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StudyInput {
    pub custom_id: Option<String>,
    pub name: String,
    pub year: Option<i64>,
    pub authors: Option<String>,
    pub document_type: Option<String>,
    pub journal_conference: Option<String>,
    pub tags: Option<String>,
    pub notes: Option<String>,
    pub doi: Option<String>,
    pub keywords: Option<String>,
    pub source: Option<String>,
    #[serde(rename = "abstract")]
    pub abstract_text: Option<String>,
    pub link: Option<String>,
    pub duplicates_status: Option<bool>,
    pub initial_status: Option<bool>,
    pub final_status: Option<bool>,
    pub extraction_status: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StudyError {
    #[error("the title is required")]
    NameRequired,
    #[error("the title is longer than 255 characters")]
    NameTooLong,
    #[error("the code is longer than 30 characters")]
    CustomIdTooLong,
    #[error("o ano precisa estar entre 1900 e 2100")]
    InvalidYear,
    #[error("the DOI is longer than 255 characters")]
    DoiTooLong,
    #[error("the document type is longer than 255 characters")]
    DocumentTypeTooLong,
    #[error("the journal or venue is longer than 255 characters")]
    JournalTooLong,
    #[error("the link must be a full address (https://...)")]
    InvalidLink,
    #[error("the link is longer than 500 characters")]
    LinkTooLong,
}

/// `trim()` e texto vazio vira `None` (middlewares TrimStrings e ConvertEmptyStringsToNull).
fn opt(value: Option<String>) -> Option<String> {
    value
        .map(|v| php::trim(&v).to_string())
        .filter(|v| !v.is_empty())
}

fn too_long(value: &Option<String>, max: usize) -> bool {
    value.as_ref().is_some_and(|v| v.chars().count() > max)
}

/// Regra `url` do Laravel, simplificada: esquema, `://` e nada de espaços.
fn is_url(value: &str) -> bool {
    match value.split_once("://") {
        Some((scheme, rest)) => {
            !scheme.is_empty()
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && !rest.is_empty()
                && !rest.chars().any(char::is_whitespace)
        }
        None => false,
    }
}

impl StudyInput {
    /// Validação do formulário (`StudyController::store` e `update`).
    pub fn normalized(self) -> Result<Self, StudyError> {
        let s = StudyInput {
            custom_id: opt(self.custom_id),
            name: php::trim(&self.name).to_string(),
            year: self.year,
            authors: opt(self.authors),
            document_type: opt(self.document_type),
            journal_conference: opt(self.journal_conference),
            tags: opt(self.tags),
            notes: opt(self.notes),
            doi: opt(self.doi),
            keywords: opt(self.keywords),
            source: opt(self.source),
            abstract_text: opt(self.abstract_text),
            link: opt(self.link),
            ..self
        };
        if s.name.is_empty() {
            return Err(StudyError::NameRequired);
        }
        if s.name.chars().count() > 255 {
            return Err(StudyError::NameTooLong);
        }
        if too_long(&s.custom_id, 30) {
            return Err(StudyError::CustomIdTooLong);
        }
        if s.year.is_some_and(|y| !(1900..=2100).contains(&y)) {
            return Err(StudyError::InvalidYear);
        }
        if too_long(&s.doi, 255) {
            return Err(StudyError::DoiTooLong);
        }
        if too_long(&s.document_type, 255) {
            return Err(StudyError::DocumentTypeTooLong);
        }
        if too_long(&s.journal_conference, 255) {
            return Err(StudyError::JournalTooLong);
        }
        if let Some(link) = &s.link {
            if !is_url(link) {
                return Err(StudyError::InvalidLink);
            }
            if link.chars().count() > 500 {
                return Err(StudyError::LinkTooLong);
            }
        }
        Ok(s)
    }
}

// ------------------------------------------------------------------ planilhas

/// Campos que uma coluna de planilha pode preencher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Column {
    CustomId,
    Name,
    Doi,
    Keywords,
    Source,
    Abstract,
    Link,
    Year,
    Authors,
    DocumentType,
    JournalConference,
    Tags,
    Notes,
    DuplicatesStatus,
    InitialStatus,
    FinalStatus,
    ExtractionStatus,
}

/// Nomes de cabeçalho aceitos (`importExcel`), já em minúsculas.
fn column_for(header: &str) -> Option<Column> {
    use Column::*;
    Some(match header {
        "custom_id" | "custom id" | "customid" => CustomId,
        "name" | "nome" | "title" | "titulo" | "título" => Name,
        "doi" | "dois" => Doi,
        "keywords" | "keyword" | "palavras-chave" | "palavras chave" | "palavraschave" => Keywords,
        "source" | "fonte" | "origem" | "database" | "base de dados" => Source,
        "abstract" | "resumo" | "summary" | "resumen" => Abstract,
        "link" | "url" | "link_url" | "linkurl" | "hyperlink" => Link,
        "year" | "ano" | "year published" | "publication year" | "pub year" => Year,
        "authors" | "author" | "autores" | "autor" | "writer" | "writers" => Authors,
        "document type" | "document_type" | "documenttype" | "type" | "doc type"
        | "publication type" | "pub type" => DocumentType,
        "journal/conference" | "journal_conference" | "journalconference" | "journal"
        | "conference" | "venue" | "publication venue" => JournalConference,
        "tags" | "tag" | "etiquetas" | "etiqueta" => Tags,
        "notes" | "note" | "notas" | "nota" | "comments" | "comment" | "observations"
        | "observation" => Notes,
        "duplicates and exclusion criteria"
        | "duplicates_exclusion_criteria"
        | "duplicatesexclusioncriteria"
        | "duplicados e criterios de exclusao"
        | "status_duplicados_exclusao"
        | "duplicates exclusion" => DuplicatesStatus,
        "initial selection"
        | "initial_selection"
        | "initialselection"
        | "selecao inicial"
        | "status_selecao_inicial"
        | "initial" => InitialStatus,
        "final selection"
        | "final_selection"
        | "finalselection"
        | "selecao final"
        | "status_selecao_final"
        | "final" => FinalStatus,
        "extraction" | "extração" | "extraccao" | "status_extracao" | "extract" => {
            ExtractionStatus
        }
        _ => return None,
    })
}

/// Coluna de cada campo; com cabeçalhos repetidos vale o último, como na web.
pub fn map_columns(headers: &[String]) -> HashMap<Column, usize> {
    headers
        .iter()
        .enumerate()
        .filter_map(|(i, h)| column_for(&php::trim(h).to_ascii_lowercase()).map(|c| (c, i)))
        .collect()
}

/// Por que uma linha da planilha não entrou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RowIssue {
    NameRequired,
}

/// `empty()` do PHP para texto: vazio ou "0".
fn php_empty(s: &str) -> bool {
    s.is_empty() || s == "0"
}

fn status(value: &str) -> Option<bool> {
    match php::trim(value).to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "sim" | "y" => Some(true),
        "0" | "false" | "no" | "não" | "nao" | "n" => Some(false),
        _ => None,
    }
}

/// Lê uma linha de dados. `Ok(None)`: linha vazia, ignorada sem erro.
pub fn sheet_row(
    columns: &HashMap<Column, usize>,
    row: &[String],
) -> Result<Option<StudyInput>, RowIssue> {
    if row.iter().all(|c| php_empty(c)) {
        return Ok(None);
    }
    let cell = |c: Column| -> Option<&str> {
        columns
            .get(&c)
            .and_then(|&i| row.get(i))
            .map(|v| php::trim(v))
    };
    let text = |c: Column| cell(c).filter(|v| !php_empty(v)).map(str::to_string);
    let limited = |c: Column, n: usize| text(c).map(|v| php::truncate(&v, n));

    let name = cell(Column::Name).unwrap_or("");
    if php_empty(name) {
        return Err(RowIssue::NameRequired);
    }
    let year = text(Column::Year)
        .and_then(|y| y.parse::<f64>().ok())
        .filter(|y| y.is_finite())
        .map(|y| y.trunc() as i64)
        .filter(|y| (1900..=2100).contains(y));
    // Como na web, "0" é `empty()` e não conta como "não".
    let flag = |c: Column| text(c).as_deref().and_then(status);

    Ok(Some(StudyInput {
        custom_id: limited(Column::CustomId, 30),
        name: php::truncate(name, 255),
        year,
        authors: text(Column::Authors),
        document_type: limited(Column::DocumentType, 255),
        journal_conference: limited(Column::JournalConference, 255),
        tags: text(Column::Tags),
        notes: text(Column::Notes),
        doi: text(Column::Doi),
        keywords: text(Column::Keywords),
        source: None,
        abstract_text: text(Column::Abstract),
        link: text(Column::Link),
        duplicates_status: flag(Column::DuplicatesStatus),
        initial_status: flag(Column::InitialStatus),
        final_status: flag(Column::FinalStatus),
        extraction_status: flag(Column::ExtractionStatus),
    }))
}

// ------------------------------------------------------------------ duplicados

/// Campos que identificam um mesmo trabalho.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DupFields {
    pub name: Option<String>,
    pub doi: Option<String>,
    pub link: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchField {
    Title,
    Link,
    Doi,
}

fn php_key(v: &Option<String>) -> Option<String> {
    v.as_deref()
        .filter(|s| !php_empty(s))
        .map(|s| php::trim(&s.to_ascii_lowercase()).to_string())
        .filter(|s| !s.is_empty())
}

/// "Remover duplicados" (`deleteDuplicates`): na ordem dada (a de criação), cada estudo cujo
/// título, DOI ou link já apareceu é duplicado; o primeiro fica. Um estudo duplicado pelo
/// título não registra o seu DOI nem o link, como na web.
pub fn auto_duplicates(studies: &[DupFields]) -> Vec<bool> {
    let mut names = HashSet::new();
    let mut dois = HashSet::new();
    let mut links = HashSet::new();
    studies
        .iter()
        .map(|s| {
            let mut duplicate = false;
            for (key, seen) in [
                (php_key(&s.name), &mut names),
                (php_key(&s.doi), &mut dois),
                (php_key(&s.link), &mut links),
            ] {
                if duplicate {
                    break;
                }
                if let Some(key) = key {
                    if !seen.insert(key) {
                        duplicate = true;
                    }
                }
            }
            duplicate
        })
        .collect()
}

/// Chave do aviso de duplicado da tela (`trim().toLowerCase()` do JavaScript).
fn js_key(v: &Option<String>) -> Option<String> {
    v.as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
}

/// Quais estudos compartilham título, link ou DOI com algum outro.
pub fn flag_duplicates(studies: &[DupFields]) -> Vec<bool> {
    let mut flagged = vec![false; studies.len()];
    let fields: [fn(&DupFields) -> &Option<String>; 3] = [|s| &s.name, |s| &s.link, |s| &s.doi];
    for get in fields {
        let mut first: HashMap<String, usize> = HashMap::new();
        for (i, s) in studies.iter().enumerate() {
            if let Some(key) = js_key(get(s)) {
                match first.get(&key) {
                    Some(&j) => {
                        flagged[i] = true;
                        flagged[j] = true;
                    }
                    None => {
                        first.insert(key, i);
                    }
                }
            }
        }
    }
    flagged
}

/// Campos em que `other` repete `study` (detalhes do aviso de duplicado).
pub fn matching_fields(study: &DupFields, other: &DupFields) -> Vec<MatchField> {
    let same = |a: &Option<String>, b: &Option<String>| match (js_key(a), js_key(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    };
    let mut out = Vec::new();
    if same(&study.name, &other.name) {
        out.push(MatchField::Title);
    }
    if same(&study.link, &other.link) {
        out.push(MatchField::Link);
    }
    if same(&study.doi, &other.doi) {
        out.push(MatchField::Doi);
    }
    out
}

/// DOI usado para achar o registro mantido de um duplicado excluído (`keptDuplicate`):
/// `None` quando vazio ou "n/a", e aí vale o título.
pub fn kept_duplicate_doi(doi: Option<&str>) -> Option<String> {
    let doi = php::trim(doi.unwrap_or(""));
    match doi.to_ascii_lowercase().as_str() {
        "" | "n/a" => None,
        _ => Some(doi.to_string()),
    }
}

// ------------------------------------------------------------------ bases

/// Bases para o filtro da tabela (`Project::studyDatabases`): as das strings de busca e as
/// fontes livres de estudos sem string, sem repetir (ignorando maiúsculas), em ordem alfabética.
pub fn study_databases(
    search_strings: impl IntoIterator<Item = String>,
    free_sources: impl IntoIterator<Item = String>,
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut names: Vec<String> = search_strings
        .into_iter()
        .chain(free_sources)
        .map(|n| php::trim(&n).to_string())
        .filter(|n| !n.is_empty() && seen.insert(n.to_lowercase()))
        .collect();
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names
}

/// Chave de título da busca nas bases (o `titleKey` da web): ASCII, minúsculas, só letras
/// e números.
pub fn title_key(title: &str) -> String {
    deunicode::deunicode(title)
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

static DOI_PREFIX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?i)^(https?://(dx\.)?doi\.org/|doi:\s*)").expect("DOI prefix regex")
});
static BARE_DOI: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(r"^10\.\d{4,9}/\S+$").expect("DOI regex"));

/// O DOI puro ("10.xxxx/yyy") de um campo DOI, ou `None` quando o campo não tem um DOI
/// (`OpenAccessPdf::normalizeDoi` da web).
pub fn bare_doi(doi: Option<&str>) -> Option<String> {
    let doi = doi?.trim();
    let doi = DOI_PREFIX.replace(doi, "");
    BARE_DOI.is_match(&doi).then(|| doi.into_owned())
}

/// DOIs e títulos do projeto, para marcar os resultados de uma busca que já estão nele.
#[derive(Debug, Default)]
pub struct ProjectKeys {
    dois: HashSet<String>,
    titles: HashSet<String>,
}

impl ProjectKeys {
    /// `studies` traz (DOI, título) de cada estudo do projeto.
    pub fn new(studies: impl IntoIterator<Item = (Option<String>, Option<String>)>) -> Self {
        let mut keys = Self::default();
        for (doi, name) in studies {
            if let Some(doi) = doi.map(|d| php::trim(&d).to_ascii_lowercase()) {
                if !doi.is_empty() {
                    keys.dois.insert(doi);
                }
            }
            if let Some(key) = name.map(|n| title_key(&n)) {
                // Um título sem letras nem números não identifica nada.
                if !key.is_empty() {
                    keys.titles.insert(key);
                }
            }
        }
        keys
    }

    pub fn contains(&self, doi: Option<&str>, name: Option<&str>) -> bool {
        doi.is_some_and(|d| self.dois.contains(&d.to_ascii_lowercase()))
            || name.is_some_and(|n| self.titles.contains(&title_key(n)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_keys_match_doi_or_title() {
        let keys = ProjectKeys::new([
            (
                Some(" 10.1/ABC ".into()),
                Some("Avaliação de Código: um estudo".into()),
            ),
            (None, Some("???".into())),
        ]);
        assert!(keys.contains(Some("10.1/abc"), None));
        assert!(keys.contains(None, Some("avaliacao de codigo - um ESTUDO")));
        assert!(!keys.contains(Some("10.1/abd"), Some("Outro")));
        assert!(!keys.contains(None, Some("!!!")));
        assert_eq!(
            title_key("Über-Große Modelle (LLMs)"),
            "ubergrossemodellellms"
        );
    }

    fn dup(name: &str, doi: &str, link: &str) -> DupFields {
        let o = |s: &str| (!s.is_empty()).then(|| s.to_string());
        DupFields {
            name: o(name),
            doi: o(doi),
            link: o(link),
        }
    }

    #[test]
    fn next_id_skips_custom_codes() {
        assert_eq!(next_study_id(["S1", "S9", "X20", "s30", "S2a"]), "S10");
        assert_eq!(next_study_id([]), "S1");
    }

    #[test]
    fn form_validation() {
        let ok = StudyInput {
            name: "  Title ".into(),
            doi: Some("  ".into()),
            link: Some("https://example.org/a".into()),
            ..Default::default()
        }
        .normalized()
        .expect("válido");
        assert_eq!(ok.name, "Title");
        assert_eq!(ok.doi, None);

        let err = |input: StudyInput| input.normalized().expect_err("inválido");
        assert_eq!(err(StudyInput::default()), StudyError::NameRequired);
        assert_eq!(
            err(StudyInput {
                name: "t".into(),
                year: Some(1800),
                ..Default::default()
            }),
            StudyError::InvalidYear
        );
        assert_eq!(
            err(StudyInput {
                name: "t".into(),
                link: Some("www.example.org".into()),
                ..Default::default()
            }),
            StudyError::InvalidLink
        );
    }

    #[test]
    fn sheet_headers_and_rows() {
        let headers: Vec<String> = ["ID", " Title ", "Year", "DOI", "Initial", "Abstract"]
            .map(String::from)
            .to_vec();
        let columns = map_columns(&headers);
        assert_eq!(columns.get(&Column::Name), Some(&1));
        assert!(
            !columns.contains_key(&Column::CustomId),
            "\"id\" não é o código"
        );

        let row = |cells: [&str; 6]| cells.map(String::from).to_vec();
        let s = sheet_row(
            &columns,
            &row(["7", " A study ", "2020.0", "10.1/x", "Sim", ""]),
        )
        .expect("ok")
        .expect("linha");
        assert_eq!(s.name, "A study");
        assert_eq!(s.year, Some(2020));
        assert_eq!(s.initial_status, Some(true));
        assert_eq!(s.abstract_text, None);

        let s = sheet_row(&columns, &row(["", "B", "1850", "", "No", ""]))
            .expect("ok")
            .expect("linha");
        assert_eq!(s.year, None);
        assert_eq!(s.initial_status, Some(false));
        let s = sheet_row(&columns, &row(["", "B", "", "", "0", ""]))
            .expect("ok")
            .expect("linha");
        assert_eq!(s.initial_status, None, "\"0\" é vazio para o PHP");

        assert_eq!(
            sheet_row(&columns, &row(["", "", "", "", "0", ""])),
            Ok(None)
        );
        assert_eq!(
            sheet_row(&columns, &row(["1", "", "2020", "", "", ""])),
            Err(RowIssue::NameRequired)
        );
    }

    #[test]
    fn auto_duplicates_keep_the_first() {
        let studies = [
            dup("Same Title", "10.1/a", ""),
            dup("same title ", "10.1/b", ""),
            dup("Other", "10.1/B", ""),
            dup("Third", "", "http://x"),
            dup("Fourth", "", "HTTP://X"),
        ];
        assert_eq!(
            auto_duplicates(&studies),
            vec![false, true, false, false, true],
            "o DOI do segundo não conta porque ele já era duplicado pelo título"
        );
    }

    #[test]
    fn duplicate_flags_and_details() {
        let studies = [
            dup("A", "10.1/a", ""),
            dup("B", "10.1/A", ""),
            dup("C", "", ""),
        ];
        assert_eq!(flag_duplicates(&studies), vec![true, true, false]);
        assert_eq!(
            matching_fields(&studies[0], &studies[1]),
            vec![MatchField::Doi]
        );
    }

    #[test]
    fn databases_are_unique_and_sorted() {
        let list = study_databases(
            ["Scopus".to_string(), "IEEE Xplore".into()],
            ["scopus ".to_string(), "ACM".into(), " ".into()],
        );
        assert_eq!(list, vec!["ACM", "IEEE Xplore", "Scopus"]);
    }

    #[test]
    fn kept_duplicate_uses_title_without_doi() {
        assert_eq!(kept_duplicate_doi(Some(" N/A ")), None);
        assert_eq!(kept_duplicate_doi(Some("10.1/x")), Some("10.1/x".into()));
    }
}
