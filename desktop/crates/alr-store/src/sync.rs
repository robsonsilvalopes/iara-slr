//! The database side of the sync with the web (`sync-api/README.md`): link, compaction of the
//! outbox into push batches, push result, application of the pull, conflicts, and history. The HTTP
//! part is in the `alr-sync` crate.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::{Connection, SqliteConnection};

use crate::outbox::OutboxOp;
use crate::store::RUN_TABLES;
use crate::{entity, time, ProjectStore, StoreError};

/// Sync columns: they travel in the envelope, not in `fields`.
const ENVELOPE: &[&str] = &[
    "uuid",
    "created_at",
    "updated_at",
    "updated_by",
    "deleted_at",
    "server_rev",
];

/// Boolean columns of the contract (SQLite stores 0/1).
const BOOL_COLUMNS: &[&str] = &[
    "quality_assessment",
    "sample_calibration",
    "search_date_limit",
];

/// A synced entity: name in the contract, table, and columns that do not travel.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SyncEntity {
    pub name: &'static str,
    pub table: &'static str,
    pub local_only: &'static [&'static str],
    pub json_columns: &'static [&'static str],
}

const fn e(name: &'static str, table: &'static str) -> SyncEntity {
    SyncEntity {
        name,
        table,
        local_only: &[],
        json_columns: &[],
    }
}

const fn run(name: &'static str, table: &'static str) -> SyncEntity {
    SyncEntity {
        name,
        table,
        local_only: &["number"],
        json_columns: &[],
    }
}

/// The entities in the order of `sync-api/entities.json` (parents before children).
pub(crate) const ENTITIES: &[SyncEntity] = &[
    e("reviewer", "reviewers"),
    SyncEntity {
        json_columns: entity::PROJECT.json_columns,
        ..e("project", "project")
    },
    e("research_question", "research_questions"),
    e("inclusion_criterion", "inclusion_criteria"),
    e("exclusion_criterion", "exclusion_criteria"),
    e("search_string", "search_strings"),
    e("template", "templates"),
    e("quality_question", "quality_questions"),
    e("quality_question_option", "quality_question_options"),
    e("extraction_field", "extraction_fields"),
    SyncEntity {
        local_only: &["pdf_path", "md_path"],
        ..e("study", "studies")
    },
    e("study_inclusion_criterion", "study_inclusion_criteria"),
    e("study_exclusion_criterion", "study_exclusion_criteria"),
    SyncEntity {
        json_columns: entity::INITIAL_CALIBRATIONS.json_columns,
        ..e("initial_calibration", "initial_calibrations")
    },
    e("initial_calibration_study", "initial_calibration_studies"),
    run("initial_screening", "initial_screenings"),
    e("initial_screening_study", "initial_screening_studies"),
    e(
        "screening_inclusion_criterion",
        "screening_inclusion_criteria",
    ),
    e(
        "screening_exclusion_criterion",
        "screening_exclusion_criteria",
    ),
    run("final_screening", "final_screenings"),
    e("final_screening_study", "final_screening_studies"),
    run("extraction", "extractions"),
    SyncEntity {
        json_columns: entity::EXTRACTION_STUDIES.json_columns,
        ..e("extraction_study", "extraction_studies")
    },
    e("extraction_value", "extraction_values"),
    run("quality_assessment", "quality_assessments"),
    SyncEntity {
        json_columns: entity::QUALITY_ASSESSMENT_STUDIES.json_columns,
        ..e("quality_assessment_study", "quality_assessment_studies")
    },
    e("quality_score", "quality_scores"),
];

pub(crate) fn sync_entity(name: &str) -> Option<&'static SyncEntity> {
    ENTITIES.iter().find(|e| e.name == name)
}

/// Field name in the contract for a desktop column.
fn field_name<'a>(entity: &SyncEntity, column: &'a str) -> &'a str {
    if entity.name == "reviewer" && column == "remote_user_id" {
        "user_uuid"
    } else {
        column
    }
}

/// Desktop column for a contract field.
fn column_name<'a>(entity: &SyncEntity, field: &'a str) -> &'a str {
    if entity.name == "reviewer" && field == "user_uuid" {
        "remote_user_id"
    } else {
        field
    }
}

/// Columns of the table that travel in `fields` (with the desktop names).
async fn data_columns(
    conn: &mut SqliteConnection,
    entity: &SyncEntity,
) -> Result<Vec<String>, StoreError> {
    let columns: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT name FROM pragma_table_info('{}') ORDER BY cid",
        entity.table
    )))
    .fetch_all(&mut *conn)
    .await?;
    Ok(columns
        .into_iter()
        .filter(|c| !ENVELOPE.contains(&c.as_str()) && !entity.local_only.contains(&c.as_str()))
        .filter(|c| !(entity.table == "project" && c == "id"))
        .collect())
}

/// `json_object(...)` with the envelope and the data columns, with the JSON columns decoded.
fn row_json_sql(entity: &SyncEntity, columns: &[String], extra: &[&str]) -> String {
    let mut pairs: Vec<String> = ENVELOPE
        .iter()
        .chain(extra.iter())
        .map(|c| format!("'{c}', {c}"))
        .collect();
    for c in columns {
        if entity.json_columns.contains(&c.as_str()) {
            pairs.push(format!("'{c}', json({c})"));
        } else {
            pairs.push(format!("'{c}', {c}"));
        }
    }
    format!(
        "SELECT json_object({}) FROM {}",
        pairs.join(", "),
        entity.table
    )
}

/// Value of a column as the contract expects it (real booleans).
fn to_contract(column: &str, value: Value) -> Value {
    if BOOL_COLUMNS.contains(&column) {
        match value {
            Value::Number(n) => Value::Bool(n.as_i64().unwrap_or(0) != 0),
            other => other,
        }
    } else {
        value
    }
}

/// Same value for the server: numbers by value, 0/1 equal to booleans.
fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Number(n), Value::Bool(v)) | (Value::Bool(v), Value::Number(n)) => {
            n.as_i64() == Some(i64::from(*v))
        }
        (x, y) => x == y,
    }
}

type Query<'q> = sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments>;

fn bind_value<'q>(query: Query<'q>, entity: &SyncEntity, column: &str, value: &Value) -> Query<'q> {
    match value {
        Value::Null => query.bind(None::<String>),
        Value::Bool(b) => query.bind(i64::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => query.bind(i),
            None => query.bind(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) if !entity.json_columns.contains(&column) => query.bind(s.clone()),
        other => query.bind(other.to_string()),
    }
}

// ------------------------------------------------------------------ link

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncMode {
    Manual,
    Auto,
    Paused,
}

impl SyncMode {
    fn as_str(self) -> &'static str {
        match self {
            SyncMode::Manual => "manual",
            SyncMode::Auto => "auto",
            SyncMode::Paused => "paused",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "auto" => SyncMode::Auto,
            "paused" => SyncMode::Paused,
            _ => SyncMode::Manual,
        }
    }
}

/// Link of the project with a project on the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncLink {
    pub server_url: String,
    pub project_uuid: String,
    pub cursor: Option<String>,
    pub linked_at: String,
    pub last_sync_at: Option<String>,
    pub mode: SyncMode,
    pub interval_minutes: i64,
    pub sync_pdfs: bool,
    pub omit_ai_io: bool,
    /// `owner` or `collaborator`, as reported by the server.
    pub role: Option<String>,
}

/// Link preferences that the person changes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPreferences {
    pub mode: SyncMode,
    pub interval_minutes: i64,
    pub sync_pdfs: bool,
    pub omit_ai_io: bool,
}

/// Summary for the project bar and the sync screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    pub link: Option<SyncLink>,
    /// Records with a local change not yet accepted by the server.
    pub pending: i64,
    pub conflicts: i64,
    /// Changes rejected by the server (`invalid`), with the reason.
    pub errors: Vec<OutboxError>,
    /// Studies with a PDF on the server not downloaded yet.
    pub missing_pdfs: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboxError {
    pub entity: String,
    pub entity_uuid: String,
    pub error: String,
}

