//! Data extraction (Phase 6): the project's fields, the prompt with `[[jsondata]]`, and the reading
//! of the AI's response with the answers and the passages of the study that support them
//! (`_evidence`), like the web's `ExtractionEvidence` and `ProcessExtraction*Study`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

use crate::php;
use crate::quality::natural_cmp;
use crate::screening::str_ireplace;

/// Key of the passages in the AI's response.
pub const EVIDENCE_KEY: &str = "_evidence";
/// At most this many passages per field, each cut to this many characters.
pub const MAX_QUOTES: usize = 5;
pub const MAX_QUOTE_LENGTH: usize = 600;
/// Ollama context for extraction and quality (the web's `num_ctx`).
pub const OLLAMA_CONTEXT: u32 = 20000;

pub const NAME_LIMIT: usize = 255;
pub const CUSTOM_ID_LIMIT: usize = 20;

/// An extraction field (the web's `extraction_data`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractionField {
    pub uuid: String,
    pub custom_id: String,
    pub name: String,
    /// What the AI must answer (the type or format of the value).
    pub value: Option<String>,
    pub note: Option<String>,
}

/// A field as it comes from the form.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldInput {
    #[serde(default)]
    pub custom_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize)]
#[serde(tag = "code", rename_all = "camelCase")]
pub enum ExtractionError {
    #[error("the field needs a name")]
    FieldNameRequired,
    #[error("the field name is longer than 255 characters")]
    FieldNameTooLong,
    #[error("the field code is longer than 20 characters")]
    FieldIdTooLong,
    #[error("the code {custom_id} already belongs to another field")]
    FieldIdTaken { custom_id: String },
    #[error("create the extraction fields before an AI extraction")]
    NoFields,
}

impl FieldInput {
    /// Trimmed; empty texts become `None`. An empty code is generated later (`ED1`, `ED2`...).
    pub fn normalized(self) -> Result<Self, ExtractionError> {
        let name = php::trim(&self.name).to_string();
        if name.is_empty() {
            return Err(ExtractionError::FieldNameRequired);
        }
        if name.chars().count() > NAME_LIMIT {
            return Err(ExtractionError::FieldNameTooLong);
        }
        let opt = |v: Option<String>| {
            v.map(|s| php::trim(&s).to_string())
                .filter(|s| !s.is_empty())
        };
        let custom_id = opt(self.custom_id);
        if custom_id
            .as_deref()
            .is_some_and(|c| c.chars().count() > CUSTOM_ID_LIMIT)
        {
            return Err(ExtractionError::FieldIdTooLong);
        }
        Ok(Self {
            custom_id,
            name,
            value: opt(self.value),
            note: opt(self.note),
        })
    }
}

/// Next `ED<n>` code (`ExtractionData::generateNextCustomId`): the highest `ED<n>` plus one.
pub fn next_field_id<'a>(existing: impl IntoIterator<Item = &'a str>) -> String {
    next_code("ED", existing, false)
}

