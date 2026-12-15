//! Inserting, updating, and deleting (with a tombstone) rows of the domain tables, recording each
//! change in `sync_outbox` with the column names (snake_case) and the new values.

use serde_json::{Map, Value};
use sqlx::sqlite::SqliteArguments;
use sqlx::{Sqlite, SqliteConnection};

use crate::outbox::{self, OutboxOp};
use crate::{time, StoreError};

/// A table with a `uuid`, sync columns, and a tombstone.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Entity {
    pub table: &'static str,
    /// Name of the entity in `sync_outbox`.
    pub name: &'static str,
    /// TEXT columns that hold JSON: the value goes in serialized and comes back decoded.
    pub json_columns: &'static [&'static str],
}

impl Entity {
    const fn new(table: &'static str, name: &'static str) -> Self {
        Self {
            table,
            name,
            json_columns: &[],
        }
    }

    fn is_json(&self, column: &str) -> bool {
        self.json_columns.contains(&column)
    }
}

pub(crate) const PROJECT: Entity = Entity {
    table: "project",
    name: "project",
    json_columns: &[
        "calibration_settings",
        "question_framework_elements",
        "prisma_flow",
        "prisma_checklist",
    ],
};
pub(crate) const RESEARCH_QUESTIONS: Entity =
    Entity::new("research_questions", "research_question");
pub(crate) const INCLUSION_CRITERIA: Entity =
    Entity::new("inclusion_criteria", "inclusion_criterion");
pub(crate) const EXCLUSION_CRITERIA: Entity =
    Entity::new("exclusion_criteria", "exclusion_criterion");
pub(crate) const SEARCH_STRINGS: Entity = Entity::new("search_strings", "search_string");
pub(crate) const TEMPLATES: Entity = Entity::new("templates", "template");
pub(crate) const QUALITY_QUESTIONS: Entity = Entity::new("quality_questions", "quality_question");
pub(crate) const QUALITY_OPTIONS: Entity =
    Entity::new("quality_question_options", "quality_question_option");
pub(crate) const STUDIES: Entity = Entity::new("studies", "study");
pub(crate) const STUDY_INCLUSION_CRITERIA: Entity =
    Entity::new("study_inclusion_criteria", "study_inclusion_criterion");
pub(crate) const STUDY_EXCLUSION_CRITERIA: Entity =
    Entity::new("study_exclusion_criteria", "study_exclusion_criterion");
pub(crate) const INITIAL_SCREENINGS: Entity =
    Entity::new("initial_screenings", "initial_screening");
pub(crate) const INITIAL_SCREENING_STUDIES: Entity =
    Entity::new("initial_screening_studies", "initial_screening_study");
pub(crate) const SCREENING_INCLUSION_CRITERIA: Entity = Entity::new(
    "screening_inclusion_criteria",
    "screening_inclusion_criterion",
);
pub(crate) const SCREENING_EXCLUSION_CRITERIA: Entity = Entity::new(
    "screening_exclusion_criteria",
    "screening_exclusion_criterion",
);
pub(crate) const INITIAL_CALIBRATIONS: Entity = Entity {
    table: "initial_calibrations",
    name: "initial_calibration",
    json_columns: &["approval", "consolidation"],
};
pub(crate) const INITIAL_CALIBRATION_STUDIES: Entity =
    Entity::new("initial_calibration_studies", "initial_calibration_study");
pub(crate) const FINAL_SCREENINGS: Entity = Entity::new("final_screenings", "final_screening");
pub(crate) const EXTRACTION_FIELDS: Entity = Entity::new("extraction_fields", "extraction_field");
pub(crate) const EXTRACTIONS: Entity = Entity::new("extractions", "extraction");
pub(crate) const EXTRACTION_STUDIES: Entity = Entity {
    table: "extraction_studies",
    name: "extraction_study",
    json_columns: &["evidence"],
};
pub(crate) const EXTRACTION_VALUES: Entity = Entity::new("extraction_values", "extraction_value");
pub(crate) const QUALITY_ASSESSMENTS: Entity =
    Entity::new("quality_assessments", "quality_assessment");