/// A sync in the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncHistoryEntry {
    #[serde(default)]
    pub id: i64,
    pub started_at: String,
    pub finished_at: String,
    /// `sync`, `clone`, or `link`.
    pub kind: String,
    pub pushed: i64,
    pub pulled: i64,
    pub conflicts: i64,
    pub uploaded: i64,
    pub downloaded: i64,
    pub problems: Vec<String>,
    pub error: Option<String>,
}

/// A change of the batch, with the outbox entries it resolves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItem {
    pub entity: String,
    pub uuid: String,
    pub op: OutboxOp,
    pub outbox_ids: Vec<i64>,
}

/// A push batch: the body (`pushRequest`) and what each change resolves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PushBatch {
    pub batch_id: String,
    pub changes: Vec<Value>,
    pub items: Vec<BatchItem>,
}

impl PushBatch {
    /// Body of `POST /projects/{uuid}/changes`.
    pub fn request(&self) -> Value {
        json!({ "batchId": self.batch_id, "changes": self.changes })
    }
}

/// A PDF to upload before the batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadItem {
    pub sha256: String,
    pub size: u64,
    pub path: PathBuf,
}

/// A PDF that is on the server and missing here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingPdf {
    pub study_uuid: String,
    pub sha256: String,
    pub size: Option<u64>,
}

/// What happened to a push batch.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushOutcome {
    pub accepted: i64,
    pub conflicts: i64,
    /// Messages for the history (`invalid`, `forbidden`).
    pub problems: Vec<String>,
    /// Records to fetch again from the server (`forbidden`, `duplicate`): entity and uuid.
    pub refetch: Vec<(String, String)>,
}

/// What happened to a page of the pull.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyOutcome {
    pub applied: i64,
    pub conflicts: i64,
    pub problems: Vec<String>,
}

/// Conflict waiting for a decision (section 3.7.4 of the plan).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflict {
    pub id: i64,
    pub entity: String,
    pub entity_uuid: String,
    /// `fields`, `deletedRemotely`, or `editedRemotely`.
    pub kind: String,
    pub field: Option<String>,
    pub local_value: Value,
    pub remote_value: Value,
    pub remote_updated_by: Option<String>,
    pub remote_updated_by_name: Option<String>,
    pub remote_updated_at: Option<String>,
    pub detected_at: String,
    /// How the record appears to the person (code and name).
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Resolution {
    /// "Keep mine".
    Local,
    /// "Use the server's".
    Remote,
    /// "Restore": the record deleted on the server comes back with a new uuid.
    Restore,
}

// ------------------------------------------------------------------ outbox

#[derive(Debug, Clone)]
struct PendingEntry {
    id: i64,
    op: OutboxOp,
    changed: Map<String, Value>,
    base: Option<Map<String, Value>>,
    reviewer: Option<String>,
}

async fn pending_entries(
    conn: &mut SqliteConnection,
    entity: &str,
) -> Result<BTreeMap<String, Vec<PendingEntry>>, StoreError> {
    type Row = (i64, String, String, String, Option<String>, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, entity_uuid, op, changed_fields, base_fields, reviewer_uuid \
         FROM sync_outbox WHERE entity = ? ORDER BY id",
    )
    .bind(entity)
    .fetch_all(&mut *conn)
    .await?;
    let mut map: BTreeMap<String, Vec<PendingEntry>> = BTreeMap::new();
    for (id, uuid, op, changed, base, reviewer) in rows {
        map.entry(uuid).or_default().push(PendingEntry {
            id,
            op: OutboxOp::parse(&op)?,
            changed: serde_json::from_str(&changed)?,
            base: base.map(|b| serde_json::from_str(&b)).transpose()?,
            reviewer,
        });
    }
    Ok(map)
}

/// Fields of a record with a pending local change (outbox and unresolved conflicts).
async fn pending_fields(
    conn: &mut SqliteConnection,
    entity: &str,
    uuid: &str,
) -> Result<(BTreeSet<String>, bool), StoreError> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT changed_fields FROM sync_outbox WHERE entity = ? AND entity_uuid = ?",
    )
    .bind(entity)
    .bind(uuid)
    .fetch_all(&mut *conn)
    .await?;
    let has_outbox = !rows.is_empty();
    let mut fields = BTreeSet::new();
    for (changed,) in rows {
        let map: Map<String, Value> = serde_json::from_str(&changed)?;
        fields.extend(map.keys().cloned());
    }
    let conflicted: Vec<String> = sqlx::query_scalar(
        "SELECT field FROM sync_conflicts WHERE entity = ? AND entity_uuid = ? \
         AND resolved_at IS NULL AND field IS NOT NULL",
    )
    .bind(entity)
    .bind(uuid)
    .fetch_all(&mut *conn)
    .await?;
    fields.extend(conflicted);
    Ok((fields, has_outbox))
}

/// Removes fields from a record's outbox entries; entries left empty are removed (`delete` ones are
/// not touched).
async fn drop_outbox_fields(
    conn: &mut SqliteConnection,
    entity: &str,
    uuid: &str,
    fields: &[String],
) -> Result<(), StoreError> {
    if fields.is_empty() {
        return Ok(());
    }
    let rows: Vec<(i64, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, op, changed_fields, base_fields FROM sync_outbox \
         WHERE entity = ? AND entity_uuid = ?",
    )
    .bind(entity)
    .bind(uuid)
    .fetch_all(&mut *conn)
    .await?;
    for (id, op, changed, base) in rows {
        if op != "update" {
            continue;
        }
        let mut changed: Map<String, Value> = serde_json::from_str(&changed)?;
        let mut base: Option<Map<String, Value>> =
            base.map(|b| serde_json::from_str(&b)).transpose()?;
        let before = changed.len();
        for f in fields {
            changed.remove(f);
            if let Some(b) = base.as_mut() {
                b.remove(f);
            }
        }
        if changed.len() == before {
            continue;
        }
        if changed.is_empty() {
            sqlx::query("DELETE FROM sync_outbox WHERE id = ?")
                .bind(id)
                .execute(&mut *conn)
                .await?;
        } else {
            sqlx::query("UPDATE sync_outbox SET changed_fields = ?, base_fields = ? WHERE id = ?")
                .bind(serde_json::to_string(&changed)?)
                .bind(base.map(|b| serde_json::to_string(&b)).transpose()?)
                .bind(id)
                .execute(&mut *conn)
                .await?;
        }
    }
    Ok(())
}

