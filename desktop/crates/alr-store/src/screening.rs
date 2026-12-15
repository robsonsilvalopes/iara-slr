//! Initial and final selections: screenings (human and AI), decisions per study, and the work of
//! the AI screening tasks (the web's `ProcessOpenRouterStudy`, `ProcessOllamaStudy`, and
//! `ProcessFinal*Study`).
//!
//! Both phases use the same rules; what changes are the tables (`initial_screenings`,
//! `final_screenings`), the studies covered (kept after the duplicates or included in the initial
//! selection), and the study's text in the prompt (abstract or the PDF's Markdown).

use alr_domain::llm::ReasoningEffort;
use std::collections::HashMap;
use std::path::PathBuf;

use alr_domain::screening::{
    self, human_origin, CriteriaMap, CriterionScore, Origin, PromptCriterion, PromptStudy, Scope,
    ScreeningError, ScreeningInput, ScreeningKind, ScreeningPhase,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqliteConnection, SqlitePool};

use crate::entity::{self, Entity, Fields};
use crate::planning::read_framework;
use crate::studies::{get_study, set_criteria, CriteriaPhase, StudyCriteria};
use crate::{ProjectStore, StoreError};

/// A screening of the initial or the final selection.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Screening {
    pub uuid: String,
    pub phase: ScreeningPhase,
    /// Creation order in the project (1, 2, 3...).
    pub number: i64,
    pub name: String,
    pub kind: ScreeningKind,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub template_uuid: Option<String>,
    pub template_name: Option<String>,
    pub temperature: Option<f64>,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub scope: Scope,
    pub calibration_uuid: Option<String>,
    pub reviewer_uuid: String,
    pub reviewer_name: Option<String>,
    pub date: String,
    pub created_at: String,
}

/// Progress of a screening over the studies it covers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreeningProgress {
    pub total: u32,
    /// With a decision or with an AI response (even if unreadable or with an error).
    pub answered: u32,
    pub included: u32,
    pub excluded: u32,
    /// AI responses without a readable decision (or with an error).
    pub unparsed: u32,
    pub cost: f64,
    pub tokens: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreeningSummary {
    #[serde(flatten)]
    pub screening: Screening,
    pub progress: ScreeningProgress,
}

/// A new screening and the model chosen in "My models" (name and the catalog's `reasoning` object,
/// to validate the effort).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewScreening {
    #[serde(flatten)]
    pub input: ScreeningInput,
    #[serde(default)]
    pub model_name: Option<String>,
    #[serde(default)]
    pub model_reasoning: Option<Value>,
}

/// The result of a screening for a study, as the study window shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyScreening {
    pub screening: Screening,
    /// The study is among those the screening covers.
    pub in_scope: bool,
    pub answered: bool,
    pub status: Option<bool>,
    pub criteria: StudyCriteria,
    /// Text of the AI's response.
    pub content: Option<String>,
    /// Scores by criterion that the AI gave (Likert templates).
    pub scores: Vec<CriterionScore>,
    /// Error of the last attempt, when the AI could not be called.
    pub error: Option<String>,
    pub input_ai: Option<String>,
    pub output_ai: Option<String>,
    pub duration_ms: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub reasoning_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub cost: Option<f64>,
}

/// A study on a screening's screen: that screening's decision and criteria for the study.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenedStudy {
    pub uuid: String,
    pub custom_id: String,
    pub name: String,
    pub year: Option<i64>,
    pub has_pdf: bool,
    /// There is a decision or an AI response (same rule as the progress).
    pub answered: bool,
    pub status: Option<bool>,
    /// The AI responded, but the decision could not be read, or the call failed.
    pub unparsed: bool,
    pub criteria: StudyCriteria,
}

/// Result of "include all N/A".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum IncludeNaOutcome {
    Included {
        count: u32,
    },
    /// There are studies that the calibration sent to human review: confirm to include them too.
    NeedsConfirmation {
        pending: u32,
    },
}

/// Row of a screening's spreadsheet.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenedRow {
    pub custom_id: String,
    pub title: String,
    pub status: Option<bool>,
    pub duration_ms: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub reasoning_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub cost: Option<f64>,
    pub input_ai: Option<String>,
    pub output_ai: Option<String>,
}

/// Row of the spreadsheet of studies included in the initial selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitialIncluded {
    pub custom_id: String,
    pub name: String,
    pub doi: Option<String>,
    pub abstract_text: Option<String>,
    pub link: Option<String>,
    /// "Decision source" column (`SampleCalibration::originLabel`).
    pub decision_source: String,
}

// ---------------------------------------------------------------- SQL

/// Table of the phase's screenings.
pub(crate) fn screenings_table(phase: ScreeningPhase) -> &'static str {
    match phase {
        ScreeningPhase::Initial => "initial_screenings",
        ScreeningPhase::Final => "final_screenings",
    }
}

/// Table of the per-study responses of the phase's screenings.
pub(crate) fn rows_table(phase: ScreeningPhase) -> &'static str {
    match phase {
        ScreeningPhase::Initial => "initial_screening_studies",
        ScreeningPhase::Final => "final_screening_studies",
    }
}

fn screenings_entity(phase: ScreeningPhase) -> Entity {
    match phase {
        ScreeningPhase::Initial => entity::INITIAL_SCREENINGS,
        ScreeningPhase::Final => entity::FINAL_SCREENINGS,
    }
}

fn rows_entity(phase: ScreeningPhase) -> Entity {
    match phase {
        ScreeningPhase::Initial => entity::INITIAL_SCREENING_STUDIES,
        ScreeningPhase::Final => entity::FINAL_SCREENING_STUDIES,
    }
}

fn criteria_phase(phase: ScreeningPhase) -> CriteriaPhase {
    match phase {
        ScreeningPhase::Initial => CriteriaPhase::Initial,
        ScreeningPhase::Final => CriteriaPhase::Final,
    }
}

/// `SELECT ... FROM` of the phase's screenings. The final one has no scope or calibration: the
/// columns come out fixed, so that both phases read the same row.
fn screening_select(phase: ScreeningPhase) -> String {
    let (scope, calibration) = match phase {
        ScreeningPhase::Initial => ("sc.scope", "sc.calibration_uuid"),
        ScreeningPhase::Final => ("'all'", "NULL"),
    };
    format!(
        "SELECT sc.uuid, sc.number, sc.name, sc.kind, sc.model_id, sc.model_name, \
         sc.template_uuid, t.name, sc.temperature, sc.reasoning_effort, {scope}, {calibration}, \
         sc.reviewer_uuid, r.name, sc.date, sc.created_at, '{}' \
         FROM {} sc \
         LEFT JOIN templates t ON t.uuid = sc.template_uuid AND t.deleted_at IS NULL \
         LEFT JOIN reviewers r ON r.uuid = sc.reviewer_uuid",
        phase.as_str(),
        screenings_table(phase)
    )
}

