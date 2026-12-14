//! Troca de triagens entre revisores (`.alr-screening.json`): cada pessoa tria no próprio
//! computador e manda o arquivo; quem recebe importa a triagem para comparar (kappa) e decidir.
//!
//! Os estudos são achados pelo uuid, depois pelo DOI e por fim pelo título (as cópias do
//! projeto podem ter importado os mesmos estudos separadamente); os critérios, pelo código.

use std::collections::HashMap;

use alr_domain::llm::ReasoningEffort;
use alr_domain::screening::{criterion_key, Scope, ScreeningError, ScreeningKind, ScreeningPhase};
use alr_domain::studies::title_key;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::entity::{self, Fields};
use crate::screening::{
    get_screening, next_number, prompt_criteria, rows_table, screenings_table,
    set_screening_criteria, upsert_screening_row, Screening,
};
use crate::store::upsert_reviewer;
use crate::{time, Actor, ProjectStore, StoreError};

pub const SCREENING_FILE_FORMAT: &str = "alr-screening";
pub const SCREENING_FILE_VERSION: u32 = 1;
/// Extensão do arquivo de troca.
pub const SCREENING_FILE_EXTENSION: &str = "alr-screening.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreeningFile {
    pub format: String,
    pub version: u32,
    pub exported_at: String,
    pub project: FileProject,
    pub reviewer: FileReviewer,
    pub screening: FileScreening,
    pub criteria: FileCriteria,
    pub studies: Vec<FileStudy>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileProject {
    pub uuid: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileReviewer {
    pub uuid: String,
    pub name: String,
    pub initials: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileScreening {
    pub uuid: String,
    /// Arquivos da Fase 4 não têm o campo: são da seleção inicial.
    #[serde(default)]
    pub phase: ScreeningPhase,
    pub name: String,
    pub kind: ScreeningKind,
    pub model_id: Option<String>,
    pub model_name: Option<String>,
    pub template_name: Option<String>,
    pub temperature: Option<f64>,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub scope: Scope,
    pub date: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCriteria {
    pub inclusion: Vec<FileCriterion>,
    pub exclusion: Vec<FileCriterion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCriterion {
    pub custom_id: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileStudy {
    pub uuid: String,
    pub custom_id: String,
    pub title: String,
    pub doi: Option<String>,
    pub status: Option<bool>,
    /// Códigos dos critérios marcados.
    pub inclusion: Vec<String>,
    pub exclusion: Vec<String>,
    pub input_ai: Option<String>,
    pub output_ai: Option<String>,
    pub duration_ms: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub reasoning_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub cost: Option<f64>,
}

/// Resultado de uma importação.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreeningImportResult {
    pub screening: Screening,
    /// A triagem já existia (importada antes): as respostas foram atualizadas.
    pub updated: bool,
    pub matched: u32,
    /// Estudos do arquivo que não existem neste projeto (código e título).
    pub unmatched: Vec<String>,
    /// Códigos de critérios do arquivo que este projeto não tem.
    pub missing_criteria: Vec<String>,
}

/// Nome sugerido: `<triagem>.alr-screening.json`, sem caracteres proibidos em nomes de arquivo.
pub fn screening_file_name(screening_name: &str) -> String {
    let clean: String = screening_name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let clean = clean.trim().trim_end_matches('.');
    let base = if clean.is_empty() { "screening" } else { clean };
    format!("{base}.{SCREENING_FILE_EXTENSION}")
}

fn doi_key(doi: Option<&str>) -> Option<String> {
    let doi = doi?.trim().to_ascii_lowercase();
    let doi = doi
        .strip_prefix("https://doi.org/")
        .or_else(|| doi.strip_prefix("http://doi.org/"))
        .or_else(|| doi.strip_prefix("doi:"))
        .unwrap_or(&doi)
        .trim()
        .to_string();
    (!doi.is_empty() && doi != "n/a").then_some(doi)
}

/// Lê e confere um arquivo de troca.
pub fn parse_screening_file(text: &str) -> Result<ScreeningFile, ScreeningError> {
    let file: ScreeningFile =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
            ScreeningError::InvalidFile {
                detail: e.to_string(),
            }
        })?;
    if file.format != SCREENING_FILE_FORMAT {
        return Err(ScreeningError::InvalidFile {
            detail: format!("formato {:?}", file.format),
        });
    }
    if file.version > SCREENING_FILE_VERSION {
        return Err(ScreeningError::InvalidFile {
            detail: format!("versão {} (atualize o programa)", file.version),
        });
    }
    Ok(file)
}

/// Códigos dos critérios que a triagem marcou no estudo.
async fn marked_codes(
    conn: &mut sqlx::SqliteConnection,
    table: &str,
    screening: &str,
    study: &str,
    code_of: &HashMap<String, String>,
) -> Result<Vec<String>, StoreError> {
    let ids: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT criterion_uuid FROM {table}          WHERE screening_uuid = ? AND study_uuid = ? AND deleted_at IS NULL"
    )))
    .bind(screening)
    .bind(study)
    .fetch_all(conn)
    .await?;
    Ok(ids
        .iter()
        .filter_map(|id| code_of.get(id).cloned())
        .collect())
}