async fn delete_outbox_of(
    conn: &mut SqliteConnection,
    entity: &str,
    uuid: &str,
) -> Result<(), StoreError> {
    sqlx::query("DELETE FROM sync_outbox WHERE entity = ? AND entity_uuid = ?")
        .bind(entity)
        .bind(uuid)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

async fn delete_outbox_ids(conn: &mut SqliteConnection, ids: &[i64]) -> Result<(), StoreError> {
    for id in ids {
        sqlx::query("DELETE FROM sync_outbox WHERE id = ?")
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Records with an unresolved conflict over the whole record (they are not sent).
async fn record_conflicts(
    conn: &mut SqliteConnection,
    entity: &str,
) -> Result<BTreeSet<String>, StoreError> {
    let rows: Vec<String> = sqlx::query_scalar(
        "SELECT entity_uuid FROM sync_conflicts WHERE entity = ? AND resolved_at IS NULL \
         AND kind <> 'fields'",
    )
    .bind(entity)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Fields with an unresolved conflict, by record.
async fn field_conflicts(
    conn: &mut SqliteConnection,
    entity: &str,
) -> Result<HashMap<String, BTreeSet<String>>, StoreError> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT entity_uuid, field FROM sync_conflicts WHERE entity = ? AND resolved_at IS NULL \
         AND kind = 'fields' AND field IS NOT NULL",
    )
    .bind(entity)
    .fetch_all(&mut *conn)
    .await?;
    let mut map: HashMap<String, BTreeSet<String>> = HashMap::new();
    for (uuid, field) in rows {
        map.entry(uuid).or_default().insert(field);
    }
    Ok(map)
}

/// A row as a JSON object (envelope + data columns).
async fn read_row(
    conn: &mut SqliteConnection,
    entity: &SyncEntity,
    columns: &[String],
    uuid: &str,
) -> Result<Option<Map<String, Value>>, StoreError> {
    let sql = format!("{} WHERE uuid = ?", row_json_sql(entity, columns, &[]));
    let row: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(uuid)
        .fetch_optional(&mut *conn)
        .await?;
    row.map(|r| serde_json::from_str(&r).map_err(StoreError::from))
        .transpose()
}

/// `fields` of a local record, with the contract's names and values.
fn contract_fields(
    entity: &SyncEntity,
    columns: &[String],
    row: &Map<String, Value>,
) -> Map<String, Value> {
    columns
        .iter()
        .filter(|c| !(entity.name == "reviewer" && c.as_str() == "remote_user_id"))
        .map(|c| {
            let value = row.get(c).cloned().unwrap_or(Value::Null);
            (field_name(entity, c).to_string(), to_contract(c, value))
        })
        .collect()
}

fn str_of(row: &Map<String, Value>, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_string)
}

impl ProjectStore {
    // -------------------------------------------------------------- link

    pub async fn sync_link(&self) -> Result<Option<SyncLink>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        read_link(&mut conn).await
    }

    /// Records the link (when sending or downloading a project).
    pub async fn set_sync_link(
        &self,
        server_url: &str,
        project_uuid: &str,
        cursor: Option<&str>,
        role: Option<&str>,
        prefs: &SyncPreferences,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO sync_link (id, server_url, remote_project_uuid, cursor, linked_at, mode, \
             interval_minutes, sync_pdfs, omit_ai_io, role) VALUES (1, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
             ON CONFLICT (id) DO UPDATE SET server_url = excluded.server_url, \
             remote_project_uuid = excluded.remote_project_uuid, cursor = excluded.cursor, \
             linked_at = excluded.linked_at, mode = excluded.mode, \
             interval_minutes = excluded.interval_minutes, sync_pdfs = excluded.sync_pdfs, \
             omit_ai_io = excluded.omit_ai_io, role = excluded.role, pending_batch = NULL",
        )
        .bind(server_url)
        .bind(project_uuid)
        .bind(cursor)
        .bind(time::now())
        .bind(prefs.mode.as_str())
        .bind(prefs.interval_minutes.clamp(1, 1440))
        .bind(prefs.sync_pdfs)
        .bind(prefs.omit_ai_io)
        .bind(role)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn set_sync_preferences(&self, prefs: &SyncPreferences) -> Result<(), StoreError> {
        let done = sqlx::query(
            "UPDATE sync_link SET mode = ?, interval_minutes = ?, sync_pdfs = ?, omit_ai_io = ? \
             WHERE id = 1",
        )
        .bind(prefs.mode.as_str())
        .bind(prefs.interval_minutes.clamp(1, 1440))
        .bind(prefs.sync_pdfs)
        .bind(prefs.omit_ai_io)
        .execute(&self.pool)
        .await?;
        if done.rows_affected() == 0 {
            return Err(StoreError::Sync(
                "the project is not linked to a server".into(),
            ));
        }
        Ok(())
    }

    pub async fn set_sync_role(&self, role: &str) -> Result<(), StoreError> {
        sqlx::query("UPDATE sync_link SET role = ? WHERE id = 1")
            .bind(role)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn set_sync_cursor(&self, cursor: &str) -> Result<(), StoreError> {
        sqlx::query("UPDATE sync_link SET cursor = ? WHERE id = 1")
            .bind(cursor)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn mark_synced(&self) -> Result<(), StoreError> {
        sqlx::query("UPDATE sync_link SET last_sync_at = ? WHERE id = 1")
            .bind(time::now())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Unlinks: the local copy continues as an independent project.
    pub async fn unlink(&self) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("DELETE FROM sync_link")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM sync_conflicts WHERE resolved_at IS NULL")
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE sync_outbox SET last_error = NULL")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Prepares a local project to be sent to a server: every record goes back to "never sent" (it
    /// goes up as an `insert`) and the old outbox is removed.
    pub async fn prepare_link(&self) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        for e in ENTITIES {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {} SET server_rev = NULL",
                e.table
            )))
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query("DELETE FROM sync_outbox")
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM sync_conflicts")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Complete `fields` of the project, for `POST /projects`.
    pub async fn project_fields(&self) -> Result<(String, Map<String, Value>), StoreError> {
        let mut conn = self.pool.acquire().await?;
        let entity = sync_entity("project").ok_or(StoreError::NotFound)?;
        let columns = data_columns(&mut conn, entity).await?;
        let sql = format!("{} WHERE id = 1", row_json_sql(entity, &columns, &[]));
        let row: String = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_one(&mut *conn)
            .await?;
        let row: Map<String, Value> = serde_json::from_str(&row)?;
        let uuid = str_of(&row, "uuid").ok_or(StoreError::NotFound)?;
        Ok((uuid, contract_fields(entity, &columns, &row)))
    }

    /// After `POST /projects`: the project is already on the server with this revision.
    pub async fn project_created(&self, rev: i64) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let uuid: String = sqlx::query_scalar("SELECT uuid FROM project WHERE id = 1")
            .fetch_one(&mut *tx)
            .await?;
        sqlx::query("UPDATE project SET server_rev = ? WHERE id = 1")
            .bind(rev.max(1))
            .execute(&mut *tx)
            .await?;
        delete_outbox_of(&mut tx, "project", &uuid).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Local reviewers of this person not yet linked to a web account, already on the server.
    pub async fn reviewers_to_claim(&self) -> Result<Vec<String>, StoreError> {
        Ok(sqlx::query_scalar(
            "SELECT uuid FROM reviewers WHERE uuid = ? AND remote_user_id IS NULL \
             AND server_rev IS NOT NULL AND deleted_at IS NULL",
        )
        .bind(&self.actor.uuid)
        .fetch_all(&self.pool)
        .await?)
    }

    pub async fn sync_state(&self) -> Result<SyncState, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let link = read_link(&mut conn).await?;
        let mut pending = 0;
        if link.is_some() {
            pending = sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM (SELECT DISTINCT entity, entity_uuid FROM sync_outbox)",
            )
            .fetch_one(&mut *conn)
            .await?;
            for e in ENTITIES {
                let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                    "SELECT COUNT(*) FROM {} WHERE server_rev IS NULL AND deleted_at IS NULL \
                     AND uuid NOT IN (SELECT entity_uuid FROM sync_outbox WHERE entity = ?)",
                    e.table
                )))
                .bind(e.name)
                .fetch_one(&mut *conn)
                .await?;
                pending += n;
            }
        }
        let conflicts: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM sync_conflicts WHERE resolved_at IS NULL")
                .fetch_one(&mut *conn)
                .await?;
        let errors: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT entity, entity_uuid, MAX(last_error) FROM sync_outbox \
             WHERE last_error IS NOT NULL GROUP BY entity, entity_uuid LIMIT 50",
        )
        .fetch_all(&mut *conn)
        .await?;
        let missing_pdfs: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM studies WHERE deleted_at IS NULL AND pdf_sha256 IS NOT NULL \
             AND pdf_path IS NULL",
        )
        .fetch_one(&mut *conn)
        .await?;
        Ok(SyncState {
            link,
            pending,
            conflicts,
            errors: errors
                .into_iter()
                .map(|(entity, entity_uuid, error)| OutboxError {
                    entity,
                    entity_uuid,
                    error,
                })
                .collect(),
            missing_pdfs,
        })
    }

    // -------------------------------------------------------------- push

    /// The next batch to send: the batch still without a response (same `batchId`) or a new one,
    /// compacted from the outbox (section 5.1 of the contract). `only` limits it to the given
    /// entities; `skip` leaves out records (entity, uuid) already tried in this sync.
    pub async fn next_push_batch(
        &self,
        max_changes: usize,
        max_bytes: usize,
        only: Option<&[&str]>,
        skip: &BTreeSet<(String, String)>,
    ) -> Result<Option<PushBatch>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let stored: Option<Option<String>> =
            sqlx::query_scalar("SELECT pending_batch FROM sync_link WHERE id = 1")
                .fetch_optional(&mut *conn)
                .await?;
        let Some(stored) = stored else {
            return Err(StoreError::Sync(
                "the project is not linked to a server".into(),
            ));
        };
        if let Some(stored) = stored {
            return Ok(Some(serde_json::from_str(&stored)?));
        }

        let mut changes = Vec::new();
        let mut items = Vec::new();
        let mut bytes = 64usize;
        let max_changes = max_changes.max(1);
        'entities: for entity in ENTITIES {
            if only.is_some_and(|o| !o.contains(&entity.name)) {
                continue;
            }
            for (change, item) in self.entity_changes(&mut conn, entity).await? {
                if skip.contains(&(item.entity.clone(), item.uuid.clone())) {
                    continue;
                }
                let size = serde_json::to_string(&change)?.len() + 1;
                if !changes.is_empty() && (changes.len() >= max_changes || bytes + size > max_bytes)
                {
                    break 'entities;
                }
                bytes += size;
                changes.push(change);
                items.push(item);
            }
        }
        if changes.is_empty() {
            return Ok(None);
        }
        let batch = PushBatch {
            batch_id: entity::new_uuid(),
            changes,
            items,
        };
        sqlx::query("UPDATE sync_link SET pending_batch = ? WHERE id = 1")
            .bind(serde_json::to_string(&batch)?)
            .execute(&mut *conn)
            .await?;
        Ok(Some(batch))
    }

    /// Forgets the batch without a response (the server refused the whole batch).
    pub async fn discard_pending_batch(&self) -> Result<(), StoreError> {
        sqlx::query("UPDATE sync_link SET pending_batch = NULL WHERE id = 1")
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The compacted changes of an entity.
    async fn entity_changes(
        &self,
        conn: &mut SqliteConnection,
        entity: &SyncEntity,
    ) -> Result<Vec<(Value, BatchItem)>, StoreError> {
        let columns = data_columns(conn, entity).await?;
        let mut outbox = pending_entries(conn, entity.name).await?;
        let blocked = record_conflicts(conn, entity.name).await?;
        let conflicted = field_conflicts(conn, entity.name).await?;
        let mut out = Vec::new();

        // Records never sent: insert with the current values.
        let sql = format!(
            "{} WHERE server_rev IS NULL AND deleted_at IS NULL ORDER BY rowid",
            row_json_sql(entity, &columns, &[])
        );
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_all(&mut *conn)
            .await?;
        for row in rows {
            let row: Map<String, Value> = serde_json::from_str(&row)?;
            let Some(uuid) = str_of(&row, "uuid") else {
                continue;
            };
            let entries = outbox.remove(&uuid).unwrap_or_default();
            let reviewer = str_of(&row, "updated_by")
                .or_else(|| entries.last().and_then(|e| e.reviewer.clone()))
                .unwrap_or_else(|| self.actor.uuid.clone());
            let change = json!({
                "entity": entity.name,
                "uuid": uuid,
                "op": "insert",
                "baseRev": null,
                "fields": contract_fields(entity, &columns, &row),
                "changedAt": str_of(&row, "updated_at").unwrap_or_else(time::now),
                "reviewerUuid": reviewer,
            });
            out.push((
                change,
                BatchItem {
                    entity: entity.name.to_string(),
                    uuid,
                    op: OutboxOp::Insert,
                    outbox_ids: entries.iter().map(|e| e.id).collect(),
                },
            ));
        }

        // Records the server already has: update or delete.
        let mut noop_ids = Vec::new();
        for (uuid, entries) in outbox {
            let ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
            if blocked.contains(&uuid) {
                continue;
            }
            let Some(row) = read_row(conn, entity, &columns, &uuid).await? else {
                noop_ids.extend(ids);
                continue;
            };
            let Some(base_rev) = row.get("server_rev").and_then(Value::as_i64) else {
                // Never sent and already deleted: nothing to send.
                noop_ids.extend(ids);
                continue;
            };
            let reviewer = entries
                .last()
                .and_then(|e| e.reviewer.clone())
                .or_else(|| str_of(&row, "updated_by"))
                .unwrap_or_else(|| self.actor.uuid.clone());
            let changed_at = str_of(&row, "updated_at").unwrap_or_else(time::now);
            if row.get("deleted_at").is_some_and(|d| !d.is_null()) {
                let change = json!({
                    "entity": entity.name,
                    "uuid": uuid,
                    "op": "delete",
                    "baseRev": base_rev,
                    "fields": {},
                    "changedAt": changed_at,
                    "reviewerUuid": reviewer,
                });
                out.push((
                    change,
                    BatchItem {
                        entity: entity.name.to_string(),
                        uuid,
                        op: OutboxOp::Delete,
                        outbox_ids: ids,
                    },
                ));
                continue;
            }

            let skip = conflicted.get(&uuid);
            let mut fields = Map::new();
            let mut base = Map::new();
            for entry in &entries {
                if entry.op != OutboxOp::Update {
                    continue;
                }
                for key in entry.changed.keys() {
                    if !columns.iter().any(|c| c == key)
                        || (entity.name == "reviewer" && key == "remote_user_id")
                        || skip.is_some_and(|s| s.contains(key))
                        || fields.contains_key(field_name(entity, key))
                    {
                        continue;
                    }
                    let current = to_contract(key, row.get(key).cloned().unwrap_or(Value::Null));
                    let before = entry
                        .base
                        .as_ref()
                        .and_then(|b| b.get(key))
                        .cloned()
                        .unwrap_or(Value::Null);
                    let before = to_contract(key, before);
                    if same_value(&current, &before) {
                        continue;
                    }
                    let name = field_name(entity, key).to_string();
                    fields.insert(name.clone(), current);
                    base.insert(name, before);
                }
            }
            if fields.is_empty() {
                // Went back to the previous value, or only what does not travel changed.
                if skip.is_none() {
                    noop_ids.extend(ids);
                }
                continue;
            }
            let change = json!({
                "entity": entity.name,
                "uuid": uuid,
                "op": "update",
                "baseRev": base_rev,
                "fields": fields,
                "base": base,
                "changedAt": changed_at,
                "reviewerUuid": reviewer,
            });
            // With fields in conflict, the entries stay: they hold those fields.
            let outbox_ids = if skip.is_some() { Vec::new() } else { ids };
            out.push((
                change,
                BatchItem {
                    entity: entity.name.to_string(),
                    uuid,
                    op: OutboxOp::Update,
                    outbox_ids,
                },
            ));
        }
        delete_outbox_ids(conn, &noop_ids).await?;
        Ok(out)
    }

    /// PDFs of the batch's studies that must be on the server before the push.
    pub async fn batch_uploads(&self, batch: &PushBatch) -> Result<Vec<UploadItem>, StoreError> {
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for change in &batch.changes {
            if change["entity"] != "study" {
                continue;
            }
            let Some(sha) = change["fields"]["pdf_sha256"].as_str() else {
                continue;
            };
            if !seen.insert(sha.to_string()) {
                continue;
            }
            let uuid = change["uuid"].as_str().unwrap_or_default();
            let row: Option<(Option<String>, Option<String>)> =
                sqlx::query_as("SELECT pdf_path, pdf_sha256 FROM studies WHERE uuid = ?")
                    .bind(uuid)
                    .fetch_optional(&self.pool)
                    .await?;
            if let Some((Some(rel), Some(local_sha))) = row {
                let path = self.root().join(rel);
                if local_sha == sha {
                    if let Ok(meta) = std::fs::metadata(&path) {
                        out.push(UploadItem {
                            sha256: sha.to_string(),
                            size: meta.len(),
                            path,
                        });
                    }
                }
            }
        }
        Ok(out)
    }

    /// Applies the server's response to a batch (section 5.4 of the contract).
    pub async fn apply_push_results(
        &self,
        batch: &PushBatch,
        results: &[Value],
    ) -> Result<PushOutcome, StoreError> {
        let mut outcome = PushOutcome::default();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        for (i, item) in batch.items.iter().enumerate() {
            let Some(result) = results.get(i) else {
                break;
            };
            let Some(entity) = sync_entity(&item.entity) else {
                continue;
            };
            let status = result["status"].as_str().unwrap_or_default();
            let code = result["code"]
                .as_str()
                .or_else(|| result["error"]["code"].as_str())
                .unwrap_or_default()
                .to_string();
            let detail = result["detail"]
                .as_str()
                .or_else(|| result["error"]["detail"].as_str())
                .unwrap_or_default()
                .to_string();
            match status {
                "accepted" => {
                    outcome.accepted += 1;
                    let rev = result["rev"].as_i64();
                    if item.op == OutboxOp::Delete {
                        sqlx::query(sqlx::AssertSqlSafe(format!(
                            "UPDATE {} SET server_rev = COALESCE(?, server_rev) WHERE uuid = ?",
                            entity.table
                        )))
                        .bind(rev)
                        .bind(&item.uuid)
                        .execute(&mut *tx)
                        .await?;
                    } else {
                        let mut sets = vec!["server_rev = COALESCE(?, server_rev, 1)".to_string()];
                        let mut values = Vec::new();
                        if let Some(normalized) = result["normalized"].as_object() {
                            let columns = data_columns(&mut tx, entity).await?;
                            for (field, value) in normalized {
                                let column = column_name(entity, field);
                                if columns.iter().any(|c| c == column) {
                                    sets.push(format!("{column} = ?"));
                                    values.push((column.to_string(), value.clone()));
                                }
                            }
                        }
                        let sql = format!(
                            "UPDATE {} SET {} WHERE uuid = ?",
                            entity.table,
                            sets.join(", ")
                        );
                        let mut q = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(rev);
                        for (column, value) in &values {
                            q = bind_value(q, entity, column, value);
                        }
                        q.bind(&item.uuid).execute(&mut *tx).await?;
                    }
                    delete_outbox_ids(&mut tx, &item.outbox_ids).await?;
                }
                "conflict" => {
                    outcome.conflicts += 1;
                    self.record_push_conflict(&mut tx, entity, item, result)
                        .await?;
                }
                "duplicate" => {
                    let existing = result["existingUuid"].as_str().unwrap_or_default();
                    if existing.is_empty() {
                        outcome.problems.push(format!(
                            "{} {}: duplicate without uuid",
                            item.entity, item.uuid
                        ));
                        continue;
                    }
                    replace_uuid(&mut tx, entity, &item.uuid, existing).await?;
                    outcome
                        .refetch
                        .push((item.entity.clone(), existing.to_string()));
                }
                "forbidden" => {
                    outcome.problems.push(format!(
                        "{} {}: refused by the server ({}){}",
                        item.entity,
                        item.uuid,
                        if code.is_empty() {
                            "no permission"
                        } else {
                            &code
                        },
                        if detail.is_empty() {
                            String::new()
                        } else {
                            format!(": {detail}")
                        }
                    ));
                    delete_outbox_of(&mut tx, &item.entity, &item.uuid).await?;
                    if item.op == OutboxOp::Insert {
                        // The server never had the record: it is removed here too, without adding
                        // to the outbox.
                        sqlx::query(sqlx::AssertSqlSafe(format!(
                            "UPDATE {} SET deleted_at = ?, server_rev = NULL WHERE uuid = ?",
                            entity.table
                        )))
                        .bind(time::now())
                        .bind(&item.uuid)
                        .execute(&mut *tx)
                        .await?;
                    } else {
                        outcome
                            .refetch
                            .push((item.entity.clone(), item.uuid.clone()));
                    }
                }
                _ => {
                    let message = format!(
                        "{}{}",
                        if code.is_empty() { "invalid" } else { &code },
                        if detail.is_empty() {
                            String::new()
                        } else {
                            format!(": {detail}")
                        }
                    );
                    outcome
                        .problems
                        .push(format!("{} {}: {message}", item.entity, item.uuid));
                    sqlx::query(
                        "UPDATE sync_outbox SET last_error = ? WHERE entity = ? AND entity_uuid = ?",
                    )
                    .bind(&message)
                    .bind(&item.entity)
                    .bind(&item.uuid)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }
        sqlx::query("UPDATE sync_link SET pending_batch = NULL WHERE id = 1")
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(outcome)
    }

    async fn record_push_conflict(
        &self,
        conn: &mut SqliteConnection,
        entity: &SyncEntity,
        item: &BatchItem,
        result: &Value,
    ) -> Result<(), StoreError> {
        let conflict = &result["conflict"];
        let kind = conflict["kind"].as_str().unwrap_or("fields");
        let server = &conflict["server"];
        let remote_rev = server["rev"].as_i64();
        let remote_by = server["updatedBy"].as_str();
        let remote_at = server["updatedAt"].as_str();
        let columns = data_columns(conn, entity).await?;
        let local = read_row(conn, entity, &columns, &item.uuid)
            .await?
            .unwrap_or_default();
        let now = time::now();
        match kind {
            "fields" => {
                let fields: Vec<String> = conflict["fields"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
                let applied: Vec<String> = result["applied"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|f| column_name(entity, f).to_string())
                    .collect();
                drop_outbox_fields(conn, &item.entity, &item.uuid, &applied).await?;
                for field in &fields {
                    let column = column_name(entity, field);
                    sqlx::query(
                        "DELETE FROM sync_conflicts WHERE entity = ? AND entity_uuid = ? \
                         AND field = ? AND resolved_at IS NULL",
                    )
                    .bind(&item.entity)
                    .bind(&item.uuid)
                    .bind(column)
                    .execute(&mut *conn)
                    .await?;
                    let local_value =
                        to_contract(column, local.get(column).cloned().unwrap_or(Value::Null));
                    sqlx::query(
                        "INSERT INTO sync_conflicts (entity, entity_uuid, field, local_value, \
                         remote_value, remote_updated_by, remote_updated_at, detected_at, kind, \
                         remote_rev) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'fields', ?)",
                    )
                    .bind(&item.entity)
                    .bind(&item.uuid)
                    .bind(column)
                    .bind(local_value.to_string())
                    .bind(server["fields"][field.as_str()].to_string())
                    .bind(remote_by)
                    .bind(remote_at)
                    .bind(&now)
                    .bind(remote_rev)
                    .execute(&mut *conn)
                    .await?;
                }
                // The rest of the server's record is applied (the pending fields stay).
                if server.is_object() {
                    apply_record(conn, entity, server, &mut ApplyOutcome::default(), None).await?;
                }
            }
            other => {
                sqlx::query(
                    "DELETE FROM sync_conflicts WHERE entity = ? AND entity_uuid = ? \
                     AND resolved_at IS NULL AND kind <> 'fields'",
                )
                .bind(&item.entity)
                .bind(&item.uuid)
                .execute(&mut *conn)
                .await?;
                let local_value = Value::Object(contract_fields(entity, &columns, &local));
                sqlx::query(
                    "INSERT INTO sync_conflicts (entity, entity_uuid, field, local_value, \
                     remote_value, remote_updated_by, remote_updated_at, detected_at, kind, \
                     remote_rev) VALUES (?, ?, NULL, ?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(&item.entity)
                .bind(&item.uuid)
                .bind(local_value.to_string())
                .bind(server.to_string())
                .bind(remote_by)
                .bind(remote_at)
                .bind(&now)
                .bind(if other == "editedRemotely" {
                    "editedRemotely"
                } else {
                    "deletedRemotely"
                })
                .bind(remote_rev)
                .execute(&mut *conn)
                .await?;
            }
        }
        Ok(())
    }

    // -------------------------------------------------------------- pull

    /// Opens a connection of its own, with foreign keys off, to apply the pages of the pull: they
    /// come in revision order, and a record may arrive before its parent.
    pub async fn begin_pull(&self) -> Result<PullSession, StoreError> {
        let options = crate::store::options(self.root(), false)?.foreign_keys(false);
        let conn = SqliteConnection::connect_with(&options).await?;
        Ok(PullSession {
            conn,
            root: self.root().to_path_buf(),
            files_to_remove: Vec::new(),
        })
    }

    // -------------------------------------------------------------- files

    /// Studies with a PDF on the server that is not here yet.
    pub async fn missing_pdfs(&self) -> Result<Vec<MissingPdf>, StoreError> {
        let rows: Vec<(String, String, Option<i64>)> = sqlx::query_as(
            "SELECT uuid, pdf_sha256, pdf_size FROM studies WHERE deleted_at IS NULL \
             AND pdf_sha256 IS NOT NULL AND pdf_path IS NULL ORDER BY rowid",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(study_uuid, sha256, size)| MissingPdf {
                study_uuid,
                sha256,
                size: size.and_then(|s| u64::try_from(s).ok()),
            })
            .collect())
    }

    /// Where to download a PDF in parts (resumable).
    pub fn pdf_part_path(&self, sha256: &str) -> PathBuf {
        self.root().join("pdfs").join(format!(".{sha256}.part"))
    }

    /// Adopts a downloaded PDF, if the hash matches and the study is still waiting for that file.
    /// Another study with the same hash uses its own copy (as on the web).
    pub async fn adopt_pdf(&self, study_uuid: &str, part: &Path) -> Result<bool, StoreError> {
        let (hash, _) = crate::files::hash_file(part)?;
        let rel = format!("pdfs/{}.pdf", entity::new_uuid());
        let target = self.root().join(&rel);
        std::fs::copy(part, &target)?;
        let done = sqlx::query(
            "UPDATE studies SET pdf_path = ?, md_path = NULL WHERE uuid = ? AND pdf_sha256 = ? \
             AND pdf_path IS NULL",
        )
        .bind(&rel)
        .bind(study_uuid)
        .bind(&hash)
        .execute(&self.pool)
        .await?;
        if done.rows_affected() == 0 {
            let _ = std::fs::remove_file(&target);
            return Ok(false);
        }
        sqlx::query("DELETE FROM markdown_failures WHERE study_uuid = ?")
            .bind(study_uuid)
            .execute(&self.pool)
            .await?;
        Ok(true)
    }

    // -------------------------------------------------------------- conflicts

    pub async fn sync_conflicts(&self) -> Result<Vec<SyncConflict>, StoreError> {
        type Row = (
            i64,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
        );
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, entity, entity_uuid, kind, field, local_value, remote_value, \
             remote_updated_by, remote_updated_at, detected_at FROM sync_conflicts \
             WHERE resolved_at IS NULL ORDER BY id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut out = Vec::new();
        let mut conn = self.pool.acquire().await?;
        for (id, entity, uuid, kind, field, local, remote, by, at, detected) in rows {
            let parse = |v: Option<String>| {
                v.and_then(|s| serde_json::from_str::<Value>(&s).ok())
                    .unwrap_or(Value::Null)
            };
            let by_name: Option<String> = match &by {
                Some(b) => {
                    sqlx::query_scalar("SELECT name FROM reviewers WHERE uuid = ?")
                        .bind(b)
                        .fetch_optional(&mut *conn)
                        .await?
                }
                None => None,
            };
            let label = record_label(&mut conn, &entity, &uuid).await?;
            out.push(SyncConflict {
                id,
                entity,
                entity_uuid: uuid,
                kind,
                field,
                local_value: parse(local),
                remote_value: parse(remote),
                remote_updated_by: by,
                remote_updated_by_name: by_name,
                remote_updated_at: at,
                detected_at: detected,
                label,
            });
        }
        Ok(out)
    }

    /// Resolves a conflict (section 5.5 of the contract).
    pub async fn resolve_conflict(
        &self,
        id: i64,
        resolution: Resolution,
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        type Row = (
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<i64>,
        );
        let row: Option<Row> = sqlx::query_as(
            "SELECT entity, entity_uuid, kind, field, remote_value, remote_rev \
                 FROM sync_conflicts WHERE id = ? AND resolved_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let (entity_name, uuid, kind, field, remote, remote_rev) =
            row.ok_or(StoreError::NotFound)?;
        let entity = sync_entity(&entity_name).ok_or(StoreError::NotFound)?;
        let remote: Value = remote
            .and_then(|r| serde_json::from_str(&r).ok())
            .unwrap_or(Value::Null);
        let now = time::now();
        let resolution_name = match (kind.as_str(), resolution) {
            ("fields", Resolution::Local) => {
                let column = field.clone().ok_or(StoreError::NotFound)?;
                let columns = data_columns(&mut tx, entity).await?;
                let row = read_row(&mut tx, entity, &columns, &uuid)
                    .await?
                    .ok_or(StoreError::NotFound)?;
                drop_outbox_fields(&mut tx, &entity_name, &uuid, std::slice::from_ref(&column))
                    .await?;
                let current = row.get(&column).cloned().unwrap_or(Value::Null);
                let mut changed = Map::new();
                changed.insert(column.clone(), current);
                let mut base = Map::new();
                base.insert(column.clone(), remote);
                crate::outbox::record_with_base(
                    &mut tx,
                    &entity_name,
                    &uuid,
                    OutboxOp::Update,
                    &changed,
                    Some(&base),
                    remote_rev,
                    &self.actor.uuid,
                )
                .await?;
                "local"
            }
            ("fields", _) => {
                let column = field.clone().ok_or(StoreError::NotFound)?;
                // The name came from the server and goes into the SQL below: only real columns.
                let columns = data_columns(&mut tx, entity).await?;
                if !columns.contains(&column) {
                    return Err(StoreError::NotFound);
                }
                drop_outbox_fields(&mut tx, &entity_name, &uuid, std::slice::from_ref(&column))
                    .await?;
                let sql = format!("UPDATE {} SET {column} = ? WHERE uuid = ?", entity.table);
                bind_value(
                    sqlx::query(sqlx::AssertSqlSafe(sql)),
                    entity,
                    &column,
                    &remote,
                )
                .bind(&uuid)
                .execute(&mut *tx)
                .await?;
                "remote"
            }
            ("deletedRemotely", Resolution::Restore) | ("deletedRemotely", Resolution::Local) => {
                restore_as_new(&mut tx, entity, &uuid).await?;
                "restored"
            }
            ("deletedRemotely", Resolution::Remote) => {
                delete_outbox_of(&mut tx, &entity_name, &uuid).await?;
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "UPDATE {} SET deleted_at = COALESCE(deleted_at, ?) WHERE uuid = ?",
                    entity.table
                )))
                .bind(&now)
                .bind(&uuid)
                .execute(&mut *tx)
                .await?;
                "remote"
            }
            ("editedRemotely", Resolution::Remote) => {
                delete_outbox_of(&mut tx, &entity_name, &uuid).await?;
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "UPDATE {} SET deleted_at = NULL WHERE uuid = ?",
                    entity.table
                )))
                .bind(&uuid)
                .execute(&mut *tx)
                .await?;
                sqlx::query(
                    "UPDATE sync_conflicts SET resolved_at = ?, resolution = 'remote' WHERE id = ?",
                )
                .bind(&now)
                .bind(id)
                .execute(&mut *tx)
                .await?;
                if remote.is_object() {
                    apply_record(&mut tx, entity, &remote, &mut ApplyOutcome::default(), None)
                        .await?;
                }
                tx.commit().await?;
                return Ok(());
            }
            ("editedRemotely", _) => {
                // Keep the deletion: the delete goes up with the revision seen in the conflict.
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "UPDATE {} SET server_rev = COALESCE(?, server_rev) WHERE uuid = ?",
                    entity.table
                )))
                .bind(remote_rev)
                .bind(&uuid)
                .execute(&mut *tx)
                .await?;
                "local"
            }
            _ => return Err(StoreError::NotFound),
        };
        sqlx::query("UPDATE sync_conflicts SET resolved_at = ?, resolution = ? WHERE id = ?")
            .bind(&now)
            .bind(resolution_name)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    // -------------------------------------------------------------- history

    pub async fn add_sync_history(&self, entry: &SyncHistoryEntry) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO sync_history (started_at, finished_at, kind, pushed, pulled, conflicts, \
             uploaded, downloaded, problems, error) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&entry.started_at)
        .bind(&entry.finished_at)
        .bind(&entry.kind)
        .bind(entry.pushed)
        .bind(entry.pulled)
        .bind(entry.conflicts)
        .bind(entry.uploaded)
        .bind(entry.downloaded)
        .bind(serde_json::to_string(&entry.problems)?)
        .bind(&entry.error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn sync_history(&self, limit: i64) -> Result<Vec<SyncHistoryEntry>, StoreError> {
        type Row = (
            i64,
            String,
            String,
            String,
            i64,
            i64,
            i64,
            i64,
            i64,
            String,
            Option<String>,
        );
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, started_at, finished_at, kind, pushed, pulled, conflicts, uploaded, \
             downloaded, problems, error FROM sync_history ORDER BY id DESC LIMIT ?",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(
                    id,
                    started_at,
                    finished_at,
                    kind,
                    pushed,
                    pulled,
                    conflicts,
                    uploaded,
                    downloaded,
                    problems,
                    error,
                )| {
                    SyncHistoryEntry {
                        id,
                        started_at,
                        finished_at,
                        kind,
                        pushed,
                        pulled,
                        conflicts,
                        uploaded,
                        downloaded,
                        problems: serde_json::from_str(&problems).unwrap_or_default(),
                        error,
                    }
                },
            )
            .collect())
    }

    /// Runs that this installation does not process: (uuid, executor).
    pub async fn foreign_executors(&self) -> Result<Vec<(String, String)>, StoreError> {
        let mine = self.executor_for(true);
        let mut out = Vec::new();
        for table in RUN_TABLES {
            let rows: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT uuid, executor FROM {table} WHERE deleted_at IS NULL AND executor IS NOT NULL"
            )))
            .fetch_all(&self.pool)
            .await?;
            out.extend(
                rows.into_iter()
                    .filter(|(_, e)| Some(e.as_str()) != mine.as_deref()),
            );
        }
        Ok(out)
    }
}

