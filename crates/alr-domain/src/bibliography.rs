//! Leitura de exportações BibTeX e RIS (Scopus, Web of Science, IEEE, ACM, PubMed...) em campos
//! de estudo, como `app/Services/BibliographyParser.php` da web.
//!
//! O PHP trabalha com bytes e expressões sem a flag `u`; por isso `\s`, `trim()` e `strtolower()`
//! aqui só tratam ASCII.

use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde::Serialize;

use crate::php;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BibFormat {
    Bibtex,
    Ris,
}

impl BibFormat {
    /// Valor de `registration_method` dos estudos importados.
    pub fn registration_method(self) -> &'static str {
        match self {
            BibFormat::Bibtex => "BibTeX",
            BibFormat::Ris => "RIS",
        }
    }
}

/// Um estudo lido do arquivo. Campos vazios ficam `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BibRecord {
    pub name: String,
    pub authors: Option<String>,
    pub year: Option<i64>,
    pub doi: Option<String>,
    pub keywords: Option<String>,
    pub abstract_text: Option<String>,
    pub link: Option<String>,
    pub journal_conference: Option<String>,
    pub document_type: Option<String>,
}

#[allow(clippy::unwrap_used)] // expressões fixas, testadas
fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

static RIS_DETECT: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^(?-u:\s)*TY(?-u:\s){1,2}-"));
static BIB_DETECT: LazyLock<Regex> = LazyLock::new(|| re(r"@(?-u:\s)*[a-zA-Z]+(?-u:\s)*[{(]"));
static RIS_LINE: LazyLock<Regex> =
    LazyLock::new(|| re(r"^([A-Z][A-Z0-9])(?-u:\s){1,2}-(?-u:\s)?(.*)$"));
static SEMICOLON: LazyLock<Regex> = LazyLock::new(|| re(r"(?-u:\s)*;(?-u:\s)*"));
static YEAR: LazyLock<Regex> = LazyLock::new(|| re(r"(1[89][0-9]{2}|20[0-9]{2}|2100)"));
static DOI_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)^(https?://(dx\.)?doi\.org/|doi:(?-u:\s)*)"));
static ENTRY_START: LazyLock<Regex> =
    LazyLock::new(|| re(r"^@(?-u:\s)*([a-zA-Z]+)(?-u:\s)*([{(])"));
static FIELD_NAME: LazyLock<Regex> =
    LazyLock::new(|| re(r"^[ \t\n\x0B\x0C\r,]*([a-zA-Z0-9_\-:.+]+)(?-u:\s)*=(?-u:\s)*"));
static BARE_VALUE: LazyLock<Regex> = LazyLock::new(|| re(r"^[^,#} \t\n\x0B\x0C\r]+"));
static HASH: LazyLock<Regex> = LazyLock::new(|| re(r"^(?-u:\s)*#(?-u:\s)*"));
static AND: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)(?-u:\s)+and(?-u:\s)+"));
static KEYWORD_SEP: LazyLock<Regex> = LazyLock::new(|| re(r"(?-u:\s)*[;,](?-u:\s)*"));
static ACCENT: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"\{?\\(?:(['`^~"])(?-u:\s)*\{?|([cv])(?:(?-u:\s)*\{|(?-u:\s)+))(?-u:\s)*(\\i|[a-zA-Z])(?-u:\s)*\}?\}?"#,
    )
});
static COMMAND: LazyLock<Regex> = LazyLock::new(|| re(r"\\[a-zA-Z]+(?-u:\s)*"));

/// Formato pelo conteúdo (para exportações `.txt`) ou, se não der, pela extensão.
pub fn detect_format(content: &str, extension: &str) -> Option<BibFormat> {
    if RIS_DETECT.is_match(content) {
        return Some(BibFormat::Ris);
    }
    if BIB_DETECT.is_match(content) {
        return Some(BibFormat::Bibtex);
    }
    match extension.to_ascii_lowercase().as_str() {
        "ris" => Some(BibFormat::Ris),
        "bib" | "bibtex" => Some(BibFormat::Bibtex),
        _ => None,
    }
}

