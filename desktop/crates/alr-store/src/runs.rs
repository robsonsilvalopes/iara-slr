//! Execuções da extração de dados e da avaliação de qualidade (Fase 6): uma extração ou uma
//! avaliação, humana ou por IA, sobre os estudos incluídos na seleção final (`Extraction` e
//! `QualityAssessment` da web). As duas têm a mesma forma; mudam as tabelas, o tipo do template
//! e o que se grava de cada resposta (valores dos campos ou notas das questões).

use std::collections::BTreeMap;
use std::path::PathBuf;

use alr_domain::screening::{ScreeningError, ScreeningInput, ScreeningKind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqliteConnection, SqlitePool};

use crate::entity::{self, Entity, Fields};
use crate::{ProjectStore, StoreError};

/// Extração de dados ou avaliação de qualidade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunPhase {
    Extraction,
    Quality,
}

impl RunPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            RunPhase::Extraction => "extraction",
            RunPhase::Quality => "quality",
        }
    }

    /// Tipo do template (`templates.type`).
    pub fn template_type(self) -> &'static str {
        self.as_str()
    }

    pub(crate) fn runs_table(self) -> &'static str {
        match self {
            RunPhase::Extraction => "extractions",
            RunPhase::Quality => "quality_assessments",
        }
    }

    pub(crate) fn rows_table(self) -> &'static str {
        match self {
            RunPhase::Extraction => "extraction_studies",
            RunPhase::Quality => "quality_assessment_studies",
        }
    }

    /// Coluna das linhas por estudo que aponta para a execução.
    pub(crate) fn run_column(self) -> &'static str {
        match self {
            RunPhase::Extraction => "extraction_uuid",
            RunPhase::Quality => "assessment_uuid",
        }
    }

    /// Onde ficam as respostas humanas (valores dos campos ou notas).
    pub(crate) fn answers_table(self) -> &'static str {
        match self {
            RunPhase::Extraction => "extraction_values",
            RunPhase::Quality => "quality_scores",
        }
    }

    fn runs_entity(self) -> Entity {
        match self {
            RunPhase::Extraction => entity::EXTRACTIONS,
            RunPhase::Quality => entity::QUALITY_ASSESSMENTS,
        }
    }

    pub(crate) fn rows_entity(self) -> Entity {
        match self {
            RunPhase::Extraction => entity::EXTRACTION_STUDIES,
            RunPhase::Quality => entity::QUALITY_ASSESSMENT_STUDIES,
        }
    }

    pub(crate) fn answers_entity(self) -> Entity {
        match self {
            RunPhase::Extraction => entity::EXTRACTION_VALUES,
            RunPhase::Quality => entity::QUALITY_SCORES,
        }
    }
}

/// Os estudos que a extração e a qualidade cobrem: os incluídos na seleção final.
pub(crate) const ELIGIBLE: &str = "s.deleted_at IS NULL AND s.final_status = 1";

/// Uma extração ou avaliação.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub uuid: String,
    pub phase: RunPhase,
    pub number: i64,
    pub name: String,
    pub kind: ScreeningKind,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub template_uuid: Option<String>,
    pub template_name: Option<String>,
    pub temperature: Option<f64>,
    pub reviewer_uuid: String,
    pub reviewer_name: Option<String>,
    pub date: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunProgress {
    /// Estudos incluídos na seleção final.
    pub total: u32,
    /// Feitos: por IA, com resposta gravada; por uma pessoa, com algum valor ou nota.
    pub done: u32,
    pub cost: f64,
    pub tokens: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    #[serde(flatten)]
    pub run: Run,
    pub progress: RunProgress,
}

/// O que a IA gravou para um estudo numa execução.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunReply {
    pub answered: bool,
    pub error: Option<String>,
    pub input_ai: Option<String>,
    pub output_ai: Option<String>,
    /// Trechos por campo ou questão (uuid → trechos).
    pub evidence: BTreeMap<String, Vec<String>>,
    pub duration_ms: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub cost: Option<f64>,
}

