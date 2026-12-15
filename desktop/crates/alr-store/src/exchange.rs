//! Export and import of the planning in the web's JSON (`ai-litreview-project`, version 1).

use alr_domain::exchange::{self, ExchangeError, Section, SectionResult};
use alr_domain::planning::ApiSource;
use serde::Serialize;
use serde_json::{json, Map, Value};
use sqlx::SqliteConnection;

use crate::entity::{self, Fields};
use crate::planning::{
    framework_fields, insert_numbered, insert_search_string, insert_template, list_numbered,
    list_quality_questions, list_search_strings, list_templates, read_calibration, read_framework,
};
use crate::store::read_info;
use crate::{ProjectStore, StoreError};

/// JSON with 4-space indentation, like PHP's `JSON_PRETTY_PRINT` (serde_json already does not
/// escape slashes or non-ASCII characters).
pub fn to_pretty_json(value: &Value) -> Result<String, StoreError> {
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut ser = serde_json::Serializer::with_formatter(&mut out, formatter);
    value.serialize(&mut ser)?;
    String::from_utf8(out).map_err(|e| StoreError::Corrupt(e.to_string()))
}

/// File name as on the web: `<slug>-export-YYYY-MM-DD.json`.
pub fn export_file_name(project_name: &str) -> String {
    let slug = slug(project_name);
    let slug = if slug.is_empty() {
        "project".to_string()
    } else {
        slug
    };
    format!(
        "{slug}-export-{}.json",
        jiff::ZonedDateTime::now().strftime("%Y-%m-%d")
    )
}

/// Name of a PRISMA or report file: `<prefix>-<slug>.<ext>` (the web's `filename`).
pub fn report_file_name(project_name: &str, prefix: &str, ext: &str) -> String {
    let slug = slug(project_name);
    let slug = if slug.is_empty() {
        "project".to_string()
    } else {
        slug
    };
    format!("{prefix}-{slug}.{ext}")
}

/// Approximation of Laravel's `Str::slug`: removes common accents, lowercase, separates with a
/// hyphen.
fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in name.chars() {
        let mapped = fold_accent(c);
        for c in mapped.chars() {
            if c.is_ascii_alphanumeric() {
                if dash && !out.is_empty() {
                    out.push('-');
                }
                dash = false;
                out.push(c.to_ascii_lowercase());
            } else if c == '@' {
                if !out.is_empty() {
                    out.push('-');
                }
                out.push_str("at");
                dash = true;
            } else {
                dash = true;
            }
        }
    }
    out
}

fn fold_accent(c: char) -> String {
    let s = match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => "a",
        'Á' | 'À' | 'Â' | 'Ã' | 'Ä' | 'Å' => "A",
        'é' | 'è' | 'ê' | 'ë' => "e",
        'É' | 'È' | 'Ê' | 'Ë' => "E",
        'í' | 'ì' | 'î' | 'ï' => "i",
        'Í' | 'Ì' | 'Î' | 'Ï' => "I",
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => "o",
        'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => "O",
        'ú' | 'ù' | 'û' | 'ü' => "u",
        'Ú' | 'Ù' | 'Û' | 'Ü' => "U",
        'ç' => "c",
        'Ç' => "C",
        'ñ' => "n",
        'Ñ' => "N",
        'ß' => "ss",
        _ => return c.to_string(),
    };
    s.to_string()
}

/// Result of an imported section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedSection {
    pub section: Section,
    pub result: SectionResult,
}