async fn read_link(conn: &mut SqliteConnection) -> Result<Option<SyncLink>, StoreError> {
    type Row = (
        String,
        String,
        Option<String>,
        String,
        Option<String>,
        String,
        i64,
        bool,
        bool,
        Option<String>,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT server_url, remote_project_uuid, cursor, linked_at, last_sync_at, mode, \
         interval_minutes, sync_pdfs, omit_ai_io, role FROM sync_link WHERE id = 1",
    )
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(
        |(
            server_url,
            project_uuid,
            cursor,
            linked_at,
            last_sync_at,
            mode,
            interval,
            pdfs,
            omit,
            role,
        )| {
            SyncLink {
                server_url,
                project_uuid,
                cursor,
                linked_at,
                last_sync_at,
                mode: SyncMode::parse(&mode),
                interval_minutes: interval,
                sync_pdfs: pdfs,
                omit_ai_io: omit,
                role,
            }
        },
    ))
}

/// How the record appears on the conflicts screen.
async fn record_label(
    conn: &mut SqliteConnection,
    entity: &str,
    uuid: &str,
) -> Result<String, StoreError> {
    let Some(e) = sync_entity(entity) else {
        return Ok(uuid.to_string());
    };
    let columns = data_columns(conn, e).await?;
    let pick = |names: &[&str]| -> Option<String> {
        names
            .iter()
            .find(|n| columns.iter().any(|c| c == *n))
            .map(|n| (*n).to_string())
    };
    let code = pick(&["custom_id", "code"]);
    let name = pick(&["name", "title", "description", "question"]);
    let parts: Vec<String> = [code, name].into_iter().flatten().collect();
    if parts.is_empty() {
        return Ok(uuid.to_string());
    }
    let expr = parts
        .iter()
        .map(|c| format!("COALESCE({c}, '')"))
        .collect::<Vec<_>>()
        .join(" || ' ' || ");
    let label: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT TRIM({expr}) FROM {} WHERE uuid = ?",
        e.table
    )))
    .bind(uuid)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(label
        .filter(|l| !l.is_empty())
        .map(|l| l.chars().take(120).collect())
        .unwrap_or_else(|| uuid.to_string()))
}