/// Um estudo na lista de uma execução.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunStudy {
    pub uuid: String,
    pub custom_id: String,
    pub name: String,
    pub year: Option<i64>,
    pub has_pdf: bool,
    pub done: bool,
    /// Na qualidade: a soma das notas do estudo.
    pub total: Option<f64>,
}

fn select(phase: RunPhase) -> String {
    format!(
        "SELECT r.uuid, r.number, r.name, r.kind, r.model_id, r.model_name, r.template_uuid, \
         t.name, r.temperature, r.reviewer_uuid, v.name, r.date, r.created_at \
         FROM {} r \
         LEFT JOIN templates t ON t.uuid = r.template_uuid AND t.deleted_at IS NULL \
         LEFT JOIN reviewers v ON v.uuid = r.reviewer_uuid",
        phase.runs_table()
    )
}

fn read_run(phase: RunPhase, row: &SqliteRow) -> Result<Run, StoreError> {
    let kind: String = row.try_get(3)?;
    Ok(Run {
        uuid: row.try_get(0)?,
        phase,
        number: row.try_get(1)?,
        name: row.try_get(2)?,
        kind: ScreeningKind::parse(&kind)
            .ok_or_else(|| StoreError::Corrupt(format!("tipo de execução: {kind}")))?,
        model_id: row.try_get(4)?,
        model_name: row.try_get(5)?,
        template_uuid: row.try_get(6)?,
        template_name: row.try_get(7)?,
        temperature: row.try_get(8)?,
        reviewer_uuid: row.try_get(9)?,
        reviewer_name: row.try_get(10)?,
        date: row.try_get(11)?,
        created_at: row.try_get(12)?,
    })
}

/// A execução com esse uuid, de qualquer das duas fases.
pub(crate) async fn get_run(conn: &mut SqliteConnection, uuid: &str) -> Result<Run, StoreError> {
    for phase in [RunPhase::Extraction, RunPhase::Quality] {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "{} WHERE r.uuid = ? AND r.deleted_at IS NULL",
            select(phase)
        )))
        .bind(uuid)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(row) = row {
            return read_run(phase, &row);
        }
    }
    Err(StoreError::NotFound)
}

async fn list_runs(conn: &mut SqliteConnection, phase: RunPhase) -> Result<Vec<Run>, StoreError> {
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "{} WHERE r.deleted_at IS NULL ORDER BY r.number DESC",
        select(phase)
    )))
    .fetch_all(conn)
    .await?;
    rows.iter().map(|r| read_run(phase, r)).collect()
}

/// Subconsulta dos estudos feitos numa execução (`assessedStudyIds` da web).
fn done_clause(run: &Run) -> String {
    let p = run.phase;
    if run.kind.is_ai() {
        format!(
            "SELECT study_uuid FROM {} WHERE {} = ?1 AND deleted_at IS NULL AND output_ai IS NOT NULL",
            p.rows_table(),
            p.run_column()
        )
    } else {
        format!(
            "SELECT study_uuid FROM {} WHERE {} = ?1 AND deleted_at IS NULL",
            p.answers_table(),
            p.run_column()
        )
    }
}

async fn progress(conn: &mut SqliteConnection, run: &Run) -> Result<RunProgress, StoreError> {
    let p = run.phase;
    let sql = format!(
        "SELECT COUNT(*), SUM(s.uuid IN ({})), TOTAL(r.cost), TOTAL(r.total_tokens) \
         FROM studies s LEFT JOIN {} r ON r.study_uuid = s.uuid AND r.{} = ?1 \
         AND r.deleted_at IS NULL WHERE {ELIGIBLE}",
        done_clause(run),
        p.rows_table(),
        p.run_column()
    );
    let (total, done, cost, tokens): (i64, Option<i64>, f64, f64) =
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(&run.uuid)
            .fetch_one(conn)
            .await?;
    let n = |v: i64| u32::try_from(v).unwrap_or(0);
    Ok(RunProgress {
        total: n(total),
        done: n(done.unwrap_or(0)),
        cost,
        tokens: tokens as i64,
    })
}

