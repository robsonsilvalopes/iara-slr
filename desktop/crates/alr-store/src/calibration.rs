//! Sample calibration of the initial selection (`SampleCalibration.php`): draw, evaluation of the
//! AI configurations against the human reference, application to the rest, and consolidation.

use std::collections::{HashMap, HashSet};

use alr_domain::calibration::{
    self as cal, agreement, consolidate_study, evaluate_config, is_human_decision, suggested,
    AiAnswer, CalibrationError, CalibrationSettings, ConfigEvaluation, Consolidated, ReviewReason,
    RunResult, Seal,
};
use alr_domain::screening::{self, CriteriaMap, Origin, Scope, ScreeningPhase};
use alr_domain::steps::CalibrationStage;
use serde::Serialize;
use serde_json::{json, Map, Value};
use sqlx::SqliteConnection;

use crate::entity::{self, Fields};
use crate::planning::read_calibration;
use crate::screening::{
    get_initial_screening, list_screenings, next_number, pending_review_count, prompt_criteria,
    read_origin, scope_clause, today, Screening,
};
use crate::studies::{set_criteria, CriteriaPhase};
use crate::{ProjectStore, StoreError};

/// Which step the calibration is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CalibrationStep {
    Draw,
    Humans,
    Ai,
    Evaluate,
    Apply,
    Consolidate,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceSummary {
    pub decided: usize,
    pub included: usize,
    pub excluded: usize,
    pub complete: bool,
    pub min_included: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanScreening {
    pub uuid: String,
    pub name: String,
    pub reviewer: Option<String>,
    pub decided: usize,
}

/// Agreement between the first two human screenings of the sample.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HumanAgreement {
    pub screenings: Vec<HumanScreening>,
    pub kappa: Option<f64>,
    pub compared: u32,
    pub divergent: usize,
    #[serde(skip)]
    pub divergent_studies: Vec<String>,
}

/// An AI configuration tested on the sample.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigView {
    pub screening: Screening,
    pub cost: f64,
    pub tokens: i64,
    pub evaluation: ConfigEvaluation,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestScreening {
    pub uuid: String,
    pub name: String,
    /// It is one of the runs of the current approval.
    pub current: bool,
    pub processed: u32,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationView {
    pub uuid: String,
    pub fraction: f64,
    pub seed: i64,
    pub created_at: String,
    pub created_by: Option<String>,
    pub sample_size: usize,
    pub rest_size: usize,
    pub reference: ReferenceSummary,
    pub humans: HumanAgreement,
    pub configs: Vec<ConfigView>,
    pub suggested: Option<String>,
    pub approved_screening_uuid: Option<String>,
    pub approval: Option<Value>,
    pub approved_by: Option<String>,
    pub approved_at: Option<String>,
    pub rest_screenings: Vec<RestScreening>,
    pub consolidation: Option<Value>,
    pub consolidated_by: Option<String>,
    pub consolidated_at: Option<String>,
    pub has_screenings: bool,
}

/// Everything the calibration card shows (`SampleCalibration::state`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationState {
    pub enabled: bool,
    pub settings: CalibrationSettings,
    pub eligible: usize,
    pub pending_review: u32,
    pub step: CalibrationStep,
    pub calibration: Option<CalibrationView>,
}

/// Studies of the sample and those on which the first two human screenings disagree (highlights of
/// the studies table).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CalibrationFlags {
    pub sample: HashSet<String>,
    pub divergent: HashSet<String>,
}

// ---------------------------------------------------------------- reading

struct CalibrationRow {
    uuid: String,
    fraction: f64,
    seed: i64,
    created_at: String,
    created_by: Option<String>,
    approved_screening_uuid: Option<String>,
    approved_by: Option<String>,
    approved_at: Option<String>,
    approval: Option<Value>,
    consolidated_by: Option<String>,
    consolidated_at: Option<String>,
    consolidation: Option<Value>,
}

pub(crate) async fn current_uuid(
    conn: &mut SqliteConnection,
) -> Result<Option<String>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT uuid FROM initial_calibrations WHERE deleted_at IS NULL ORDER BY rowid LIMIT 1",
    )
    .fetch_optional(conn)
    .await?)
}

