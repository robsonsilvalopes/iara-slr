//! Planning: research questions, criteria, search strings, prompt templates, question framework,
//! calibration thresholds, and quality questions.

use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;

use alr_domain::calibration::CalibrationSettings;
use alr_domain::framework::{Element, FrameworkInput, ProjectFramework};
use alr_domain::planning::ApiSource;
use alr_domain::planning::{
    next_custom_id, NumberedInput, NumberedItem, NumberedKind, SearchString, SearchStringInput,
};
use alr_domain::quality::{natural_cmp, QualityOption, QualityQuestion};
use alr_domain::steps::{self, PlanningCounts, StepStatus};
use alr_domain::templates::{Template, TemplateInput, TemplateType};
use serde_json::{json, Value};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};

use crate::entity::{self, Entity, Fields};
use crate::store::read_info;
use crate::{folder, ProjectStore, StoreError};

pub(crate) fn numbered_entity(kind: NumberedKind) -> Entity {
    match kind {
        NumberedKind::ResearchQuestion => entity::RESEARCH_QUESTIONS,
        NumberedKind::InclusionCriterion => entity::INCLUSION_CRITERIA,
        NumberedKind::ExclusionCriterion => entity::EXCLUSION_CRITERIA,
    }
}

/// Order of the template types like the `ORDER BY type` of the web's enum.
const TEMPLATE_ORDER: &str =
    "CASE type WHEN 'initial' THEN 0 WHEN 'final' THEN 1 WHEN 'extraction' THEN 2 ELSE 3 END";

pub(crate) async fn list_numbered(
    conn: &mut SqliteConnection,
    kind: NumberedKind,
) -> Result<Vec<NumberedItem>, StoreError> {
    let e = numbered_entity(kind);
    let answer = if kind.has_answer() { "answer" } else { "NULL" };
    let sql = format!(
        "SELECT uuid, custom_id, {text}, {answer} FROM {table} \
         WHERE deleted_at IS NULL ORDER BY rowid",
        text = kind.text_field(),
        table = e.table,
    );
    let rows: Vec<(String, String, String, Option<String>)> =
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .fetch_all(conn)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(uuid, custom_id, text, answer)| NumberedItem {
            uuid,
            custom_id,
            text,
            answer,
        })
        .collect())
}

pub(crate) async fn list_search_strings(
    conn: &mut SqliteConnection,
) -> Result<Vec<SearchString>, StoreError> {
    let rows: Vec<(String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT uuid, database, api_source, string FROM search_strings \
         WHERE deleted_at IS NULL ORDER BY rowid",
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(uuid, database, api, string)| SearchString {
            uuid,
            database,
            api_source: api.as_deref().and_then(ApiSource::parse),
            string,
        })
        .collect())
}

pub(crate) async fn list_templates(
    conn: &mut SqliteConnection,
) -> Result<Vec<Template>, StoreError> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT uuid, name, type, template FROM templates \
         WHERE deleted_at IS NULL ORDER BY {TEMPLATE_ORDER}, rowid"
    )))
    .fetch_all(conn)
    .await?;
    rows.into_iter()
        .map(|(uuid, name, kind, template)| {
            Ok(Template {
                uuid,
                name,
                kind: TemplateType::parse(&kind)
                    .ok_or_else(|| StoreError::Corrupt(format!("template type: {kind}")))?,
                template,
            })
        })
        .collect()
}

pub(crate) async fn read_framework(
    conn: &mut SqliteConnection,
) -> Result<ProjectFramework, StoreError> {
    let (framework, elements, date_limit, date_from, date_to): (
        Option<String>,
        Option<String>,
        bool,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT question_framework, question_framework_elements, search_date_limit, \
         search_date_from, search_date_to FROM project WHERE id = 1",
    )
    .fetch_one(conn)
    .await?;
    let elements: Vec<Element> = match elements {
        Some(json) => serde_json::from_str(&json)?,
        None => Vec::new(),
    };
    Ok(ProjectFramework {
        framework,
        elements,
        date_limit,
        date_from,
        date_to,
    })
}

pub(crate) fn framework_fields(fw: &ProjectFramework) -> Fields {
    vec![
        ("question_framework", json!(fw.framework)),
        (
            "question_framework_elements",
            if fw.framework.is_some() {
                json!(fw.elements)
            } else {
                Value::Null
            },
        ),
        ("search_date_limit", json!(fw.date_limit)),
        ("search_date_from", json!(fw.date_from)),
        ("search_date_to", json!(fw.date_to)),
    ]
}

