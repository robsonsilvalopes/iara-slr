//! Report and PRISMA 2020 (Phase 7): the data of the project report (the web's `report_print`, with
//! the calibration and quality sections), the PRISMA flow with the adjustments, and the checklist
//! with the answers, stored in `project.prisma_flow` and `project.prisma_checklist`.

use std::collections::{BTreeMap, HashMap};

use alr_domain::calibration::{fmt3, CalibrationSettings, REFERENCE};
use alr_domain::planning::{NumberedItem, NumberedKind, SearchString};
use alr_domain::prisma::{
    self, Answer, ChecklistContext, ChecklistRow, FinalExclusion, Flow, FlowAdjustments, FlowStudy,
    QualityReport, QualityReportQuestion, QualityReportRun, QualityReportStudy, RunLine,
    SourceLine,
};
use alr_domain::quality::{format_score, natural_cmp};
use alr_domain::screening::ScreeningPhase;
use alr_domain::ProjectInfo;
use serde::Serialize;
use serde_json::Value;
use sqlx::SqliteConnection;

use crate::entity;
use crate::extraction::FieldView;
use crate::runs::{Run, RunPhase, RunSummary};
use crate::screening::Screening;
use crate::{CalibrationView, ProjectStore, StoreError};

/// The criteria marked on a study in a phase (codes).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhaseCriteria {
    pub inclusion: Vec<String>,
    pub exclusion: Vec<String>,
}

/// A study in the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportStudy {
    pub uuid: String,
    pub custom_id: String,
    pub name: String,
    pub doi: Option<String>,
    #[serde(rename = "abstract")]
    pub abstract_text: Option<String>,
    pub duplicates: Option<bool>,
    pub initial: Option<bool>,
    pub final_status: Option<bool>,
    /// Criteria by phase: `duplicates`, `initial`, `final`.
    pub criteria: BTreeMap<String, PhaseCriteria>,
}

/// Who decided the initial selection, by path (`paths` of the calibration report).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionPaths {
    pub human: i64,
    pub ai_included: i64,
    pub ai_excluded: i64,
    pub review_pending: i64,
    pub reviewed: i64,
    pub na_bulk: i64,
    pub undecided: i64,
}

/// The sample calibration in the report.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationReport {
    pub eligible: usize,
    pub settings: CalibrationSettings,
    pub calibration: CalibrationView,
    pub paths: DecisionPaths,
}

/// A study in an extraction of the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRunStudy {
    pub custom_id: String,
    pub name: String,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportExtraction {
    pub run: RunSummary,
    pub studies: Vec<ReportRunStudy>,
}

/// The Sankey numbers (`ProjectStatistics::sankey`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SankeyNumbers {
    pub total: i64,
    pub duplicates_excluded: i64,
    pub passed_to_initial: i64,
    pub initial_excluded: i64,
    pub passed_to_final: i64,
    pub final_excluded: i64,
    pub passed_to_extraction: i64,
}

/// Everything the report shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectReport {
    pub info: ProjectInfo,
    pub framework_text: String,
    pub search_strings: Vec<SearchString>,
    pub inclusion: Vec<NumberedItem>,
    pub exclusion: Vec<NumberedItem>,
    pub research_questions: Vec<NumberedItem>,
    /// Reviewers who recorded something in the project (the web's collaborators).
    pub reviewers: Vec<String>,
    pub studies: Vec<ReportStudy>,
    pub initial_screenings: Vec<Screening>,
    pub final_screenings: Vec<Screening>,
    pub calibration: Option<CalibrationReport>,
    pub extraction_fields: Vec<FieldView>,
    pub extractions: Vec<ReportExtraction>,
    pub quality: Option<QualityReport>,
    pub sankey: SankeyNumbers,
}

/// The PRISMA screen: the flow, the SVG, the saved adjustments, and the checklist.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrismaView {
    pub flow: Flow,
    pub svg: String,
    pub adjustments: FlowAdjustments,
    pub checklist: Vec<ChecklistRow>,
}

fn status(v: Option<i64>) -> Option<bool> {
    v.map(|v| v != 0)
}

fn date_of(date: &str) -> Option<String> {
    (!date.is_empty()).then(|| date.to_string())
}