async fn current(conn: &mut SqliteConnection) -> Result<Option<CalibrationRow>, StoreError> {
    type Raw = (
        String,
        f64,
        i64,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let raw: Option<Raw> = sqlx::query_as(
        "SELECT c.uuid, c.sample_fraction, c.seed, c.created_at, rc.name, \
         c.approved_screening_uuid, ra.name, c.approved_at, c.approval, rn.name, \
         c.consolidated_at, c.consolidation \
         FROM initial_calibrations c \
         LEFT JOIN reviewers rc ON rc.uuid = c.created_by \
         LEFT JOIN reviewers ra ON ra.uuid = c.approved_by \
         LEFT JOIN reviewers rn ON rn.uuid = c.consolidated_by \
         WHERE c.deleted_at IS NULL ORDER BY c.rowid LIMIT 1",
    )
    .fetch_optional(conn)
    .await?;
    let Some(r) = raw else {
        return Ok(None);
    };
    let json = |s: Option<String>| -> Result<Option<Value>, StoreError> {
        Ok(s.as_deref().map(serde_json::from_str).transpose()?)
    };
    Ok(Some(CalibrationRow {
        uuid: r.0,
        fraction: r.1,
        seed: r.2,
        created_at: r.3,
        created_by: r.4,
        approved_screening_uuid: r.5,
        approved_by: r.6,
        approved_at: r.7,
        approval: json(r.8)?,
        consolidated_by: r.9,
        consolidated_at: r.10,
        consolidation: json(r.11)?,
    }))
}

/// Eligible studies (kept after the duplicates): `rowid` and uuid, ordered by `rowid`.
async fn eligible(conn: &mut SqliteConnection) -> Result<Vec<(i64, String)>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT rowid, uuid FROM studies WHERE deleted_at IS NULL AND duplicates_status = 1 \
         ORDER BY rowid",
    )
    .fetch_all(conn)
    .await?)
}

/// Studies of the sample that are still eligible, in the order of the draw, with the reference
/// decision.
async fn sample(
    conn: &mut SqliteConnection,
    calibration: &str,
) -> Result<Vec<(String, Option<bool>)>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT cs.study_uuid, s.initial_status FROM initial_calibration_studies cs \
         JOIN studies s ON s.uuid = cs.study_uuid AND s.deleted_at IS NULL \
         AND s.duplicates_status = 1 \
         WHERE cs.calibration_uuid = ? AND cs.deleted_at IS NULL ORDER BY cs.position",
    )
    .bind(calibration)
    .fetch_all(conn)
    .await?)
}

/// status, whether there is a response, cost, and tokens of each study in a screening.
type ScreeningRow = (Option<bool>, bool, Option<f64>, Option<i64>);
type ScreeningRows = HashMap<String, ScreeningRow>;

async fn screening_rows(
    conn: &mut SqliteConnection,
    screening: &str,
) -> Result<ScreeningRows, StoreError> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(String, Option<bool>, bool, Option<f64>, Option<i64>)> = sqlx::query_as(
        "SELECT study_uuid, status, output_ai IS NOT NULL, cost, total_tokens \
         FROM initial_screening_studies WHERE screening_uuid = ? AND deleted_at IS NULL",
    )
    .bind(screening)
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(study, status, output, cost, tokens)| (study, (status, output, cost, tokens)))
        .collect())
}

struct Evaluation {
    sample_size: usize,
    reference: ReferenceSummary,
    humans: HumanAgreement,
    configs: Vec<ConfigView>,
    suggested: Option<String>,
    settings: CalibrationSettings,
}