impl ProjectStore {
    /// The export document with the chosen sections, in the web's order.
    pub async fn export_planning(&self, sections: &[Section]) -> Result<Value, StoreError> {
        let sections = Section::ordered(sections);
        let mut conn = self.pool.acquire().await?;
        let info = read_info(&mut conn).await?;

        let mut data = Map::new();
        data.insert("format".into(), json!(exchange::FORMAT));
        data.insert("version".into(), json!(exchange::VERSION));
        data.insert(
            "exported_at".into(),
            json!(jiff::ZonedDateTime::now()
                .strftime("%Y-%m-%dT%H:%M:%S%:z")
                .to_string()),
        );
        data.insert("project".into(), json!({ "name": info.name }));
        data.insert(
            "sections".into(),
            json!(sections.iter().map(|s| s.key()).collect::<Vec<_>>()),
        );

        for section in sections {
            let value = match section {
                Section::Protocol => json!({
                    "description": info.description,
                    "objective": info.objective,
                    "research_time_interval": info.research_time_interval,
                    "area": info.area,
                    "type_of_publication": info.type_of_publication,
                }),
                Section::QuestionFramework => {
                    let fw = read_framework(&mut conn).await?;
                    json!({
                        "framework": fw.framework,
                        "elements": fw.elements,
                        "search_date_limit": fw.date_limit,
                        "search_date_from": fw.date_from,
                        "search_date_to": fw.date_to,
                    })
                }
                Section::SearchStrings => Value::Array(
                    list_search_strings(&mut conn)
                        .await?
                        .into_iter()
                        .map(|s| {
                            json!({
                                "database": s.database,
                                "api_source": s.api_source.map(ApiSource::as_str),
                                "string": s.string,
                            })
                        })
                        .collect(),
                ),
                Section::ResearchQuestions
                | Section::InclusionCriteria
                | Section::ExclusionCriteria => {
                    let Some(kind) = section.numbered() else {
                        continue;
                    };
                    Value::Array(
                        list_numbered(&mut conn, kind)
                            .await?
                            .into_iter()
                            .map(|item| {
                                let mut o = Map::new();
                                o.insert("custom_id".into(), json!(item.custom_id));
                                o.insert(kind.text_field().into(), json!(item.text));
                                if kind.has_answer() {
                                    o.insert("answer".into(), json!(item.answer));
                                }
                                Value::Object(o)
                            })
                            .collect(),
                    )
                }
                Section::PromptTemplates => Value::Array(
                    list_templates(&mut conn)
                        .await?
                        .into_iter()
                        .map(|t| {
                            json!({
                                "name": t.name,
                                "type": t.kind.as_str(),
                                "template": t.template,
                            })
                        })
                        .collect(),
                ),
                Section::QualityAssessment => {
                    let questions: Vec<Value> = list_quality_questions(&mut conn)
                        .await?
                        .into_iter()
                        .map(|q| {
                            json!({
                                "custom_id": q.custom_id,
                                "dimension": q.dimension,
                                "question": q.question,
                                "options": q.options.iter().map(|o| json!({
                                    "score": o.score,
                                    "description": o.description,
                                })).collect::<Vec<_>>(),
                            })
                        })
                        .collect();
                    json!({ "enabled": info.quality_assessment, "questions": questions })
                }
                Section::SampleCalibration => json!({
                    "enabled": info.sample_calibration,
                    "thresholds": read_calibration(&mut conn).await?,
                }),
            };
            data.insert(section.key().into(), value);
        }
        Ok(Value::Object(data))
    }