async fn next_number(conn: &mut SqliteConnection, phase: RunPhase) -> Result<i64, StoreError> {
    let max: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT MAX(number) FROM {}",
        phase.runs_table()
    )))
    .fetch_one(conn)
    .await?;
    Ok(max.unwrap_or(0) + 1)
}

/// Uma execução nova: os dados do formulário e o nome do modelo em "Meus modelos".
#[derive(Debug, Clone)]
pub struct NewRun {
    pub input: ScreeningInput,
    pub model_name: Option<String>,
}

pub(crate) async fn row_uuid(
    conn: &mut SqliteConnection,
    phase: RunPhase,
    run: &str,
    study: &str,
) -> Result<Option<String>, StoreError> {
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT uuid FROM {} WHERE {} = ? AND study_uuid = ? AND deleted_at IS NULL",
        phase.rows_table(),
        phase.run_column()
    )))
    .bind(run)
    .bind(study)
    .fetch_optional(conn)
    .await?)
}

/// Cria ou altera a linha da execução para o estudo (`updateOrInsert` da web).
pub(crate) async fn upsert_row(
    conn: &mut SqliteConnection,
    phase: RunPhase,
    run: &str,
    study: &str,
    fields: Fields,
    actor: &str,
) -> Result<(), StoreError> {
    match row_uuid(conn, phase, run, study).await? {
        Some(uuid) => {
            entity::update(conn, phase.rows_entity(), &uuid, &fields, actor).await?;
        }
        None => {
            let mut all: Fields = vec![
                (phase.run_column(), json!(run)),
                ("study_uuid", json!(study)),
            ];
            all.extend(fields);
            entity::insert(conn, phase.rows_entity(), &all, actor).await?;
        }
    }
    Ok(())
}

/// O erro gravado quando a IA não pôde ser chamada (`{"error": "..."}`).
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

/// O que a IA gravou para o estudo, ou o padrão se ainda não rodou.
pub(crate) async fn read_reply(
    conn: &mut SqliteConnection,
    phase: RunPhase,
    run: &str,
    study: &str,
) -> Result<RunReply, StoreError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT input_ai, output_ai, evidence, duration_ms, input_tokens, output_tokens, \
         total_tokens, cost FROM {} WHERE {} = ? AND study_uuid = ? AND deleted_at IS NULL",
        phase.rows_table(),
        phase.run_column()
    )))
    .bind(run)
    .bind(study)
    .fetch_optional(conn)
    .await?;
    let Some(row) = row else {
        return Ok(RunReply::default());
    };
    let output: Option<String> = row.try_get(1)?;
    let evidence: Option<String> = row.try_get(2)?;
    Ok(RunReply {
        answered: output.is_some(),
        error: output_error(output.as_deref()),
        input_ai: row.try_get(0)?,
        evidence: evidence
            .as_deref()
            .and_then(|e| serde_json::from_str(e).ok())
            .unwrap_or_default(),
        output_ai: output,
        duration_ms: row.try_get(3)?,
        input_tokens: row.try_get(4)?,
        output_tokens: row.try_get(5)?,
        total_tokens: row.try_get(6)?,
        cost: row.try_get(7)?,
    })
}

/// O template da execução, para o prompt.
pub(crate) async fn run_template(
    conn: &mut SqliteConnection,
    run: &Run,
) -> Result<String, StoreError> {
    let uuid = run
        .template_uuid
        .as_deref()
        .ok_or(ScreeningError::TemplateRequired)?;
    Ok(
        sqlx::query_scalar("SELECT template FROM templates WHERE uuid = ? AND deleted_at IS NULL")
            .bind(uuid)
            .fetch_optional(conn)
            .await?
            .ok_or(ScreeningError::TemplateRequired)?,
    )
}