fn read_screening(row: &SqliteRow) -> Result<Screening, StoreError> {
    let kind: String = row.try_get(3)?;
    let scope: String = row.try_get(10)?;
    let effort: Option<String> = row.try_get(9)?;
    let phase: String = row.try_get(16)?;
    Ok(Screening {
        uuid: row.try_get(0)?,
        phase: ScreeningPhase::parse(&phase)
            .ok_or_else(|| StoreError::Corrupt(format!("screening phase: {phase}")))?,
        number: row.try_get(1)?,
        name: row.try_get(2)?,
        kind: ScreeningKind::parse(&kind)
            .ok_or_else(|| StoreError::Corrupt(format!("screening type: {kind}")))?,
        model_id: row.try_get(4)?,
        model_name: row.try_get(5)?,
        template_uuid: row.try_get(6)?,
        template_name: row.try_get(7)?,
        temperature: row.try_get(8)?,
        reasoning_effort: effort.as_deref().and_then(ReasoningEffort::parse),
        scope: Scope::parse(&scope)
            .ok_or_else(|| StoreError::Corrupt(format!("screening scope: {scope}")))?,
        calibration_uuid: row.try_get(11)?,
        reviewer_uuid: row.try_get(12)?,
        reviewer_name: row.try_get(13)?,
        date: row.try_get(14)?,
        created_at: row.try_get(15)?,
    })
}

pub(crate) async fn list_screenings(
    conn: &mut SqliteConnection,
    phase: ScreeningPhase,
) -> Result<Vec<Screening>, StoreError> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{} WHERE sc.deleted_at IS NULL ORDER BY sc.number",
        screening_select(phase)
    )))
    .fetch_all(conn)
    .await?;
    rows.iter().map(read_screening).collect()
}

/// The screening with that uuid, of any phase.
pub(crate) async fn get_screening(
    conn: &mut SqliteConnection,
    uuid: &str,
) -> Result<Screening, StoreError> {
    for phase in [ScreeningPhase::Initial, ScreeningPhase::Final] {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{} WHERE sc.uuid = ? AND sc.deleted_at IS NULL",
            screening_select(phase)
        )))
        .bind(uuid)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(row) = row {
            return read_screening(&row);
        }
    }
    Err(StoreError::NotFound)
}

/// The screening, which must be of the initial selection (calibration).
pub(crate) async fn get_initial_screening(
    conn: &mut SqliteConnection,
    uuid: &str,
) -> Result<Screening, StoreError> {
    let sc = get_screening(conn, uuid).await?;
    if sc.phase != ScreeningPhase::Initial {
        return Err(StoreError::NotFound);
    }
    Ok(sc)
}

/// Condition (over `studies s`) of the phase's studies: those kept after the duplicates (initial)
/// or those included in the initial selection (final, like `FinalScreening::pendingStudies`).
pub(crate) fn phase_clause(phase: ScreeningPhase) -> &'static str {
    match phase {
        ScreeningPhase::Initial => "s.deleted_at IS NULL AND s.duplicates_status = 1",
        ScreeningPhase::Final => "s.deleted_at IS NULL AND s.initial_status = 1",
    }
}

/// Condition (over `studies s`) of the studies a screening covers. In the initial selection,
/// depending on the scope, only those of the sample or only those outside it
/// (`InitialScreening::scopedStudies`). It always has one parameter: the calibration's uuid.
pub(crate) fn scope_clause(phase: ScreeningPhase, scope: Scope) -> String {
    let base = phase_clause(phase);
    if phase == ScreeningPhase::Final {
        return format!("{base} AND ? IS NOT NULL");
    }
    let sample = "SELECT study_uuid FROM initial_calibration_studies \
                  WHERE calibration_uuid = ? AND deleted_at IS NULL";
    match scope {
        // The parameter filters nothing here; it exists so that every scope has the same one.
        Scope::All => format!("{base} AND ? IS NOT NULL"),
        Scope::Sample => format!("{base} AND s.uuid IN ({sample})"),
        Scope::Rest => format!("{base} AND s.uuid NOT IN ({sample})"),
    }
}

fn scope_bind(screening: &Screening) -> String {
    screening.calibration_uuid.clone().unwrap_or_default()
}

pub(crate) async fn progress(
    conn: &mut SqliteConnection,
    screening: &Screening,
) -> Result<ScreeningProgress, StoreError> {
    type Sums = (
        i64,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        f64,
        f64,
    );
    let sql = format!(
        "SELECT COUNT(*), SUM(r.status IS NOT NULL OR r.output_ai IS NOT NULL), \
         SUM(r.status = 1), SUM(r.status = 0), SUM(r.status IS NULL AND r.output_ai IS NOT NULL), \
         TOTAL(r.cost), TOTAL(r.total_tokens) \
         FROM studies s LEFT JOIN {} r \
         ON r.study_uuid = s.uuid AND r.screening_uuid = ? AND r.deleted_at IS NULL \
         WHERE {}",
        rows_table(screening.phase),
        scope_clause(screening.phase, screening.scope)
    );
    let (total, answered, included, excluded, unparsed, cost, tokens): Sums =
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(&screening.uuid)
            .bind(scope_bind(screening))
            .fetch_one(conn)
            .await?;
    let n = |v: Option<i64>| u32::try_from(v.unwrap_or(0)).unwrap_or(0);
    Ok(ScreeningProgress {
        total: n(Some(total)),
        answered: n(answered),
        included: n(included),
        excluded: n(excluded),
        unparsed: n(unparsed),
        cost,
        tokens: tokens as i64,
    })
}

/// Studies the screening covers, in natural order of the code. With `only_pending`, only those that
/// do not have a decision in this screening yet (the web's "process pending").
pub(crate) async fn scoped_studies(
    conn: &mut SqliteConnection,
    screening: &Screening,
    only_pending: bool,
) -> Result<Vec<String>, StoreError> {
    let pending = if only_pending {
        format!(
            " AND s.uuid NOT IN (SELECT study_uuid FROM {} \
             WHERE screening_uuid = ? AND deleted_at IS NULL AND status IS NOT NULL)",
            rows_table(screening.phase)
        )
    } else {
        " AND ? IS NOT NULL".to_string()
    };
    let sql = format!(
        "SELECT s.uuid FROM studies s WHERE {}{pending} ORDER BY {}",
        scope_clause(screening.phase, screening.scope),
        crate::studies::order_by(crate::SortKey::CustomId, false)
    );
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(scope_bind(screening))
        .bind(&screening.uuid)
        .fetch_all(conn)
        .await?)
}

