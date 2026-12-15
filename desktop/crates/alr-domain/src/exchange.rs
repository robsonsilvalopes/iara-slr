//! Planning export file (`ai-litreview-project`, version 1), compatible with the web both ways.
//! This module has the sections, the preview of a file, and the import plan (what goes in and what
//! is skipped), with the rules of `app/Services/ProjectImporter.php`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::calibration::CalibrationSettings;
use crate::framework::{self, ProjectFramework};
use crate::php;
use crate::planning::{next_custom_id, ApiSource, NumberedKind, SearchStringInput, CUSTOM_ID_MAX};
use crate::quality::{round_score, MAX_OPTIONS, SCORE_LIMIT};
use crate::templates::{TemplateInput, TemplateType};

pub const FORMAT: &str = "ai-litreview-project";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Protocol,
    QuestionFramework,
    SearchStrings,
    ResearchQuestions,
    InclusionCriteria,
    ExclusionCriteria,
    PromptTemplates,
    QualityAssessment,
    SampleCalibration,
}

impl Section {
    /// In the web's order (`ProjectController::EXPORT_SECTIONS`).
    pub const ALL: [Section; 9] = [
        Section::Protocol,
        Section::QuestionFramework,
        Section::SearchStrings,
        Section::ResearchQuestions,
        Section::InclusionCriteria,
        Section::ExclusionCriteria,
        Section::PromptTemplates,
        Section::QualityAssessment,
        Section::SampleCalibration,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Section::Protocol => "protocol",
            Section::QuestionFramework => "question_framework",
            Section::SearchStrings => "search_strings",
            Section::ResearchQuestions => "research_questions",
            Section::InclusionCriteria => "inclusion_criteria",
            Section::ExclusionCriteria => "exclusion_criteria",
            Section::PromptTemplates => "prompt_templates",
            Section::QualityAssessment => "quality_assessment",
            Section::SampleCalibration => "sample_calibration",
        }
    }

    pub fn numbered(self) -> Option<NumberedKind> {
        match self {
            Section::ResearchQuestions => Some(NumberedKind::ResearchQuestion),
            Section::InclusionCriteria => Some(NumberedKind::InclusionCriterion),
            Section::ExclusionCriteria => Some(NumberedKind::ExclusionCriterion),
            _ => None,
        }
    }

    /// Sections that are an object (the others are lists).
    pub fn is_object(self) -> bool {
        matches!(
            self,
            Section::Protocol
                | Section::QuestionFramework
                | Section::QualityAssessment
                | Section::SampleCalibration
        )
    }

    /// Sorts and removes repetitions, in the web's order.
    pub fn ordered(sections: &[Section]) -> Vec<Section> {
        Self::ALL
            .into_iter()
            .filter(|s| sections.contains(s))
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExchangeError {
    #[error("the file is not an IAra-slr project export")]
    NotAnExport,
    #[error("the file has none of the chosen sections")]
    NothingToImport,
}

/// The decoded file, if it is a project export.
pub fn parse(text: &str) -> Result<Map<String, Value>, ExchangeError> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) if map.get("format").and_then(Value::as_str) == Some(FORMAT) => {
            Ok(map)
        }
        _ => Err(ExchangeError::NotAnExport),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub project_name: Option<String>,
    pub exported_at: Option<String>,
    pub sections: Vec<SectionPreview>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionPreview {
    pub section: Section,
    /// Items of the lists (and questions of the quality assessment); `None` in the other sections.
    pub count: Option<usize>,
}

/// What the file contains, for the person to choose what to import.
pub fn preview(data: &Map<String, Value>) -> Preview {
    let sections = Section::ALL
        .into_iter()
        .filter_map(|section| {
            let payload = data.get(section.key())?;
            if !matches!(payload, Value::Array(_) | Value::Object(_)) {
                return None;
            }
            let count = match section {
                Section::QualityAssessment => Some(items(payload.get("questions")).len()),
                s if s.is_object() => None,
                _ => Some(items(Some(payload)).len()),
            };
            Some(SectionPreview { section, count })
        })
        .collect();
    let text = |v: Option<&Value>| Some(php::text(v)).filter(|s| !s.is_empty());
    Preview {
        project_name: text(data.get("project").and_then(|p| p.get("name"))),
        exported_at: text(data.get("exported_at")),
        sections,
    }
}