pub(crate) async fn read_calibration(
    conn: &mut SqliteConnection,
) -> Result<CalibrationSettings, StoreError> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT calibration_settings FROM project WHERE id = 1")
            .fetch_one(conn)
            .await?;
    let value: Option<Value> = raw.as_deref().map(serde_json::from_str).transpose()?;
    Ok(CalibrationSettings::sanitize(value.as_ref()))
}

/// Questions in natural order of the code, with the options in insertion order.
pub(crate) async fn list_quality_questions(
    conn: &mut SqliteConnection,
) -> Result<Vec<QualityQuestion>, StoreError> {
    let questions: Vec<(String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT uuid, custom_id, dimension, question FROM quality_questions \
         WHERE deleted_at IS NULL ORDER BY rowid",
    )
    .fetch_all(&mut *conn)
    .await?;
    let options: Vec<(String, f64, Option<String>)> = sqlx::query_as(
        "SELECT question_uuid, score, description FROM quality_question_options \
         WHERE deleted_at IS NULL ORDER BY rowid",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut by_question: HashMap<String, Vec<QualityOption>> = HashMap::new();
    for (question, score, description) in options {
        by_question
            .entry(question)
            .or_default()
            .push(QualityOption { score, description });
    }
    let mut out: Vec<QualityQuestion> = questions
        .into_iter()
        .map(|(uuid, custom_id, dimension, question)| QualityQuestion {
            options: by_question.remove(&uuid).unwrap_or_default(),
            uuid,
            custom_id,
            dimension,
            question,
        })
        .collect();
    out.sort_by(|a, b| natural_cmp(&a.custom_id, &b.custom_id));
    Ok(out)
}

async fn count(conn: &mut SqliteConnection, table: &str) -> Result<usize, StoreError> {
    let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT COUNT(*) FROM {table} WHERE deleted_at IS NULL"
    )))
    .fetch_one(conn)
    .await?;
    Ok(usize::try_from(n).unwrap_or(0))
}

fn numbered_fields(
    kind: NumberedKind,
    custom_id: &str,
    text: &str,
    answer: Option<&str>,
) -> Fields {
    let mut fields: Fields = vec![
        ("custom_id", json!(custom_id)),
        (kind.text_field(), json!(text)),
    ];
    if kind.has_answer() {
        fields.push(("answer", json!(answer.filter(|a| !a.is_empty()))));
    }
    fields
}

fn search_string_fields(input: &SearchStringInput) -> Fields {
    vec![
        ("database", json!(input.database)),
        ("api_source", json!(input.api_source.map(ApiSource::as_str))),
        ("string", json!(input.string)),
    ]
}

fn template_fields(input: &TemplateInput) -> Fields {
    vec![
        ("name", json!(input.name)),
        ("type", json!(input.kind.as_str())),
        ("template", json!(input.template)),
    ]
}

pub(crate) async fn insert_numbered(
    conn: &mut SqliteConnection,
    kind: NumberedKind,
    custom_id: &str,
    text: &str,
    answer: Option<&str>,
    actor: &str,
) -> Result<String, StoreError> {
    let fields = numbered_fields(kind, custom_id, text, answer);
    entity::insert(conn, numbered_entity(kind), &fields, actor).await
}

pub(crate) async fn insert_search_string(
    conn: &mut SqliteConnection,
    input: &SearchStringInput,
    actor: &str,
) -> Result<String, StoreError> {
    entity::insert(
        conn,
        entity::SEARCH_STRINGS,
        &search_string_fields(input),
        actor,
    )
    .await
}

pub(crate) async fn insert_template(
    conn: &mut SqliteConnection,
    input: &TemplateInput,
    actor: &str,
) -> Result<String, StoreError> {
    entity::insert(conn, entity::TEMPLATES, &template_fields(input), actor).await
}

impl ProjectStore {
    // ------------------------------------------------------------ numbered lists