fn screening_criteria_entity(inclusion: bool) -> Entity {
    if inclusion {
        entity::SCREENING_INCLUSION_CRITERIA
    } else {
        entity::SCREENING_EXCLUSION_CRITERIA
    }
}

/// Criteria that a screening marked on a study.
async fn screening_criteria(
    conn: &mut SqliteConnection,
    screening: &str,
    study: &str,
) -> Result<StudyCriteria, StoreError> {
    let mut out = StudyCriteria::default();
    for inclusion in [true, false] {
        let (table, criteria) = if inclusion {
            ("screening_inclusion_criteria", "inclusion_criteria")
        } else {
            ("screening_exclusion_criteria", "exclusion_criteria")
        };
        let ids: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT p.criterion_uuid FROM {table} p \
             JOIN {criteria} c ON c.uuid = p.criterion_uuid AND c.deleted_at IS NULL \
             WHERE p.screening_uuid = ? AND p.study_uuid = ? AND p.deleted_at IS NULL \
             ORDER BY c.rowid"
        )))
        .bind(screening)
        .bind(study)
        .fetch_all(&mut *conn)
        .await?;
        if inclusion {
            out.inclusion = ids;
        } else {
            out.exclusion = ids;
        }
    }
    Ok(out)
}

/// Leaves exactly the given criteria marked in the screening: the inclusion ones on an included
/// study, the exclusion ones on an excluded study, and none without a decision.
pub(crate) async fn set_screening_criteria(
    conn: &mut SqliteConnection,
    phase: ScreeningPhase,
    screening: &str,
    study: &str,
    status: Option<bool>,
    criteria: &[String],
    actor: &str,
) -> Result<(), StoreError> {
    for inclusion in [true, false] {
        let e = screening_criteria_entity(inclusion);
        let (table, criteria_table) = if inclusion {
            ("screening_inclusion_criteria", "inclusion_criteria")
        } else {
            ("screening_exclusion_criteria", "exclusion_criteria")
        };
        let wanted: &[String] = if status == Some(inclusion) {
            criteria
        } else {
            &[]
        };
        let current: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT uuid, criterion_uuid FROM {table} \
             WHERE screening_uuid = ? AND study_uuid = ? AND deleted_at IS NULL"
        )))
        .bind(screening)
        .bind(study)
        .fetch_all(&mut *conn)
        .await?;
        for (pivot, criterion) in &current {
            if !wanted.contains(criterion) {
                entity::soft_delete(conn, e, pivot, actor).await?;
            }
        }
        for criterion in wanted {
            if current.iter().any(|(_, c)| c == criterion) {
                continue;
            }
            let exists: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT uuid FROM {criteria_table} WHERE uuid = ? AND deleted_at IS NULL"
            )))
            .bind(criterion)
            .fetch_optional(&mut *conn)
            .await?;
            if exists.is_none() {
                return Err(StoreError::NotFound);
            }
            let fields: Fields = vec![
                ("phase", json!(criteria_phase(phase).as_str())),
                ("screening_uuid", json!(screening)),
                ("study_uuid", json!(study)),
                ("criterion_uuid", json!(criterion)),
            ];
            entity::insert(conn, e, &fields, actor).await?;
        }
    }
    Ok(())
}

async fn screening_row_uuid(
    conn: &mut SqliteConnection,
    phase: ScreeningPhase,
    screening: &str,
    study: &str,
) -> Result<Option<String>, StoreError> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT uuid FROM {} \
         WHERE screening_uuid = ? AND study_uuid = ? AND deleted_at IS NULL",
        rows_table(phase)
    )))
    .bind(screening)
    .bind(study)
    .fetch_optional(conn)
    .await?)
}

/// Creates or updates the screening's row for the study.
pub(crate) async fn upsert_screening_row(
    conn: &mut SqliteConnection,
    phase: ScreeningPhase,
    screening: &str,
    study: &str,
    fields: Fields,
    actor: &str,
) -> Result<(), StoreError> {
    match screening_row_uuid(conn, phase, screening, study).await? {
        Some(uuid) => {
            entity::update(conn, rows_entity(phase), &uuid, &fields, actor).await?;
        }
        None => {
            let mut all: Fields = vec![
                ("screening_uuid", json!(screening)),
                ("study_uuid", json!(study)),
            ];
            all.extend(fields);
            entity::insert(conn, rows_entity(phase), &all, actor).await?;
        }
    }
    Ok(())
}

/// The project's inclusion and exclusion criteria as they go into the prompt, in creation order.
pub(crate) async fn prompt_criteria(
    conn: &mut SqliteConnection,
) -> Result<(Vec<PromptCriterion>, Vec<PromptCriterion>), StoreError> {
    let mut out = (Vec::new(), Vec::new());
    for inclusion in [true, false] {
        let (table, column) = if inclusion {
            ("inclusion_criteria", "inclusion_criteria")
        } else {
            ("exclusion_criteria", "exclusion_criteria")
        };
        let rows: Vec<(String, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT uuid, custom_id, {column} FROM {table} WHERE deleted_at IS NULL ORDER BY rowid"
        )))
        .fetch_all(&mut *conn)
        .await?;
        let list = rows
            .into_iter()
            .map(|(uuid, custom_id, text)| PromptCriterion {
                uuid,
                custom_id,
                text,
            })
            .collect();
        if inclusion {
            out.0 = list;
        } else {
            out.1 = list;
        }
    }
    Ok(out)
}

/// The error stored when the AI could not be called (`{"error": "..."}`, like the web).
fn output_error(output: Option<&str>) -> Option<String> {
    let value: Value = serde_json::from_str(output?).ok()?;
    let object = value.as_object()?;
    if object.contains_key("choices") || object.contains_key("message") {
        return None;
    }
    match object.get("error")? {
        Value::String(s) => Some(s.clone()),
        Value::Object(o) => o
            .get("message")
            .and_then(Value::as_str)
            .map(String::from)
            .or_else(|| Some(Value::Object(o.clone()).to_string())),
        other => Some(other.to_string()),
    }
}

pub(crate) fn valid_date(date: &str) -> Result<String, ScreeningError> {
    let date = date.trim();
    jiff::civil::Date::strptime("%Y-%m-%d", date)
        .map(|d| d.strftime("%Y-%m-%d").to_string())
        .map_err(|_| ScreeningError::InvalidDate)
}