/// Items of a list. As in PHP, a JSON object is also iterated through its values.
pub fn items(v: Option<&Value>) -> Vec<&Value> {
    match v {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(Value::Object(o)) => o.values().collect(),
        _ => Vec::new(),
    }
}

/// Content of a section, if it is a list or an object (PHP's `is_array`).
pub fn section_payload(data: &Map<String, Value>, section: Section) -> Option<&Value> {
    data.get(section.key())
        .filter(|v| matches!(v, Value::Array(_) | Value::Object(_)))
}

fn field<'a>(item: &'a Value, key: &str) -> Option<&'a Value> {
    match item {
        Value::Object(o) => o.get(key),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Counts {
    pub imported: usize,
    pub skipped: usize,
}

/// Result per section: "updated" (protocol, framework) or counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SectionResult {
    Updated,
    Counts(Counts),
}

// ------------------------------------------------------------------ protocol

/// Project columns changed by the protocol: only the fields present in the file.
pub fn plan_protocol(payload: &Value) -> Vec<(&'static str, Option<String>)> {
    const FIELDS: [(&str, &str, Option<usize>); 5] = [
        ("description", "description", None),
        ("objective", "objective", None),
        (
            "research_time_interval",
            "research_time_interval",
            Some(255),
        ),
        ("area", "area", Some(255)),
        ("type_of_publication", "type_of_publication", Some(255)),
    ];
    let Value::Object(map) = payload else {
        return Vec::new();
    };
    FIELDS
        .iter()
        .filter(|(key, _, _)| map.contains_key(*key))
        .map(|&(key, column, max)| {
            let value = php::text(map.get(key));
            let value = match max {
                Some(max) => php::truncate(&value, max),
                None => value,
            };
            (column, Some(value).filter(|v| !v.is_empty()))
        })
        .collect()
}

// ------------------------------------------------------------------ framework

pub fn plan_framework(payload: &Value) -> ProjectFramework {
    let key = field(payload, "framework")
        .and_then(Value::as_str)
        .filter(|k| framework::definition(k).is_some())
        .map(str::to_string);
    let elements = match &key {
        Some(k) => {
            let list: Vec<Value> = match field(payload, "elements") {
                Some(Value::Array(a)) => a.clone(),
                Some(Value::Object(o)) => o.values().cloned().collect(),
                _ => Vec::new(),
            };
            framework::sanitize(k, &list)
        }
        None => Vec::new(),
    };
    let date = |name: &str| {
        field(payload, name)
            .and_then(Value::as_str)
            .filter(|s| framework::parse_date(s).is_some())
            .map(str::to_string)
    };
    let from = date("search_date_from");
    let mut to = date("search_date_to");
    if let (Some(f), Some(t)) = (&from, &to) {
        if t < f {
            to = None;
        }
    }
    let date_limit =
        php::truthy(field(payload, "search_date_limit")) && from.is_some() && to.is_some();
    ProjectFramework {
        framework: key,
        elements,
        date_limit,
        date_from: from,
        date_to: to,
    }
}

// ------------------------------------------------------------------ lists

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewNumbered {
    pub custom_id: String,
    pub text: String,
    pub answer: Option<String>,
}

/// Questions and criteria: skips texts the project already has; keeps the imported code when it is
/// free, otherwise uses the next one.
pub fn plan_numbered(
    kind: NumberedKind,
    existing: &[(String, String)],
    payload: &Value,
) -> (Vec<NewNumbered>, Counts) {
    let mut texts: Vec<String> = existing
        .iter()
        .map(|(_, t)| php::compare_key(&[t]))
        .collect();
    let mut ids: Vec<String> = existing.iter().map(|(id, _)| id.clone()).collect();
    let mut out = Vec::new();
    let mut counts = Counts::default();

    for item in items(Some(payload)) {
        let text = php::text(field(item, kind.text_field()));
        if text.is_empty() || texts.contains(&php::compare_key(&[&text])) {
            counts.skipped += 1;
            continue;
        }
        let mut custom_id = php::truncate(&php::text(field(item, "custom_id")), CUSTOM_ID_MAX);
        let lower = custom_id.to_lowercase();
        if custom_id.is_empty() || ids.iter().any(|id| id.to_lowercase() == lower) {
            custom_id = next_custom_id(kind.prefix(), ids.iter().map(String::as_str), false);
        }
        let answer = if kind.has_answer() {
            Some(php::text(field(item, "answer"))).filter(|a| !a.is_empty())
        } else {
            None
        };
        texts.push(php::compare_key(&[&text]));
        ids.push(custom_id.clone());
        out.push(NewNumbered {
            custom_id,
            text,
            answer,
        });
        counts.imported += 1;
    }
    (out, counts)
}