/// The server already has the same record with another uuid (`duplicate`): the references now point
/// to it and the local copy is removed (the pull or `/records` brings the server's).
async fn replace_uuid(
    conn: &mut SqliteConnection,
    entity: &SyncEntity,
    local: &str,
    existing: &str,
) -> Result<(), StoreError> {
    for other in ENTITIES {
        let fks: Vec<(String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT \"from\", \"table\" FROM pragma_foreign_key_list('{}')",
            other.table
        )))
        .fetch_all(&mut *conn)
        .await?;
        let mut columns: Vec<String> = fks
            .into_iter()
            .filter(|(_, t)| t == entity.table)
            .map(|(c, _)| c)
            .collect();
        // References without a foreign key (the screening of the marked criteria comes from two
        // tables).
        if other.table.starts_with("screening_")
            && matches!(entity.name, "initial_screening" | "final_screening")
        {
            columns.push("screening_uuid".into());
        }
        for column in columns {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {} SET {column} = ? WHERE {column} = ?",
                other.table
            )))
            .bind(existing)
            .bind(local)
            .execute(&mut *conn)
            .await?;
        }
    }
    delete_outbox_of(conn, entity.name, local).await?;
    // The local copy becomes a tombstone without adding to the outbox (it never existed on the
    // server).
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE {} SET deleted_at = ?, server_rev = NULL WHERE uuid = ?",
        entity.table
    )))
    .bind(time::now())
    .bind(local)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// "Restore": the record deleted on the server comes back as a new record, with the local values