    pub async fn numbered_items(
        &self,
        kind: NumberedKind,
    ) -> Result<Vec<NumberedItem>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        list_numbered(&mut conn, kind).await
    }

    async fn next_id(
        conn: &mut SqliteConnection,
        kind: NumberedKind,
    ) -> Result<String, StoreError> {
        let items = list_numbered(conn, kind).await?;
        Ok(next_custom_id(
            kind.prefix(),
            items.iter().map(|i| i.custom_id.as_str()),
            false,
        ))
    }

    pub async fn add_numbered(
        &self,
        kind: NumberedKind,
        input: NumberedInput,
    ) -> Result<NumberedItem, StoreError> {
        let input = input.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let custom_id = match input.custom_id {
            Some(id) => id,
            None => Self::next_id(&mut tx, kind).await?,
        };
        let answer = input.answer.filter(|a| !a.is_empty());
        let uuid = insert_numbered(
            &mut tx,
            kind,
            &custom_id,
            &input.text,
            answer.as_deref(),
            &self.actor.uuid,
        )
        .await?;
        tx.commit().await?;
        Ok(NumberedItem {
            uuid,
            custom_id,
            text: input.text,
            answer: answer.filter(|_| kind.has_answer()),
        })
    }

    /// A cleared code gets the next free one; `answer: None` keeps the answer.
    pub async fn update_numbered(
        &self,
        kind: NumberedKind,
        uuid: &str,
        input: NumberedInput,
    ) -> Result<NumberedItem, StoreError> {
        let input = input.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let current = list_numbered(&mut tx, kind)
            .await?
            .into_iter()
            .find(|i| i.uuid == uuid)
            .ok_or(StoreError::NotFound)?;
        let custom_id = match input.custom_id {
            Some(id) => id,
            None => {
                let others = list_numbered(&mut tx, kind).await?;
                next_custom_id(
                    kind.prefix(),
                    others
                        .iter()
                        .filter(|i| i.uuid != uuid)
                        .map(|i| i.custom_id.as_str()),
                    false,
                )
            }
        };
        let answer = match input.answer {
            Some(a) => Some(a).filter(|a| !a.is_empty()),
            None => current.answer,
        };
        let fields = numbered_fields(kind, &custom_id, &input.text, answer.as_deref());
        entity::update(
            &mut tx,
            numbered_entity(kind),
            uuid,
            &fields,
            &self.actor.uuid,
        )
        .await?;
        tx.commit().await?;
        Ok(NumberedItem {
            uuid: uuid.to_string(),
            custom_id,
            text: input.text,
            answer: answer.filter(|_| kind.has_answer()),
        })
    }

    pub async fn delete_numbered(&self, kind: NumberedKind, uuid: &str) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        entity::soft_delete(&mut tx, numbered_entity(kind), uuid, &self.actor.uuid).await?;
        tx.commit().await?;
        Ok(())
    }

    // ------------------------------------------------------------ search strings

    pub async fn search_strings(&self) -> Result<Vec<SearchString>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        list_search_strings(&mut conn).await
    }

    pub async fn add_search_string(
        &self,
        input: SearchStringInput,
    ) -> Result<SearchString, StoreError> {
        let input = input.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let uuid = insert_search_string(&mut tx, &input, &self.actor.uuid).await?;
        tx.commit().await?;
        Ok(SearchString {
            uuid,
            database: input.database,
            api_source: input.api_source,
            string: input.string,
        })
    }

    pub async fn update_search_string(
        &self,
        uuid: &str,
        input: SearchStringInput,
    ) -> Result<SearchString, StoreError> {
        let input = input.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        entity::update(
            &mut tx,
            entity::SEARCH_STRINGS,
            uuid,
            &search_string_fields(&input),
            &self.actor.uuid,
        )
        .await?;
        tx.commit().await?;
        Ok(SearchString {
            uuid: uuid.to_string(),
            database: input.database,
            api_source: input.api_source,
            string: input.string,
        })
    }

    pub async fn delete_search_string(&self, uuid: &str) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        entity::soft_delete(&mut tx, entity::SEARCH_STRINGS, uuid, &self.actor.uuid).await?;
        tx.commit().await?;
        Ok(())
    }

    // ------------------------------------------------------------ templates

    pub async fn templates(&self) -> Result<Vec<Template>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        list_templates(&mut conn).await
    }

    pub async fn add_template(&self, input: TemplateInput) -> Result<Template, StoreError> {
        let input = input.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let uuid = insert_template(&mut tx, &input, &self.actor.uuid).await?;
        tx.commit().await?;
        Ok(Template {
            uuid,
            name: input.name,
            kind: input.kind,
            template: input.template,
        })
    }

    pub async fn update_template(
        &self,
        uuid: &str,
        input: TemplateInput,
    ) -> Result<Template, StoreError> {
        let input = input.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        entity::update(
            &mut tx,
            entity::TEMPLATES,
            uuid,
            &template_fields(&input),
            &self.actor.uuid,
        )
        .await?;
        tx.commit().await?;
        Ok(Template {
            uuid: uuid.to_string(),
            name: input.name,
            kind: input.kind,
            template: input.template,
        })
    }

    pub async fn delete_template(&self, uuid: &str) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        entity::soft_delete(&mut tx, entity::TEMPLATES, uuid, &self.actor.uuid).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Copies a template from another project (like `TemplateController::copy`: name, type, and
    /// text).
    pub async fn copy_template_from(
        &self,
        other: &Path,
        template_uuid: &str,
    ) -> Result<Template, StoreError> {
        if other == self.root() {
            return Err(StoreError::NotFound);
        }
        let source = templates_of(other)
            .await?
            .into_iter()
            .find(|t| t.uuid == template_uuid)
            .ok_or(StoreError::NotFound)?;
        let input = TemplateInput {
            name: source.name,
            kind: source.kind,
            template: source.template,
        };
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let uuid = insert_template(&mut tx, &input, &self.actor.uuid).await?;
        tx.commit().await?;
        Ok(Template {
            uuid,
            name: input.name,
            kind: input.kind,
            template: input.template,
        })
    }

    // ------------------------------------------------------------ framework and thresholds

    pub async fn framework(&self) -> Result<ProjectFramework, StoreError> {
        let mut conn = self.pool.acquire().await?;
        read_framework(&mut conn).await
    }

    pub async fn save_framework(
        &self,
        input: FrameworkInput,
    ) -> Result<ProjectFramework, StoreError> {
        let fw = input.validated()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let uuid = read_info(&mut tx).await?.uuid;
        entity::update(
            &mut tx,
            entity::PROJECT,
            &uuid,
            &framework_fields(&fw),
            &self.actor.uuid,
        )
        .await?;
        let saved = read_framework(&mut tx).await?;
        tx.commit().await?;
        Ok(saved)
    }

    pub async fn calibration_settings(&self) -> Result<CalibrationSettings, StoreError> {
        let mut conn = self.pool.acquire().await?;
        read_calibration(&mut conn).await
    }

    pub async fn quality_questions(&self) -> Result<Vec<QualityQuestion>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        list_quality_questions(&mut conn).await
    }

    // ------------------------------------------------------------ steps

    pub async fn planning_counts(&self) -> Result<PlanningCounts, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let mut counts = PlanningCounts {
            research_questions: count(&mut conn, "research_questions").await?,
            inclusion_criteria: count(&mut conn, "inclusion_criteria").await?,
            exclusion_criteria: count(&mut conn, "exclusion_criteria").await?,
            search_strings: count(&mut conn, "search_strings").await?,
            ..Default::default()
        };
        let (studies, included, excluded, unclassified) = self.corpus_counts().await?;
        counts.studies = studies;
        counts.duplicates_included = included;
        counts.duplicates_excluded = excluded;
        counts.duplicates_unclassified = unclassified;
        let (included, excluded, unclassified) = self.initial_counts().await?;
        counts.initial_included = included;
        counts.initial_excluded = excluded;
        counts.initial_unclassified = unclassified;
        counts.calibration = Some(self.calibration_stage().await?);
        let (included, excluded, unclassified) = self.final_counts().await?;
        counts.final_included = included;
        counts.final_excluded = excluded;
        counts.final_unclassified = unclassified;
        let (total, extractions, quality, assessed) = self.appraisal_counts().await?;
        counts.appraisal_total = total;
        counts.extraction_runs = extractions;
        counts.quality_runs = quality;
        counts.quality_assessed = assessed;
        let (answered, checklist) = self.reporting_counts().await?;
        counts.research_questions_answered = answered;
        counts.prisma_answered = checklist;
        let per_type: Vec<(String, i64)> = sqlx::query_as(
            "SELECT type, COUNT(*) FROM templates WHERE deleted_at IS NULL GROUP BY type",
        )
        .fetch_all(&mut *conn)
        .await?;
        for (kind, n) in per_type {
            if let Some(kind) = TemplateType::parse(&kind) {
                counts
                    .templates
                    .insert(kind, usize::try_from(n).unwrap_or(0));
            }
        }
        Ok(counts)
    }

    pub async fn step_statuses(&self) -> Result<Vec<StepStatus>, StoreError> {
        let info = self.info().await?;
        let framework = self.framework().await?;
        let counts = self.planning_counts().await?;
        Ok(steps::statuses(&info, &framework, &counts))
    }
}

/// Templates of another project, read without locking the folder (the project may be open in
/// another window) and without changing the database.
pub async fn templates_of(root: &Path) -> Result<Vec<Template>, StoreError> {
    if !folder::is_project_folder(root) {
        return Err(StoreError::NotAProject(root.to_path_buf()));
    }
    let options = SqliteConnectOptions::from_str("sqlite:")?
        .filename(folder::db_path(root))
        .read_only(true);
    let mut conn = SqliteConnection::connect_with(&options).await?;
    let has_table: Option<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'templates'",
    )
    .fetch_optional(&mut conn)
    .await?;
    let templates = match has_table {
        Some(_) => list_templates(&mut conn).await?,
        None => Vec::new(),
    };
    conn.close().await?;
    Ok(templates)
}