/// Compares each AI screening of the sample with the human reference (`evaluate`).
async fn evaluate(
    conn: &mut SqliteConnection,
    calibration: &CalibrationRow,
    settings: CalibrationSettings,
) -> Result<Evaluation, StoreError> {
    let sample = sample(conn, &calibration.uuid).await?;
    let n = sample.len();
    let decided = sample.iter().filter(|(_, r)| r.is_some()).count();
    let included = sample.iter().filter(|(_, r)| *r == Some(true)).count();
    let reference = ReferenceSummary {
        decided,
        included,
        excluded: decided - included,
        complete: n > 0 && decided == n,
        min_included: settings.min_included,
    };

    let screenings: Vec<Screening> = list_screenings(conn, ScreeningPhase::Initial)
        .await?
        .into_iter()
        .filter(|s| {
            s.scope == Scope::Sample && s.calibration_uuid.as_deref() == Some(&calibration.uuid)
        })
        .collect();

    // Human screenings: decisions on the sample and the agreement of the first two.
    let mut humans = HumanAgreement {
        screenings: Vec::new(),
        kappa: None,
        compared: 0,
        divergent: 0,
        divergent_studies: Vec::new(),
    };
    let mut decisions: Vec<Vec<(String, bool)>> = Vec::new();
    for s in screenings.iter().filter(|s| !s.kind.is_ai()) {
        let rows = screening_rows(conn, &s.uuid).await?;
        let list: Vec<(String, bool)> = sample
            .iter()
            .filter_map(|(study, _)| {
                rows.get(study)
                    .and_then(|r| r.0)
                    .map(|status| (study.clone(), status))
            })
            .collect();
        humans.screenings.push(HumanScreening {
            uuid: s.uuid.clone(),
            name: s.name.clone(),
            reviewer: s.reviewer_name.clone(),
            decided: list.len(),
        });
        decisions.push(list);
    }
    if decisions.len() >= 2 {
        let a = agreement(&decisions[0], &decisions[1]);
        humans.kappa = a.kappa;
        humans.compared = a.compared;
        humans.divergent = a.divergent.len();
        humans.divergent_studies = a.divergent;
    }

    let mut configs = Vec::new();
    for s in screenings.iter().filter(|s| s.kind.is_ai()) {
        let rows = screening_rows(conn, &s.uuid).await?;
        let mut cost = 0.0;
        let mut tokens = 0;
        let answers: Vec<(Option<bool>, Option<AiAnswer>)> = sample
            .iter()
            .map(|(study, reference)| {
                let answer = rows.get(study).map(|(status, output, c, t)| {
                    cost += c.unwrap_or(0.0);
                    tokens += t.unwrap_or(0);
                    AiAnswer {
                        status: *status,
                        has_output: *output,
                    }
                });
                (*reference, answer)
            })
            .collect();
        let evaluation = evaluate_config(&answers, &settings, calibration.seed + s.number);
        configs.push(ConfigView {
            screening: s.clone(),
            cost: (cost * 1e6).round() / 1e6,
            tokens,
            evaluation,
        });
    }
    let ranked: Vec<(&ConfigEvaluation, f64)> =
        configs.iter().map(|c| (&c.evaluation, c.cost)).collect();
    let suggested = suggested(&ranked).map(|i| configs[i].screening.uuid.clone());

    Ok(Evaluation {
        sample_size: n,
        reference,
        humans,
        configs,
        suggested,
        settings,
    })
}

fn step_of(view: &CalibrationView) -> CalibrationStep {
    if view.consolidation.is_some() {
        CalibrationStep::Done
    } else if view.approval.is_some() {
        CalibrationStep::Consolidate
    } else if view.reference.decided < view.sample_size || view.humans.screenings.len() < 2 {
        CalibrationStep::Humans
    } else if view.configs.is_empty() {
        CalibrationStep::Ai
    } else if view.suggested.is_some() {
        CalibrationStep::Apply
    } else {
        CalibrationStep::Evaluate
    }
}

async fn enabled(conn: &mut SqliteConnection) -> Result<bool, StoreError> {
    Ok(
        sqlx::query_scalar("SELECT sample_calibration FROM project WHERE id = 1")
            .fetch_one(conn)
            .await?,
    )
}

async fn guard(conn: &mut SqliteConnection) -> Result<(), StoreError> {
    if enabled(conn).await? {
        Ok(())
    } else {
        Err(CalibrationError::Disabled.into())
    }
}

async fn require(conn: &mut SqliteConnection) -> Result<CalibrationRow, StoreError> {
    current(conn)
        .await?
        .ok_or_else(|| CalibrationError::NoSample.into())
}

/// A new seed between 1 and 2³¹−1, like the web's `random_int`.
fn new_seed() -> i64 {
    let bytes = uuid::Uuid::now_v7().into_bytes();
    let tail = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    i64::from(tail & 0x7fff_ffff).max(1)
}

async fn insert_sample(
    conn: &mut SqliteConnection,
    calibration: &str,
    studies: &[String],
    first_position: usize,
    actor: &str,
) -> Result<(), StoreError> {
    for (i, study) in studies.iter().enumerate() {
        let fields: Fields = vec![
            ("calibration_uuid", json!(calibration)),
            ("study_uuid", json!(study)),
            ("position", json!(first_position + i)),
        ];
        entity::insert(conn, entity::INITIAL_CALIBRATION_STUDIES, &fields, actor).await?;
    }
    Ok(())
}