/// and another uuid; the old one becomes a tombstone here too.
async fn restore_as_new(
    conn: &mut SqliteConnection,
    entity: &SyncEntity,
    uuid: &str,
) -> Result<(), StoreError> {
    let all: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT name FROM pragma_table_info('{}') ORDER BY cid",
        entity.table
    )))
    .fetch_all(&mut *conn)
    .await?;
    if entity.table == "project" {
        return Err(StoreError::Sync(
            "a project deleted on the server cannot be restored from here".into(),
        ));
    }
    let copy: Vec<&String> = all
        .iter()
        .filter(|c| !matches!(c.as_str(), "uuid" | "server_rev" | "deleted_at"))
        .collect();
    let list = copy
        .iter()
        .map(|c| c.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let now = time::now();
    delete_outbox_of(conn, entity.name, uuid).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE {} SET deleted_at = ? WHERE uuid = ?",
        entity.table
    )))
    .bind(&now)
    .bind(uuid)
    .execute(&mut *conn)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO {t} (uuid, {list}) SELECT ?, {list} FROM {t} WHERE uuid = ?",
        t = entity.table
    )))
    .bind(entity::new_uuid())
    .bind(uuid)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Applies a record from the server (pull, `/records`, conflict response). Fields with a pending
/// local change stay; the rest is written without adding to the outbox.
async fn apply_record(
    conn: &mut SqliteConnection,
    entity: &SyncEntity,
    record: &Value,
    outcome: &mut ApplyOutcome,
    files_to_remove: Option<&mut Vec<String>>,
) -> Result<(), StoreError> {
    let Some(uuid) = record["uuid"].as_str() else {
        return Ok(());
    };
    let rev = record["rev"].as_i64();
    let updated_at = record["updatedAt"].as_str().map(str::to_string);
    let updated_by = record["updatedBy"].as_str().map(str::to_string);
    let created_at = record["createdAt"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(time::now);
    let (pending, has_outbox) = pending_fields(conn, entity.name, uuid).await?;
    let local: Option<(Option<String>, Option<String>)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT deleted_at, {} FROM {} WHERE uuid = ?",
            if entity.table == "studies" {
                "pdf_sha256"
            } else {
                "NULL"
            },
            entity.table
        )))
        .bind(uuid)
        .fetch_optional(&mut *conn)
        .await?;
    let now = time::now();

    if record["deleted"].as_bool() == Some(true) {
        let Some((local_deleted, _)) = local else {
            return Ok(());
        };
        if local_deleted.is_none() && has_outbox {
            // Edited here and deleted there: conflict (unless one already exists).
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM sync_conflicts WHERE entity = ? AND entity_uuid = ? \
                 AND resolved_at IS NULL AND kind <> 'fields')",
            )
            .bind(entity.name)
            .bind(uuid)
            .fetch_one(&mut *conn)
            .await?;
            if !exists {
                sqlx::query(
                    "INSERT INTO sync_conflicts (entity, entity_uuid, field, local_value, \
                     remote_value, remote_updated_by, remote_updated_at, detected_at, kind, \
                     remote_rev) VALUES (?, ?, NULL, NULL, ?, ?, ?, ?, 'deletedRemotely', ?)",
                )
                .bind(entity.name)
                .bind(uuid)
                .bind(record.to_string())
                .bind(&updated_by)
                .bind(&updated_at)
                .bind(&now)
                .bind(rev)
                .execute(&mut *conn)
                .await?;
                outcome.conflicts += 1;
            }
            return Ok(());
        }
        if entity.table == "studies" {
            if let Some(files) = files_to_remove {
                let paths: Option<(Option<String>, Option<String>)> =
                    sqlx::query_as("SELECT pdf_path, md_path FROM studies WHERE uuid = ?")
                        .bind(uuid)
                        .fetch_optional(&mut *conn)
                        .await?;
                if let Some((pdf, md)) = paths {
                    files.extend(pdf);
                    files.extend(md);
                }
            }
            sqlx::query("UPDATE studies SET pdf_path = NULL, md_path = NULL WHERE uuid = ?")
                .bind(uuid)
                .execute(&mut *conn)
                .await?;
        }
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {} SET deleted_at = COALESCE(deleted_at, ?), server_rev = ?, updated_at = \
             COALESCE(?, updated_at), updated_by = COALESCE(?, updated_by) WHERE uuid = ?",
            entity.table
        )))
        .bind(record["deletedAt"].as_str().unwrap_or(&now))
        .bind(rev)
        .bind(&updated_at)
        .bind(&updated_by)
        .bind(uuid)
        .execute(&mut *conn)
        .await?;
        delete_outbox_of(conn, entity.name, uuid).await?;
        outcome.applied += 1;
        return Ok(());
    }

    let columns = data_columns(conn, entity).await?;
    let omitted: BTreeSet<&str> = record["omitted"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut values: Vec<(String, Value)> = Vec::new();
    if let Some(fields) = record["fields"].as_object() {
        for (field, value) in fields {
            if omitted.contains(field.as_str()) {
                continue;
            }
            let column = column_name(entity, field);
            if columns.iter().any(|c| c == column) {
                values.push((column.to_string(), value.clone()));
            }
        }
    }

    match local {
        None => {
            let mut cols: Vec<String> = values.iter().map(|(c, _)| c.clone()).collect();
            let mut extra: Vec<(String, Value)> = Vec::new();
            if entity.table == "project" {
                extra.push(("id".into(), json!(1)));
            }
            if entity.local_only.contains(&"number") {
                let n: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                    "SELECT MAX(number) FROM {}",
                    entity.table
                )))
                .fetch_one(&mut *conn)
                .await?;
                extra.push(("number".into(), json!(n.unwrap_or(0) + 1)));
            }
            cols.extend(extra.iter().map(|(c, _)| c.clone()));
            let placeholders = vec!["?"; cols.len()].join(", ");
            let sql = format!(
                "INSERT INTO {} (uuid, {}, created_at, updated_at, updated_by, server_rev) \
                 VALUES (?, {placeholders}, ?, ?, ?, ?)",
                entity.table,
                cols.join(", ")
            );
            let mut q = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(uuid);
            for (column, value) in values.iter().chain(extra.iter()) {
                q = bind_value(q, entity, column, value);
            }
            let result = q
                .bind(&created_at)
                .bind(updated_at.as_deref().unwrap_or(&created_at))
                .bind(&updated_by)
                .bind(rev)
                .execute(&mut *conn)
                .await;
            match result {
                Ok(_) => outcome.applied += 1,
                Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
                    outcome.problems.push(format!(
                        "{} {uuid}: an identical record with another uuid already exists here",
                        entity.name
                    ));
                }
                Err(err) => return Err(err.into()),
            }
        }
        Some((local_deleted, local_sha)) => {
            if local_deleted.is_some() && has_outbox {
                // Deleted here and changed there: the push handles it (editedRemotely conflict).
                return Ok(());
            }
            let mut sets = Vec::new();
            let mut binds: Vec<(String, Value)> = Vec::new();
            for (column, value) in &values {
                if pending.contains(column) {
                    continue;
                }
                sets.push(format!("{column} = ?"));
                binds.push((column.clone(), value.clone()));
            }
            if entity.table == "studies" {
                let remote_sha = values
                    .iter()
                    .find(|(c, _)| c == "pdf_sha256")
                    .map(|(_, v)| v.as_str().map(str::to_string));
                if let Some(remote_sha) = remote_sha {
                    if remote_sha != local_sha && !pending.contains("pdf_sha256") {
                        // Another PDF: the local one is removed and the new one is downloaded
                        // later.
                        if let Some(files) = files_to_remove {
                            let paths: Option<(Option<String>, Option<String>)> = sqlx::query_as(
                                "SELECT pdf_path, md_path FROM studies WHERE uuid = ?",
                            )
                            .bind(uuid)
                            .fetch_optional(&mut *conn)
                            .await?;
                            if let Some((pdf, md)) = paths {
                                files.extend(pdf);
                                files.extend(md);
                            }
                        }
                        sets.push("pdf_path = NULL".into());
                        sets.push("md_path = NULL".into());
                        sqlx::query("DELETE FROM markdown_failures WHERE study_uuid = ?")
                            .bind(uuid)
                            .execute(&mut *conn)
                            .await?;
                    }
                }
            }
            sets.push("deleted_at = NULL".into());
            sets.push("server_rev = ?".into());
            sets.push("updated_at = COALESCE(?, updated_at)".into());
            sets.push("updated_by = COALESCE(?, updated_by)".into());
            let sql = format!(
                "UPDATE {} SET {} WHERE uuid = ?",
                entity.table,
                sets.join(", ")
            );
            let mut q = sqlx::query(sqlx::AssertSqlSafe(sql));
            for (column, value) in &binds {
                q = bind_value(q, entity, column, value);
            }
            let result = q
                .bind(rev)
                .bind(&updated_at)
                .bind(&updated_by)
                .bind(uuid)
                .execute(&mut *conn)
                .await;
            match result {
                Ok(_) => outcome.applied += 1,
                Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
                    outcome.problems.push(format!(
                        "{} {uuid}: an identical record with another uuid already exists here",
                        entity.name
                    ));
                }
                Err(err) => return Err(err.into()),
            }
            // Open conflicts follow the server's current value.
            for (column, value) in &values {
                if pending.contains(column) {
                    sqlx::query(
                        "UPDATE sync_conflicts SET remote_value = ?, remote_rev = ?, \
                         remote_updated_by = ?, remote_updated_at = ? WHERE entity = ? \
                         AND entity_uuid = ? AND field = ? AND resolved_at IS NULL",
                    )
                    .bind(value.to_string())
                    .bind(rev)
                    .bind(&updated_by)
                    .bind(&updated_at)
                    .bind(entity.name)
                    .bind(uuid)
                    .bind(column)
                    .execute(&mut *conn)
                    .await?;
                }
            }
        }
    }
    Ok(())
}