/// O que a tarefa manda para a IA.
#[derive(Debug, Clone, PartialEq)]
pub struct RunWork {
    pub phase: RunPhase,
    pub kind: ScreeningKind,
    pub model_id: String,
    pub prompt: String,
    pub temperature: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RunPrepared {
    Ready(RunWork),
    /// Sem texto completo: grava a linha vazia e o estudo fica pendente, como a web.
    NoFullText {
        reason: String,
    },
    /// O PDF ainda está virando texto: a tarefa espera e tenta de novo.
    TextPending,
}

/// A resposta da IA a gravar.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunOutcome {
    pub input_ai: Option<String>,
    pub output_ai: Option<String>,
    /// O texto da resposta (a mensagem do modelo), de onde saem os valores ou as notas.
    pub content: Option<String>,
    pub duration_ms: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub reasoning_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub cost: Option<f64>,
}

impl RunOutcome {
    /// A IA não pôde ser chamada: o prompt e `{"error": "..."}`, como a web grava.
    pub fn failure(prompt: Option<String>, message: &str) -> Self {
        Self {
            input_ai: prompt,
            output_ai: Some(json!({ "error": message }).to_string()),
            ..Self::default()
        }
    }
}

/// Acesso ao banco para as tarefas de extração e de qualidade, fora dos comandos da interface.
#[derive(Clone)]
pub struct RunJobs {
    pub(crate) pool: SqlitePool,
    pub(crate) root: PathBuf,
    pub(crate) actor: String,
}