pub(crate) fn today() -> String {
    jiff::ZonedDateTime::now().strftime("%Y-%m-%d").to_string()
}

pub(crate) async fn read_origin(
    conn: &mut SqliteConnection,
    study: &str,
) -> Result<(Option<bool>, Option<Origin>, Option<String>), StoreError> {
    let (status, origin, comment): (Option<bool>, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT initial_status, initial_origin, initial_comment FROM studies \
             WHERE uuid = ? AND deleted_at IS NULL",
    )
    .bind(study)
    .fetch_optional(conn)
    .await?
    .ok_or(StoreError::NotFound)?;
    Ok((status, origin.as_deref().and_then(Origin::parse), comment))
}

/// Studies kept after the duplicates, without a decision, that the calibration sent to review.
pub(crate) async fn pending_review_count(conn: &mut SqliteConnection) -> Result<u32, StoreError> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM studies WHERE deleted_at IS NULL AND duplicates_status = 1 \
         AND initial_origin = 'review' AND initial_status IS NULL",
    )
    .fetch_one(conn)
    .await?;
    Ok(u32::try_from(n).unwrap_or(0))
}

// ---------------------------------------------------------------- AI tasks

/// What an AI screening task needs to call the model.
#[derive(Debug, Clone)]
pub struct ScreeningWork {
    pub phase: ScreeningPhase,
    pub kind: ScreeningKind,
    pub model_id: String,
    pub prompt: String,
    pub temperature: Option<f64>,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub criteria: CriteriaMap,
}

/// What to do with a screening task before calling the AI.
#[derive(Debug, Clone)]
pub enum Prepared {
    Ready(ScreeningWork),
    /// Final selection: the study already has a decision in this screening (a task repeated in the
    /// queue does not pay again or overwrite the decision).
    AlreadyDecided,
    /// Final selection: the study has no text (no PDF, a PDF without text, or one that did not
    /// convert). It stays pending, without calling the AI: it is not an exclusion by the criteria.
    NoFullText {
        reason: String,
    },
    /// Final selection: the PDF is still being converted to Markdown; try later.
    TextPending,
}

/// The AI's response for a study, ready to store.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScreeningOutcome {
    pub status: Option<bool>,
    pub input_ai: Option<String>,
    pub output_ai: Option<String>,
    pub duration_ms: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub reasoning_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub cost: Option<f64>,
    /// Criteria with a score of 6 or 7 that match the decision.
    pub criteria: Vec<String>,
}

impl ScreeningOutcome {
    /// Final failure when calling the AI: no decision, with the error in the response (like the
    /// web).
    pub fn failure(prompt: Option<String>, message: &str) -> Self {
        Self {
            input_ai: Some(prompt.unwrap_or_else(|| "No AI input available".into())),
            output_ai: Some(json!({ "error": message }).to_string()),
            ..Self::default()
        }
    }

    /// Study without text in the final selection: empty row, zero cost (like the web).
    pub fn no_text() -> Self {
        Self {
            cost: Some(0.0),
            ..Self::default()
        }
    }
}

/// The full text of a study for the prompt (`StudyMarkdown::fullTextFor`): the Markdown generated
/// from the PDF. `Err` says why there is no text; `Ok(None)`, that the conversion has not run yet.
pub(crate) async fn full_text(
    conn: &mut SqliteConnection,
    root: &std::path::Path,
    study: &alr_domain::studies::Study,
) -> Result<Result<Option<String>, String>, StoreError> {
    let Some(pdf) = &study.pdf_path else {
        return Ok(Err("No PDF available for this study.".into()));
    };
    if let Some(md) = &study.md_path {
        return Ok(match std::fs::read_to_string(root.join(md)) {
            Ok(text) if text.trim().is_empty() => {
                Err("PDF file available but no text was extracted.".into())
            }
            Ok(text) => Ok(Some(text)),
            Err(e) => Err(format!(
                "PDF file available but text extraction failed. {e}"
            )),
        });
    }
    let failure: Option<String> = sqlx::query_scalar(
        "SELECT reason FROM markdown_failures WHERE study_uuid = ? AND pdf_path = ?",
    )
    .bind(&study.uuid)
    .bind(pdf)
    .fetch_optional(conn)
    .await?;
    Ok(match failure {
        Some(reason) => Err(format!(
            "PDF file available but text extraction failed. {reason}"
        )),
        None => Ok(None),
    })
}

/// Database access for the screening tasks, which run outside the interface's commands.
#[derive(Clone)]
pub struct ScreeningJobs {
    pool: SqlitePool,
    root: PathBuf,
    actor: String,
}