fn uuids_in_order(order: &[i64], by_rowid: &HashMap<i64, String>) -> Vec<String> {
    order
        .iter()
        .filter_map(|id| by_rowid.get(id).cloned())
        .collect()
}

/// Responses of a run on the rest: status and the raw response, by study.
async fn run_rows(
    conn: &mut SqliteConnection,
    screening: &str,
) -> Result<HashMap<String, (Option<bool>, Option<String>)>, StoreError> {
    let rows: Vec<(String, Option<bool>, Option<String>)> = sqlx::query_as(
        "SELECT study_uuid, status, output_ai FROM initial_screening_studies \
         WHERE screening_uuid = ? AND deleted_at IS NULL",
    )
    .bind(screening)
    .fetch_all(conn)
    .await?;
    Ok(rows.into_iter().map(|(s, st, o)| (s, (st, o))).collect())
}

/// Criteria that the first run marked on the study become the initial selection criteria.
async fn copy_criteria(
    conn: &mut SqliteConnection,
    study: &str,
    screening: &str,
    status: Option<bool>,
    actor: &str,
) -> Result<(), StoreError> {
    let phase = CriteriaPhase::Initial;
    let mut wanted: [Vec<String>; 2] = [Vec::new(), Vec::new()];
    if let Some(status) = status {
        let table = if status {
            "screening_inclusion_criteria"
        } else {
            "screening_exclusion_criteria"
        };
        let ids: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT DISTINCT criterion_uuid FROM {table} \
             WHERE screening_uuid = ? AND study_uuid = ? AND deleted_at IS NULL"
        )))
        .bind(screening)
        .bind(study)
        .fetch_all(&mut *conn)
        .await?;
        wanted[usize::from(!status)] = ids;
    }
    set_criteria(conn, true, study, phase, &wanted[0], actor).await?;
    set_criteria(conn, false, study, phase, &wanted[1], actor).await
}