impl RunJobs {
    /// Monta o prompt do estudo com o template, o framework e os campos ou questões atuais.
    pub async fn prepare(&self, run: &str, study: &str) -> Result<RunPrepared, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let r = get_run(&mut conn, run).await?;
        if !r.kind.is_ai() {
            return Err(StoreError::Corrupt(
                "execução humana não roda por IA".into(),
            ));
        }
        let model_id = r.model_id.clone().ok_or(ScreeningError::ModelRequired)?;
        let template = run_template(&mut conn, &r).await?;
        let s = crate::studies::get_study(&mut conn, study).await?;
        let text = match crate::screening::full_text(&mut conn, &self.root, &s).await? {
            Ok(Some(text)) => text,
            Ok(None) => return Ok(RunPrepared::TextPending),
            Err(reason) => return Ok(RunPrepared::NoFullText { reason }),
        };
        let framework = crate::planning::read_framework(&mut conn).await?.text();
        let prompt = match r.phase {
            RunPhase::Extraction => {
                let fields = crate::extraction::list_fields(&mut conn).await?;
                alr_domain::extraction::build_prompt(
                    &template,
                    &s.custom_id,
                    &s.name,
                    &framework,
                    &text,
                    &fields,
                )
            }
            RunPhase::Quality => {
                let questions = crate::quality::questions_for_ai(&mut conn).await?;
                alr_domain::quality::build_prompt(
                    &template,
                    &s.custom_id,
                    &s.name,
                    &framework,
                    &text,
                    &questions,
                )
            }
        };
        Ok(RunPrepared::Ready(RunWork {
            phase: r.phase,
            kind: r.kind,
            model_id,
            prompt,
            temperature: r.temperature,
        }))
    }

    /// O prompt que seria mandado, para gravar junto de um erro.
    pub async fn prompt(&self, run: &str, study: &str) -> Option<String> {
        match self.prepare(run, study).await {
            Ok(RunPrepared::Ready(work)) => Some(work.prompt),
            _ => None,
        }
    }

    /// Grava a linha vazia de um estudo sem texto (custo 0, sem resposta).
    pub async fn save_no_text(&self, run: &str, study: &str) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let r = get_run(&mut tx, run).await?;
        crate::studies::get_study(&mut tx, study).await?;
        let fields: Fields = vec![
            ("input_ai", Value::Null),
            ("output_ai", Value::Null),
            ("evidence", Value::Null),
            ("duration_ms", Value::Null),
            ("input_tokens", Value::Null),
            ("output_tokens", Value::Null),
            ("reasoning_tokens", Value::Null),
            ("total_tokens", Value::Null),
            ("cost", json!(0.0)),
        ];
        upsert_row(&mut tx, r.phase, run, study, fields, &self.actor).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Grava a resposta, os trechos e os valores ou notas que a IA deu. Devolve quantos campos
    /// ou questões foram respondidos.
    pub async fn save(
        &self,
        run: &str,
        study: &str,
        outcome: &RunOutcome,
    ) -> Result<usize, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        // A execução ou o estudo podem ter sido apagados enquanto a IA respondia.
        let r = get_run(&mut tx, run).await?;
        crate::studies::get_study(&mut tx, study).await?;
        let output = alr_domain::extraction::parse_json(outcome.content.as_deref());
        let (evidence, answered) = match r.phase {
            RunPhase::Extraction => {
                crate::extraction::save_ai_answers(
                    &mut tx,
                    run,
                    study,
                    output.as_ref(),
                    &self.actor,
                )
                .await?
            }
            RunPhase::Quality => {
                crate::quality::save_ai_scores(&mut tx, run, study, output.as_ref(), &self.actor)
                    .await?
            }
        };
        let fields: Fields = vec![
            ("input_ai", json!(outcome.input_ai)),
            ("output_ai", json!(outcome.output_ai)),
            (
                "evidence",
                if evidence.is_empty() {
                    Value::Null
                } else {
                    json!(evidence)
                },
            ),
            ("duration_ms", json!(outcome.duration_ms)),
            ("input_tokens", json!(outcome.input_tokens)),
            ("output_tokens", json!(outcome.output_tokens)),
            ("reasoning_tokens", json!(outcome.reasoning_tokens)),
            ("total_tokens", json!(outcome.total_tokens)),
            ("cost", json!(outcome.cost)),
        ];
        upsert_row(&mut tx, r.phase, run, study, fields, &self.actor).await?;
        tx.commit().await?;
        Ok(answered)
    }

    /// Grava só o erro (a resposta da IA não chegou).
    pub async fn save_failure(
        &self,
        run: &str,
        study: &str,
        outcome: &RunOutcome,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let r = get_run(&mut tx, run).await?;
        crate::studies::get_study(&mut tx, study).await?;
        let fields: Fields = vec![
            ("input_ai", json!(outcome.input_ai)),
            ("output_ai", json!(outcome.output_ai)),
        ];
        upsert_row(&mut tx, r.phase, run, study, fields, &self.actor).await?;
        tx.commit().await?;
        Ok(())
    }
}

impl ProjectStore {
    pub fn run_jobs(&self) -> RunJobs {
        RunJobs {
            pool: self.pool.clone(),
            root: self.root().to_path_buf(),
            actor: self.actor.uuid.clone(),
        }
    }