fn screening_line(s: &Screening) -> RunLine {
    RunLine {
        name: s.name.clone(),
        kind: s.kind,
        reviewer: s.reviewer_name.clone(),
        model: s.model_name.clone(),
        template: s.template_name.clone(),
        reasoning_effort: s.reasoning_effort.map(|e| e.as_str().to_string()),
        temperature: s.temperature,
        date: date_of(&s.date),
    }
}

fn run_of(r: &Run) -> RunLine {
    RunLine {
        name: r.name.clone(),
        kind: r.kind,
        reviewer: r.reviewer_name.clone(),
        model: r.model_name.clone(),
        template: r.template_name.clone(),
        reasoning_effort: None,
        temperature: r.temperature,
        date: date_of(&r.date),
    }
}

async fn project_json(
    conn: &mut SqliteConnection,
    column: &str,
) -> Result<Option<Value>, StoreError> {
    let raw: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT {column} FROM project WHERE id = 1"
    )))
    .fetch_one(conn)
    .await?;
    Ok(raw.as_deref().map(serde_json::from_str).transpose()?)
}

impl ProjectStore {
    /// The studies as the PRISMA flow sees them and the exclusion criteria of the final selection.
    async fn flow_inputs(&self) -> Result<(Vec<FlowStudy>, Vec<FinalExclusion>), StoreError> {
        let mut conn = self.pool.acquire().await?;
        type Raw = (
            String,
            Option<String>,
            Option<String>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<String>,
        );
        let rows: Vec<Raw> = sqlx::query_as(
            "SELECT s.uuid, ss.database, s.source, s.duplicates_status, s.initial_status, \
             s.final_status, s.pdf_path FROM studies s \
             LEFT JOIN search_strings ss ON ss.uuid = s.search_string_uuid AND ss.deleted_at IS NULL \
             WHERE s.deleted_at IS NULL ORDER BY s.rowid",
        )
        .fetch_all(&mut *conn)
        .await?;
        let studies = rows
            .into_iter()
            .map(|(uuid, db, source, dup, ini, fin, pdf)| FlowStudy {
                uuid,
                database: db.filter(|d| !d.trim().is_empty()).or(source),
                duplicates: status(dup),
                initial: status(ini),
                final_status: status(fin),
                has_pdf: pdf.is_some_and(|p| !p.is_empty()),
            })
            .collect();
        let exclusions: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT sec.study_uuid, c.uuid, c.custom_id, c.exclusion_criteria FROM study_exclusion_criteria sec \
             JOIN exclusion_criteria c ON c.uuid = sec.criterion_uuid AND c.deleted_at IS NULL \
             WHERE sec.type = 'final' AND sec.deleted_at IS NULL",
        )
        .fetch_all(&mut *conn)
        .await?;
        Ok((
            studies,
            exclusions
                .into_iter()
                .map(
                    |(study_uuid, criterion_uuid, custom_id, text)| FinalExclusion {
                        study_uuid,
                        criterion_uuid,
                        custom_id,
                        text,
                    },
                )
                .collect(),
        ))
    }

    async fn flow_adjustments(&self) -> Result<FlowAdjustments, StoreError> {
        let mut conn = self.pool.acquire().await?;
        Ok(FlowAdjustments::from_value(
            project_json(&mut conn, "prisma_flow").await?.as_ref(),
        ))
    }

    async fn checklist_answers(&self) -> Result<HashMap<String, Answer>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        Ok(prisma::answers_from(
            project_json(&mut conn, "prisma_checklist").await?.as_ref(),
        ))
    }

    /// The computed flow with the project's adjustments.
    pub async fn prisma_flow(&self) -> Result<Flow, StoreError> {
        let (studies, exclusions) = self.flow_inputs().await?;
        let adjustments = self.flow_adjustments().await?;
        Ok(prisma::resolve(
            prisma::compute(&studies, &exclusions),
            &adjustments,
        ))
    }

    /// The diagram's SVG; with a title, the project name at the top (the version to download).
    pub async fn prisma_svg(&self, with_title: bool) -> Result<String, StoreError> {
        let flow = self.prisma_flow().await?;
        let title = if with_title {
            self.info().await?.name
        } else {
            String::new()
        };
        Ok(prisma::svg(&flow, &title))
    }

    pub async fn prisma_checklist(&self) -> Result<Vec<ChecklistRow>, StoreError> {
        let flow = self.prisma_flow().await?;
        let ctx = self.checklist_context().await?;
        let answers = self.checklist_answers().await?;
        Ok(prisma::rows(&answers, &prisma::suggestions(&ctx, &flow)))
    }

    pub async fn prisma_view(&self) -> Result<PrismaView, StoreError> {
        let flow = self.prisma_flow().await?;
        let ctx = self.checklist_context().await?;
        let answers = self.checklist_answers().await?;
        Ok(PrismaView {
            svg: prisma::svg(&flow, ""),
            checklist: prisma::rows(&answers, &prisma::suggestions(&ctx, &flow)),
            adjustments: self.flow_adjustments().await?,
            flow,
        })
    }

    /// Saves the flow adjustments (no number = the computed one) and the typed reasons.
    pub async fn save_prisma_flow(
        &self,
        adjustments: FlowAdjustments,
    ) -> Result<PrismaView, StoreError> {
        let adjustments = adjustments.sanitized()?;
        self.update_project_json("prisma_flow", adjustments.to_value())
            .await?;
        self.prisma_view().await
    }

    /// Saves the checklist answers (only known items and fields).
    pub async fn save_prisma_checklist(
        &self,
        answers: HashMap<String, Answer>,
    ) -> Result<usize, StoreError> {
        let clean = prisma::sanitize(&answers);
        self.update_project_json("prisma_checklist", serde_json::to_value(&clean)?)
            .await?;
        Ok(prisma::answered(&clean.into_iter().collect()))
    }

    async fn update_project_json(
        &self,
        column: &'static str,
        value: Value,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let project: String = sqlx::query_scalar("SELECT uuid FROM project WHERE id = 1")
            .fetch_one(&mut *tx)
            .await?;
        entity::update(
            &mut tx,
            entity::PROJECT,
            &project,
            &[(column, value)],
            &self.actor.uuid,
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Checklist items answered and research questions with an answer (steps).
    pub(crate) async fn reporting_counts(&self) -> Result<(usize, usize), StoreError> {
        let mut conn = self.pool.acquire().await?;
        let answered: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM research_questions \
             WHERE deleted_at IS NULL AND answer IS NOT NULL AND TRIM(answer) <> ''",
        )
        .fetch_one(&mut *conn)
        .await?;
        drop(conn);
        let checklist = prisma::answered(&self.checklist_answers().await?);
        Ok((usize::try_from(answered).unwrap_or(0), checklist))
    }

    /// Who decided the initial selection among those kept after the duplicates.
    async fn decision_paths(&self) -> Result<DecisionPaths, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let rows: Vec<(Option<String>, Option<i64>, i64)> = sqlx::query_as(
            "SELECT initial_origin, initial_status, COUNT(*) FROM studies \
             WHERE deleted_at IS NULL AND duplicates_status = 1 \
             GROUP BY initial_origin, initial_status",
        )
        .fetch_all(&mut *conn)
        .await?;
        let mut p = DecisionPaths::default();
        for (origin, st, total) in rows {
            let st = status(st);
            let slot = match (origin.as_deref(), st) {
                (Some("ai"), Some(true)) => &mut p.ai_included,
                (Some("ai"), _) => &mut p.ai_excluded,
                (Some("review"), None) => &mut p.review_pending,
                (Some("reviewed"), _) => &mut p.reviewed,
                (Some("na_bulk"), _) => &mut p.na_bulk,
                (_, None) => &mut p.undecided,
                _ => &mut p.human,
            };
            *slot += total;
        }
        Ok(p)
    }

    async fn calibration_report(&self) -> Result<Option<CalibrationReport>, StoreError> {
        let state = self.calibration_state().await?;
        let Some(calibration) = state.calibration else {
            return Ok(None);
        };
        Ok(Some(CalibrationReport {
            eligible: state.eligible,
            settings: state.settings,
            calibration,
            paths: self.decision_paths().await?,
        }))
    }

    /// The quality assessment, if the project uses the phase.
    async fn quality_report(&self) -> Result<Option<QualityReport>, StoreError> {
        if !self.info().await?.quality_assessment {
            return Ok(None);
        }
        let questions = self.quality_question_views().await?;
        let mut runs = self.runs(RunPhase::Quality).await?;
        runs.sort_by(|a, b| {
            a.run
                .date
                .cmp(&b.run.date)
                .then(a.run.number.cmp(&b.run.number))
        });
        let mut conn = self.pool.acquire().await?;
        let mut studies: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT uuid, custom_id, name FROM studies WHERE deleted_at IS NULL AND final_status = 1",
        )
        .fetch_all(&mut *conn)
        .await?;
        studies.sort_by(|a, b| natural_cmp(&a.1, &b.1));
        let mut assessments = Vec::new();
        for summary in runs {
            let run = summary.run;
            let scores: Vec<(String, String, Option<f64>)> = sqlx::query_as(
                "SELECT study_uuid, question_uuid, score FROM quality_scores \
                 WHERE assessment_uuid = ? AND deleted_at IS NULL",
            )
            .bind(&run.uuid)
            .fetch_all(&mut *conn)
            .await?;
            let rows: Vec<QualityReportStudy> = studies
                .iter()
                .map(|(uuid, custom_id, name)| {
                    let mine: Vec<&(String, String, Option<f64>)> =
                        scores.iter().filter(|s| &s.0 == uuid).collect();
                    let per: Vec<Option<f64>> = questions
                        .iter()
                        .map(|q| {
                            mine.iter()
                                .find(|s| s.1 == q.question.uuid)
                                .and_then(|s| s.2)
                        })
                        .collect();
                    QualityReportStudy {
                        custom_id: custom_id.clone(),
                        name: name.clone(),
                        total: per.iter().flatten().sum(),
                        scores: per,
                        assessed: !mine.is_empty(),
                    }
                })
                .collect();
            let line = run_of(&run);
            assessments.push(QualityReportRun {
                who: line.who(true),
                name: run.name,
                kind: run.kind,
                model: run.model_name,
                template: run.template_name,
                reviewer: run.reviewer_name,
                date: (!run.date.is_empty()).then(|| run.date.chars().take(10).collect()),
                assessed: rows.iter().filter(|r| r.assessed).count(),
                studies: rows,
            });
        }
        Ok(Some(QualityReport {
            max_total: questions.iter().map(|q| q.max_score).sum(),
            questions: questions
                .into_iter()
                .map(|q| QualityReportQuestion {
                    options: q
                        .question
                        .options
                        .iter()
                        .map(|o| (format_score(o.score), o.description.clone()))
                        .collect(),
                    uuid: q.question.uuid,
                    custom_id: q.question.custom_id,
                    dimension: q.question.dimension,
                    question: q.question.question,
                })
                .collect(),
            assessments,
        }))
    }

    /// What the project recorded, for the checklist suggestions.
    async fn checklist_context(&self) -> Result<ChecklistContext, StoreError> {
        let info = self.info().await?;
        let framework = self.framework().await?;
        let pairs = |items: Vec<NumberedItem>| -> Vec<(String, String)> {
            items.into_iter().map(|i| (i.custom_id, i.text)).collect()
        };
        let sources = self.search_strings().await?;
        let mut conn = self.pool.acquire().await?;
        let imports: Vec<(String, i64, String)> = sqlx::query_as(
            "SELECT search_string_uuid, COUNT(*), MAX(created_at) FROM studies \
             WHERE deleted_at IS NULL AND search_string_uuid IS NOT NULL GROUP BY search_string_uuid",
        )
        .fetch_all(&mut *conn)
        .await?;
        drop(conn);
        let mut initial = self.screenings(ScreeningPhase::Initial).await?;
        let mut final_ = self.screenings(ScreeningPhase::Final).await?;
        initial.sort_by_key(|s| s.screening.number);
        final_.sort_by_key(|s| s.screening.number);
        let mut extractions = self.runs(RunPhase::Extraction).await?;
        extractions.sort_by_key(|r| r.run.number);
        Ok(ChecklistContext {
            objective: info.objective.clone(),
            research_questions: pairs(self.numbered_items(NumberedKind::ResearchQuestion).await?),
            framework_text: framework.text(),
            framework_elements: framework
                .filled_elements()
                .into_iter()
                .filter(|e| !e.not_applicable && !e.description.trim().is_empty())
                .map(|e| (e.label.clone(), e.description.clone()))
                .collect(),
            inclusion: pairs(
                self.numbered_items(NumberedKind::InclusionCriterion)
                    .await?,
            ),
            exclusion: pairs(
                self.numbered_items(NumberedKind::ExclusionCriterion)
                    .await?,
            ),
            research_time_interval: info.research_time_interval.clone(),
            type_of_publication: info.type_of_publication.clone(),
            area: info.area.clone(),
            sources: sources
                .into_iter()
                .map(|s| SourceLine {
                    imported: imports
                        .iter()
                        .find(|(u, ..)| *u == s.uuid)
                        .map(|(_, n, last)| (*n, last.clone())),
                    api: s.api_source.is_some(),
                    database: s.database,
                    string: s.string,
                })
                .collect(),
            initial_screenings: initial
                .iter()
                .map(|s| screening_line(&s.screening))
                .collect(),
            final_screenings: final_
                .iter()
                .map(|s| screening_line(&s.screening))
                .collect(),
            calibration: match self.calibration_report().await? {
                Some(r) => calibration_lines(&r),
                None => Vec::new(),
            },
            extractions: extractions.iter().map(|r| run_of(&r.run)).collect(),
            quality: self.quality_report().await?,
        })
    }

    /// Everything the project report shows.
    pub async fn project_report(&self) -> Result<ProjectReport, StoreError> {
        let info = self.info().await?;
        let framework = self.framework().await?;
        let mut conn = self.pool.acquire().await?;
        type Raw = (
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
        );
        let rows: Vec<Raw> = sqlx::query_as(
            "SELECT uuid, custom_id, name, doi, abstract, duplicates_status, initial_status, \
             final_status FROM studies WHERE deleted_at IS NULL",
        )
        .fetch_all(&mut *conn)
        .await?;
        let mut criteria: HashMap<String, BTreeMap<String, PhaseCriteria>> = HashMap::new();
        for (table, criteria_table, inclusion) in [
            ("study_inclusion_criteria", "inclusion_criteria", true),
            ("study_exclusion_criteria", "exclusion_criteria", false),
        ] {
            let mut marked: Vec<(String, String, String)> =
                sqlx::query_as(sqlx::AssertSqlSafe(format!(
                    "SELECT sc.study_uuid, sc.type, c.custom_id FROM {table} sc \
                 JOIN {criteria_table} c ON c.uuid = sc.criterion_uuid AND c.deleted_at IS NULL \
                 WHERE sc.deleted_at IS NULL"
                )))
                .fetch_all(&mut *conn)
                .await?;
            marked.sort_by(|a, b| natural_cmp(&a.2, &b.2));
            for (study, phase, code) in marked {
                let entry = criteria.entry(study).or_default().entry(phase).or_default();
                if inclusion {
                    entry.inclusion.push(code);
                } else {
                    entry.exclusion.push(code);
                }
            }
        }
        let reviewers: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM reviewers WHERE deleted_at IS NULL ORDER BY name COLLATE NOCASE",
        )
        .fetch_all(&mut *conn)
        .await?;
        drop(conn);

        let mut studies: Vec<ReportStudy> = rows
            .into_iter()
            .map(
                |(uuid, custom_id, name, doi, abs, dup, ini, fin)| ReportStudy {
                    criteria: criteria.remove(&uuid).unwrap_or_default(),
                    uuid,
                    custom_id,
                    name,
                    doi,
                    abstract_text: abs,
                    duplicates: status(dup),
                    initial: status(ini),
                    final_status: status(fin),
                },
            )
            .collect();
        studies.sort_by(|a, b| natural_cmp(&a.custom_id, &b.custom_id));

        let sankey = SankeyNumbers {
            total: studies.len() as i64,
            duplicates_excluded: count(&studies, |s| s.duplicates == Some(false)),
            passed_to_initial: count(&studies, |s| s.duplicates == Some(true)),
            initial_excluded: count(&studies, |s| {
                s.duplicates == Some(true) && s.initial == Some(false)
            }),
            passed_to_final: count(&studies, |s| {
                s.duplicates == Some(true) && s.initial == Some(true)
            }),
            final_excluded: count(&studies, |s| {
                s.initial == Some(true) && s.final_status == Some(false)
            }),
            passed_to_extraction: count(&studies, |s| {
                s.initial == Some(true) && s.final_status == Some(true)
            }),
        };

        let screenings = |mut list: Vec<crate::ScreeningSummary>| {
            list.sort_by_key(|s| s.screening.number);
            list.into_iter().map(|s| s.screening).collect::<Vec<_>>()
        };
        let mut extraction_runs = self.runs(RunPhase::Extraction).await?;
        extraction_runs.sort_by_key(|r| r.run.number);
        let mut extractions = Vec::new();
        for run in extraction_runs {
            let list = self.run_studies(&run.run.uuid).await?;
            extractions.push(ReportExtraction {
                studies: list
                    .into_iter()
                    .map(|s| ReportRunStudy {
                        custom_id: s.custom_id,
                        name: s.name,
                        done: s.done,
                    })
                    .collect(),
                run,
            });
        }

        Ok(ProjectReport {
            framework_text: framework.text(),
            search_strings: self.search_strings().await?,
            inclusion: self
                .numbered_items(NumberedKind::InclusionCriterion)
                .await?,
            exclusion: self
                .numbered_items(NumberedKind::ExclusionCriterion)
                .await?,
            research_questions: self.numbered_items(NumberedKind::ResearchQuestion).await?,
            reviewers,
            studies,
            initial_screenings: screenings(self.screenings(ScreeningPhase::Initial).await?),
            final_screenings: screenings(self.screenings(ScreeningPhase::Final).await?),
            calibration: self.calibration_report().await?,
            extraction_fields: self.extraction_fields().await?,
            extractions,
            quality: self.quality_report().await?,
            sankey,
            info,
        })
    }
}

