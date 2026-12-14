//! Extração de dados (Fase 6): os campos do projeto (`ExtractionDataController` da web), os
//! valores por estudo em cada extração (`study_extraction_data`) e o que se grava da resposta
//! da IA (`ProcessExtraction*Study`).

use std::collections::{BTreeMap, HashMap};

use alr_domain::extraction::{
    self, next_field_id, ExtractionError, ExtractionField, FieldInput, FieldInputKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::SqliteConnection;

use crate::entity::{self, Fields};
use crate::runs::{get_run, read_reply, RunPhase, RunReply, ELIGIBLE};
use crate::{ProjectStore, StoreError};

/// Uma linha de `extraction_fields`: uuid, código, nome, valor e observação.
type FieldRow = (String, String, String, Option<String>, Option<String>);

/// Os campos do projeto em ordem natural do código.
pub(crate) async fn list_fields(
    conn: &mut SqliteConnection,
) -> Result<Vec<ExtractionField>, StoreError> {
    let rows: Vec<FieldRow> = sqlx::query_as(
        "SELECT uuid, custom_id, name, value, note FROM extraction_fields \
         WHERE deleted_at IS NULL ORDER BY rowid",
    )
    .fetch_all(conn)
    .await?;
    let fields: Vec<ExtractionField> = rows
        .into_iter()
        .map(|(uuid, custom_id, name, value, note)| ExtractionField {
            uuid,
            custom_id,
            name,
            value,
            note,
        })
        .collect();
    Ok(extraction::sorted(&fields).into_iter().cloned().collect())
}

/// Grava as respostas da IA nos valores do estudo e devolve os trechos por campo e quantos
/// campos ela respondeu. Campos sem resposta ficam com o valor que tinham.
pub(crate) async fn save_ai_answers(
    conn: &mut SqliteConnection,
    run: &str,
    study: &str,
    output: Option<&Map<String, Value>>,
    actor: &str,
) -> Result<(BTreeMap<String, Vec<String>>, usize), StoreError> {
    let Some(output) = output else {
        return Ok((BTreeMap::new(), 0));
    };
    let fields = list_fields(&mut *conn).await?;
    let answers = extraction::answers(output, &fields);
    for (field, value) in &answers {
        upsert_value(&mut *conn, run, study, field, Some(value), actor).await?;
    }
    Ok((extraction::field_evidence(output, &fields), answers.len()))
}

async fn upsert_value(
    conn: &mut SqliteConnection,
    run: &str,
    study: &str,
    field: &str,
    value: Option<&str>,
    actor: &str,
) -> Result<(), StoreError> {
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT uuid FROM extraction_values WHERE extraction_uuid = ? AND study_uuid = ? \
         AND field_uuid = ? AND deleted_at IS NULL",
    )
    .bind(run)
    .bind(study)
    .bind(field)
    .fetch_optional(&mut *conn)
    .await?;
    match existing {
        Some(uuid) => {
            entity::update(
                conn,
                entity::EXTRACTION_VALUES,
                &uuid,
                &[("value", json!(value))],
                actor,
            )
            .await?;
        }
        None => {
            let fields: Fields = vec![
                ("extraction_uuid", json!(run)),
                ("study_uuid", json!(study)),
                ("field_uuid", json!(field)),
                ("value", json!(value)),
            ];
            entity::insert(conn, entity::EXTRACTION_VALUES, &fields, actor).await?;
        }
    }
    Ok(())
}

/// Um campo com o jeito de preenchê-lo na extração humana.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldView {
    #[serde(flatten)]
    pub field: ExtractionField,
    pub input: FieldInputKind,
}

/// Um estudo numa extração: os valores por campo e o que a IA respondeu.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractionDetail {
    pub study: alr_domain::studies::Study,
    /// Valor por uuid do campo.
    pub values: HashMap<String, Option<String>>,
    pub reply: RunReply,
}

/// Um valor da extração humana.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueInput {
    pub field: String,
    pub value: Option<String>,
}