    pub async fn runs(&self, phase: RunPhase) -> Result<Vec<RunSummary>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let list = list_runs(&mut conn, phase).await?;
        let mut out = Vec::with_capacity(list.len());
        for run in list {
            let progress = progress(&mut conn, &run).await?;
            out.push(RunSummary { run, progress });
        }
        Ok(out)
    }

    pub async fn run(&self, uuid: &str) -> Result<RunSummary, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let run = get_run(&mut conn, uuid).await?;
        let progress = progress(&mut conn, &run).await?;
        Ok(RunSummary { run, progress })
    }

    /// Cria uma extração ou avaliação (`store` da web). Por IA, precisa de modelo e de um
    /// template do tipo da fase; a qualidade precisa das questões, e a extração por IA, dos campos.
    pub async fn add_run(&self, phase: RunPhase, new: NewRun) -> Result<Run, StoreError> {
        let mut input = new.input.normalized(None)?;
        input.reasoning_effort = None;
        let date = crate::screening::valid_date(&input.date)?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if phase == RunPhase::Quality {
            crate::quality::ensure_enabled(&mut tx).await?;
            let n: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM quality_questions WHERE deleted_at IS NULL",
            )
            .fetch_one(&mut *tx)
            .await?;
            if n == 0 {
                return Err(alr_domain::quality::QualityError::NoQuestions.into());
            }
        }
        if input.kind.is_ai() {
            if phase == RunPhase::Extraction {
                let n: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM extraction_fields WHERE deleted_at IS NULL",
                )
                .fetch_one(&mut *tx)
                .await?;
                if n == 0 {
                    return Err(alr_domain::extraction::ExtractionError::NoFields.into());
                }
            }
            let kind: Option<String> = sqlx::query_scalar(
                "SELECT type FROM templates WHERE uuid = ? AND deleted_at IS NULL",
            )
            .bind(&input.template_uuid)
            .fetch_optional(&mut *tx)
            .await?;
            if kind.as_deref() != Some(phase.template_type()) {
                return Err(ScreeningError::InvalidTemplate.into());
            }
        }
        let number = next_number(&mut tx, phase).await?;
        let model_name = if input.kind.is_ai() {
            new.model_name.or_else(|| input.model_id.clone())
        } else {
            None
        };
        let fields: Fields = vec![
            ("number", json!(number)),
            ("name", json!(input.name)),
            ("kind", json!(input.kind.as_str())),
            ("model_id", json!(input.model_id)),
            ("model_name", json!(model_name)),
            ("template_uuid", json!(input.template_uuid)),
            ("temperature", json!(input.temperature)),
            ("reviewer_uuid", json!(self.actor.uuid)),
            ("date", json!(date)),
            ("executor", json!(self.executor_for(input.kind.is_ai()))),
        ];
        let uuid = entity::insert(&mut tx, phase.runs_entity(), &fields, &self.actor.uuid).await?;
        let run = get_run(&mut tx, &uuid).await?;
        tx.commit().await?;
        Ok(run)
    }

    /// Apaga a execução com as respostas, os valores e as notas dela.
    pub async fn delete_run(&self, uuid: &str) -> Result<(), StoreError> {
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let r = get_run(&mut tx, uuid).await?;
        let p = r.phase;
        for (e, table) in [
            (p.rows_entity(), p.rows_table()),
            (p.answers_entity(), p.answers_table()),
        ] {
            let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT uuid FROM {table} WHERE {} = ? AND deleted_at IS NULL",
                p.run_column()
            )))
            .bind(uuid)
            .fetch_all(&mut *tx)
            .await?;
            for row in rows {
                entity::soft_delete(&mut tx, e, &row, actor).await?;
            }
        }
        entity::soft_delete(&mut tx, p.runs_entity(), uuid, actor).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Estudos a mandar para a IA: todos os incluídos na seleção final ou só os sem resposta
    /// (`pendingStudies` da web), em ordem natural do código.
    pub async fn run_targets(
        &self,
        uuid: &str,
        only_pending: bool,
    ) -> Result<Vec<String>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let r = get_run(&mut conn, uuid).await?;
        let p = r.phase;
        self.ensure_executor(&mut conn, p.runs_table(), uuid)
            .await?;
        let pending = if only_pending {
            format!(
                " AND s.uuid NOT IN (SELECT study_uuid FROM {} WHERE {} = ?1 \
                 AND deleted_at IS NULL AND output_ai IS NOT NULL)",
                p.rows_table(),
                p.run_column()
            )
        } else {
            " AND ?1 IS NOT NULL".to_string()
        };
        let sql = format!(
            "SELECT s.uuid FROM studies s WHERE {ELIGIBLE}{pending} ORDER BY {}",
            crate::studies::order_by(crate::SortKey::CustomId, false)
        );
        Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(uuid)
            .fetch_all(&mut *conn)
            .await?)
    }

    /// Os estudos incluídos na seleção final com o que a execução fez em cada um.
    pub async fn run_studies(&self, uuid: &str) -> Result<Vec<RunStudy>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let r = get_run(&mut conn, uuid).await?;
        let total = if r.phase == RunPhase::Quality {
            "(SELECT TOTAL(q.score) FROM quality_scores q WHERE q.assessment_uuid = ?1 \
             AND q.study_uuid = s.uuid AND q.deleted_at IS NULL)"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT s.uuid, s.custom_id, s.name, s.year, s.pdf_path IS NOT NULL, \
             s.uuid IN ({}), {total} FROM studies s WHERE {ELIGIBLE} ORDER BY {}",
            done_clause(&r),
            crate::studies::order_by(crate::SortKey::CustomId, false)
        );
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(uuid)
            .fetch_all(&mut *conn)
            .await?;
        rows.iter()
            .map(|row| {
                let done: bool = row.try_get(5)?;
                let total: Option<f64> = row.try_get(6)?;
                Ok(RunStudy {
                    uuid: row.try_get(0)?,
                    custom_id: row.try_get(1)?,
                    name: row.try_get(2)?,
                    year: row.try_get(3)?,
                    has_pdf: row.try_get(4)?,
                    done,
                    total: if r.phase == RunPhase::Quality && done {
                        total
                    } else {
                        None
                    },
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(Into::into)
    }

    /// O que a IA respondeu para o estudo nesta execução.
    pub async fn run_reply(&self, run: &str, study: &str) -> Result<RunReply, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let r = get_run(&mut conn, run).await?;
        read_reply(&mut conn, r.phase, run, study).await
    }

    /// Execuções e estudos feitos para as etapas: extrações, avaliações e estudos da seleção
    /// final com alguma nota de qualidade (`ProjectStatistics`).
    pub(crate) async fn appraisal_counts(
        &self,
    ) -> Result<(usize, usize, usize, usize), StoreError> {
        let mut conn = self.pool.acquire().await?;
        let n = |v: i64| usize::try_from(v).unwrap_or(0);
        let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT COUNT(*) FROM studies s WHERE {ELIGIBLE}"
        )))
        .fetch_one(&mut *conn)
        .await?;
        let extractions: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM extractions WHERE deleted_at IS NULL")
                .fetch_one(&mut *conn)
                .await?;
        let enabled: bool =
            sqlx::query_scalar("SELECT quality_assessment FROM project WHERE id = 1")
                .fetch_one(&mut *conn)
                .await?;
        let (quality, assessed) = if enabled {
            let runs: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM quality_assessments WHERE deleted_at IS NULL",
            )
            .fetch_one(&mut *conn)
            .await?;
            let assessed: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT COUNT(DISTINCT q.study_uuid) FROM quality_scores q \
                 JOIN quality_assessments a ON a.uuid = q.assessment_uuid AND a.deleted_at IS NULL \
                 JOIN studies s ON s.uuid = q.study_uuid \
                 WHERE q.deleted_at IS NULL AND {ELIGIBLE}"
            )))
            .fetch_one(&mut *conn)
            .await?;
            (runs, assessed)
        } else {
            (0, 0)
        };
        Ok((n(total), n(extractions), n(quality), n(assessed)))
    }
}

/// O nome do arquivo da planilha de uma execução (`extraction_data_<n>_<data>.xlsx`).
pub fn run_export_name(run: &Run) -> String {
    let stamp = jiff::ZonedDateTime::now().strftime("%Y-%m-%d_%H%M%S");
    match run.phase {
        RunPhase::Extraction => format!("extraction_data_{}_{stamp}.xlsx", run.number),
        RunPhase::Quality => format!("quality_assessment_{}_{stamp}.xlsx", run.number),
    }
}