pub fn plan_search_strings(
    existing: &[(String, String)],
    payload: &Value,
) -> (Vec<SearchStringInput>, Counts) {
    let mut keys: Vec<String> = existing
        .iter()
        .map(|(d, s)| php::compare_key(&[d, s]))
        .collect();
    let mut out = Vec::new();
    let mut counts = Counts::default();

    for item in items(Some(payload)) {
        let database = php::truncate(&php::text(field(item, "database")), 250);
        let string = php::text(field(item, "string"));
        let key = php::compare_key(&[&database, &string]);
        if database.is_empty() || string.is_empty() || keys.contains(&key) {
            counts.skipped += 1;
            continue;
        }
        let api_source = field(item, "api_source")
            .and_then(Value::as_str)
            .and_then(ApiSource::parse);
        keys.push(key);
        out.push(SearchStringInput {
            database,
            api_source,
            string,
        });
        counts.imported += 1;
    }
    (out, counts)
}

pub fn plan_templates(
    existing: &[(TemplateType, String, String)],
    payload: &Value,
) -> (Vec<TemplateInput>, Counts) {
    let mut keys: Vec<String> = existing
        .iter()
        .map(|(t, n, x)| php::compare_key(&[t.as_str(), n, x]))
        .collect();
    let mut out = Vec::new();
    let mut counts = Counts::default();

    for item in items(Some(payload)) {
        let name = php::truncate(&php::text(field(item, "name")), 255);
        let template = php::text(field(item, "template"));
        let kind = field(item, "type")
            .and_then(Value::as_str)
            .and_then(TemplateType::parse);
        let Some(kind) = kind else {
            counts.skipped += 1;
            continue;
        };
        let key = php::compare_key(&[kind.as_str(), &name, &template]);
        if name.is_empty() || template.is_empty() || keys.contains(&key) {
            counts.skipped += 1;
            continue;
        }
        keys.push(key);
        out.push(TemplateInput {
            name,
            kind,
            template,
        });
        counts.imported += 1;
    }
    (out, counts)
}

// ------------------------------------------------------------------ quality and calibration

#[derive(Debug, Clone, PartialEq)]
pub struct NewQualityQuestion {
    pub custom_id: String,
    pub dimension: Option<String>,
    pub question: String,
    /// (score, description), in the file's order, without repeated scores.
    pub options: Vec<(f64, Option<String>)>,
}

/// Turns the phase on when the file has it on (never turns it off) and adds the questions.
pub fn plan_quality(
    existing: &[(String, String)],
    payload: &Value,
) -> (bool, Vec<NewQualityQuestion>, Counts) {
    let enable = php::truthy(field(payload, "enabled"));
    let mut texts: Vec<String> = existing
        .iter()
        .map(|(_, q)| php::compare_key(&[q]))
        .collect();
    let mut ids: Vec<String> = existing.iter().map(|(id, _)| id.clone()).collect();
    let mut out = Vec::new();
    let mut counts = Counts::default();

    for item in items(field(payload, "questions")) {
        let question = php::text(field(item, "question"));
        let mut options: Vec<(f64, Option<String>)> = Vec::new();
        for option in items(field(item, "options")) {
            let raw = if option.is_object() {
                php::text(field(option, "score")).replace(',', ".")
            } else {
                String::new()
            };
            let Some(score) = php::numeric_str(&raw) else {
                continue;
            };
            if score.abs() > SCORE_LIMIT {
                continue;
            }
            let score = round_score(score);
            if !options.iter().any(|(s, _)| *s == score) && options.len() < MAX_OPTIONS {
                let description = php::truncate(&php::text(field(option, "description")), 5000);
                options.push((score, Some(description).filter(|d| !d.is_empty())));
            }
        }
        if question.is_empty()
            || options.is_empty()
            || texts.contains(&php::compare_key(&[&question]))
        {
            counts.skipped += 1;
            continue;
        }
        let mut custom_id = php::truncate(&php::text(field(item, "custom_id")), CUSTOM_ID_MAX);
        let lower = custom_id.to_lowercase();
        if custom_id.is_empty() || ids.iter().any(|id| id.to_lowercase() == lower) {
            custom_id = next_custom_id("QA", ids.iter().map(String::as_str), true);
        }
        let dimension = php::truncate(&php::text(field(item, "dimension")), 255);
        texts.push(php::compare_key(&[&question]));
        ids.push(custom_id.clone());
        out.push(NewQualityQuestion {
            custom_id,
            dimension: Some(dimension).filter(|d| !d.is_empty()),
            question,
            options,
        });
        counts.imported += 1;
    }
    (enable, out, counts)
}

