//! Quality assessment (Phase 6, only with the phase on in the project): the questions with their
//! possible scores (the web's `QualityQuestionController`), the scores per study in each assessment
//! (`study_quality_scores`), and what is stored from the AI's response
//! (`ProcessQualityAssessmentStudy`).

use std::collections::{BTreeMap, HashMap};

use alr_domain::quality::{
    self, format_score, max_score, next_question_id, QualityError, QualityQuestion, QuestionInput,
    ScoreAnswer, JUSTIFICATION_LIMIT,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::SqliteConnection;

use crate::entity::{self, Fields};
use crate::planning::list_quality_questions;
use crate::runs::{get_run, read_reply, RunPhase, RunReply, ELIGIBLE};
use crate::{ProjectStore, StoreError};

pub(crate) async fn ensure_enabled(conn: &mut SqliteConnection) -> Result<(), StoreError> {
    let enabled: bool = sqlx::query_scalar("SELECT quality_assessment FROM project WHERE id = 1")
        .fetch_one(conn)
        .await?;
    if enabled {
        Ok(())
    } else {
        Err(QualityError::Disabled.into())
    }
}

/// The questions in natural order of the code, with the scores from highest to lowest.
pub(crate) async fn questions_for_ai(
    conn: &mut SqliteConnection,
) -> Result<Vec<QualityQuestion>, StoreError> {
    let mut questions = list_quality_questions(conn).await?;
    for q in &mut questions {
        quality::sort_options(&mut q.options);
    }
    Ok(questions)
}

async fn upsert_score(
    conn: &mut SqliteConnection,
    run: &str,
    study: &str,
    question: &str,
    answer: &ScoreAnswer,
    actor: &str,
) -> Result<(), StoreError> {
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT uuid FROM quality_scores WHERE assessment_uuid = ? AND study_uuid = ? \
         AND question_uuid = ? AND deleted_at IS NULL",
    )
    .bind(run)
    .bind(study)
    .bind(question)
    .fetch_optional(&mut *conn)
    .await?;
    let values: Fields = vec![
        ("score", json!(answer.score)),
        ("justification", json!(answer.justification)),
    ];
    match existing {
        Some(uuid) => {
            entity::update(conn, entity::QUALITY_SCORES, &uuid, &values, actor).await?;
        }
        None => {
            let mut fields: Fields = vec![
                ("assessment_uuid", json!(run)),
                ("study_uuid", json!(study)),
                ("question_uuid", json!(question)),
            ];
            fields.extend(values);
            entity::insert(conn, entity::QUALITY_SCORES, &fields, actor).await?;
        }
    }
    Ok(())
}

/// Stores the AI's scores and returns the passages by question and how many questions it answered.
pub(crate) async fn save_ai_scores(
    conn: &mut SqliteConnection,
    run: &str,
    study: &str,
    output: Option<&Map<String, Value>>,
    actor: &str,
) -> Result<(BTreeMap<String, Vec<String>>, usize), StoreError> {
    let Some(output) = output else {
        return Ok((BTreeMap::new(), 0));
    };
    let questions = questions_for_ai(&mut *conn).await?;
    let scores = quality::scores_from_output(output, &questions);
    for (question, answer) in &scores {
        upsert_score(&mut *conn, run, study, question, answer, actor).await?;
    }
    Ok((quality::question_evidence(output, &questions), scores.len()))
}

/// A question as the interface shows it: with the maximum score and the formatted scores.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionView {
    #[serde(flatten)]
    pub question: QualityQuestion,
    pub max_score: f64,
    /// The text of each score, in the order of the options ("1", "0.5").
    pub labels: Vec<String>,
}

/// A study in an assessment: the scores by question and what the AI answered.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityDetail {
    pub study: alr_domain::studies::Study,
    /// Score and justification by uuid of the question.
    pub scores: HashMap<String, ScoreAnswer>,
    pub reply: RunReply,
}

/// A score of the human assessment.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreInput {
    pub question: String,
    pub score: Option<f64>,
    pub justification: Option<String>,
}

/// The spreadsheet of an assessment: the sheet of the scores and that of the questions.
#[derive(Debug, Clone, PartialEq)]
pub struct QualitySheet {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub legend: Vec<Vec<Value>>,
}