    /// Imports the chosen sections in a single transaction, with the rules of the web's
    /// `ProjectImporter`.
    pub async fn import_planning(
        &self,
        data: &Map<String, Value>,
        sections: &[Section],
    ) -> Result<Vec<ImportedSection>, StoreError> {
        let actor = self.actor.uuid.as_str();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let project_uuid = read_info(&mut tx).await?.uuid;
        let mut summary = Vec::new();

        for section in Section::ordered(sections) {
            let Some(payload) = exchange::section_payload(data, section) else {
                continue;
            };
            let result = match section {
                Section::Protocol => {
                    let fields: Fields = exchange::plan_protocol(payload)
                        .into_iter()
                        .map(|(column, value)| (column, json!(value)))
                        .collect();
                    if !fields.is_empty() {
                        entity::update(&mut tx, entity::PROJECT, &project_uuid, &fields, actor)
                            .await?;
                    }
                    SectionResult::Updated
                }
                Section::QuestionFramework => {
                    let fw = exchange::plan_framework(payload);
                    entity::update(
                        &mut tx,
                        entity::PROJECT,
                        &project_uuid,
                        &framework_fields(&fw),
                        actor,
                    )
                    .await?;
                    SectionResult::Updated
                }
                Section::SearchStrings => {
                    let existing: Vec<(String, String)> = list_search_strings(&mut tx)
                        .await?
                        .into_iter()
                        .map(|s| (s.database, s.string))
                        .collect();
                    let (new, counts) = exchange::plan_search_strings(&existing, payload);
                    for input in &new {
                        insert_search_string(&mut tx, input, actor).await?;
                    }
                    SectionResult::Counts(counts)
                }
                Section::ResearchQuestions
                | Section::InclusionCriteria
                | Section::ExclusionCriteria => {
                    let Some(kind) = section.numbered() else {
                        continue;
                    };
                    let existing: Vec<(String, String)> = list_numbered(&mut tx, kind)
                        .await?
                        .into_iter()
                        .map(|i| (i.custom_id, i.text))
                        .collect();
                    let (new, counts) = exchange::plan_numbered(kind, &existing, payload);
                    for item in &new {
                        insert_numbered(
                            &mut tx,
                            kind,
                            &item.custom_id,
                            &item.text,
                            item.answer.as_deref(),
                            actor,
                        )
                        .await?;
                    }
                    SectionResult::Counts(counts)
                }
                Section::PromptTemplates => {
                    let existing: Vec<_> = list_templates(&mut tx)
                        .await?
                        .into_iter()
                        .map(|t| (t.kind, t.name, t.template))
                        .collect();
                    let (new, counts) = exchange::plan_templates(&existing, payload);
                    for input in &new {
                        insert_template(&mut tx, input, actor).await?;
                    }
                    SectionResult::Counts(counts)
                }
                Section::QualityAssessment => {
                    let existing: Vec<(String, String)> = list_quality_questions(&mut tx)
                        .await?
                        .into_iter()
                        .map(|q| (q.custom_id, q.question))
                        .collect();
                    let (enable, new, counts) = exchange::plan_quality(&existing, payload);
                    if enable {
                        let fields: Fields = vec![("quality_assessment", json!(true))];
                        entity::update(&mut tx, entity::PROJECT, &project_uuid, &fields, actor)
                            .await?;
                    }
                    for q in &new {
                        insert_quality_question(&mut tx, q, actor).await?;
                    }
                    SectionResult::Counts(counts)
                }
                Section::SampleCalibration => {
                    let (enable, settings, counts) = exchange::plan_calibration(payload);
                    let mut fields: Fields = Vec::new();
                    if enable {
                        fields.push(("sample_calibration", json!(true)));
                    }
                    if let Some(settings) = settings {
                        fields.push(("calibration_settings", serde_json::to_value(settings)?));
                    }
                    if !fields.is_empty() {
                        entity::update(&mut tx, entity::PROJECT, &project_uuid, &fields, actor)
                            .await?;
                    }
                    SectionResult::Counts(counts)
                }
            };
            summary.push(ImportedSection { section, result });
        }

        if summary.is_empty() {
            return Err(ExchangeError::NothingToImport.into());
        }
        tx.commit().await?;
        Ok(summary)
    }
}

async fn insert_quality_question(
    conn: &mut SqliteConnection,
    q: &exchange::NewQualityQuestion,
    actor: &str,
) -> Result<(), StoreError> {
    let fields: Fields = vec![
        ("custom_id", json!(q.custom_id)),
        ("dimension", json!(q.dimension)),
        ("question", json!(q.question)),
    ];
    let question_uuid = entity::insert(conn, entity::QUALITY_QUESTIONS, &fields, actor).await?;
    for (score, description) in &q.options {
        let fields: Fields = vec![
            ("question_uuid", json!(question_uuid)),
            ("score", json!(score)),
            ("description", json!(description)),
        ];
        entity::insert(conn, entity::QUALITY_OPTIONS, &fields, actor).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(
            slug("Revisão: LLMs em Educação"),
            "revisao-llms-em-educacao"
        );
        assert_eq!(slug("  ---  "), "");
        assert_eq!(slug("A & B"), "a-b");
    }

    #[test]
    fn pretty_json_uses_four_spaces_and_keeps_slashes() {
        let text = to_pretty_json(&json!({"a": ["x/y", "ç"]})).expect("json");
        assert_eq!(
            text,
            "{\n    \"a\": [\n        \"x/y\",\n        \"ç\"\n    ]\n}"
        );
    }
}