impl ProjectStore {
    /// A triagem com as decisões, critérios e respostas, para mandar a outro revisor.
    pub async fn export_screening(&self, uuid: &str) -> Result<ScreeningFile, StoreError> {
        type Row = (
            String,
            String,
            String,
            Option<String>,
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
        let sc = get_screening(&mut conn, uuid).await?;
        let (project_uuid, project_name): (String, String) =
            sqlx::query_as("SELECT uuid, name FROM project WHERE id = 1")
                .fetch_one(&mut *conn)
                .await?;
        let (reviewer_name, initials): (String, Option<String>) =
            sqlx::query_as("SELECT name, initials FROM reviewers WHERE uuid = ?")
                .bind(&sc.reviewer_uuid)
                .fetch_optional(&mut *conn)
                .await?
                .unwrap_or_else(|| (sc.reviewer_name.clone().unwrap_or_default(), None));
        let (inclusion, exclusion) = prompt_criteria(&mut conn).await?;
        let code_of: HashMap<String, String> = inclusion
            .iter()
            .chain(&exclusion)
            .map(|c| (c.uuid.clone(), c.custom_id.clone()))
            .collect();
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT s.uuid, s.custom_id, s.name, s.doi, r.status, r.input_ai, r.output_ai, \
             r.duration_ms, r.input_tokens, r.output_tokens, r.reasoning_tokens, r.total_tokens, \
             r.cost FROM {} r JOIN studies s ON s.uuid = r.study_uuid \
             WHERE r.screening_uuid = ? AND r.deleted_at IS NULL AND s.deleted_at IS NULL \
             ORDER BY {}",
            rows_table(sc.phase),
            crate::studies::order_by(crate::SortKey::CustomId, false)
        )))
        .bind(uuid)
        .fetch_all(&mut *conn)
        .await?;
        let mut studies = Vec::with_capacity(rows.len());
        for r in rows {
            let inc = marked_codes(
                &mut conn,
                "screening_inclusion_criteria",
                uuid,
                &r.0,
                &code_of,
            )
            .await?;
            let exc = marked_codes(
                &mut conn,
                "screening_exclusion_criteria",
                uuid,
                &r.0,
                &code_of,
            )
            .await?;
            studies.push(FileStudy {
                uuid: r.0,
                custom_id: r.1,
                title: r.2,
                doi: r.3,
                status: r.4,
                inclusion: inc,
                exclusion: exc,
                input_ai: r.5,
                output_ai: r.6,
                duration_ms: r.7,
                input_tokens: r.8,
                output_tokens: r.9,
                reasoning_tokens: r.10,
                total_tokens: r.11,
                cost: r.12,
            });
        }
        let criteria = |list: &[alr_domain::screening::PromptCriterion]| {
            list.iter()
                .map(|c| FileCriterion {
                    custom_id: c.custom_id.clone(),
                    text: c.text.clone(),
                })
                .collect()
        };
        Ok(ScreeningFile {
            format: SCREENING_FILE_FORMAT.into(),
            version: SCREENING_FILE_VERSION,
            exported_at: time::now(),
            project: FileProject {
                uuid: project_uuid,
                name: project_name,
            },
            reviewer: FileReviewer {
                uuid: sc.reviewer_uuid.clone(),
                name: reviewer_name,
                initials,
            },
            criteria: FileCriteria {
                inclusion: criteria(&inclusion),
                exclusion: criteria(&exclusion),
            },
            screening: FileScreening {
                uuid: sc.uuid,
                phase: sc.phase,
                name: sc.name,
                kind: sc.kind,
                model_id: sc.model_id,
                model_name: sc.model_name,
                template_name: sc.template_name,
                temperature: sc.temperature,
                reasoning_effort: sc.reasoning_effort,
                scope: sc.scope,
                date: sc.date,
            },
            studies,
        })
    }

    /// Importa a triagem de outro revisor. Importar de novo o mesmo arquivo (ou uma versão
    /// mais nova dele) atualiza as respostas.
    pub async fn import_screening(
        &self,
        file: &ScreeningFile,
    ) -> Result<ScreeningImportResult, StoreError> {
        let actor = self.actor.uuid.clone();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;

        let reviewer = Actor {
            uuid: file.reviewer.uuid.clone(),
            name: file.reviewer.name.clone(),
            initials: file.reviewer.initials.clone(),
        };
        if reviewer.uuid != self.actor.uuid {
            upsert_reviewer(&mut tx, &reviewer).await?;
        }

        let phase = file.screening.phase;
        let existing: Option<Option<String>> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT deleted_at FROM {} WHERE uuid = ?",
            screenings_table(phase)
        )))
        .bind(&file.screening.uuid)
        .fetch_optional(&mut *tx)
        .await?;
        let (uuid, updated) = match existing {
            Some(None) => (file.screening.uuid.clone(), true),
            other => {
                // Apagada aqui antes: entra como uma triagem nova.
                let uuid = if other.is_some() {
                    entity::new_uuid()
                } else {
                    file.screening.uuid.clone()
                };
                let calibration = match phase {
                    ScreeningPhase::Initial => crate::calibration::current_uuid(&mut tx).await?,
                    ScreeningPhase::Final => None,
                };
                let (scope, calibration) = match (file.screening.scope, calibration) {
                    (Scope::All, _) | (_, None) => (Scope::All, None),
                    (scope, Some(c)) => (scope, Some(c)),
                };
                let template: Option<String> = match &file.screening.template_name {
                    Some(name) => {
                        sqlx::query_scalar(
                            "SELECT uuid FROM templates WHERE name = ? AND type = ? \
                         AND deleted_at IS NULL ORDER BY rowid LIMIT 1",
                        )
                        .bind(name)
                        .bind(phase.as_str())
                        .fetch_optional(&mut *tx)
                        .await?
                    }
                    None => None,
                };
                let mut fields: Fields = vec![
                    ("number", json!(next_number(&mut tx, phase).await?)),
                    ("name", json!(file.screening.name)),
                    ("kind", json!(file.screening.kind.as_str())),
                    ("model_id", json!(file.screening.model_id)),
                    ("model_name", json!(file.screening.model_name)),
                    ("template_uuid", json!(template)),
                    ("temperature", json!(file.screening.temperature)),
                    (
                        "reasoning_effort",
                        json!(file.screening.reasoning_effort.map(ReasoningEffort::as_str)),
                    ),
                    ("reviewer_uuid", json!(file.reviewer.uuid)),
                    ("date", json!(file.screening.date)),
                ];
                if phase == ScreeningPhase::Initial {
                    fields.push(("scope", json!(scope.as_str())));
                    fields.push(("calibration_uuid", json!(calibration)));
                }
                let e = match phase {
                    ScreeningPhase::Initial => entity::INITIAL_SCREENINGS,
                    ScreeningPhase::Final => entity::FINAL_SCREENINGS,
                };
                entity::insert_with_uuid(&mut tx, e, &uuid, &fields, &actor).await?;
                (uuid, false)
            }
        };

        // Índices dos estudos e critérios deste projeto.
        let local: Vec<(String, String, Option<String>)> =
            sqlx::query_as("SELECT uuid, name, doi FROM studies WHERE deleted_at IS NULL")
                .fetch_all(&mut *tx)
                .await?;
        let by_uuid: HashMap<&str, &str> = local
            .iter()
            .map(|(u, _, _)| (u.as_str(), u.as_str()))
            .collect();
        let mut by_doi: HashMap<String, &str> = HashMap::new();
        let mut by_title: HashMap<String, &str> = HashMap::new();
        for (u, name, doi) in &local {
            if let Some(k) = doi_key(doi.as_deref()) {
                by_doi.entry(k).or_insert(u);
            }
            let k = title_key(name);
            if !k.is_empty() {
                by_title.entry(k).or_insert(u);
            }
        }
        let (inclusion, exclusion) = prompt_criteria(&mut tx).await?;
        let codes = |list: &[alr_domain::screening::PromptCriterion]| -> HashMap<String, String> {
            list.iter()
                .map(|c| (criterion_key(&c.custom_id), c.uuid.clone()))
                .collect()
        };
        let (inc_codes, exc_codes) = (codes(&inclusion), codes(&exclusion));

        let mut matched = 0;
        let mut unmatched = Vec::new();
        let mut missing_criteria: Vec<String> = Vec::new();
        for s in &file.studies {
            let found = by_uuid
                .get(s.uuid.as_str())
                .copied()
                .or_else(|| doi_key(s.doi.as_deref()).and_then(|k| by_doi.get(&k).copied()))
                .or_else(|| {
                    let k = title_key(&s.title);
                    (!k.is_empty()).then(|| by_title.get(&k).copied()).flatten()
                });
            let Some(study) = found else {
                unmatched.push(format!("{} – {}", s.custom_id, s.title));
                continue;
            };
            let (list, map) = match s.status {
                Some(true) => (&s.inclusion, &inc_codes),
                Some(false) => (&s.exclusion, &exc_codes),
                None => (&s.inclusion, &inc_codes),
            };
            let mut criteria = Vec::new();
            if s.status.is_some() {
                for code in list {
                    match map.get(&criterion_key(code)) {
                        Some(u) if !criteria.contains(u) => criteria.push(u.clone()),
                        Some(_) => {}
                        None => {
                            if !missing_criteria.contains(code) {
                                missing_criteria.push(code.clone());
                            }
                        }
                    }
                }
            }
            let fields: Fields = vec![
                ("status", json!(s.status)),
                ("input_ai", json!(s.input_ai)),
                ("output_ai", json!(s.output_ai)),
                ("duration_ms", json!(s.duration_ms)),
                ("input_tokens", json!(s.input_tokens)),
                ("output_tokens", json!(s.output_tokens)),
                ("reasoning_tokens", json!(s.reasoning_tokens)),
                ("total_tokens", json!(s.total_tokens)),
                ("cost", json!(s.cost)),
            ];
            upsert_screening_row(&mut tx, phase, &uuid, study, fields, &actor).await?;
            set_screening_criteria(&mut tx, phase, &uuid, study, s.status, &criteria, &actor)
                .await?;
            matched += 1;
        }
        let screening = get_screening(&mut tx, &uuid).await?;
        tx.commit().await?;
        Ok(ScreeningImportResult {
            screening,
            updated,
            matched,
            unmatched,
            missing_criteria,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_and_keys() {
        assert_eq!(
            screening_file_name("Ana: rodada 1/2"),
            "Ana- rodada 1-2.alr-screening.json"
        );
        assert_eq!(screening_file_name("  "), "screening.alr-screening.json");
        assert_eq!(
            doi_key(Some(" https://doi.org/10.1/ABC ")).as_deref(),
            Some("10.1/abc")
        );
        assert_eq!(doi_key(Some("N/A")), None);
    }

    #[test]
    fn rejects_other_files() {
        assert!(parse_screening_file("{}").is_err());
        assert!(parse_screening_file(r#"{"format":"x"}"#).is_err());
    }
}