impl ProjectStore {
    pub async fn quality_question_views(&self) -> Result<Vec<QuestionView>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        Ok(questions_for_ai(&mut conn)
            .await?
            .into_iter()
            .map(|q| QuestionView {
                max_score: max_score(&q),
                labels: q.options.iter().map(|o| format_score(o.score)).collect(),
                question: q,
            })
            .collect())
    }

    async fn question_code(
        conn: &mut SqliteConnection,
        custom_id: Option<String>,
        except: Option<&str>,
    ) -> Result<String, StoreError> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT uuid, custom_id FROM quality_questions WHERE deleted_at IS NULL",
        )
        .fetch_all(conn)
        .await?;
        match custom_id {
            Some(id) => {
                if rows
                    .iter()
                    .any(|(u, c)| *c == id && Some(u.as_str()) != except)
                {
                    return Err(QualityError::QuestionIdTaken { custom_id: id }.into());
                }
                Ok(id)
            }
            None => Ok(next_question_id(rows.iter().map(|(_, c)| c.as_str()))),
        }
    }

    async fn insert_options(
        conn: &mut SqliteConnection,
        question: &str,
        input: &QuestionInput,
        actor: &str,
    ) -> Result<(), StoreError> {
        for o in &input.options {
            let fields: Fields = vec![
                ("question_uuid", json!(question)),
                ("score", json!(o.score)),
                ("description", json!(o.description)),
            ];
            entity::insert(conn, entity::QUALITY_OPTIONS, &fields, actor).await?;
        }
        Ok(())
    }

    /// Creates a question with its scores; without a code, it gets the next `QA<n>`.
    pub async fn add_quality_question(&self, input: QuestionInput) -> Result<String, StoreError> {
        let input = input.normalized()?;
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        ensure_enabled(&mut tx).await?;
        let custom_id = Self::question_code(&mut tx, input.custom_id.clone(), None).await?;
        let fields: Fields = vec![
            ("custom_id", json!(custom_id)),
            ("dimension", json!(input.dimension)),
            ("question", json!(input.question)),
        ];
        let uuid = entity::insert(&mut tx, entity::QUALITY_QUESTIONS, &fields, actor).await?;
        Self::insert_options(&mut tx, &uuid, &input, actor).await?;
        tx.commit().await?;
        Ok(uuid)
    }

    /// Updates the question; the scores are replaced, and those already given to studies stay as
    /// they are.
    pub async fn update_quality_question(
        &self,
        uuid: &str,
        input: QuestionInput,
    ) -> Result<(), StoreError> {
        let input = input.normalized()?;
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        ensure_enabled(&mut tx).await?;
        let custom_id = Self::question_code(&mut tx, input.custom_id.clone(), Some(uuid)).await?;
        let fields: Fields = vec![
            ("custom_id", json!(custom_id)),
            ("dimension", json!(input.dimension)),
            ("question", json!(input.question)),
        ];
        entity::update(&mut tx, entity::QUALITY_QUESTIONS, uuid, &fields, actor).await?;
        let old: Vec<String> = sqlx::query_scalar(
            "SELECT uuid FROM quality_question_options WHERE question_uuid = ? AND deleted_at IS NULL",
        )
        .bind(uuid)
        .fetch_all(&mut *tx)
        .await?;
        for o in old {
            entity::soft_delete(&mut tx, entity::QUALITY_OPTIONS, &o, actor).await?;
        }
        Self::insert_options(&mut tx, uuid, &input, actor).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Deletes the question with its possible scores and the scores given to it (the web's
    /// cascade).
    pub async fn delete_quality_question(&self, uuid: &str) -> Result<(), StoreError> {
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        ensure_enabled(&mut tx).await?;
        for (e, table, column) in [
            (
                entity::QUALITY_OPTIONS,
                "quality_question_options",
                "question_uuid",
            ),
            (entity::QUALITY_SCORES, "quality_scores", "question_uuid"),
        ] {
            let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT uuid FROM {table} WHERE {column} = ? AND deleted_at IS NULL"
            )))
            .bind(uuid)
            .fetch_all(&mut *tx)
            .await?;
            for row in rows {
                entity::soft_delete(&mut tx, e, &row, actor).await?;
            }
        }
        entity::soft_delete(&mut tx, entity::QUALITY_QUESTIONS, uuid, actor).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn quality_detail(
        &self,
        run: &str,
        study: &str,
    ) -> Result<QualityDetail, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let r = get_run(&mut conn, run).await?;
        if r.phase != RunPhase::Quality {
            return Err(StoreError::NotFound);
        }
        let s = crate::studies::get_study(&mut conn, study).await?;
        let rows: Vec<(String, Option<f64>, Option<String>)> = sqlx::query_as(
            "SELECT question_uuid, score, justification FROM quality_scores \
             WHERE assessment_uuid = ? AND study_uuid = ? AND deleted_at IS NULL",
        )
        .bind(run)
        .bind(study)
        .fetch_all(&mut *conn)
        .await?;
        let reply = read_reply(&mut conn, RunPhase::Quality, run, study).await?;
        Ok(QualityDetail {
            study: s,
            scores: rows
                .into_iter()
                .map(|(q, score, justification)| {
                    (
                        q,
                        ScoreAnswer {
                            score,
                            justification,
                        },
                    )
                })
                .collect(),
            reply,
        })
    }

    /// Saves the scores the person gave (`saveScores`): each score must be one of the question's
    /// options; without a score and a justification, the row is removed. Returns the study's total.
    pub async fn save_quality_scores(
        &self,
        run: &str,
        study: &str,
        scores: &[ScoreInput],
    ) -> Result<f64, StoreError> {
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        ensure_enabled(&mut tx).await?;
        let r = get_run(&mut tx, run).await?;
        if r.phase != RunPhase::Quality {
            return Err(StoreError::NotFound);
        }
        crate::studies::get_study(&mut tx, study).await?;
        let questions = questions_for_ai(&mut tx).await?;
        for input in scores {
            let Some(q) = questions.iter().find(|q| q.uuid == input.question) else {
                continue;
            };
            if let Some(score) = input.score {
                if !q.options.iter().any(|o| (o.score - score).abs() < 0.0001) {
                    return Err(QualityError::InvalidScore {
                        score,
                        custom_id: q.custom_id.clone(),
                    }
                    .into());
                }
            }
            let justification = input
                .justification
                .as_deref()
                .map(|j| alr_domain::php::trim(j).to_string())
                .filter(|j| !j.is_empty());
            if justification
                .as_deref()
                .is_some_and(|j| j.chars().count() > JUSTIFICATION_LIMIT)
            {
                return Err(QualityError::JustificationTooLong.into());
            }
            if input.score.is_none() && justification.is_none() {
                let existing: Option<String> = sqlx::query_scalar(
                    "SELECT uuid FROM quality_scores WHERE assessment_uuid = ? AND study_uuid = ? \
                     AND question_uuid = ? AND deleted_at IS NULL",
                )
                .bind(run)
                .bind(study)
                .bind(&q.uuid)
                .fetch_optional(&mut *tx)
                .await?;
                if let Some(uuid) = existing {
                    entity::soft_delete(&mut tx, entity::QUALITY_SCORES, &uuid, actor).await?;
                }
                continue;
            }
            let answer = ScoreAnswer {
                score: input.score,
                justification,
            };
            upsert_score(&mut tx, run, study, &q.uuid, &answer, actor).await?;
        }
        let total: f64 = sqlx::query_scalar(
            "SELECT TOTAL(score) FROM quality_scores WHERE assessment_uuid = ? AND study_uuid = ? \
             AND deleted_at IS NULL",
        )
        .bind(run)
        .bind(study)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(total)
    }

    /// The assessment's spreadsheet (the web's `download`): one row per study with the score of
    /// each question, the total, the maximum, and the justifications; the "Questions" sheet with
    /// the possible scores.
    pub async fn quality_sheet(&self, run: &str) -> Result<QualitySheet, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let r = get_run(&mut conn, run).await?;
        if r.phase != RunPhase::Quality {
            return Err(StoreError::NotFound);
        }
        let questions = questions_for_ai(&mut conn).await?;
        let mut headers = vec!["Study ID".to_string(), "Study Name".to_string()];
        for q in &questions {
            headers.push(match q.dimension.as_deref().filter(|d| !d.is_empty()) {
                Some(d) => format!("{} ({d})", q.custom_id),
                None => q.custom_id.clone(),
            });
        }
        headers.push("Total".into());
        headers.push("Maximum".into());
        for q in &questions {
            headers.push(format!("{} justification", q.custom_id));
        }
        let max_total: f64 = questions.iter().map(max_score).sum();
        let studies: Vec<(String, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT s.uuid, s.custom_id, s.name FROM studies s WHERE {ELIGIBLE} ORDER BY {}",
            crate::studies::order_by(crate::SortKey::CustomId, false)
        )))
        .fetch_all(&mut *conn)
        .await?;
        let scores: Vec<(String, String, Option<f64>, Option<String>)> = sqlx::query_as(
            "SELECT study_uuid, question_uuid, score, justification FROM quality_scores \
             WHERE assessment_uuid = ? AND deleted_at IS NULL",
        )
        .bind(run)
        .fetch_all(&mut *conn)
        .await?;
        // By study and question: the score and the justification.
        type Answer = (Option<f64>, Option<String>);
        let mut by: HashMap<String, HashMap<String, Answer>> = HashMap::new();
        for (s, q, score, j) in scores {
            by.entry(s).or_default().insert(q, (score, j));
        }
        let empty = HashMap::new();
        let rows = studies
            .into_iter()
            .map(|(uuid, custom_id, name)| {
                let study = by.get(&uuid).unwrap_or(&empty);
                let mut row = vec![json!(custom_id), json!(name)];
                let mut total = 0.0;
                for q in &questions {
                    let score = study.get(&q.uuid).and_then(|(s, _)| *s);
                    row.push(score.map_or(json!(""), |s| json!(s)));
                    total += score.unwrap_or(0.0);
                }
                row.push(if study.is_empty() {
                    json!("")
                } else {
                    json!(total)
                });
                row.push(json!(max_total));
                for q in &questions {
                    let j = study.get(&q.uuid).and_then(|(_, j)| j.clone());
                    row.push(json!(j.unwrap_or_default()));
                }
                row
            })
            .collect();
        let mut legend = vec![vec![
            json!("Code"),
            json!("Dimension"),
            json!("Question"),
            json!("Score"),
            json!("When to apply"),
        ]];
        for q in &questions {
            for o in &q.options {
                legend.push(vec![
                    json!(q.custom_id),
                    json!(q.dimension.clone().unwrap_or_default()),
                    json!(q.question),
                    json!(o.score),
                    json!(o.description.clone().unwrap_or_default()),
                ]);
            }
        }
        Ok(QualitySheet {
            headers,
            rows,
            legend,
        })
    }
}