impl ProjectStore {
    pub async fn calibration_state(&self) -> Result<CalibrationState, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let settings = read_calibration(&mut conn).await?;
        let eligible = eligible(&mut conn).await?.len();
        let pending_review = pending_review_count(&mut conn).await?;
        let enabled = enabled(&mut conn).await?;
        let Some(row) = current(&mut conn).await? else {
            return Ok(CalibrationState {
                enabled,
                settings,
                eligible,
                pending_review,
                step: CalibrationStep::Draw,
                calibration: None,
            });
        };
        let ev = evaluate(&mut conn, &row, settings).await?;
        let all = list_screenings(&mut conn, ScreeningPhase::Initial).await?;
        let rest_ids: Vec<String> = row
            .approval
            .as_ref()
            .and_then(|a| a.get("rest_screening_uuids"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let mut rest_screenings = Vec::new();
        for s in all
            .iter()
            .filter(|s| s.scope == Scope::Rest && s.calibration_uuid.as_deref() == Some(&row.uuid))
        {
            let p = crate::screening::progress(&mut conn, s).await?;
            rest_screenings.push(RestScreening {
                uuid: s.uuid.clone(),
                name: s.name.clone(),
                current: rest_ids.contains(&s.uuid),
                processed: p.answered,
                total: p.total,
            });
        }
        let has_screenings = all
            .iter()
            .any(|s| s.calibration_uuid.as_deref() == Some(&row.uuid));
        let view = CalibrationView {
            uuid: row.uuid,
            fraction: row.fraction,
            seed: row.seed,
            created_at: row.created_at,
            created_by: row.created_by,
            sample_size: ev.sample_size,
            rest_size: eligible.saturating_sub(ev.sample_size),
            reference: ev.reference,
            humans: ev.humans,
            configs: ev.configs,
            suggested: ev.suggested,
            approved_screening_uuid: row.approved_screening_uuid,
            approval: row.approval,
            approved_by: row.approved_by,
            approved_at: row.approved_at,
            rest_screenings,
            consolidation: row.consolidation,
            consolidated_by: row.consolidated_by,
            consolidated_at: row.consolidated_at,
            has_screenings,
        };
        Ok(CalibrationState {
            enabled,
            settings,
            eligible,
            pending_review,
            step: step_of(&view),
            calibration: Some(view),
        })
    }

    /// Draws the sample (`draw`): the fraction of the eligible studies in the order drawn by the
    /// seed.
    pub async fn draw_calibration(
        &self,
        fraction: f64,
        seed: Option<i64>,
    ) -> Result<CalibrationState, StoreError> {
        let actor = self.actor.uuid.clone();
        {
            let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
            guard(&mut tx).await?;
            if current(&mut tx).await?.is_some() {
                return Err(CalibrationError::AlreadyDrawn.into());
            }
            let studies = eligible(&mut tx).await?;
            if studies.is_empty() {
                return Err(CalibrationError::NoEligible.into());
            }
            let fraction = fraction.clamp(0.01, 1.0);
            let seed = seed.filter(|s| *s > 0).unwrap_or_else(new_seed);
            let ids: Vec<i64> = studies.iter().map(|(id, _)| *id).collect();
            let by_rowid: HashMap<i64, String> = studies.into_iter().collect();
            let size = cal::sample_size(ids.len(), fraction);
            let order = cal::permutation(&ids, seed);
            let chosen = uuids_in_order(&order[..size], &by_rowid);
            let fields: Fields = vec![
                ("sample_fraction", json!(fraction)),
                ("seed", json!(seed)),
                ("created_by", json!(actor)),
            ];
            let uuid =
                entity::insert(&mut tx, entity::INITIAL_CALIBRATIONS, &fields, &actor).await?;
            insert_sample(&mut tx, &uuid, &chosen, 1, &actor).await?;
            tx.commit().await?;
        }
        self.calibration_state().await
    }

    /// Enlarges the sample (`enlarge`) keeping those already drawn: the next ones of the same drawn
    /// order are added. Returns how many studies were added.
    pub async fn enlarge_calibration(&self, fraction: f64) -> Result<usize, StoreError> {
        let actor = self.actor.uuid.clone();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        guard(&mut tx).await?;
        let row = require(&mut tx).await?;
        if fraction <= row.fraction {
            return Err(CalibrationError::FractionNotLarger {
                current: row.fraction,
            }
            .into());
        }
        let fraction = fraction.min(1.0);
        let studies = eligible(&mut tx).await?;
        let current: Vec<String> = sqlx::query_scalar(
            "SELECT study_uuid FROM initial_calibration_studies \
             WHERE calibration_uuid = ? AND deleted_at IS NULL",
        )
        .bind(&row.uuid)
        .fetch_all(&mut *tx)
        .await?;
        let in_sample: HashSet<&str> = current.iter().map(String::as_str).collect();
        let target = cal::sample_size(studies.len(), fraction);
        let kept = studies
            .iter()
            .filter(|(_, u)| in_sample.contains(u.as_str()))
            .count();
        let mut missing = target.saturating_sub(kept);
        let ids: Vec<i64> = studies.iter().map(|(id, _)| *id).collect();
        let by_rowid: HashMap<i64, String> = studies.iter().cloned().collect();
        let mut added = Vec::new();
        for id in cal::permutation(&ids, row.seed) {
            if missing == 0 {
                break;
            }
            let uuid = &by_rowid[&id];
            if !in_sample.contains(uuid.as_str()) {
                added.push(uuid.clone());
                missing -= 1;
            }
        }
        entity::update(
            &mut tx,
            entity::INITIAL_CALIBRATIONS,
            &row.uuid,
            &[("sample_fraction", json!(fraction))],
            &actor,
        )
        .await?;
        insert_sample(&mut tx, &row.uuid, &added, current.len() + 1, &actor).await?;
        tx.commit().await?;
        Ok(added.len())
    }

    /// Deletes the sample; only without screenings of the sample or of the rest.
    pub async fn delete_calibration(&self) -> Result<(), StoreError> {
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        guard(&mut tx).await?;
        let row = require(&mut tx).await?;
        let screenings: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM initial_screenings \
             WHERE calibration_uuid = ? AND deleted_at IS NULL",
        )
        .bind(&row.uuid)
        .fetch_one(&mut *tx)
        .await?;
        if screenings > 0 {
            return Err(CalibrationError::HasScreenings.into());
        }
        let studies: Vec<String> = sqlx::query_scalar(
            "SELECT uuid FROM initial_calibration_studies \
             WHERE calibration_uuid = ? AND deleted_at IS NULL",
        )
        .bind(&row.uuid)
        .fetch_all(&mut *tx)
        .await?;
        for s in studies {
            entity::soft_delete(&mut tx, entity::INITIAL_CALIBRATION_STUDIES, &s, actor).await?;
        }
        entity::soft_delete(&mut tx, entity::INITIAL_CALIBRATIONS, &row.uuid, actor).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Saves the project's thresholds (already limited to the accepted ranges).
    pub async fn save_calibration_settings(
        &self,
        settings: CalibrationSettings,
    ) -> Result<CalibrationSettings, StoreError> {
        let settings = CalibrationSettings::sanitize(Some(&serde_json::to_value(settings)?));
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        guard(&mut tx).await?;
        let project: String = sqlx::query_scalar("SELECT uuid FROM project WHERE id = 1")
            .fetch_one(&mut *tx)
            .await?;
        entity::update(
            &mut tx,
            entity::PROJECT,
            &project,
            &[("calibration_settings", serde_json::to_value(settings)?)],
            &self.actor.uuid,
        )
        .await?;
        tx.commit().await?;
        Ok(settings)
    }

    /// Applies an approved configuration (a borderline one only with confirmation) to the rest,
    /// once or, with a temperature above zero, two or three times. Returns the uuids of the
    /// screenings created, which the caller puts in the queue.
    pub async fn apply_calibration(
        &self,
        screening: &str,
        confirm_borderline: bool,
        runs: u32,
    ) -> Result<Vec<String>, StoreError> {
        let actor = self.actor.uuid.clone();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        guard(&mut tx).await?;
        let row = require(&mut tx).await?;
        let settings = read_calibration(&mut tx).await?;
        let ev = evaluate(&mut tx, &row, settings).await?;
        let config = ev
            .configs
            .iter()
            .find(|c| c.screening.uuid == screening)
            .ok_or(CalibrationError::NotAConfig)?;
        let seal = config.evaluation.seal;
        if seal == Seal::Borderline && !confirm_borderline {
            return Err(CalibrationError::BorderlineNeedsConfirmation.into());
        }
        if !seal.applicable() {
            return Err(CalibrationError::NotApproved { seal }.into());
        }
        let source = get_initial_screening(&mut tx, screening).await?;
        let runs = runs.clamp(1, 3);
        if runs > 1 && source.temperature.unwrap_or(0.0) <= 0.0 {
            return Err(CalibrationError::RepeatsNeedTemperature.into());
        }

        let date = today();
        let mut created = Vec::new();
        for run in 1..=runs {
            let name = if runs > 1 {
                format!("{} (rest, run {run})", source.name)
            } else {
                format!("{} (rest)", source.name)
            };
            let fields: Fields = vec![
                (
                    "number",
                    json!(next_number(&mut tx, ScreeningPhase::Initial).await?),
                ),
                ("name", json!(name)),
                ("kind", json!(source.kind.as_str())),
                ("model_id", json!(source.model_id)),
                ("model_name", json!(source.model_name)),
                ("template_uuid", json!(source.template_uuid)),
                ("temperature", json!(source.temperature)),
                (
                    "reasoning_effort",
                    json!(source.reasoning_effort.map(|e| e.as_str())),
                ),
                ("scope", json!(Scope::Rest.as_str())),
                ("calibration_uuid", json!(row.uuid)),
                // The responsible person of the source configuration, as on the web.
                ("reviewer_uuid", json!(source.reviewer_uuid)),
                ("date", json!(date)),
            ];
            created
                .push(entity::insert(&mut tx, entity::INITIAL_SCREENINGS, &fields, &actor).await?);
        }

        let tested: Vec<Value> = ev
            .configs
            .iter()
            .map(|c| {
                json!({
                    "uuid": c.screening.uuid,
                    "name": c.screening.name,
                    "model": c.screening.model_name,
                    "template": c.screening.template_name,
                    "temperature": c.screening.temperature,
                    "reasoning_effort": c.screening.reasoning_effort.map(|e| e.as_str()),
                    "seal": c.evaluation.seal.web_key(),
                    "metrics": c.evaluation.metrics,
                    "ci": c.evaluation.ci,
                    "unparsed": c.evaluation.unparsed,
                    "cost": c.cost,
                })
            })
            .collect();
        let approval = json!({
            "screening_name": source.name,
            "model": source.model_name,
            "template": source.template_name,
            "temperature": source.temperature,
            "reasoning_effort": source.reasoning_effort.map(|e| e.as_str()),
            "seal": seal.web_key(),
            "reasons": config.evaluation.reasons.iter().map(|r| r.web_text()).collect::<Vec<_>>(),
            "confirmed_borderline": seal == Seal::Borderline,
            "metrics": config.evaluation.metrics,
            "ci": config.evaluation.ci,
            "counts": config.evaluation.counts,
            "unparsed": config.evaluation.unparsed,
            "cost": config.cost,
            "thresholds": ev.settings,
            "sample_size": ev.sample_size,
            "reference": {
                "decided": ev.reference.decided,
                "included": ev.reference.included,
                "excluded": ev.reference.excluded,
                "complete": ev.reference.complete,
                "min_included": ev.reference.min_included,
            },
            "human_kappa": ev.humans.kappa,
            "human_divergent": ev.humans.divergent,
            "configs_tested": tested,
            "runs": runs,
            "rest_screening_uuids": created,
        });
        let now = crate::time::now();
        entity::update(
            &mut tx,
            entity::INITIAL_CALIBRATIONS,
            &row.uuid,
            &[
                ("approved_screening_uuid", json!(source.uuid)),
                ("approved_by", json!(actor)),
                ("approved_at", json!(now)),
                ("approval", approval),
                // A new application invalidates the summary of the previous consolidation.
                ("consolidation", Value::Null),
                ("consolidated_at", Value::Null),
                ("consolidated_by", Value::Null),
            ],
            &actor,
        )
        .await?;
        tx.commit().await?;
        Ok(created)
    }

    /// Records the AI's decisions on the rest (`consolidate`). Never overwrites a decision given by
    /// a person; doubtful cases are left without a decision and flagged for human review.
    pub async fn consolidate_calibration(&self) -> Result<Value, StoreError> {
        let actor = self.actor.uuid.clone();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        guard(&mut tx).await?;
        let row = require(&mut tx).await?;
        let ids: Vec<String> = row
            .approval
            .as_ref()
            .and_then(|a| a.get("rest_screening_uuids"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let runs: Vec<Screening> = list_screenings(&mut tx, ScreeningPhase::Initial)
            .await?
            .into_iter()
            .filter(|s| ids.contains(&s.uuid) && s.calibration_uuid.as_deref() == Some(&row.uuid))
            .collect();
        let Some(first) = runs.first().cloned() else {
            return Err(CalibrationError::NothingToConsolidate.into());
        };
        let studies: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT s.uuid FROM studies s WHERE {} ORDER BY s.rowid",
            scope_clause(ScreeningPhase::Initial, first.scope)
        )))
        .bind(first.calibration_uuid.clone().unwrap_or_default())
        .fetch_all(&mut *tx)
        .await?;
        let mut rows = Vec::new();
        for run in &runs {
            rows.push(run_rows(&mut tx, &run.uuid).await?);
        }
        let (inclusion, exclusion) = prompt_criteria(&mut tx).await?;
        let map = CriteriaMap::new(&inclusion, &exclusion);
        let names = runs
            .iter()
            .map(|r| format!("\"{}\"", r.name))
            .collect::<Vec<_>>()
            .join(", ");
        let date = today();

        let (mut included, mut excluded, mut review, mut kept_human, mut pending) =
            (0u32, 0u32, 0u32, 0u32, 0u32);
        let mut reasons: HashMap<ReviewReason, u32> = HashMap::new();
        for study in &studies {
            let (status, origin, comment) = read_origin(&mut tx, study).await?;
            if is_human_decision(origin, status) {
                kept_human += 1;
                continue;
            }
            let mut results = Vec::new();
            for run in &rows {
                match run.get(study) {
                    Some((status, output)) if status.is_some() || output.is_some() => {
                        let scores = screening::parse_criteria(output.as_deref());
                        results.push(RunResult {
                            status: *status,
                            firm_exclusion: map.is_firm_exclusion(&scores),
                        });
                    }
                    _ => break,
                }
            }
            if results.len() < rows.len() {
                pending += 1;
                continue;
            }
            let (new_status, new_origin, mut new_comment) = match consolidate_study(&results) {
                Consolidated::Review(reason) => {
                    review += 1;
                    *reasons.entry(reason).or_default() += 1;
                    (
                        None,
                        Origin::Review,
                        format!(
                            "Flagged for human review by the sample calibration ({names}): {}. {date}",
                            reason.web_text()
                        ),
                    )
                }
                Consolidated::Decided(status) => {
                    if status {
                        included += 1;
                    } else {
                        excluded += 1;
                    }
                    (
                        Some(status),
                        Origin::Ai,
                        format!(
                            "{} by the AI screening {names} after the sample calibration. {date}",
                            if status { "Included" } else { "Excluded" }
                        ),
                    )
                }
            };
            // Keeps a note that a person wrote on a study without a decision.
            if let Some(previous) = comment.filter(|c| origin.is_none() && !c.trim().is_empty()) {
                new_comment.push('\n');
                new_comment.push_str(&previous);
            }
            entity::update(
                &mut tx,
                entity::STUDIES,
                study,
                &[
                    ("initial_status", json!(new_status)),
                    ("initial_origin", json!(new_origin.as_str())),
                    ("initial_comment", json!(new_comment)),
                ],
                &actor,
            )
            .await?;
            copy_criteria(&mut tx, study, &first.uuid, new_status, &actor).await?;
        }

        let mut review_reasons = Map::new();
        for reason in ReviewReason::ALL {
            review_reasons.insert(
                reason.web_key().into(),
                json!(reasons.get(&reason).copied().unwrap_or(0)),
            );
        }
        let summary = json!({
            "included": included,
            "excluded": excluded,
            "review": review,
            "review_reasons": review_reasons,
            "kept_human": kept_human,
            "pending": pending,
            "total": studies.len(),
            "runs": runs.len(),
            "screenings": runs.iter().map(|r| json!({"uuid": r.uuid, "name": r.name})).collect::<Vec<_>>(),
        });
        let now = crate::time::now();
        entity::update(
            &mut tx,
            entity::INITIAL_CALIBRATIONS,
            &row.uuid,
            &[
                ("consolidated_by", json!(actor)),
                ("consolidated_at", json!(now)),
                ("consolidation", summary.clone()),
            ],
            &actor,
        )
        .await?;
        tx.commit().await?;
        Ok(summary)
    }

