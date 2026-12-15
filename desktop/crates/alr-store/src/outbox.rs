//! Record of the local changes for syncing (section 3.7.2 of the plan).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::SqliteConnection;

use crate::{time, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutboxOp {
    Insert,
    Update,
    Delete,
}

impl OutboxOp {
    fn as_str(self) -> &'static str {
        match self {
            OutboxOp::Insert => "insert",
            OutboxOp::Update => "update",
            OutboxOp::Delete => "delete",
        }
    }

    pub(crate) fn parse(s: &str) -> Result<Self, StoreError> {
        match s {
            "insert" => Ok(OutboxOp::Insert),
            "update" => Ok(OutboxOp::Update),
            "delete" => Ok(OutboxOp::Delete),
            other => Err(StoreError::Corrupt(format!("unknown operation: {other}"))),
        }
    }
}

/// A pending local change.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboxEntry {
    pub id: i64,
    pub entity: String,
    pub entity_uuid: String,
    pub op: OutboxOp,
    pub changed_fields: Map<String, Value>,
    pub base_rev: Option<i64>,
    pub reviewer_uuid: Option<String>,
    pub created_at: String,
}

/// Writes a change to `sync_outbox`, inside the transaction of whoever made the change.
pub(crate) async fn record(
    conn: &mut SqliteConnection,
    entity: &str,
    entity_uuid: &str,
    op: OutboxOp,
    changed_fields: &Map<String, Value>,
    base_rev: Option<i64>,
    reviewer_uuid: &str,
) -> Result<(), StoreError> {
    record_with_base(
        conn,
        entity,
        entity_uuid,
        op,
        changed_fields,
        None,
        base_rev,
        reviewer_uuid,
    )
    .await
}

/// Like `record`, with the value of each field before the change (`base_fields`, used in the push
/// of an `update` for the field-by-field merge on the server).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn record_with_base(
    conn: &mut SqliteConnection,
    entity: &str,
    entity_uuid: &str,
    op: OutboxOp,
    changed_fields: &Map<String, Value>,
    base_fields: Option<&Map<String, Value>>,
    base_rev: Option<i64>,
    reviewer_uuid: &str,
) -> Result<(), StoreError> {
    let base = base_fields.map(serde_json::to_string).transpose()?;
    sqlx::query(
        "INSERT INTO sync_outbox \
         (entity, entity_uuid, op, changed_fields, base_fields, base_rev, reviewer_uuid, \
         created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(entity)
    .bind(entity_uuid)
    .bind(op.as_str())
    .bind(serde_json::to_string(changed_fields)?)
    .bind(base)
    .bind(base_rev)
    .bind(reviewer_uuid)
    .bind(time::now())
    .execute(conn)
    .await?;
    Ok(())
}

/// id, entity, entity_uuid, op, changed_fields, base_rev, reviewer_uuid, created_at
type OutboxRow = (
    i64,
    String,
    String,
    String,
    String,
    Option<i64>,
    Option<String>,
    String,
);

pub(crate) async fn list(conn: &mut SqliteConnection) -> Result<Vec<OutboxEntry>, StoreError> {
    let rows: Vec<OutboxRow> = sqlx::query_as(
        "SELECT id, entity, entity_uuid, op, changed_fields, base_rev, reviewer_uuid, created_at \
             FROM sync_outbox ORDER BY id",
    )
    .fetch_all(conn)
    .await?;

    rows.into_iter()
        .map(
            |(id, entity, entity_uuid, op, fields, base_rev, reviewer_uuid, created_at)| {
                Ok(OutboxEntry {
                    id,
                    entity,
                    entity_uuid,
                    op: OutboxOp::parse(&op)?,
                    changed_fields: serde_json::from_str(&fields)?,
                    base_rev,
                    reviewer_uuid,
                    created_at,
                })
            },
        )
        .collect()
}