/// Turns the calibration on when the file has it on (never turns it off) and uses the file's
/// thresholds.
pub fn plan_calibration(payload: &Value) -> (bool, Option<CalibrationSettings>, Counts) {
    let enable = php::truthy(field(payload, "enabled"));
    let thresholds = field(payload, "thresholds")
        .filter(|t| php::truthy(Some(t)) && (t.is_object() || t.is_array()));
    let settings = thresholds.map(|t| CalibrationSettings::sanitize(Some(t)));
    let counts = Counts {
        imported: usize::from(settings.is_some()),
        skipped: 0,
    };
    (enable, settings, counts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_files_that_are_not_exports() {
        assert_eq!(parse("{}"), Err(ExchangeError::NotAnExport));
        assert_eq!(parse("[1]"), Err(ExchangeError::NotAnExport));
        assert_eq!(parse("not json"), Err(ExchangeError::NotAnExport));
        assert!(parse(r#"{"format":"ai-litreview-project"}"#).is_ok());
    }

    #[test]
    fn preview_counts_sections() {
        let data = parse(
            &json!({
                "format": FORMAT,
                "project": {"name": " RSL "},
                "protocol": {"description": "d"},
                "research_questions": [{"research_question": "a"}, {"research_question": "b"}],
                "inclusion_criteria": "not a list",
                "quality_assessment": {"enabled": true, "questions": [{}]}
            })
            .to_string(),
        )
        .expect("export");
        let p = preview(&data);
        assert_eq!(p.project_name.as_deref(), Some("RSL"));
        assert_eq!(
            p.sections,
            vec![
                SectionPreview {
                    section: Section::Protocol,
                    count: None
                },
                SectionPreview {
                    section: Section::ResearchQuestions,
                    count: Some(2)
                },
                SectionPreview {
                    section: Section::QualityAssessment,
                    count: Some(1)
                },
            ]
        );
    }

    #[test]
    fn protocol_changes_only_present_fields() {
        let plan = plan_protocol(&json!({"objective": "  x ", "area": "", "unknown": 1}));
        assert_eq!(
            plan,
            vec![("objective", Some("x".to_string())), ("area", None)]
        );
    }

    #[test]
    fn framework_import_validates_key_and_dates() {
        let fw = plan_framework(&json!({
            "framework": "pcc",
            "elements": [{"key": "C", "description": "d", "keywords": "a;b"}, {"key": "Z"}],
            "search_date_limit": true,
            "search_date_from": "2020-01-01",
            "search_date_to": "2019-12-31"
        }));
        assert_eq!(fw.framework.as_deref(), Some("pcc"));
        assert_eq!(fw.elements.len(), 1);
        assert_eq!(fw.elements[0].label, "Concept");
        assert_eq!(fw.date_to, None, "an end before the start is discarded");
        assert!(!fw.date_limit);

        let none = plan_framework(&json!({"framework": "bogus", "elements": [{"key": "P"}]}));
        assert_eq!(none.framework, None);
        assert!(none.elements.is_empty());
    }

    #[test]
    fn numbered_import_skips_duplicates_and_renumbers_taken_ids() {
        let existing = vec![("RQ1".to_string(), "What  is X?".to_string())];
        let (new, counts) = plan_numbered(
            NumberedKind::ResearchQuestion,
            &existing,
            &json!([
                {"custom_id": "RQ1", "research_question": "what is x?"},
                {"custom_id": "rq1", "research_question": "How?", "answer": " A "},
                {"custom_id": "RQ9", "research_question": "Why?"},
                {"research_question": "   "},
                {"custom_id": "", "research_question": "When?"},
                "junk"
            ]),
        );
        assert_eq!(
            counts,
            Counts {
                imported: 3,
                skipped: 3
            }
        );
        let got: Vec<_> = new
            .iter()
            .map(|n| (n.custom_id.as_str(), n.text.as_str()))
            .collect();
        assert_eq!(
            got,
            vec![("RQ2", "How?"), ("RQ9", "Why?"), ("RQ10", "When?")]
        );
        assert_eq!(new[0].answer.as_deref(), Some("A"));
    }

    #[test]
    fn criteria_have_no_answer() {
        let (new, _) = plan_numbered(
            NumberedKind::InclusionCriterion,
            &[],
            &json!([{"inclusion_criteria": "Primary studies", "answer": "x"}]),
        );
        assert_eq!(new[0].custom_id, "IC1");
        assert_eq!(new[0].answer, None);
    }

    #[test]
    fn search_strings_import() {
        let existing = vec![("Scopus".to_string(), "a AND b".to_string())];
        let (new, counts) = plan_search_strings(
            &existing,
            &json!([
                {"database": "scopus", "string": "A  AND b"},
                {"database": "IEEE", "api_source": "ieee", "string": "x"},
                {"database": "Other", "api_source": "google", "string": "y"},
                {"database": "", "string": "z"}
            ]),
        );
        assert_eq!(
            counts,
            Counts {
                imported: 2,
                skipped: 2
            }
        );
        assert_eq!(new[0].api_source, Some(ApiSource::Ieee));
        assert_eq!(new[1].api_source, None);
    }

    #[test]
    fn templates_import_requires_known_type() {
        let (new, counts) = plan_templates(
            &[(TemplateType::Initial, "T".into(), "body".into())],
            &json!([
                {"name": "T", "type": "initial", "template": " body "},
                {"name": "T", "type": "final", "template": "body"},
                {"name": "X", "type": "other", "template": "body"},
                {"name": "", "type": "final", "template": "body"}
            ]),
        );
        assert_eq!(
            counts,
            Counts {
                imported: 1,
                skipped: 3
            }
        );
        assert_eq!(new[0].kind, TemplateType::Final);
    }

    #[test]
    fn quality_import() {
        let (enable, new, counts) = plan_quality(
            &[("QA1".into(), "Is the aim clear?".into())],
            &json!({
                "enabled": true,
                "questions": [
                    {"custom_id": "QA1", "question": "Are methods described?", "dimension": "Rigor",
                     "options": [{"score": "1"}, {"score": "0,5", "description": "partially"},
                                 {"score": 1.0}, {"score": "x"}, {"score": 1e9}]},
                    {"question": "is the aim  clear?", "options": [{"score": 1}]},
                    {"question": "No options", "options": []}
                ]
            }),
        );
        assert!(enable);
        assert_eq!(
            counts,
            Counts {
                imported: 1,
                skipped: 2
            }
        );
        assert_eq!(new[0].custom_id, "QA2");
        assert_eq!(new[0].dimension.as_deref(), Some("Rigor"));
        assert_eq!(
            new[0].options,
            vec![(1.0, None), (0.5, Some("partially".to_string()))]
        );
    }

    #[test]
    fn calibration_import() {
        let (enable, settings, counts) =
            plan_calibration(&json!({"enabled": true, "thresholds": {"recall": 0.95}}));
        assert!(enable);
        assert_eq!(settings.map(|s| s.recall), Some(0.95));
        assert_eq!(counts.imported, 1);

        let (enable, settings, _) = plan_calibration(&json!({"enabled": false, "thresholds": []}));
        assert!(!enable);
        assert!(settings.is_none());
    }
}