fn count(studies: &[ReportStudy], f: impl Fn(&ReportStudy) -> bool) -> i64 {
    studies.iter().filter(|s| f(s)).count() as i64
}

const SEALS: &[(&str, &str)] = &[
    ("approved", "Approved"),
    ("borderline", "Borderline"),
    ("rejected", "Rejected"),
    ("insufficient", "Insufficient sample"),
    ("waiting_reference", "Waiting for the human decisions"),
    ("processing", "Processing"),
];

fn seal_text(key: &str) -> String {
    SEALS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(key, |(_, v)| v)
        .to_string()
}

fn num(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
}

/// Item 8: how the sample calibration decided the AI configuration that screened the rest and the
/// human review of the doubtful cases (`calibrationLines`).
fn calibration_lines(r: &CalibrationReport) -> Vec<String> {
    let c = &r.calibration;
    let t = &r.settings;
    let f = |v: Option<f64>| fmt3(v);
    let fraction = (c.fraction * 100.0 * 100.0).round() / 100.0;
    let mut lines = vec![
        format!(
            "Sample calibration of the AI screening (title and abstract): a random sample of {} of {} records ({}%, seed {}) was screened by people; the consolidated human decision was the reference ({} included, {} excluded).",
            c.sample_size, r.eligible, fraction, c.seed, c.reference.included, c.reference.excluded
        ),
        format!(
            "An AI configuration could screen the remaining records only with recall >= {} and Cohen's kappa >= {} against the reference, with at least {} included records in the sample; within {} of a threshold the release needed explicit confirmation{}.",
            f(Some(t.recall)),
            f(Some(t.kappa)),
            t.min_included,
            f(Some(t.margin)),
            if t.require_ci {
                "; the lower bound of the 95% bootstrap interval also had to reach the thresholds"
            } else {
                ""
            }
        ),
    ];
    if c.humans.kappa.is_some() {
        lines.push(format!(
            "Agreement between the two human screenings of the sample: kappa {} ({} of {} records diverged and were resolved in the study decision).",
            f(c.humans.kappa),
            c.humans.divergent,
            c.humans.compared
        ));
    }
    // The configurations of the approval (as they were), otherwise the current ones.
    let tested = c
        .approval
        .as_ref()
        .and_then(|a| a.get("configs_tested"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| {
            c.configs
                .iter()
                .map(|cfg| {
                    serde_json::json!({
                        "name": cfg.screening.name,
                        "model": cfg.screening.model_name,
                        "template": cfg.screening.template_name,
                        "temperature": cfg.screening.temperature,
                        "reasoning_effort": cfg.screening.reasoning_effort.map(|e| e.as_str()),
                        "seal": cfg.evaluation.seal.web_key(),
                        "metrics": cfg.evaluation.metrics,
                        "ci": cfg.evaluation.ci,
                        "unparsed": cfg.evaluation.unparsed,
                    })
                })
                .collect()
        });
    for cfg in &tested {
        let Some(m) = cfg.get("metrics").filter(|m| m.is_object()) else {
            continue;
        };
        let ci = |metric: &str, bound: &str| {
            num(cfg
                .get("ci")
                .and_then(|c| c.get(metric))
                .and_then(|c| c.get(bound)))
        };
        let text = |key: &str| cfg.get(key).and_then(Value::as_str).unwrap_or_default();
        let unparsed = cfg.get("unparsed").and_then(Value::as_i64).unwrap_or(0);
        lines.push(format!(
            "Configuration \"{}\" ({}{}, temperature {}{}): recall {} (95% CI {}-{}), precision {}, kappa {} (95% CI {}-{}), accuracy {}{}: {}.",
            text("name"),
            Some(text("model")).filter(|m| !m.is_empty()).unwrap_or("model not recorded"),
            Some(text("template"))
                .filter(|t| !t.is_empty())
                .map(|t| format!(", template \"{t}\""))
                .unwrap_or_default(),
            num(cfg.get("temperature")).map_or_else(|| "n/a".to_string(), |v| v.to_string()),
            Some(text("reasoning_effort"))
                .filter(|e| !e.is_empty())
                .map(|e| format!(", reasoning effort {e}"))
                .unwrap_or_default(),
            f(num(m.get("recall"))),
            f(ci("recall", "low")),
            f(ci("recall", "high")),
            f(num(m.get("precision"))),
            f(num(m.get("kappa"))),
            f(ci("kappa", "low")),
            f(ci("kappa", "high")),
            f(num(m.get("accuracy"))),
            if unparsed > 0 {
                format!(", {unparsed} responses not interpreted (counted as inclusions)")
            } else {
                String::new()
            },
            seal_text(text("seal")).to_lowercase()
        ));
    }
    if let Some(a) = &c.approval {
        let runs = a.get("runs").and_then(Value::as_i64).unwrap_or(1);
        lines.push(format!(
            "Configuration \"{}\" was released for the remaining records{}{}{}{}.",
            a.get("screening_name")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            c.approved_by
                .as_deref()
                .map(|b| format!(" by {b}"))
                .unwrap_or_default(),
            c.approved_at
                .as_deref()
                .map(|d| format!(" on {}", d.get(..10).unwrap_or(d)))
                .unwrap_or_default(),
            if a.get("confirmed_borderline").and_then(Value::as_bool) == Some(true) {
                " (borderline, confirmed explicitly)"
            } else {
                ""
            },
            if runs > 1 {
                format!(", run {runs} times")
            } else {
                String::new()
            }
        ));
    }
    if c.consolidation.is_some() {
        let p = &r.paths;
        lines.push(format!(
            "AI decisions on the remaining records: {} included, {} excluded with a firm exclusion (a criterion with an extreme score). Weak exclusions, responses not interpreted and disagreeing runs were sent to human review: {} reviewed, {} still pending. {} records were decided by people{}.",
            p.ai_included,
            p.ai_excluded,
            p.reviewed,
            p.review_pending,
            p.human,
            if p.na_bulk > 0 {
                format!("; {} were included with \"include all N/A\"", p.na_bulk)
            } else {
                String::new()
            }
        ));
    }
    lines.push(format!(
        "Calibration workflow and default thresholds based on: {REFERENCE}"
    ));
    lines
}
