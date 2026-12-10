//! Seleção inicial: triagens (humanas e por IA), decisões por estudo e o trabalho das tarefas
//! de triagem por IA (`ProcessOpenRouterStudy`, `ProcessOllamaStudy` da web).

use alr_domain::llm::ReasoningEffort;
use alr_domain::screening::{
    self, human_origin, CriteriaMap, CriterionScore, Origin, PromptCriterion, PromptStudy, Scope,
    ScreeningError, ScreeningInput, ScreeningKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqliteConnection, SqlitePool};

use crate::entity::{self, Entity, Fields};
use crate::planning::read_framework;
use crate::studies::{get_study, set_criteria, CriteriaPhase, StudyCriteria};
use crate::{ProjectStore, StoreError};

/// Uma triagem da seleção inicial.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Screening {
    pub uuid: String,
    /// Ordem de criação no projeto (1, 2, 3...).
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

/// Andamento de uma triagem nos estudos que ela cobre.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreeningProgress {
    pub total: u32,
    /// Com decisão ou com resposta da IA (mesmo ilegível ou com erro).
    pub answered: u32,
    pub included: u32,
    pub excluded: u32,
    /// Respostas da IA sem decisão legível (ou com erro).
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

/// Uma triagem nova e o modelo escolhido em "Meus modelos" (nome e o objeto `reasoning` do
/// catálogo, para validar o esforço).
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

/// O resultado de uma triagem para um estudo, como a janela do estudo mostra.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyScreening {
    pub screening: Screening,
    /// O estudo está entre os que a triagem cobre.
    pub in_scope: bool,
    pub answered: bool,
    pub status: Option<bool>,
    pub criteria: StudyCriteria,
    /// Texto da resposta da IA.
    pub content: Option<String>,
    /// Notas por critério que a IA deu (templates Likert).
    pub scores: Vec<CriterionScore>,
    /// Erro da última tentativa, quando a IA não pôde ser chamada.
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

/// Resultado de "incluir todos os N/A".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum IncludeNaOutcome {
    Included {
        count: u32,
    },
    /// Há estudos que a calibração mandou para revisão humana: confirme para incluí-los também.
    NeedsConfirmation {
        pending: u32,
    },
}

/// Linha da planilha de uma triagem.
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

/// Linha da planilha dos incluídos na seleção inicial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitialIncluded {
    pub custom_id: String,
    pub name: String,
    pub doi: Option<String>,
    pub abstract_text: Option<String>,
    pub link: Option<String>,
    /// Coluna "Decision source" (`SampleCalibration::originLabel`).
    pub decision_source: String,
}

// ---------------------------------------------------------------- SQL

const SCREENING_COLUMNS: &str = "sc.uuid, sc.number, sc.name, sc.kind, sc.model_id, \
     sc.model_name, sc.template_uuid, t.name, sc.temperature, sc.reasoning_effort, sc.scope, \
     sc.calibration_uuid, sc.reviewer_uuid, r.name, sc.date, sc.created_at";

const SCREENING_FROM: &str = "initial_screenings sc \
     LEFT JOIN templates t ON t.uuid = sc.template_uuid AND t.deleted_at IS NULL \
     LEFT JOIN reviewers r ON r.uuid = sc.reviewer_uuid";

fn read_screening(row: &SqliteRow) -> Result<Screening, StoreError> {
    let kind: String = row.try_get(3)?;
    let scope: String = row.try_get(10)?;
    let effort: Option<String> = row.try_get(9)?;
    Ok(Screening {
        uuid: row.try_get(0)?,
        number: row.try_get(1)?,
        name: row.try_get(2)?,
        kind: ScreeningKind::parse(&kind)
            .ok_or_else(|| StoreError::Corrupt(format!("tipo de triagem: {kind}")))?,
        model_id: row.try_get(4)?,
        model_name: row.try_get(5)?,
        template_uuid: row.try_get(6)?,
        template_name: row.try_get(7)?,
        temperature: row.try_get(8)?,
        reasoning_effort: effort.as_deref().and_then(ReasoningEffort::parse),
        scope: Scope::parse(&scope)
            .ok_or_else(|| StoreError::Corrupt(format!("escopo de triagem: {scope}")))?,
        calibration_uuid: row.try_get(11)?,
        reviewer_uuid: row.try_get(12)?,
        reviewer_name: row.try_get(13)?,
        date: row.try_get(14)?,
        created_at: row.try_get(15)?,
    })
}