/// Application of the pull on a connection of its own (foreign keys checked at the end).
pub struct PullSession {
    conn: SqliteConnection,
    root: PathBuf,
    files_to_remove: Vec<String>,
}

impl PullSession {
    /// Applies a page of records and stores the cursor, in one transaction.
    pub async fn apply(
        &mut self,
        records: &[Value],
        cursor: Option<&str>,
    ) -> Result<ApplyOutcome, StoreError> {
        let mut outcome = ApplyOutcome::default();
        let mut files = Vec::new();
        let mut tx = self.conn.begin_with("BEGIN IMMEDIATE").await?;
        for record in records {
            let name = record["entity"].as_str().unwrap_or_default();
            let Some(entity) = sync_entity(name) else {
                outcome
                    .problems
                    .push(format!("unknown entity in the pull: {name}"));
                continue;
            };
            apply_record(&mut tx, entity, record, &mut outcome, Some(&mut files)).await?;
        }
        if let Some(cursor) = cursor {
            sqlx::query("UPDATE sync_link SET cursor = ? WHERE id = 1")
                .bind(cursor)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        self.files_to_remove.extend(files);
        Ok(outcome)
    }

    /// Closes the session: checks the references and deletes the files of the replaced PDFs.
    /// Returns the tables with broken references (there should be none after the complete pull).
    pub async fn finish(mut self) -> Result<Vec<String>, StoreError> {
        let rows = sqlx::query("PRAGMA foreign_key_check")
            .fetch_all(&mut self.conn)
            .await?;
        let mut broken: Vec<String> = Vec::new();
        for row in rows {
            let table: String = sqlx::Row::try_get(&row, 0)?;
            if !broken.contains(&table) {
                broken.push(table);
            }
        }
        for rel in &self.files_to_remove {
            let path = self.root.join(rel);
            if let Err(e) = std::fs::remove_file(&path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(path = %path.display(), error = %e, "file not deleted");
                }
            }
        }
        self.conn.close().await?;
        Ok(broken)
    }
}