/// The highest `<prefix><n>` plus one; `ignore_case` accepts the prefix in lowercase.
pub(crate) fn next_code<'a>(
    prefix: &str,
    existing: impl IntoIterator<Item = &'a str>,
    ignore_case: bool,
) -> String {
    let max = existing
        .into_iter()
        .filter_map(|id| {
            let head = id.get(..prefix.len())?;
            let same = if ignore_case {
                head.eq_ignore_ascii_case(prefix)
            } else {
                head == prefix
            };
            let digits = &id[prefix.len()..];
            (same && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
                .then(|| digits.parse::<u64>().ok())
                .flatten()
        })
        .max()
        .unwrap_or(0);
    format!("{prefix}{}", max + 1)
}

/// The fields in natural order of the code, as the web builds the JSON.
pub fn sorted(fields: &[ExtractionField]) -> Vec<&ExtractionField> {
    let mut out: Vec<_> = fields.iter().collect();
    out.sort_by(|a, b| natural_cmp(&key_for(a), &key_for(b)));
    out
}

/// The field's key in the JSON: the code (`ED1`), or the name in a field without a code.
pub fn key_for(field: &ExtractionField) -> String {
    let id = php::trim(&field.custom_id);
    if id.is_empty() {
        field.name.clone()
    } else {
        id.to_string()
    }
}

/// `json_encode($v, JSON_PRETTY_PRINT | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES)`:
/// four-space indentation, without escaping slashes or accents.
pub fn pretty_json(value: &Value) -> String {
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
    serde::Serialize::serialize(value, &mut serializer).expect("in-memory JSON");
    String::from_utf8(out).expect("UTF-8 JSON")
}

/// `json_encode($v)` without options: slashes and non-ASCII characters escaped.
pub fn php_json_encode(value: &Value) -> String {
    let compact = value.to_string();
    let mut out = String::with_capacity(compact.len());
    for c in compact.chars() {
        match c {
            '/' => out.push_str("\\/"),
            c if c.is_ascii() => out.push(c),
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out
}

/// What replaces `[[jsondata]]` (`ExtractionEvidence::jsonData`): the JSON skeleton (answers and
/// `_evidence`) and the instructions.
pub fn json_data(fields: &[ExtractionField]) -> String {
    let fields = sorted(fields);
    let mut template = Map::new();
    let mut evidence = Map::new();
    let mut instructions = Vec::new();
    for field in &fields {
        let key = key_for(field);
        template.insert(key.clone(), Value::Null);
        evidence.insert(key.clone(), Value::Array(Vec::new()));
        let note = field
            .note
            .as_deref()
            .filter(|n| !n.is_empty() && *n != "0")
            .map(|n| format!(" + {n}"))
            .unwrap_or_default();
        instructions.push(format!(
            "In the json, in the '{key}' key ({}), include the answer: {}{note}",
            field.name,
            field.value.as_deref().unwrap_or_default()
        ));
    }
    template.insert(EVIDENCE_KEY.into(), Value::Object(evidence));
    let first = fields
        .first()
        .map(|f| key_for(f))
        .unwrap_or_else(|| "ED1".into());
    instructions.push(String::new());
    instructions.push(format!(
        "In the json, in the '{EVIDENCE_KEY}' key, for each key above, list the passages of the study that support the answer, \
         copied word for word from the study text (exact sentences, no paraphrasing, no ellipsis inside a passage). \
         Use one or more short passages of at most 2 sentences each, at most {MAX_QUOTES} per key. \
         Use an empty list when the answer is not stated in the study. \
         A passage is always text copied from the study: never put the answer itself, a summary, a list of values or \"not reported\" in it. \
         For values taken from a table, copy the table caption or the sentence of the text that reports them. \
         Always include the '{EVIDENCE_KEY}' key, even if an example elsewhere in these instructions shows the JSON without it. \
         Use the field IDs above ('{first}', ...) as keys, both for the answers and inside '{EVIDENCE_KEY}'."
    ));
    format!(
        "{}\n\n{}",
        pretty_json(&Value::Object(template)),
        instructions.join("\n")
    )
}

/// The extraction prompt: the template with the variables replaced, in the web's order (`[[pico]]`
/// before the study's text, so that a `[[pico]]` inside the article stays as it is).
pub fn build_prompt(
    template: &str,
    custom_id: &str,
    title: &str,
    framework_text: &str,
    full_text: &str,
    fields: &[ExtractionField],
) -> String {
    let mut prompt = str_ireplace(template, "[[id]]", custom_id);
    prompt = str_ireplace(&prompt, "[[pico]]", framework_text);
    prompt = str_ireplace(&prompt, "[[title]]", title);
    prompt = str_ireplace(&prompt, "[[fullstudy]]", full_text);
    str_ireplace(&prompt, "[[jsondata]]", &json_data(fields))
}

// ---------------------------------------------------------------- response

static CODE_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)```(?:json)?\s*(\{[\s\S]*\})\s*```").expect("code block regex")
});
static COMMENTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"("(?:\\.|[^"\\])*")|//[^\n]*|/\*[\s\S]*?\*/"#).expect("comments regex")
});
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(not reported|not applicable|nr|na|n/a|none|not stated|not available|-)\.?$")
        .expect("markers regex")
});

/// Removes `//` and `/* */` comments outside strings (some local models put them in the JSON).
fn without_comments(json: &str) -> String {
    COMMENTS
        .replace_all(json, |c: &regex::Captures| {
            c.get(1).map(|m| m.as_str().to_string()).unwrap_or_default()
        })
        .into_owned()
}

/// The JSON object of the response (`parseJson`): a ```json block or the outermost `{...}`.
/// Comments are only removed if the JSON is not valid as it is, because the passages may contain
/// URLs.
pub fn parse_json(content: Option<&str>) -> Option<Map<String, Value>> {
    let content = content?;
    if php::trim(content).is_empty() {
        return None;
    }
    let mut candidates = Vec::new();
    if let Some(c) = CODE_BLOCK.captures(content) {
        candidates.push(c[1].to_string());
    }
    if let (Some(start), Some(end)) = (content.find('{'), content.rfind('}')) {
        if end > start {
            candidates.push(content[start..=end].to_string());
        }
    }
    for json in candidates {
        for attempt in [json.clone(), without_comments(&json)] {
            if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(php::trim(&attempt)) {
                return Some(map);
            }
        }
    }
    None
}