/// Lê o conteúdo no formato dado. Referências sem título são ignoradas.
pub fn parse(content: &str, format: BibFormat) -> Vec<BibRecord> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let content = content.replace("\r\n", "\n").replace('\r', "\n");
    match format {
        BibFormat::Ris => parse_ris(&content),
        BibFormat::Bibtex => parse_bibtex(&content),
    }
}

// ---------------------------------------------------------------- RIS

type RisRecord = Vec<(String, Vec<String>)>;

fn ris_push(record: &mut RisRecord, tag: &str, value: String) {
    match record.iter_mut().find(|(t, _)| t == tag) {
        Some((_, values)) => values.push(value),
        None => record.push((tag.to_string(), vec![value])),
    }
}

fn parse_ris(content: &str) -> Vec<BibRecord> {
    let mut records: Vec<RisRecord> = Vec::new();
    let mut current: Option<RisRecord> = None;
    let mut last_tag: Option<String> = None;

    for line in content.split('\n') {
        if let Some(m) = RIS_LINE.captures(line) {
            let tag = &m[1];
            let value = php::trim(&m[2]).to_string();
            if tag == "TY" {
                current = Some(vec![("TY".into(), vec![value])]);
                last_tag = Some("TY".into());
                continue;
            }
            let Some(record) = current.as_mut() else {
                continue;
            };
            if tag == "ER" {
                if let Some(done) = current.take() {
                    records.push(done);
                }
                last_tag = None;
                continue;
            }
            ris_push(record, tag, value);
            last_tag = Some(tag.to_string());
        } else if let (Some(record), Some(tag)) = (current.as_mut(), last_tag.as_deref()) {
            // Linha de continuação (resumos longos quebrados por algumas bases).
            if !php::trim(line).is_empty() {
                if let Some(last) = record
                    .iter_mut()
                    .find(|(t, _)| t == tag)
                    .and_then(|(_, v)| v.last_mut())
                {
                    last.push(' ');
                    last.push_str(php::trim(line));
                }
            }
        }
    }
    if let Some(record) = current {
        records.push(record);
    }
    records.iter().filter_map(ris_to_study).collect()
}

fn ris_to_study(r: &RisRecord) -> Option<BibRecord> {
    let values = |tag: &str| {
        r.iter()
            .find(|(t, _)| t == tag)
            .map(|(_, v)| v.as_slice())
            .unwrap_or(&[])
    };
    let all = |tags: &[&str]| -> Vec<String> {
        tags.iter()
            .flat_map(|t| values(t).iter())
            .map(|v| php::trim(v))
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .collect()
    };
    let first = |tags: &[&str]| all(tags).into_iter().next();

    let title = first(&["TI", "T1", "CT", "BT"])?;

    let mut keywords: Vec<String> = Vec::new();
    for kw in all(&["KW", "DE"]) {
        for part in SEMICOLON.split(&kw) {
            if !part.is_empty() && !keywords.iter().any(|k| k == part) {
                keywords.push(part.to_string());
            }
        }
    }
    let authors = all(&["AU", "A1", "A2"]).join("; ");

    Some(study(BibRecord {
        name: title,
        authors: Some(authors),
        year: year(first(&["PY", "Y1", "DA", "Y2"]).as_deref()),
        doi: first(&["DO", "DI"]),
        keywords: Some(keywords.join("; ")),
        abstract_text: first(&["AB", "N2"]),
        link: first(&["UR", "L2", "L1"]),
        journal_conference: first(&["T2", "JO", "JF", "J2", "JA", "BT"]),
        document_type: first(&["TY"]).map(|t| ris_type(&t)),
    }))
}

fn ris_type(kind: &str) -> String {
    match kind.to_ascii_uppercase().as_str() {
        "JOUR" => "Journal Article",
        "JFULL" => "Journal",
        "CONF" | "CPAPER" => "Conference Paper",
        "BOOK" => "Book",
        "CHAP" => "Book Chapter",
        "THES" => "Thesis",
        "RPRT" => "Report",
        "GEN" => "Generic",
        "ELEC" => "Web Page",
        "MGZN" => "Magazine Article",
        "NEWS" => "Newspaper Article",
        "PAT" => "Patent",
        "STAND" => "Standard",
        "UNPB" => "Unpublished",
        _ => kind,
    }
    .to_string()
}