/// A planilha de uma extração: cabeçalhos e uma linha por estudo da seleção final.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractionSheet {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl ProjectStore {
    pub async fn extraction_fields(&self) -> Result<Vec<FieldView>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        Ok(list_fields(&mut conn)
            .await?
            .into_iter()
            .map(|field| FieldView {
                input: extraction::input_kind(field.value.as_deref()),
                field,
            })
            .collect())
    }

    async fn check_field_id(
        conn: &mut SqliteConnection,
        custom_id: &str,
        except: Option<&str>,
    ) -> Result<(), StoreError> {
        let taken: Option<String> = sqlx::query_scalar(
            "SELECT uuid FROM extraction_fields WHERE custom_id = ? AND deleted_at IS NULL \
             AND uuid IS NOT ?",
        )
        .bind(custom_id)
        .bind(except)
        .fetch_optional(conn)
        .await?;
        match taken {
            Some(_) => Err(ExtractionError::FieldIdTaken {
                custom_id: custom_id.to_string(),
            }
            .into()),
            None => Ok(()),
        }
    }

    async fn next_field_code(conn: &mut SqliteConnection) -> Result<String, StoreError> {
        let ids: Vec<String> =
            sqlx::query_scalar("SELECT custom_id FROM extraction_fields WHERE deleted_at IS NULL")
                .fetch_all(conn)
                .await?;
        Ok(next_field_id(ids.iter().map(String::as_str)))
    }

    /// Cria um campo; sem código, ganha o próximo `ED<n>`.
    pub async fn add_extraction_field(
        &self,
        input: FieldInput,
    ) -> Result<ExtractionField, StoreError> {
        let input = input.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let custom_id = match input.custom_id {
            Some(id) => {
                Self::check_field_id(&mut tx, &id, None).await?;
                id
            }
            None => Self::next_field_code(&mut tx).await?,
        };
        let fields: Fields = vec![
            ("custom_id", json!(custom_id)),
            ("name", json!(input.name)),
            ("value", json!(input.value)),
            ("note", json!(input.note)),
        ];
        let uuid = entity::insert(
            &mut tx,
            entity::EXTRACTION_FIELDS,
            &fields,
            &self.actor.uuid,
        )
        .await?;
        tx.commit().await?;
        Ok(ExtractionField {
            uuid,
            custom_id,
            name: input.name,
            value: input.value,
            note: input.note,
        })
    }

    pub async fn update_extraction_field(
        &self,
        uuid: &str,
        input: FieldInput,
    ) -> Result<ExtractionField, StoreError> {
        let input = input.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let custom_id = match input.custom_id {
            Some(id) => {
                Self::check_field_id(&mut tx, &id, Some(uuid)).await?;
                id
            }
            None => Self::next_field_code(&mut tx).await?,
        };
        let fields: Fields = vec![
            ("custom_id", json!(custom_id)),
            ("name", json!(input.name)),
            ("value", json!(input.value)),
            ("note", json!(input.note)),
        ];
        entity::update(
            &mut tx,
            entity::EXTRACTION_FIELDS,
            uuid,
            &fields,
            &self.actor.uuid,
        )
        .await?;
        tx.commit().await?;
        Ok(ExtractionField {
            uuid: uuid.to_string(),
            custom_id,
            name: input.name,
            value: input.value,
            note: input.note,
        })
    }

    /// Apaga o campo e os valores dele em todas as extrações (a web apaga em cascata).
    pub async fn delete_extraction_field(&self, uuid: &str) -> Result<(), StoreError> {
        let actor = &self.actor.uuid;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let values: Vec<String> = sqlx::query_scalar(
            "SELECT uuid FROM extraction_values WHERE field_uuid = ? AND deleted_at IS NULL",
        )
        .bind(uuid)
        .fetch_all(&mut *tx)
        .await?;
        for v in values {
            entity::soft_delete(&mut tx, entity::EXTRACTION_VALUES, &v, actor).await?;
        }
        entity::soft_delete(&mut tx, entity::EXTRACTION_FIELDS, uuid, actor).await?;
        tx.commit().await?;
        Ok(())
    }

    pub async fn extraction_detail(
        &self,
        run: &str,
        study: &str,
    ) -> Result<ExtractionDetail, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let r = get_run(&mut conn, run).await?;
        if r.phase != RunPhase::Extraction {
            return Err(StoreError::NotFound);
        }
        let s = crate::studies::get_study(&mut conn, study).await?;
        let rows: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT field_uuid, value FROM extraction_values \
             WHERE extraction_uuid = ? AND study_uuid = ? AND deleted_at IS NULL",
        )
        .bind(run)
        .bind(study)
        .fetch_all(&mut *conn)
        .await?;
        let reply = read_reply(&mut conn, RunPhase::Extraction, run, study).await?;
        Ok(ExtractionDetail {
            study: s,
            values: rows.into_iter().collect(),
            reply,
        })
    }

    /// Grava os valores que a pessoa preencheu (`saveStudyExtractionData`): todos os campos
    /// enviados, vazios inclusive.
    pub async fn save_extraction_values(
        &self,
        run: &str,
        study: &str,
        values: &[ValueInput],
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let r = get_run(&mut tx, run).await?;
        if r.phase != RunPhase::Extraction {
            return Err(StoreError::NotFound);
        }
        crate::studies::get_study(&mut tx, study).await?;
        let fields = list_fields(&mut tx).await?;
        for v in values {
            if !fields.iter().any(|f| f.uuid == v.field) {
                return Err(StoreError::NotFound);
            }
            let value = v.value.as_deref().filter(|s| !s.is_empty());
            upsert_value(&mut tx, run, study, &v.field, value, &self.actor.uuid).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// A planilha da extração (`downloadExtractionData`): "Study ID", "Study Name" e um campo
    /// por coluna, "nome (código)".
    pub async fn extraction_sheet(&self, run: &str) -> Result<ExtractionSheet, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let r = get_run(&mut conn, run).await?;
        if r.phase != RunPhase::Extraction {
            return Err(StoreError::NotFound);
        }
        let fields = list_fields(&mut conn).await?;
        let mut headers = vec!["Study ID".to_string(), "Study Name".to_string()];
        headers.extend(
            fields
                .iter()
                .map(|f| format!("{} ({})", f.name, f.custom_id)),
        );
        let studies: Vec<(String, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT s.uuid, s.custom_id, s.name FROM studies s WHERE {ELIGIBLE} ORDER BY {}",
            crate::studies::order_by(crate::SortKey::CustomId, false)
        )))
        .fetch_all(&mut *conn)
        .await?;
        let values: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT study_uuid, field_uuid, value FROM extraction_values \
             WHERE extraction_uuid = ? AND deleted_at IS NULL",
        )
        .bind(run)
        .fetch_all(&mut *conn)
        .await?;
        let by: HashMap<(String, String), Option<String>> =
            values.into_iter().map(|(s, f, v)| ((s, f), v)).collect();
        let rows = studies
            .into_iter()
            .map(|(uuid, custom_id, name)| {
                let mut row = vec![custom_id, name];
                for f in &fields {
                    row.push(
                        by.get(&(uuid.clone(), f.uuid.clone()))
                            .cloned()
                            .flatten()
                            .unwrap_or_default(),
                    );
                }
                row
            })
            .collect();
        Ok(ExtractionSheet { headers, rows })
    }
}