pub(crate) async fn list_screenings(
    conn: &mut SqliteConnection,
) -> Result<Vec<Screening>, StoreError> {
    let rows = sqlx::query(&format!(
        "SELECT {SCREENING_COLUMNS} FROM {SCREENING_FROM} \
         WHERE sc.deleted_at IS NULL ORDER BY sc.number"
    ))
    .fetch_all(conn)
    .await?;
    rows.iter().map(read_screening).collect()
}

pub(crate) async fn get_screening(
    conn: &mut SqliteConnection,
    uuid: &str,
) -> Result<Screening, StoreError> {
    let row = sqlx::query(&format!(
        "SELECT {SCREENING_COLUMNS} FROM {SCREENING_FROM} \
         WHERE sc.uuid = ? AND sc.deleted_at IS NULL"
    ))
    .bind(uuid)
    .fetch_optional(conn)
    .await?
    .ok_or(StoreError::NotFound)?;
    read_screening(&row)
}

/// Condição (sobre `studies s`) dos estudos que uma triagem cobre: os mantidos após os
/// duplicados e, conforme o escopo, só os da amostra ou só os de fora dela
/// (`InitialScreening::scopedStudies`). Tem sempre um parâmetro: o uuid da calibração.
pub(crate) fn scope_clause(scope: Scope) -> String {
    let base = "s.deleted_at IS NULL AND s.duplicates_status = 1";
    let sample = "SELECT study_uuid FROM initial_calibration_studies \
                  WHERE calibration_uuid = ? AND deleted_at IS NULL";
    match scope {
        // O parâmetro não filtra nada aqui; existe para todos os escopos terem o mesmo.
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
         FROM studies s LEFT JOIN initial_screening_studies r \
         ON r.study_uuid = s.uuid AND r.screening_uuid = ? AND r.deleted_at IS NULL \
         WHERE {}",
        scope_clause(screening.scope)
    );
    let (total, answered, included, excluded, unparsed, cost, tokens): Sums = sqlx::query_as(&sql)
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

/// Estudos que a triagem cobre, em ordem natural do código. Com `only_pending`, só os que ainda
/// não têm decisão nesta triagem ("processar pendentes" da web).
pub(crate) async fn scoped_studies(
    conn: &mut SqliteConnection,
    screening: &Screening,
    only_pending: bool,
) -> Result<Vec<String>, StoreError> {
    let pending = if only_pending {
        " AND s.uuid NOT IN (SELECT study_uuid FROM initial_screening_studies \
         WHERE screening_uuid = ? AND deleted_at IS NULL AND status IS NOT NULL)"
    } else {
        " AND ? IS NOT NULL"
    };
    let sql = format!(
        "SELECT s.uuid FROM studies s WHERE {}{pending} ORDER BY {}",
        scope_clause(screening.scope),
        crate::studies::order_by(crate::SortKey::CustomId, false)
    );
    Ok(sqlx::query_scalar(&sql)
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

/// Critérios que uma triagem marcou num estudo.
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
        let ids: Vec<String> = sqlx::query_scalar(&format!(
            "SELECT p.criterion_uuid FROM {table} p \
             JOIN {criteria} c ON c.uuid = p.criterion_uuid AND c.deleted_at IS NULL \
             WHERE p.screening_uuid = ? AND p.study_uuid = ? AND p.deleted_at IS NULL \
             ORDER BY c.rowid"
        ))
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

/// Deixa marcados na triagem exatamente os critérios dados: os de inclusão num estudo incluído,
/// os de exclusão num excluído e nenhum sem decisão.
pub(crate) async fn set_screening_criteria(
    conn: &mut SqliteConnection,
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
        let current: Vec<(String, String)> = sqlx::query_as(&format!(
            "SELECT uuid, criterion_uuid FROM {table} \
             WHERE screening_uuid = ? AND study_uuid = ? AND deleted_at IS NULL"
        ))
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
            let exists: Option<String> = sqlx::query_scalar(&format!(
                "SELECT uuid FROM {criteria_table} WHERE uuid = ? AND deleted_at IS NULL"
            ))
            .bind(criterion)
            .fetch_optional(&mut *conn)
            .await?;
            if exists.is_none() {
                return Err(StoreError::NotFound);
            }
            let fields: Fields = vec![
                ("phase", json!(CriteriaPhase::Initial.as_str())),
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
    screening: &str,
    study: &str,
) -> Result<Option<String>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT uuid FROM initial_screening_studies \
         WHERE screening_uuid = ? AND study_uuid = ? AND deleted_at IS NULL",
    )
    .bind(screening)
    .bind(study)
    .fetch_optional(conn)
    .await?)
}

/// Cria ou altera a linha da triagem para o estudo.
pub(crate) async fn upsert_screening_row(
    conn: &mut SqliteConnection,
    screening: &str,
    study: &str,
    fields: Fields,
    actor: &str,
) -> Result<(), StoreError> {
    match screening_row_uuid(conn, screening, study).await? {
        Some(uuid) => {
            entity::update(
                conn,
                entity::INITIAL_SCREENING_STUDIES,
                &uuid,
                &fields,
                actor,
            )
            .await?;
        }
        None => {
            let mut all: Fields = vec![
                ("screening_uuid", json!(screening)),
                ("study_uuid", json!(study)),
            ];
            all.extend(fields);
            entity::insert(conn, entity::INITIAL_SCREENING_STUDIES, &all, actor).await?;
        }
    }
    Ok(())
}

/// Critérios de inclusão e de exclusão do projeto como vão para o prompt, na ordem de criação.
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
        let rows: Vec<(String, String, String)> = sqlx::query_as(&format!(
            "SELECT uuid, custom_id, {column} FROM {table} WHERE deleted_at IS NULL ORDER BY rowid"
        ))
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

/// O erro gravado quando a IA não pôde ser chamada (`{"error": "..."}`, como a web).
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

fn valid_date(date: &str) -> Result<String, ScreeningError> {
    let date = date.trim();
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| d.format("%Y-%m-%d").to_string())
        .map_err(|_| ScreeningError::InvalidDate)
}