/// An item of `output[key] ?? output[name] ?? null`: the first non-null one.
fn lookup<'a>(map: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    keys.iter()
        .filter_map(|k| map.get(*k))
        .find(|v| !v.is_null())
}

/// The AI's answer to a field, by code or, in old responses, by name (`answerFor`).
pub fn answer_for<'a>(
    output: &'a Map<String, Value>,
    field: &ExtractionField,
) -> Option<&'a Value> {
    lookup(output, &[&key_for(field), &field.name])
}

/// The stored value of an answer: text like PHP's `(string)`; lists and objects as JSON.
pub fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Array(_) | Value::Object(_) => Some(php_json_encode(value)),
        scalar => php::scalar_string(scalar),
    }
}

/// The AI's answers by field (uuid → value), only for the fields it answered.
pub fn answers(output: &Map<String, Value>, fields: &[ExtractionField]) -> Vec<(String, String)> {
    fields
        .iter()
        .filter_map(|f| Some((f.uuid.clone(), value_text(answer_for(output, f)?)?)))
        .collect()
}

/// Only letters and digits, in lowercase: to compare a passage with the answer.
fn normalized(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// An item that reads as a passage: the key (the code) and, if missing, the name.
pub struct EvidenceKey<'a> {
    pub uuid: &'a str,
    pub key: String,
    pub name: &'a str,
}

/// The passages by item (uuid → passages), only for items that have any (`fromOutput`). Markers
/// ("not reported", "N/A"...) and the repeated answer itself are removed.
pub fn evidence_from_output(
    output: &Map<String, Value>,
    items: &[EvidenceKey],
) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let Some(Value::Object(evidence)) = output.get(EVIDENCE_KEY) else {
        return out;
    };
    for item in items {
        let answer = lookup(output, &[&item.key, item.name])
            .and_then(php::scalar_string)
            .map(|s| normalized(&s))
            .unwrap_or_default();
        let quotes: Vec<&Value> = match lookup(evidence, &[&item.key, item.name]) {
            Some(single @ Value::String(_)) => vec![single],
            Some(Value::Array(list)) => list.iter().collect(),
            Some(Value::Object(map)) => map.values().collect(),
            _ => continue,
        };
        let mut clean: Vec<String> = Vec::new();
        for quote in quotes {
            let Value::String(quote) = quote else {
                continue;
            };
            let text = php::truncate(php::trim(&php::collapse_ws(quote)), MAX_QUOTE_LENGTH);
            if text.chars().count() < 3 || PLACEHOLDER.is_match(&text) {
                continue;
            }
            if !answer.is_empty() && normalized(&text) == answer {
                continue;
            }
            if !clean.contains(&text) {
                clean.push(text);
            }
            if clean.len() == MAX_QUOTES {
                break;
            }
        }
        if !clean.is_empty() {
            out.insert(item.uuid.to_string(), clean);
        }
    }
    out
}

/// The passages of the extraction fields.
pub fn field_evidence(
    output: &Map<String, Value>,
    fields: &[ExtractionField],
) -> BTreeMap<String, Vec<String>> {
    let keys: Vec<EvidenceKey> = fields
        .iter()
        .map(|f| EvidenceKey {
            uuid: &f.uuid,
            key: key_for(f),
            name: &f.name,
        })
        .collect();
    evidence_from_output(output, &keys)
}

/// How a person fills in the field in a human extraction, from what is expected in the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldInputKind {
    YesNo,
    Number,
    Text,
}

static YES_NO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\byes\b|\bno\b").expect("yes/no regex"));