    /// Sample and human disagreements, for the table's highlights and filters.
    pub async fn calibration_flags(&self) -> Result<CalibrationFlags, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let Some(row) = current(&mut conn).await? else {
            return Ok(CalibrationFlags::default());
        };
        let sample = sample(&mut conn, &row.uuid).await?;
        let mut flags = CalibrationFlags {
            sample: sample.into_iter().map(|(s, _)| s).collect(),
            divergent: HashSet::new(),
        };
        // Only the human agreement matters here: the AI configurations are left out.
        let humans: Vec<Screening> = list_screenings(&mut conn, ScreeningPhase::Initial)
            .await?
            .into_iter()
            .filter(|s| {
                !s.kind.is_ai()
                    && s.scope == Scope::Sample
                    && s.calibration_uuid.as_deref() == Some(&row.uuid)
            })
            .take(2)
            .collect();
        if humans.len() == 2 {
            let mut lists = Vec::new();
            for h in &humans {
                let rows = screening_rows(&mut conn, &h.uuid).await?;
                lists.push(
                    rows.into_iter()
                        .filter(|(s, _)| flags.sample.contains(s))
                        .filter_map(|(s, r)| r.0.map(|st| (s, st)))
                        .collect::<Vec<_>>(),
                );
            }
            flags.divergent = agreement(&lists[0], &lists[1])
                .divergent
                .into_iter()
                .collect();
        }
        Ok(flags)
    }

    /// Where the calibration is, for the "Initial selection" step (`summary`).
    pub(crate) async fn calibration_stage(&self) -> Result<CalibrationStage, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let Some(row) = current(&mut conn).await? else {
            return Ok(CalibrationStage::NoSample);
        };
        if row.consolidated_at.is_some() {
            let pending = pending_review_count(&mut conn).await?;
            return Ok(CalibrationStage::Consolidated {
                pending: pending as usize,
            });
        }
        if row.approved_screening_uuid.is_some() || row.approval.is_some() {
            return Ok(CalibrationStage::Approved);
        }
        let sample = sample(&mut conn, &row.uuid).await?;
        Ok(CalibrationStage::Sample {
            decided: sample.iter().filter(|(_, r)| r.is_some()).count(),
            size: sample.len(),
        })
    }
}