pub(crate) fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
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

/// Estudos mantidos após os duplicados, sem decisão, que a calibração mandou para revisão.
pub(crate) async fn pending_review_count(conn: &mut SqliteConnection) -> Result<u32, StoreError> {
    let n: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM studies WHERE deleted_at IS NULL AND duplicates_status = 1 \
         AND initial_origin = 'review' AND initial_status IS NULL",
    )
    .fetch_one(conn)
    .await?;
    Ok(u32::try_from(n).unwrap_or(0))
}

// ---------------------------------------------------------------- tarefas de IA

/// O que uma tarefa de triagem por IA precisa para chamar o modelo.
#[derive(Debug, Clone)]
pub struct ScreeningWork {
    pub kind: ScreeningKind,
    pub model_id: String,
    pub prompt: String,
    pub temperature: Option<f64>,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub criteria: CriteriaMap,
}

/// A resposta da IA para um estudo, pronta para gravar.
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
    /// Critérios com nota 6 ou 7 que combinam com a decisão.
    pub criteria: Vec<String>,
}

impl ScreeningOutcome {
    /// Falha final ao chamar a IA: sem decisão, com o erro na resposta (como a web).
    pub fn failure(prompt: Option<String>, message: &str) -> Self {
        Self {
            input_ai: Some(prompt.unwrap_or_else(|| "No AI input available".into())),
            output_ai: Some(json!({ "error": message }).to_string()),
            ..Self::default()
        }
    }
}

/// Acesso ao banco para as tarefas de triagem, que rodam fora dos comandos da interface.
#[derive(Clone)]
pub struct ScreeningJobs {
    pool: SqlitePool,
    actor: String,
}