// ------------------------------------------------------------- BibTeX

/// `substr` do PHP com limites tolerantes, em bytes, voltando a texto.
fn slice(bytes: &[u8], start: usize, end: usize) -> String {
    let end = end.min(bytes.len());
    let start = start.min(end);
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

fn parse_bibtex(content: &str) -> Vec<BibRecord> {
    let bytes = content.as_bytes();
    let len = bytes.len();
    let mut studies = Vec::new();
    let mut pos = 0;

    while let Some(offset) = bytes
        .get(pos..)
        .and_then(|b| b.iter().position(|&c| c == b'@'))
    {
        let at = pos + offset;
        let Some(m) = content.get(at..).and_then(|s| ENTRY_START.captures(s)) else {
            pos = at + 1;
            continue;
        };
        let kind = m[1].to_ascii_lowercase();
        let open = m[2].as_bytes()[0];
        let close = if open == b'{' { b'}' } else { b')' };
        let body_start = at + m[0].len();

        // Delimitador de fechamento correspondente, respeitando chaves aninhadas.
        let mut depth = 1;
        let mut i = body_start;
        while i < len && depth > 0 {
            let ch = bytes[i];
            if ch == b'\\' {
                i += 2;
                continue;
            }
            if ch == open {
                depth += 1;
            } else if ch == close {
                depth -= 1;
            }
            i += 1;
        }
        let body = slice(bytes, body_start, i.saturating_sub(1));
        pos = i;

        if matches!(kind.as_str(), "comment" | "string" | "preamble") {
            continue;
        }
        if let Some(study) = bibtex_to_study(&kind, &bibtex_fields(&body)) {
            studies.push(study);
        }
    }
    studies
}

/// Lê `chave, campo = {valor}, campo = "valor", campo = 2020` em pares (campo, valor).
fn bibtex_fields(body: &str) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = Vec::new();
    let bytes = body.as_bytes();
    let len = bytes.len();

    let Some(comma) = body.find(',') else {
        return fields;
    };
    let mut i = comma + 1;

    while i < len {
        let Some(m) = body.get(i..).and_then(|s| FIELD_NAME.captures(s)) else {
            break;
        };
        let name = m[1].to_ascii_lowercase();
        i += m[0].len();

        let mut value = String::new();
        // Um valor pode ser várias partes unidas por "#".
        while i < len {
            let ch = bytes[i];
            if ch == b'{' {
                let mut depth = 1;
                i += 1;
                let start = i;
                while i < len && depth > 0 {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'{' {
                        depth += 1;
                    } else if bytes[i] == b'}' {
                        depth -= 1;
                    }
                    i += 1;
                }
                value.push_str(&slice(bytes, start, i.saturating_sub(1)));
            } else if ch == b'"' {
                i += 1;
                let start = i;
                let mut depth = 0;
                while i < len && !(bytes[i] == b'"' && depth == 0) {
                    if bytes[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == b'{' {
                        depth += 1;
                    } else if bytes[i] == b'}' {
                        depth -= 1;
                    }
                    i += 1;
                }
                value.push_str(&slice(bytes, start, i));
                i += 1;
            } else if let Some(bare) = body.get(i..).and_then(|s| BARE_VALUE.find(s)) {
                // Número ou macro @string (a macro fica como texto).
                value.push_str(bare.as_str());
                i += bare.len();
            }

            if let Some(hash) = body.get(i..).and_then(|s| HASH.find(s)) {
                i += hash.len();
                continue;
            }
            break;
        }

        let value = clean_latex(&value);
        match fields.iter_mut().find(|(n, _)| *n == name) {
            Some((_, v)) => *v = value,
            None => fields.push((name, value)),
        }
    }
    fields
}

fn bibtex_to_study(kind: &str, f: &[(String, String)]) -> Option<BibRecord> {
    let get = |key: &str| f.iter().find(|(n, _)| n == key).map(|(_, v)| v.clone());
    // `$a ?? $b`: o primeiro campo presente, mesmo vazio.
    let first = |keys: &[&str]| keys.iter().find_map(|k| get(k));

    let title = get("title").filter(|t| !t.is_empty())?;

    let authors = get("author")
        .filter(|a| !a.is_empty())
        .map(|a| AND.split(&a).map(php::trim).collect::<Vec<_>>().join("; "));

    let keywords = first(&["keywords", "keyword", "author_keywords"]).map(|k| {
        KEYWORD_SEP
            .split(&k)
            .map(php::trim)
            .filter(|p| !p.is_empty() && *p != "0")
            .collect::<Vec<_>>()
            .join("; ")
    });

    Some(study(BibRecord {
        name: title,
        authors,
        year: year(first(&["year", "date"]).as_deref()),
        doi: get("doi"),
        keywords,
        abstract_text: get("abstract"),
        link: get("url"),
        journal_conference: first(&[
            "journal",
            "journaltitle",
            "booktitle",
            "series",
            "publisher",
        ]),
        document_type: Some(first(&["type", "document_type"]).unwrap_or_else(|| bibtex_type(kind))),
    }))
}

fn bibtex_type(kind: &str) -> String {
    let known = match kind {
        "article" => "Journal Article",
        "inproceedings" | "conference" => "Conference Paper",
        "proceedings" => "Proceedings",
        "book" => "Book",
        "inbook" | "incollection" => "Book Chapter",
        "phdthesis" | "mastersthesis" => "Thesis",
        "techreport" => "Report",
        "misc" => "Misc",
        "online" => "Web Page",
        "unpublished" => "Unpublished",
        _ => {
            // ucfirst
            let mut chars = kind.chars();
            return match chars.next() {
                Some(c) => c.to_ascii_uppercase().to_string() + chars.as_str(),
                None => String::new(),
            };
        }
    };
    known.to_string()
}

fn accent(mark: &str, letter: &str) -> Option<&'static str> {
    Some(match (mark, letter) {
        ("'", "a") => "á",
        ("'", "e") => "é",
        ("'", "i") => "í",
        ("'", "o") => "ó",
        ("'", "u") => "ú",
        ("'", "y") => "ý",
        ("'", "c") => "ć",
        ("'", "n") => "ń",
        ("'", "s") => "ś",
        ("'", "z") => "ź",
        ("'", "A") => "Á",
        ("'", "E") => "É",
        ("'", "I") => "Í",
        ("'", "O") => "Ó",
        ("'", "U") => "Ú",
        ("'", "Y") => "Ý",
        ("'", "C") => "Ć",
        ("'", "N") => "Ń",
        ("'", "S") => "Ś",
        ("'", "Z") => "Ź",
        ("`", "a") => "à",
        ("`", "e") => "è",
        ("`", "i") => "ì",
        ("`", "o") => "ò",
        ("`", "u") => "ù",
        ("`", "A") => "À",
        ("`", "E") => "È",
        ("`", "I") => "Ì",
        ("`", "O") => "Ò",
        ("`", "U") => "Ù",
        ("^", "a") => "â",
        ("^", "e") => "ê",
        ("^", "i") => "î",
        ("^", "o") => "ô",
        ("^", "u") => "û",
        ("^", "A") => "Â",
        ("^", "E") => "Ê",
        ("^", "I") => "Î",
        ("^", "O") => "Ô",
        ("^", "U") => "Û",
        ("~", "a") => "ã",
        ("~", "o") => "õ",
        ("~", "n") => "ñ",
        ("~", "A") => "Ã",
        ("~", "O") => "Õ",
        ("~", "N") => "Ñ",
        ("\"", "a") => "ä",
        ("\"", "e") => "ë",
        ("\"", "i") => "ï",
        ("\"", "o") => "ö",
        ("\"", "u") => "ü",
        ("\"", "y") => "ÿ",
        ("\"", "A") => "Ä",
        ("\"", "E") => "Ë",
        ("\"", "I") => "Ï",
        ("\"", "O") => "Ö",
        ("\"", "U") => "Ü",
        ("c", "c") => "ç",
        ("c", "C") => "Ç",
        ("c", "s") => "ş",
        ("c", "S") => "Ş",
        ("v", "c") => "č",
        ("v", "s") => "š",
        ("v", "z") => "ž",
        ("v", "r") => "ř",
        ("v", "e") => "ě",
        ("v", "C") => "Č",
        ("v", "S") => "Š",
        ("v", "Z") => "Ž",
        ("v", "R") => "Ř",
        _ => return None,
    })
}