/// "Yes/No" (or just "yes"/"no") becomes a choice; "number", a number; the rest, free text.
pub fn input_kind(value: Option<&str>) -> FieldInputKind {
    let Some(v) = value else {
        return FieldInputKind::Text;
    };
    if YES_NO.is_match(v) {
        FieldInputKind::YesNo
    } else if v.to_lowercase().contains("number") {
        FieldInputKind::Number
    } else {
        FieldInputKind::Text
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn field(uuid: &str, id: &str, name: &str, value: &str) -> ExtractionField {
        ExtractionField {
            uuid: uuid.into(),
            custom_id: id.into(),
            name: name.into(),
            value: Some(value.into()),
            note: None,
        }
    }

    #[test]
    fn next_ids() {
        assert_eq!(next_field_id([]), "ED1");
        assert_eq!(next_field_id(["ED1", "ED10", "ed20", "X3", "ED2b"]), "ED11");
        assert_eq!(next_code("QA", ["qa4", "QA2"], true), "QA5");
    }

    #[test]
    fn json_data_like_the_web() {
        let fields = vec![
            field("b", "ED10", "Country", "the country"),
            ExtractionField {
                note: Some("use ISO codes".into()),
                ..field("a", "ED2", "Sample/size", "a number")
            },
        ];
        let text = json_data(&fields);
        let expected = "{\n    \"ED2\": null,\n    \"ED10\": null,\n    \"_evidence\": {\n        \"ED2\": [],\n        \"ED10\": []\n    }\n}\n\n\
In the json, in the 'ED2' key (Sample/size), include the answer: a number + use ISO codes\n\
In the json, in the 'ED10' key (Country), include the answer: the country\n\n";
        assert!(text.starts_with(expected), "{text}");
        assert!(text.contains("Use the field IDs above ('ED2', ...) as keys"));
    }

    #[test]
    fn json_data_without_fields() {
        let text = json_data(&[]);
        assert!(
            text.starts_with("{\n    \"_evidence\": {}\n}\n\n\nIn the json"),
            "{text}"
        );
        assert!(text.contains("('ED1', ...)"));
    }

    #[test]
    fn prompt_order() {
        let fields = vec![field("a", "ED1", "Aim", "text")];
        let p = build_prompt(
            "[[ID]] [[title]] [[pico]] [[fullstudy]] [[JSONDATA]]",
            "S1",
            "T",
            "P",
            "text with [[pico]]",
            &fields,
        );
        assert!(p.starts_with("S1 T P text with [[pico]] {\n    \"ED1\": null"));
    }

    #[test]
    fn parses_blocks_and_comments() {
        let out = parse_json(Some(
            "Here:\n```json\n{\"ED1\": \"x\", \"_evidence\": {\"ED1\": [\"see http://a.b\"]}}\n```",
        ))
        .unwrap();
        assert_eq!(out["ED1"], json!("x"));
        let out = parse_json(Some(
            "{\"ED1\": 1, // comment\n \"ED2\": \"a // b\" /* c */}",
        ))
        .unwrap();
        assert_eq!(out["ED2"], json!("a // b"));
        assert!(parse_json(Some("in the json")).is_none());
        assert!(parse_json(Some("  ")).is_none());
    }

    #[test]
    fn answers_by_code_or_name() {
        let fields = vec![
            field("a", "ED1", "Aim", "text"),
            field("b", "ED2", "Sample", "number"),
            field("c", "ED3", "Tools", "list"),
            field("d", "ED4", "Blind", "yes/no"),
        ];
        let out = json!({"ED1": "Assess/évaluer", "Sample": 2.0, "ED3": ["a/b", "ç"], "ED4": false, "ED5": "x"});
        let got = answers(out.as_object().unwrap(), &fields);
        assert_eq!(
            got,
            vec![
                ("a".into(), "Assess/évaluer".into()),
                ("b".into(), "2".into()),
                ("c".into(), "[\"a\\/b\",\"\\u00e7\"]".into()),
                ("d".into(), String::new()),
            ]
        );
    }

    #[test]
    fn evidence_is_cleaned() {
        let fields = vec![
            field("a", "ED1", "Aim", "text"),
            field("b", "ED2", "Size", "n"),
        ];
        let long = "x".repeat(700);
        let out = json!({
            "ED1": "Reduce errors",
            "ED2": 40,
            "_evidence": {
                "ED1": ["  The   aim was\nto reduce errors. ", "reduce errors", "N/A", "ab", "The aim was to reduce errors.", long],
                "Size": "Forty patients took part."
            }
        });
        let ev = field_evidence(out.as_object().unwrap(), &fields);
        assert_eq!(ev["a"].len(), 2);
        assert_eq!(ev["a"][0], "The aim was to reduce errors.");
        assert_eq!(ev["a"][1].chars().count(), 600);
        assert_eq!(ev["b"], vec!["Forty patients took part.".to_string()]);
    }

    #[test]
    fn input_kinds() {
        assert_eq!(input_kind(Some("Yes/No")), FieldInputKind::YesNo);
        assert_eq!(
            input_kind(Some("a number of patients")),
            FieldInputKind::Number
        );
        assert_eq!(
            input_kind(Some("Name of the country")),
            FieldInputKind::Text
        );
        assert_eq!(input_kind(None), FieldInputKind::Text);
    }
}