pub(crate) const QUALITY_ASSESSMENT_STUDIES: Entity = Entity {
    table: "quality_assessment_studies",
    name: "quality_assessment_study",
    json_columns: &["evidence"],
};
pub(crate) const QUALITY_SCORES: Entity = Entity::new("quality_scores", "quality_score");
pub(crate) const FINAL_SCREENING_STUDIES: Entity =
    Entity::new("final_screening_studies", "final_screening_study");

/// Every entity written by this module (reviewers are written separately, in `store`).
#[cfg(test)]
pub(crate) const ALL: &[Entity] = &[
    PROJECT,
    RESEARCH_QUESTIONS,
    INCLUSION_CRITERIA,
    EXCLUSION_CRITERIA,
    SEARCH_STRINGS,
    TEMPLATES,
    QUALITY_QUESTIONS,
    QUALITY_OPTIONS,
    EXTRACTION_FIELDS,
    STUDIES,
    STUDY_INCLUSION_CRITERIA,
    STUDY_EXCLUSION_CRITERIA,
    INITIAL_CALIBRATIONS,
    INITIAL_CALIBRATION_STUDIES,
    INITIAL_SCREENINGS,
    INITIAL_SCREENING_STUDIES,
    SCREENING_INCLUSION_CRITERIA,
    SCREENING_EXCLUSION_CRITERIA,
    FINAL_SCREENINGS,
    FINAL_SCREENING_STUDIES,
    EXTRACTIONS,
    EXTRACTION_STUDIES,
    EXTRACTION_VALUES,
    QUALITY_ASSESSMENTS,
    QUALITY_ASSESSMENT_STUDIES,
    QUALITY_SCORES,
];

/// Columns and values, in the order they go to the database and the outbox.
pub(crate) type Fields = Vec<(&'static str, Value)>;

type Query<'q> = sqlx::query::Query<'q, Sqlite, SqliteArguments>;

fn bind<'q>(query: Query<'q>, entity: &Entity, column: &str, value: &Value) -> Query<'q> {
    match value {
        Value::Null => query.bind(None::<String>),
        Value::Bool(b) => query.bind(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => query.bind(i),
            None => query.bind(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) if !entity.is_json(column) => query.bind(s.clone()),
        other => query.bind(other.to_string()),
    }
}