impl ScreeningJobs {
    /// Monta o prompt do estudo com o template, o framework e os critérios atuais do projeto.
    pub async fn work(&self, screening: &str, study: &str) -> Result<ScreeningWork, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let sc = get_screening(&mut conn, screening).await?;
        if !sc.kind.is_ai() {
            return Err(StoreError::Corrupt("triagem humana não roda por IA".into()));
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
        let framework = read_framework(&mut conn).await?;
        let (inclusion, exclusion) = prompt_criteria(&mut conn).await?;
        let prompt = screening::build_prompt(
            &template,
            &PromptStudy {
                custom_id: s.custom_id,
                title: s.name,
                abstract_text: s.abstract_text,
            },
            &framework.text(),
            &inclusion,
            &exclusion,
        );
        Ok(ScreeningWork {
            kind: sc.kind,
            model_id,
            prompt,
            temperature: sc.temperature,
            reasoning_effort: sc.reasoning_effort,
            criteria: CriteriaMap::new(&inclusion, &exclusion),
        })
    }

    /// Grava a resposta (`updateOrInsert` da web) e os critérios que a IA deu como aplicáveis.
    pub async fn save(
        &self,
        screening: &str,
        study: &str,
        outcome: &ScreeningOutcome,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        // A triagem ou o estudo podem ter sido apagados enquanto a IA respondia.
        get_screening(&mut tx, screening).await?;
        read_origin(&mut tx, study).await?;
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
        upsert_screening_row(&mut tx, screening, study, fields, &self.actor).await?;
        set_screening_criteria(
            &mut tx,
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

// ---------------------------------------------------------------- comandos

impl ProjectStore {
    pub fn screening_jobs(&self) -> ScreeningJobs {
        ScreeningJobs {
            pool: self.pool.clone(),
            actor: self.actor.uuid.clone(),
        }
    }

    pub async fn screenings(&self) -> Result<Vec<ScreeningSummary>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let list = list_screenings(&mut conn).await?;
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

    /// Cria uma triagem (`store` da web). Uma triagem da amostra precisa da calibração ligada e
    /// sorteada; o resto só nasce ao aplicar uma configuração aprovada.
    pub async fn add_screening(&self, new: NewScreening) -> Result<Screening, StoreError> {
        let input = new.input.normalized(new.model_reasoning.as_ref())?;
        let date = valid_date(&input.date)?;
        let mut tx = self.pool.begin().await?;
        if let Some(template) = &input.template_uuid {
            let kind: Option<String> = sqlx::query_scalar(
                "SELECT type FROM templates WHERE uuid = ? AND deleted_at IS NULL",
            )
            .bind(template)
            .fetch_optional(&mut *tx)
            .await?;
            if kind.as_deref() != Some("initial") {
                return Err(ScreeningError::InvalidTemplate.into());
            }
        }
        let calibration = match input.scope {
            Scope::All => None,
            Scope::Rest => return Err(ScreeningError::RestNotAllowed.into()),
            Scope::Sample => {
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
        let number = next_number(&mut tx).await?;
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
            (
                "reasoning_effort",
                json!(input.reasoning_effort.map(ReasoningEffort::as_str)),
            ),
            ("scope", json!(input.scope.as_str())),
            ("calibration_uuid", json!(calibration)),
            ("reviewer_uuid", json!(self.actor.uuid)),
            ("date", json!(date)),
        ];
        let uuid = entity::insert(
            &mut tx,
            entity::INITIAL_SCREENINGS,
            &fields,
            &self.actor.uuid,
        )
        .await?;
        let screening = get_screening(&mut tx, &uuid).await?;
        tx.commit().await?;
        Ok(screening)
    }

    /// Só a data muda depois de criada (`update` da web): modelo, template, temperatura e
    /// esforço descrevem como os estudos foram triados.
    pub async fn update_screening_date(
        &self,
        uuid: &str,
        date: &str,
    ) -> Result<Screening, StoreError> {
        let date = valid_date(date)?;
        let mut tx = self.pool.begin().await?;
        get_screening(&mut tx, uuid).await?;
        entity::update(
            &mut tx,
            entity::INITIAL_SCREENINGS,
            uuid,
            &[("date", json!(date))],
            &self.actor.uuid,
        )
        .await?;
        let screening = get_screening(&mut tx, uuid).await?;
        tx.commit().await?;
        Ok(screening)
    }

    /// Apaga a triagem com as respostas e os critérios que ela marcou. As decisões dos estudos
    /// ficam (as consolidadas continuam valendo, como na web).
    pub async fn delete_screening(&self, uuid: &str) -> Result<(), StoreError> {
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin().await?;
        get_screening(&mut tx, uuid).await?;
        for (e, table) in [
            (
                entity::INITIAL_SCREENING_STUDIES,
                "initial_screening_studies",
            ),
            (
                entity::SCREENING_INCLUSION_CRITERIA,
                "screening_inclusion_criteria",
            ),
            (
                entity::SCREENING_EXCLUSION_CRITERIA,
                "screening_exclusion_criteria",
            ),
        ] {
            let rows: Vec<String> = sqlx::query_scalar(&format!(
                "SELECT uuid FROM {table} WHERE screening_uuid = ? AND deleted_at IS NULL"
            ))
            .bind(uuid)
            .fetch_all(&mut *tx)
            .await?;
            for row in rows {
                entity::soft_delete(&mut tx, e, &row, actor).await?;
            }
        }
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
        entity::soft_delete(&mut tx, entity::INITIAL_SCREENINGS, uuid, actor).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Estudos a mandar para a IA: todos os que a triagem cobre ou só os sem decisão.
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
        scoped_studies(&mut conn, &screening, only_pending).await
    }

    /// Decisão de uma triagem para um estudo (`updateScreeningStatus`), com os critérios do
    /// tipo da decisão.
    pub async fn set_screening_decision(
        &self,
        screening: &str,
        study: &str,
        status: Option<bool>,
        criteria: &[String],
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        get_screening(&mut tx, screening).await?;
        read_origin(&mut tx, study).await?;
        upsert_screening_row(
            &mut tx,
            screening,
            study,
            vec![("status", json!(status))],
            &self.actor.uuid,
        )
        .await?;
        set_screening_criteria(
            &mut tx,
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

    /// Todas as triagens com o resultado de cada uma para o estudo.
    pub async fn study_screenings(&self, study: &str) -> Result<Vec<StudyScreening>, StoreError> {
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
        read_origin(&mut conn, study).await?;
        let mut out = Vec::new();
        for screening in list_screenings(&mut conn).await? {
            let in_scope: bool = sqlx::query_scalar(&format!(
                "SELECT EXISTS (SELECT 1 FROM studies s WHERE s.uuid = ? AND {})",
                scope_clause(screening.scope)
            ))
            .bind(study)
            .bind(scope_bind(&screening))
            .fetch_one(&mut *conn)
            .await?;
            let row: Option<Result6> = sqlx::query_as(
                "SELECT status, input_ai, output_ai, duration_ms, input_tokens, output_tokens, \
                 reasoning_tokens, total_tokens, cost FROM initial_screening_studies \
                 WHERE screening_uuid = ? AND study_uuid = ? AND deleted_at IS NULL",
            )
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

    /// Decisão da seleção inicial do estudo (`updateInitialStatus`): status, critérios do tipo
    /// da decisão e comentário (vazio apaga). Quem decide é uma pessoa: a origem segue
    /// `Study::humanOrigin`.
    pub async fn set_initial_decision(
        &self,
        uuid: &str,
        status: Option<bool>,
        criteria: &[String],
        comment: Option<&str>,
    ) -> Result<alr_domain::studies::Study, StoreError> {
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin().await?;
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
        let phase = CriteriaPhase::Initial;
        let none: &[String] = &[];
        let (inc, exc) = match status {
            Some(true) => (criteria, none),
            Some(false) => (none, criteria),
            None => (none, none),
        };
        set_criteria(&mut tx, true, uuid, phase, inc, actor).await?;
        set_criteria(&mut tx, false, uuid, phase, exc, actor).await?;
        let study = get_study(&mut tx, uuid).await?;
        tx.commit().await?;
        Ok(study)
    }

    /// O comentário e a origem da decisão da seleção inicial do estudo.
    pub async fn initial_note(
        &self,
        uuid: &str,
    ) -> Result<(Option<Origin>, Option<String>), StoreError> {
        let mut conn = self.pool.acquire().await?;
        let (_, origin, comment) = read_origin(&mut conn, uuid).await?;
        Ok((origin, comment))
    }

    /// "Incluir todos os N/A" (`includeInitialNa`): os estudos mantidos após os duplicados sem
    /// decisão viram incluídos, com origem `na_bulk`. Os marcados para revisão pela calibração
    /// só com confirmação.
    pub async fn include_initial_na(
        &self,
        confirm_flagged: bool,
    ) -> Result<IncludeNaOutcome, StoreError> {
        let mut tx = self.pool.begin().await?;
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

    /// Concordância (kappa de Cohen) entre duas triagens nos estudos que as duas decidiram,
    /// com os divergentes na ordem natural do código.
    pub async fn compare_screenings(
        &self,
        first: &str,
        second: &str,
    ) -> Result<alr_domain::calibration::Agreement, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let mut lists = Vec::new();
        for uuid in [first, second] {
            get_screening(&mut conn, uuid).await?;
            let rows: Vec<(String, bool)> = sqlx::query_as(&format!(
                "SELECT s.uuid, r.status FROM initial_screening_studies r                  JOIN studies s ON s.uuid = r.study_uuid AND s.deleted_at IS NULL                  WHERE r.screening_uuid = ? AND r.deleted_at IS NULL AND r.status IS NOT NULL                  ORDER BY {}",
                crate::studies::order_by(crate::SortKey::CustomId, false)
            ))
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

    /// Linhas da planilha de uma triagem (`downloadStudiesXls`): os estudos com resposta ou
    /// decisão, em ordem natural do código.
    pub async fn screening_export(
        &self,
        uuid: &str,
    ) -> Result<(Screening, Vec<ScreenedRow>), StoreError> {
        let mut conn = self.pool.acquire().await?;
        let screening = get_screening(&mut conn, uuid).await?;
        let sql = format!(
            "SELECT s.custom_id, s.name, r.status, r.duration_ms, r.input_tokens, \
             r.output_tokens, r.reasoning_tokens, r.total_tokens, r.cost, r.input_ai, r.output_ai \
             FROM initial_screening_studies r JOIN studies s ON s.uuid = r.study_uuid \
             WHERE r.screening_uuid = ? AND r.deleted_at IS NULL AND s.deleted_at IS NULL \
             ORDER BY {}",
            crate::studies::order_by(crate::SortKey::CustomId, false)
        );
        let rows = sqlx::query(&sql).bind(uuid).fetch_all(&mut *conn).await?;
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

    /// Estudos incluídos na seleção inicial, para a planilha (`downloadInitialIncluded`).
    pub async fn initial_included(&self) -> Result<Vec<InitialIncluded>, StoreError> {
        let sql = format!(
            "SELECT s.custom_id, s.name, s.doi, s.abstract, s.link, s.initial_origin FROM studies s \
             WHERE s.deleted_at IS NULL AND s.duplicates_status = 1 AND s.initial_status = 1 \
             ORDER BY {}",
            crate::studies::order_by(crate::SortKey::CustomId, false)
        );
        let rows = sqlx::query(&sql).fetch_all(&self.pool).await?;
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

    /// Contagens da seleção inicial entre os mantidos após os duplicados: incluídos, excluídos
    /// e sem decisão.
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
}

/// Próximo número de triagem (os apagados também contam: um número nunca volta).
pub(crate) async fn next_number(conn: &mut SqliteConnection) -> Result<i64, StoreError> {
    let max: Option<i64> = sqlx::query_scalar("SELECT MAX(number) FROM initial_screenings")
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
            output_error(Some(r#"{"error":"sem conexão"}"#)).as_deref(),
            Some("sem conexão")
        );
        assert_eq!(
            output_error(Some(r#"{"error":{"message":"quota","code":429}}"#)).as_deref(),
            Some("quota")
        );
        assert_eq!(output_error(Some(r#"{"choices":[]}"#)), None);
        assert_eq!(output_error(Some("texto")), None);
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