impl ScreeningJobs {
    /// Builds the study's prompt with the template, the framework, and the current criteria of the
    /// project. In the final selection, the study's text is the PDF's Markdown.
    pub async fn prepare(&self, screening: &str, study: &str) -> Result<Prepared, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let sc = get_screening(&mut conn, screening).await?;
        if !sc.kind.is_ai() {
            return Err(StoreError::Corrupt(
                "a human screening is not processed by AI".into(),
            ));
        }
        let model_id = sc.model_id.clone().ok_or(ScreeningError::ModelRequired)?;
        let template_uuid = sc
            .template_uuid
            .clone()
            .ok_or(ScreeningError::TemplateRequired)?;
        let template: String = sqlx::query_scalar(
            "SELECT template FROM templates WHERE uuid = ? AND deleted_at IS NULL",
        )
        .bind(&template_uuid)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(ScreeningError::TemplateRequired)?;
        let s = get_study(&mut conn, study).await?;
        let full = if sc.phase == ScreeningPhase::Final {
            let decided: Option<i64> = sqlx::query_scalar(
                "SELECT 1 FROM final_screening_studies WHERE screening_uuid = ? \
                 AND study_uuid = ? AND deleted_at IS NULL AND status IS NOT NULL",
            )
            .bind(screening)
            .bind(study)
            .fetch_optional(&mut *conn)
            .await?;
            if decided.is_some() {
                return Ok(Prepared::AlreadyDecided);
            }
            match full_text(&mut conn, &self.root, &s).await? {
                Ok(Some(text)) => Some(text),
                Ok(None) => return Ok(Prepared::TextPending),
                Err(reason) => return Ok(Prepared::NoFullText { reason }),
            }
        } else {
            None
        };
        let framework = read_framework(&mut conn).await?;
        let (inclusion, exclusion) = prompt_criteria(&mut conn).await?;
        let prompt = screening::build_prompt(
            &template,
            &PromptStudy {
                custom_id: s.custom_id,
                title: s.name,
                abstract_text: s.abstract_text,
                full_text: full,
            },
            &framework.text(),
            &inclusion,
            &exclusion,
        );
        Ok(Prepared::Ready(ScreeningWork {
            phase: sc.phase,
            kind: sc.kind,
            model_id,
            prompt,
            temperature: sc.temperature,
            reasoning_effort: sc.reasoning_effort,
            criteria: CriteriaMap::new(&inclusion, &exclusion),
        }))
    }

    /// The prompt that would be sent, to store along with an error.
    pub async fn prompt(&self, screening: &str, study: &str) -> Option<String> {
        match self.prepare(screening, study).await {
            Ok(Prepared::Ready(work)) => Some(work.prompt),
            _ => None,
        }
    }

    /// Stores the response (the web's `updateOrInsert`) and the criteria the AI found applicable.
    pub async fn save(
        &self,
        screening: &str,
        study: &str,
        outcome: &ScreeningOutcome,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        // The screening or the study may have been deleted while the AI was answering.
        let sc = get_screening(&mut tx, screening).await?;
        get_study(&mut tx, study).await?;
        let fields: Fields = vec![
            ("status", json!(outcome.status)),
            ("input_ai", json!(outcome.input_ai)),
            ("output_ai", json!(outcome.output_ai)),
            ("duration_ms", json!(outcome.duration_ms)),
            ("input_tokens", json!(outcome.input_tokens)),
            ("output_tokens", json!(outcome.output_tokens)),
            ("reasoning_tokens", json!(outcome.reasoning_tokens)),
            ("total_tokens", json!(outcome.total_tokens)),
            ("cost", json!(outcome.cost)),
        ];
        upsert_screening_row(&mut tx, sc.phase, screening, study, fields, &self.actor).await?;
        set_screening_criteria(
            &mut tx,
            sc.phase,
            screening,
            study,
            outcome.status,
            &outcome.criteria,
            &self.actor,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

// ---------------------------------------------------------------- commands

/// Row of the spreadsheet of studies included in the final selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinalIncluded {
    pub custom_id: String,
    pub name: String,
    pub doi: Option<String>,
    pub abstract_text: Option<String>,
    pub link: Option<String>,
}

impl ProjectStore {
    pub fn screening_jobs(&self) -> ScreeningJobs {
        ScreeningJobs {
            pool: self.pool.clone(),
            root: self.root().to_path_buf(),
            actor: self.actor.uuid.clone(),
        }
    }

    pub async fn screenings(
        &self,
        phase: ScreeningPhase,
    ) -> Result<Vec<ScreeningSummary>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let list = list_screenings(&mut conn, phase).await?;
        let mut out = Vec::with_capacity(list.len());
        for screening in list {
            let progress = progress(&mut conn, &screening).await?;
            out.push(ScreeningSummary {
                screening,
                progress,
            });
        }
        Ok(out)
    }

    pub async fn screening(&self, uuid: &str) -> Result<ScreeningSummary, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let screening = get_screening(&mut conn, uuid).await?;
        let progress = progress(&mut conn, &screening).await?;
        Ok(ScreeningSummary {
            screening,
            progress,
        })
    }

    /// Creates a screening (the web's `store`). In the initial selection, a screening of the sample
    /// needs the calibration turned on and drawn; the rest is only created when an approved
    /// configuration is applied. The final one always covers every study included in the initial
    /// selection.
    pub async fn add_screening(
        &self,
        phase: ScreeningPhase,
        new: NewScreening,
    ) -> Result<Screening, StoreError> {
        let input = new.input.normalized(new.model_reasoning.as_ref())?;
        let date = valid_date(&input.date)?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(template) = &input.template_uuid {
            let kind: Option<String> = sqlx::query_scalar(
                "SELECT type FROM templates WHERE uuid = ? AND deleted_at IS NULL",
            )
            .bind(template)
            .fetch_optional(&mut *tx)
            .await?;
            if kind.as_deref() != Some(phase.as_str()) {
                return Err(ScreeningError::InvalidTemplate.into());
            }
        }
        let calibration = match (phase, input.scope) {
            (ScreeningPhase::Final, _) | (_, Scope::All) => None,
            (_, Scope::Rest) => return Err(ScreeningError::RestNotAllowed.into()),
            (_, Scope::Sample) => {
                let enabled: bool =
                    sqlx::query_scalar("SELECT sample_calibration FROM project WHERE id = 1")
                        .fetch_one(&mut *tx)
                        .await?;
                let calibration = crate::calibration::current_uuid(&mut tx).await?;
                match calibration {
                    Some(c) if enabled => Some(c),
                    _ => return Err(ScreeningError::SampleRequired.into()),
                }
            }
        };
        let number = next_number(&mut tx, phase).await?;
        let model_name = if input.kind.is_ai() {
            new.model_name.or_else(|| input.model_id.clone())
        } else {
            None
        };
        let mut fields: Fields = vec![
            ("number", json!(number)),
            ("name", json!(input.name)),
            ("kind", json!(input.kind.as_str())),
            ("model_id", json!(input.model_id)),
            ("model_name", json!(model_name)),
            ("template_uuid", json!(input.template_uuid)),
            ("temperature", json!(input.temperature)),
            (
                "reasoning_effort",
                json!(input.reasoning_effort.map(ReasoningEffort::as_str)),
            ),
            ("reviewer_uuid", json!(self.actor.uuid)),
            ("date", json!(date)),
            ("executor", json!(self.executor_for(input.kind.is_ai()))),
        ];
        if phase == ScreeningPhase::Initial {
            fields.push(("scope", json!(input.scope.as_str())));
            fields.push(("calibration_uuid", json!(calibration)));
        }
        let uuid =
            entity::insert(&mut tx, screenings_entity(phase), &fields, &self.actor.uuid).await?;
        let screening = get_screening(&mut tx, &uuid).await?;
        tx.commit().await?;
        Ok(screening)
    }

    /// Only the date changes after creation (the web's `update`): the model, template, temperature,
    /// and effort describe how the studies were screened.
    pub async fn update_screening_date(
        &self,
        uuid: &str,
        date: &str,
    ) -> Result<Screening, StoreError> {
        let date = valid_date(date)?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let sc = get_screening(&mut tx, uuid).await?;
        entity::update(
            &mut tx,
            screenings_entity(sc.phase),
            uuid,
            &[("date", json!(date))],
            &self.actor.uuid,
        )
        .await?;
        let screening = get_screening(&mut tx, uuid).await?;
        tx.commit().await?;
        Ok(screening)
    }

    /// Deletes the screening with its responses and the criteria it marked. The studies' decisions
    /// stay (the consolidated ones remain valid, as on the web).
    pub async fn delete_screening(&self, uuid: &str) -> Result<(), StoreError> {
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let sc = get_screening(&mut tx, uuid).await?;
        for (e, table) in [
            (rows_entity(sc.phase), rows_table(sc.phase)),
            (
                entity::SCREENING_INCLUSION_CRITERIA,
                "screening_inclusion_criteria",
            ),
            (
                entity::SCREENING_EXCLUSION_CRITERIA,
                "screening_exclusion_criteria",
            ),
        ] {
            let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT uuid FROM {table} WHERE screening_uuid = ? AND deleted_at IS NULL"
            )))
            .bind(uuid)
            .fetch_all(&mut *tx)
            .await?;
            for row in rows {
                entity::soft_delete(&mut tx, e, &row, actor).await?;
            }
        }
        if sc.phase == ScreeningPhase::Initial {
            let approved: Vec<String> = sqlx::query_scalar(
                "SELECT uuid FROM initial_calibrations \
                 WHERE approved_screening_uuid = ? AND deleted_at IS NULL",
            )
            .bind(uuid)
            .fetch_all(&mut *tx)
            .await?;
            for calibration in approved {
                entity::update(
                    &mut tx,
                    entity::INITIAL_CALIBRATIONS,
                    &calibration,
                    &[("approved_screening_uuid", Value::Null)],
                    actor,
                )
                .await?;
            }
        }
        entity::soft_delete(&mut tx, screenings_entity(sc.phase), uuid, actor).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Studies to send to the AI: all those the screening covers or only those without a decision.
    pub async fn screening_targets(
        &self,
        uuid: &str,
        only_pending: bool,
    ) -> Result<Vec<String>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let screening = get_screening(&mut conn, uuid).await?;
        if !screening.kind.is_ai() {
            return Ok(Vec::new());
        }
        let table = screenings_entity(screening.phase).table;
        self.ensure_executor(&mut conn, table, uuid).await?;
        scoped_studies(&mut conn, &screening, only_pending).await
    }

    /// Decision of a screening for a study (`updateScreeningStatus`), with the criteria of the
    /// decision's type.
    pub async fn set_screening_decision(
        &self,
        screening: &str,
        study: &str,
        status: Option<bool>,
        criteria: &[String],
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let sc = get_screening(&mut tx, screening).await?;
        get_study(&mut tx, study).await?;
        upsert_screening_row(
            &mut tx,
            sc.phase,
            screening,
            study,
            vec![("status", json!(status))],
            &self.actor.uuid,
        )
        .await?;
        set_screening_criteria(
            &mut tx,
            sc.phase,
            screening,
            study,
            status,
            criteria,
            &self.actor.uuid,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Every screening of the phase with each one's result for the study.
    pub async fn study_screenings(
        &self,
        phase: ScreeningPhase,
        study: &str,
    ) -> Result<Vec<StudyScreening>, StoreError> {
        type Result6 = (
            Option<bool>,
            Option<String>,
            Option<String>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<f64>,
        );
        let mut conn = self.pool.acquire().await?;
        get_study(&mut conn, study).await?;
        let mut out = Vec::new();
        for screening in list_screenings(&mut conn, phase).await? {
            let in_scope: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT EXISTS (SELECT 1 FROM studies s WHERE s.uuid = ? AND {})",
                scope_clause(phase, screening.scope)
            )))
            .bind(study)
            .bind(scope_bind(&screening))
            .fetch_one(&mut *conn)
            .await?;
            let row: Option<Result6> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT status, input_ai, output_ai, duration_ms, input_tokens, output_tokens, \
                 reasoning_tokens, total_tokens, cost FROM {} \
                 WHERE screening_uuid = ? AND study_uuid = ? AND deleted_at IS NULL",
                rows_table(phase)
            )))
            .bind(&screening.uuid)
            .bind(study)
            .fetch_optional(&mut *conn)
            .await?;
            let criteria = screening_criteria(&mut conn, &screening.uuid, study).await?;
            let (status, input, output, duration, inp, outp, reasoning, total, cost) =
                row.clone().unwrap_or_default();
            let error = output_error(output.as_deref());
            let content = if error.is_some() {
                None
            } else {
                screening::message_content(output.as_deref())
            };
            out.push(StudyScreening {
                in_scope,
                answered: row.is_some() && (status.is_some() || output.is_some()),
                status,
                criteria,
                scores: screening::parse_criteria(output.as_deref()),
                content,
                error,
                input_ai: input,
                output_ai: output,
                duration_ms: duration,
                input_tokens: inp,
                output_tokens: outp,
                reasoning_tokens: reasoning,
                total_tokens: total,
                cost,
                screening,
            });
        }
        Ok(out)
    }

    /// The studies the screening covers, in natural order of the code, with its decision and
    /// criteria (the screening's screen, `initial_screening` / `final_screening` on the web).
    pub async fn screening_studies(&self, uuid: &str) -> Result<Vec<ScreenedStudy>, StoreError> {
        type Row = (
            String,
            String,
            String,
            Option<i64>,
            bool,
            bool,
            Option<bool>,
            bool,
        );
        let mut conn = self.pool.acquire().await?;
        let screening = get_screening(&mut conn, uuid).await?;
        let sql = format!(
            "SELECT s.uuid, s.custom_id, s.name, s.year, s.pdf_path IS NOT NULL,              r.uuid IS NOT NULL AND (r.status IS NOT NULL OR r.output_ai IS NOT NULL),              r.status, r.uuid IS NOT NULL AND r.status IS NULL AND r.output_ai IS NOT NULL              FROM studies s LEFT JOIN {} r              ON r.study_uuid = s.uuid AND r.screening_uuid = ? AND r.deleted_at IS NULL              WHERE {} ORDER BY {}",
            rows_table(screening.phase),
            scope_clause(screening.phase, screening.scope),
            crate::studies::order_by(crate::SortKey::CustomId, false)
        );
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(uuid)
            .bind(scope_bind(&screening))
            .fetch_all(&mut *conn)
            .await?;
        // The screening's criteria all at once, by study.
        let mut criteria: HashMap<String, StudyCriteria> = HashMap::new();
        for inclusion in [true, false] {
            let (table, list) = if inclusion {
                ("screening_inclusion_criteria", "inclusion_criteria")
            } else {
                ("screening_exclusion_criteria", "exclusion_criteria")
            };
            let pairs: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT p.study_uuid, p.criterion_uuid FROM {table} p                  JOIN {list} c ON c.uuid = p.criterion_uuid AND c.deleted_at IS NULL                  WHERE p.screening_uuid = ? AND p.deleted_at IS NULL ORDER BY c.rowid"
            )))
            .bind(uuid)
            .fetch_all(&mut *conn)
            .await?;
            for (study, criterion) in pairs {
                let entry = criteria.entry(study).or_default();
                if inclusion {
                    entry.inclusion.push(criterion);
                } else {
                    entry.exclusion.push(criterion);
                }
            }
        }
        Ok(rows
            .into_iter()
            .map(
                |(uuid, custom_id, name, year, has_pdf, answered, status, unparsed)| {
                    ScreenedStudy {
                        criteria: criteria.remove(&uuid).unwrap_or_default(),
                        uuid,
                        custom_id,
                        name,
                        year,
                        has_pdf,
                        answered,
                        status,
                        unparsed,
                    }
                },
            )
            .collect())
    }

    /// The study's initial selection decision (`updateInitialStatus`): status, criteria of the
    /// decision's type, and comment (empty deletes it). A person decides: the source follows
    /// `Study::humanOrigin`.
    pub async fn set_initial_decision(
        &self,
        uuid: &str,
        status: Option<bool>,
        criteria: &[String],
        comment: Option<&str>,
    ) -> Result<alr_domain::studies::Study, StoreError> {
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let (previous, origin, _) = read_origin(&mut tx, uuid).await?;
        let comment = comment.map(str::trim).filter(|c| !c.is_empty());
        let mut fields: Fields = vec![
            ("initial_status", json!(status)),
            ("initial_comment", json!(comment)),
        ];
        if previous != status {
            fields.push((
                "initial_origin",
                json!(human_origin(origin, status).map(Origin::as_str)),
            ));
        }
        entity::update(&mut tx, entity::STUDIES, uuid, &fields, actor).await?;
        set_decision_criteria(
            &mut tx,
            uuid,
            CriteriaPhase::Initial,
            status,
            criteria,
            actor,
        )
        .await?;
        let study = get_study(&mut tx, uuid).await?;
        tx.commit().await?;
        Ok(study)
    }

    /// The study's final selection decision (`updateFinalStatus`): status, criteria of the
    /// decision's type, and comment (empty deletes it).
    pub async fn set_final_decision(
        &self,
        uuid: &str,
        status: Option<bool>,
        criteria: &[String],
        comment: Option<&str>,
    ) -> Result<alr_domain::studies::Study, StoreError> {
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        get_study(&mut tx, uuid).await?;
        let comment = comment.map(str::trim).filter(|c| !c.is_empty());
        let fields: Fields = vec![
            ("final_status", json!(status)),
            ("final_comment", json!(comment)),
        ];
        entity::update(&mut tx, entity::STUDIES, uuid, &fields, actor).await?;
        set_decision_criteria(&mut tx, uuid, CriteriaPhase::Final, status, criteria, actor).await?;
        let study = get_study(&mut tx, uuid).await?;
        tx.commit().await?;
        Ok(study)
    }

    /// The comment and the source of the study's initial selection decision.
    pub async fn initial_note(
        &self,
        uuid: &str,
    ) -> Result<(Option<Origin>, Option<String>), StoreError> {
        let mut conn = self.pool.acquire().await?;
        let (_, origin, comment) = read_origin(&mut conn, uuid).await?;
        Ok((origin, comment))
    }

    /// The comment of the study's final selection decision.
    pub async fn final_note(&self, uuid: &str) -> Result<Option<String>, StoreError> {
        let comment: Option<Option<String>> = sqlx::query_scalar(
            "SELECT final_comment FROM studies WHERE uuid = ? AND deleted_at IS NULL",
        )
        .bind(uuid)
        .fetch_optional(&self.pool)
        .await?;
        comment.ok_or(StoreError::NotFound)
    }

    /// "Include all N/A" (`includeInitialNa`): the studies kept after the duplicates without a
    /// decision become included, with the source `na_bulk`. Those flagged for review by the
    /// calibration only with confirmation.
    pub async fn include_initial_na(
        &self,
        confirm_flagged: bool,
    ) -> Result<IncludeNaOutcome, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let pending = pending_review_count(&mut tx).await?;
        if pending > 0 && !confirm_flagged {
            return Ok(IncludeNaOutcome::NeedsConfirmation { pending });
        }
        let uuids: Vec<String> = sqlx::query_scalar(
            "SELECT uuid FROM studies WHERE deleted_at IS NULL AND duplicates_status = 1 \
             AND initial_status IS NULL",
        )
        .fetch_all(&mut *tx)
        .await?;
        for uuid in &uuids {
            entity::update(
                &mut tx,
                entity::STUDIES,
                uuid,
                &[
                    ("initial_status", json!(true)),
                    ("initial_origin", json!(Origin::NaBulk.as_str())),
                ],
                &self.actor.uuid,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(IncludeNaOutcome::Included {
            count: u32::try_from(uuids.len()).unwrap_or(0),
        })
    }

    /// Agreement (Cohen's kappa) between two screenings on the studies that both decided, with the
    /// disagreements in natural order of the code.
    pub async fn compare_screenings(
        &self,
        first: &str,
        second: &str,
    ) -> Result<alr_domain::calibration::Agreement, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let mut lists = Vec::new();
        for uuid in [first, second] {
            let sc = get_screening(&mut conn, uuid).await?;
            let rows: Vec<(String, bool)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT s.uuid, r.status FROM {} r \
                 JOIN studies s ON s.uuid = r.study_uuid AND s.deleted_at IS NULL \
                 WHERE r.screening_uuid = ? AND r.deleted_at IS NULL AND r.status IS NOT NULL \
                 ORDER BY {}",
                rows_table(sc.phase),
                crate::studies::order_by(crate::SortKey::CustomId, false)
            )))
            .bind(uuid)
            .fetch_all(&mut *conn)
            .await?;
            lists.push(rows);
        }
        Ok(alr_domain::calibration::agreement(&lists[0], &lists[1]))
    }

    pub async fn pending_review(&self) -> Result<u32, StoreError> {
        let mut conn = self.pool.acquire().await?;
        pending_review_count(&mut conn).await
    }

    /// Rows of a screening's spreadsheet (`downloadStudiesXls`): the studies with a response or a
    /// decision, in natural order of the code.
    pub async fn screening_export(
        &self,
        uuid: &str,
    ) -> Result<(Screening, Vec<ScreenedRow>), StoreError> {
        let mut conn = self.pool.acquire().await?;
        let screening = get_screening(&mut conn, uuid).await?;
        let sql = format!(
            "SELECT s.custom_id, s.name, r.status, r.duration_ms, r.input_tokens, \
             r.output_tokens, r.reasoning_tokens, r.total_tokens, r.cost, r.input_ai, r.output_ai \
             FROM {} r JOIN studies s ON s.uuid = r.study_uuid \
             WHERE r.screening_uuid = ? AND r.deleted_at IS NULL AND s.deleted_at IS NULL \
             ORDER BY {}",
            rows_table(screening.phase),
            crate::studies::order_by(crate::SortKey::CustomId, false)
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(uuid)
            .fetch_all(&mut *conn)
            .await?;
        let rows = rows
            .iter()
            .map(|r| {
                Ok(ScreenedRow {
                    custom_id: r.try_get(0)?,
                    title: r.try_get(1)?,
                    status: r.try_get(2)?,
                    duration_ms: r.try_get(3)?,
                    input_tokens: r.try_get(4)?,
                    output_tokens: r.try_get(5)?,
                    reasoning_tokens: r.try_get(6)?,
                    total_tokens: r.try_get(7)?,
                    cost: r.try_get(8)?,
                    input_ai: r.try_get(9)?,
                    output_ai: r.try_get(10)?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        Ok((screening, rows))
    }

    /// Studies included in the initial selection, for the spreadsheet (`downloadInitialIncluded`).
    pub async fn initial_included(&self) -> Result<Vec<InitialIncluded>, StoreError> {
        let sql = format!(
            "SELECT s.custom_id, s.name, s.doi, s.abstract, s.link, s.initial_origin FROM studies s \
             WHERE s.deleted_at IS NULL AND s.duplicates_status = 1 AND s.initial_status = 1 \
             ORDER BY {}",
            crate::studies::order_by(crate::SortKey::CustomId, false)
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .fetch_all(&self.pool)
            .await?;
        rows.iter()
            .map(|r| {
                let origin: Option<String> = r.try_get(5)?;
                Ok(InitialIncluded {
                    custom_id: r.try_get(0)?,
                    name: r.try_get(1)?,
                    doi: r.try_get(2)?,
                    abstract_text: r.try_get(3)?,
                    link: r.try_get(4)?,
                    decision_source: Origin::label_for(
                        origin.as_deref().and_then(Origin::parse),
                        Some(true),
                    )
                    .to_string(),
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(Into::into)
    }

    /// Studies included in the final selection, for the spreadsheet (`downloadFinalIncluded`).
    pub async fn final_included(&self) -> Result<Vec<FinalIncluded>, StoreError> {
        let sql = format!(
            "SELECT s.custom_id, s.name, s.doi, s.abstract, s.link FROM studies s \
             WHERE s.deleted_at IS NULL AND s.initial_status = 1 AND s.final_status = 1 \
             ORDER BY {}",
            crate::studies::order_by(crate::SortKey::CustomId, false)
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .fetch_all(&self.pool)
            .await?;
        rows.iter()
            .map(|r| {
                Ok(FinalIncluded {
                    custom_id: r.try_get(0)?,
                    name: r.try_get(1)?,
                    doi: r.try_get(2)?,
                    abstract_text: r.try_get(3)?,
                    link: r.try_get(4)?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(Into::into)
    }

    /// Initial selection counts among those kept after the duplicates: included, excluded, and
    /// undecided.
    pub(crate) async fn initial_counts(&self) -> Result<(usize, usize, usize), StoreError> {
        let (total, yes, no): (i64, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT COUNT(*), SUM(initial_status = 1), SUM(initial_status = 0) \
             FROM studies WHERE deleted_at IS NULL AND duplicates_status = 1",
        )
        .fetch_one(&self.pool)
        .await?;
        let n = |v: i64| usize::try_from(v).unwrap_or(0);
        let (yes, no) = (n(yes.unwrap_or(0)), n(no.unwrap_or(0)));
        Ok((yes, no, n(total) - yes - no))
    }

    /// Final selection counts among those included in the initial selection (`ProjectStatistics`):
    /// included, excluded, and undecided.
    pub(crate) async fn final_counts(&self) -> Result<(usize, usize, usize), StoreError> {
        let (total, yes, no): (i64, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT COUNT(*), SUM(final_status = 1), SUM(final_status = 0) \
             FROM studies WHERE deleted_at IS NULL AND initial_status = 1",
        )
        .fetch_one(&self.pool)
        .await?;
        let n = |v: i64| usize::try_from(v).unwrap_or(0);
        let (yes, no) = (n(yes.unwrap_or(0)), n(no.unwrap_or(0)));
        Ok((yes, no, n(total) - yes - no))
    }
}

/// Criteria of the study's decision in a phase: only those of the decision's type.
async fn set_decision_criteria(
    conn: &mut SqliteConnection,
    uuid: &str,
    phase: CriteriaPhase,
    status: Option<bool>,
    criteria: &[String],
    actor: &str,
) -> Result<(), StoreError> {
    let none: &[String] = &[];
    let (inc, exc) = match status {
        Some(true) => (criteria, none),
        Some(false) => (none, criteria),
        None => (none, none),
    };
    set_criteria(conn, true, uuid, phase, inc, actor).await?;
    set_criteria(conn, false, uuid, phase, exc, actor).await?;
    Ok(())
}

/// Next screening number of the phase (deleted ones count too: a number never comes back).
pub(crate) async fn next_number(
    conn: &mut SqliteConnection,
    phase: ScreeningPhase,
) -> Result<i64, StoreError> {
    let max: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT MAX(number) FROM {}",
        screenings_table(phase)
    )))
    .fetch_one(conn)
    .await?;
    Ok(max.unwrap_or(0) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_rows_are_recognised() {
        assert_eq!(
            output_error(Some(r#"{"error":"no connection"}"#)).as_deref(),
            Some("no connection")
        );
        assert_eq!(
            output_error(Some(r#"{"error":{"message":"quota","code":429}}"#)).as_deref(),
            Some("quota")
        );
        assert_eq!(output_error(Some(r#"{"choices":[]}"#)), None);
        assert_eq!(output_error(Some("text")), None);
        assert_eq!(output_error(None), None);
    }

    #[test]
    fn dates_are_validated() {
        assert_eq!(
            valid_date(" 2026-12-08 ").ok().as_deref(),
            Some("2026-12-08")
        );
        assert!(valid_date("08/12/2026").is_err());
    }
}