/// Pares do `strtr` do PHP; ele troca sempre a chave mais longa possível, numa passada só.
const REPLACEMENTS: &[(&str, &str)] = &[
    ("---", "—"),
    ("\\ss", "ß"),
    ("\\ae", "æ"),
    ("\\AE", "Æ"),
    ("\\aa", "å"),
    ("\\AA", "Å"),
    ("\\&", "&"),
    ("\\%", "%"),
    ("\\$", "$"),
    ("\\#", "#"),
    ("\\_", "_"),
    ("\\o", "ø"),
    ("\\O", "Ø"),
    ("\\l", "ł"),
    ("\\L", "Ł"),
    ("--", "–"),
    ("~", " "),
];

fn strtr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    'outer: while let Some(c) = rest.chars().next() {
        for (from, to) in REPLACEMENTS {
            if let Some(after) = rest.strip_prefix(from) {
                out.push_str(to);
                rest = after;
                continue 'outer;
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// LaTeX comum em texto: acentos, caracteres escapados e chaves de agrupamento.
pub fn clean_latex(value: &str) -> String {
    // \'{e}, {\'e}, \'e, \~{\i}, \c{c}, \c c (comandos de letra precisam de chave ou espaço,
    // para \cite e \verb não virarem acentos).
    let value = ACCENT.replace_all(value, |m: &Captures| {
        let mark = m.get(1).or_else(|| m.get(2)).map_or("", |g| g.as_str());
        let letter = if &m[3] == "\\i" { "i" } else { &m[3] };
        accent(mark, letter).unwrap_or(letter).to_string()
    });
    let value = strtr(&value);
    // Comandos restantes como \textit{...} ou \emph{...}: fica o texto.
    let value = COMMAND.replace_all(&value, "");
    let value = value.replace(['{', '}'], "");
    php::trim(&php::collapse_ws(&value)).to_string()
}

// ------------------------------------------------------------- comum

fn year(value: Option<&str>) -> Option<i64> {
    YEAR.captures(value?).and_then(|m| m[1].parse().ok())
}

fn clean(value: Option<String>, max: Option<usize>) -> Option<String> {
    let value = php::trim(value.as_deref()?);
    if value.is_empty() {
        return None;
    }
    Some(match max {
        Some(n) => php::truncate(value, n),
        None => value.to_string(),
    })
}

/// Valores sem espaços nas pontas, vazios viram `None`, DOI sem prefixo de URL e tamanhos das
/// colunas da tabela de estudos.
fn study(r: BibRecord) -> BibRecord {
    let doi = clean(r.doi, None)
        .map(|d| DOI_PREFIX.replace(&d, "").into_owned())
        .map(|d| php::truncate(&d, 255))
        .filter(|d| !d.is_empty());
    BibRecord {
        name: php::truncate(php::trim(&r.name), 255),
        authors: clean(r.authors, None),
        year: r.year,
        doi,
        keywords: clean(r.keywords, None),
        abstract_text: clean(r.abstract_text, None),
        link: clean(r.link, Some(255)),
        journal_conference: clean(r.journal_conference, Some(255)),
        document_type: clean(r.document_type, Some(255)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_format_by_content_then_extension() {
        assert_eq!(detect_format("TY  - JOUR\n", "txt"), Some(BibFormat::Ris));
        assert_eq!(
            detect_format("@article{x, title={A}}", "txt"),
            Some(BibFormat::Bibtex)
        );
        assert_eq!(detect_format("nada", "ris"), Some(BibFormat::Ris));
        assert_eq!(detect_format("nada", "txt"), None);
    }

    #[test]
    fn reads_ris_with_continuations_and_keywords() {
        let ris = "\u{feff}TY  - JOUR\r\nTI  - Deep learning in education\r\nAU  - Silva, A.\r\nAU  - Souza, B.\r\nPY  - 2021/05/01\r\nKW  - AI; education\r\nKW  - AI\r\nAB  - First line\r\n  continues here\r\nDO  - https://doi.org/10.1/ABC\r\nT2  - Computers & Education\r\nER  - \r\nTY  - CONF\r\nAU  - Sem título\r\nER  - \r\n";
        let records = parse(ris, BibFormat::Ris);
        assert_eq!(records.len(), 1);
        let r = &records[0];
        assert_eq!(r.name, "Deep learning in education");
        assert_eq!(r.authors.as_deref(), Some("Silva, A.; Souza, B."));
        assert_eq!(r.year, Some(2021));
        assert_eq!(r.keywords.as_deref(), Some("AI; education"));
        assert_eq!(
            r.abstract_text.as_deref(),
            Some("First line continues here")
        );
        assert_eq!(r.doi.as_deref(), Some("10.1/ABC"));
        assert_eq!(
            r.journal_conference.as_deref(),
            Some("Computers & Education")
        );
        assert_eq!(r.document_type.as_deref(), Some("Journal Article"));
    }

    #[test]
    fn reads_bibtex_with_latex_and_nesting() {
        let bib = r#"
@comment{ignorado}
@article{key1,
  title = {A {Study} of Educa\c{c}\~{a}o and Jos\'e},
  author = {Silva, Jo{\~a}o and M\"uller, Hans},
  year = 2020,
  journal = "Revista " # {Brasileira},
  keywords = {IA, educação; ensino},
  doi = {doi: 10.5/xyz},
  abstract = {Uses \textit{deep} learning -- a lot \& more},
}
@inproceedings(key2, title="Second", booktitle={Conf}, url={http://x.org})
@misc{key3, author = {Sem Título}}
"#;
        let records = parse(bib, BibFormat::Bibtex);
        assert_eq!(records.len(), 2);
        let a = &records[0];
        assert_eq!(a.name, "A Study of Educação and José");
        assert_eq!(a.authors.as_deref(), Some("Silva, João; Müller, Hans"));
        assert_eq!(a.year, Some(2020));
        assert_eq!(a.journal_conference.as_deref(), Some("Revista Brasileira"));
        assert_eq!(a.keywords.as_deref(), Some("IA; educação; ensino"));
        assert_eq!(a.doi.as_deref(), Some("10.5/xyz"));
        assert_eq!(
            a.abstract_text.as_deref(),
            Some("Uses deep learning – a lot & more")
        );
        assert_eq!(a.document_type.as_deref(), Some("Journal Article"));
        let b = &records[1];
        assert_eq!(b.name, "Second");
        assert_eq!(b.journal_conference.as_deref(), Some("Conf"));
        assert_eq!(b.link.as_deref(), Some("http://x.org"));
        assert_eq!(b.document_type.as_deref(), Some("Conference Paper"));
    }

    #[test]
    fn latex_cleanup_matches_php() {
        assert_eq!(clean_latex(r"\c{c} and \v{s}"), "ç and š");
        assert_eq!(
            clean_latex(r"\c c and"),
            "çand",
            "o PHP também consome o espaço"
        );
        assert_eq!(clean_latex(r"{\'e}t\'e \~{\i}"), "étéi");
        assert_eq!(clean_latex(r"\cite{x} 50\% \ss"), "x 50% ß");
        assert_eq!(clean_latex("a---b  ~c"), "a—b c");
    }

    #[test]
    fn unknown_bibtex_type_is_capitalized() {
        assert_eq!(bibtex_type("dataset"), "Dataset");
        assert_eq!(ris_type("XYZ"), "XYZ");
    }
}