fn as_map(fields: &[(&'static str, Value)]) -> Map<String, Value> {
    fields
        .iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect()
}

pub(crate) fn new_uuid() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Inserts a new row and returns the uuid.
pub(crate) async fn insert(
    conn: &mut SqliteConnection,
    entity: Entity,
    fields: &[(&'static str, Value)],
    actor: &str,
) -> Result<String, StoreError> {
    insert_with_uuid(conn, entity, &new_uuid(), fields, actor).await
}

/// Inserts with a given uuid (rows that come from another computer keep theirs).
pub(crate) async fn insert_with_uuid(
    conn: &mut SqliteConnection,
    entity: Entity,
    uuid: &str,
    fields: &[(&'static str, Value)],
    actor: &str,
) -> Result<String, StoreError> {
    let uuid = uuid.to_string();
    let columns: Vec<&str> = fields.iter().map(|(c, _)| *c).collect();
    let sql = format!(
        "INSERT INTO {} (uuid, {}, created_at, updated_at, updated_by) VALUES (?, {}, ?, ?, ?)",
        entity.table,
        columns.join(", "),
        vec!["?"; columns.len()].join(", "),
    );
    let now = time::now();
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(&uuid);
    for (column, value) in fields {
        query = bind(query, &entity, column, value);
    }
    query
        .bind(&now)
        .bind(&now)
        .bind(actor)
        .execute(&mut *conn)
        .await?;
    outbox::record(
        conn,
        entity.name,
        &uuid,
        OutboxOp::Insert,
        &as_map(fields),
        None,
        actor,
    )
    .await?;
    Ok(uuid)
}

/// Equal for the database: SQLite stores booleans as 0/1 and may return 2.0 as 2.
fn same(stored: &Value, new: &Value) -> bool {
    match (stored, new) {
        (Value::Number(n), Value::Bool(b)) => n.as_i64() == Some(i64::from(*b)),
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (a, b) => a == b,
    }
}

/// Updates only the columns that changed. Returns `false` if nothing changed.
pub(crate) async fn update(
    conn: &mut SqliteConnection,
    entity: Entity,
    uuid: &str,
    fields: &[(&'static str, Value)],
    actor: &str,
) -> Result<bool, StoreError> {
    let pairs: Vec<String> = fields
        .iter()
        .map(|(c, _)| {
            if entity.is_json(c) {
                format!("'{c}', json({c})")
            } else {
                format!("'{c}', {c}")
            }
        })
        .collect();
    let sql = format!(
        "SELECT json_object({}), server_rev FROM {} WHERE uuid = ? AND deleted_at IS NULL",
        pairs.join(", "),
        entity.table
    );
    let (current, server_rev): (String, Option<i64>) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(uuid)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(StoreError::NotFound)?;
    let current: Map<String, Value> = serde_json::from_str(&current)?;

    let changed: Vec<(&'static str, Value)> = fields
        .iter()
        .filter(|(c, v)| !same(current.get(*c).unwrap_or(&Value::Null), v))
        .cloned()
        .collect();
    if changed.is_empty() {
        return Ok(false);
    }

    let sets: Vec<String> = changed.iter().map(|(c, _)| format!("{c} = ?")).collect();
    let sql = format!(
        "UPDATE {} SET {}, updated_at = ?, updated_by = ? WHERE uuid = ?",
        entity.table,
        sets.join(", ")
    );
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for (column, value) in &changed {
        query = bind(query, &entity, column, value);
    }
    query
        .bind(time::now())
        .bind(actor)
        .bind(uuid)
        .execute(&mut *conn)
        .await?;
    let base: Map<String, Value> = changed
        .iter()
        .map(|(c, _)| {
            let value = current.get(*c).cloned().unwrap_or(Value::Null);
            ((*c).to_string(), value)
        })
        .collect();
    outbox::record_with_base(
        conn,
        entity.name,
        uuid,
        OutboxOp::Update,
        &as_map(&changed),
        Some(&base),
        server_rev,
        actor,
    )
    .await?;
    Ok(true)
}

/// Marks the row as deleted (the tombstone travels in the sync).
pub(crate) async fn soft_delete(
    conn: &mut SqliteConnection,
    entity: Entity,
    uuid: &str,
    actor: &str,
) -> Result<(), StoreError> {
    let server_rev: Option<Option<i64>> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT server_rev FROM {} WHERE uuid = ? AND deleted_at IS NULL",
        entity.table
    )))
    .bind(uuid)
    .fetch_optional(&mut *conn)
    .await?;
    let server_rev = server_rev.ok_or(StoreError::NotFound)?;
    let now = time::now();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE {} SET deleted_at = ?, updated_at = ?, updated_by = ? WHERE uuid = ?",
        entity.table
    )))
    .bind(&now)
    .bind(&now)
    .bind(actor)
    .bind(uuid)
    .execute(&mut *conn)
    .await?;
    outbox::record(
        conn,
        entity.name,
        uuid,
        OutboxOp::Delete,
        &Map::new(),
        server_rev,
        actor,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sqlite_values_compare_with_json() {
        assert!(same(&json!(1), &json!(true)));
        assert!(same(&json!(0), &json!(false)));
        assert!(same(&json!(2), &json!(2.0)));
        assert!(!same(&json!(null), &json!("")));
        assert!(same(&json!([1, "a"]), &json!([1, "a"])));
    }
}
