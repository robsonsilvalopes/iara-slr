//! Background task queue (Phase 3): the `tasks` table and the state changes.
//!
//! The executor (`alr-jobs`) works with a [`TaskStore`], which only sees this table and can be
//! cloned freely. Each state change checks the previous state, so that a late result never
//! overwrites a cancellation.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqlitePool};

use crate::{time, ProjectStore, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskState {
    Pending,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl TaskState {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskState::Pending => "pending",
            TaskState::Running => "running",
            TaskState::Done => "done",
            TaskState::Failed => "failed",
            TaskState::Cancelled => "cancelled",
        }
    }

    fn parse(value: &str) -> Result<Self, StoreError> {
        Ok(match value {
            "pending" => TaskState::Pending,
            "running" => TaskState::Running,
            "done" => TaskState::Done,
            "failed" => TaskState::Failed,
            "cancelled" => TaskState::Cancelled,
            other => return Err(StoreError::Corrupt(format!("task state {other}"))),
        })
    }
}

/// A new task.
#[derive(Debug, Clone, PartialEq)]
pub struct NewTask {
    pub group_uuid: String,
    pub kind: String,
    pub provider: String,
    pub target: Option<String>,
    pub payload: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: i64,
    pub group_uuid: String,
    pub kind: String,
    pub provider: String,
    pub target: Option<String>,
    pub payload: Value,
    pub state: TaskState,
    /// Runs started (includes the current one).
    pub attempts: u32,
    pub not_before: Option<i64>,
    pub error: Option<String>,
    pub result: Option<Value>,
    pub created_at: String,
    pub updated_at: String,
}

/// How many tasks of a group are in each state.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskCounts {
    pub pending: u32,
    pub running: u32,
    pub done: u32,
    pub failed: u32,
    pub cancelled: u32,
}

impl TaskCounts {
    pub fn total(&self) -> u32 {
        self.pending + self.running + self.done + self.failed + self.cancelled
    }

    /// There is still something to run.
    pub fn active(&self) -> bool {
        self.pending + self.running > 0
    }
}

/// A group of tasks (a screening, an extraction...).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskGroup {
    pub group_uuid: String,
    pub kind: String,
    pub provider: String,
    pub counts: TaskCounts,
    /// Most recent error among the failed tasks.
    pub last_error: Option<String>,
}

/// Access to the `tasks` table of the open project. Cloning is cheap.
#[derive(Debug, Clone)]
pub struct TaskStore {
    pool: SqlitePool,
}

/// Now in milliseconds since 1970 (UTC).
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

const COLUMNS: &str = "id, group_uuid, kind, provider, target, payload, state, attempts, \
     not_before, error, result, created_at, updated_at";

fn json_of(text: Option<String>) -> Result<Option<Value>, StoreError> {
    text.map(|t| serde_json::from_str(&t))
        .transpose()
        .map_err(|e| StoreError::Corrupt(format!("task JSON: {e}")))
}

fn read_task(row: &SqliteRow) -> Result<Task, StoreError> {
    let attempts: i64 = row.try_get("attempts")?;
    Ok(Task {
        id: row.try_get("id")?,
        group_uuid: row.try_get("group_uuid")?,
        kind: row.try_get("kind")?,
        provider: row.try_get("provider")?,
        target: row.try_get("target")?,
        payload: json_of(row.try_get("payload")?)?.unwrap_or(Value::Null),
        state: TaskState::parse(row.try_get::<&str, _>("state")?)?,
        attempts: attempts.max(0) as u32,
        not_before: row.try_get("not_before")?,
        error: row.try_get("error")?,
        result: json_of(row.try_get("result")?)?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

impl ProjectStore {
    /// This project's task queue.
    pub fn tasks(&self) -> TaskStore {
        TaskStore {
            pool: self.pool.clone(),
        }
    }
}

impl TaskStore {
    /// Puts the tasks in the queue. A task with the same group and target as an existing one is
    /// ignored. Returns how many were queued.
    pub async fn enqueue(&self, tasks: &[NewTask]) -> Result<u64, StoreError> {
        let now = time::now();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let mut added = 0;
        for task in tasks {
            added += sqlx::query(
                "INSERT OR IGNORE INTO tasks \
                 (group_uuid, kind, provider, target, payload, state, created_at, updated_at) \
                 VALUES (?, ?, ?, ?, ?, 'pending', ?, ?)",
            )
            .bind(&task.group_uuid)
            .bind(&task.kind)
            .bind(&task.provider)
            .bind(&task.target)
            .bind(task.payload.to_string())
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
        tx.commit().await?;
        Ok(added)
    }

    /// Puts tasks in the queue again: those that already finished (done, failed, or canceled)
    /// become pending again with the new payload; the pending or running ones stay as they are.
    /// Returns how many were added or came back.
    pub async fn requeue(&self, tasks: &[NewTask]) -> Result<u64, StoreError> {
        let now = time::now();
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let mut added = 0;
        for task in tasks {
            added += sqlx::query(
                "INSERT INTO tasks                  (group_uuid, kind, provider, target, payload, state, created_at, updated_at)                  VALUES (?, ?, ?, ?, ?, 'pending', ?, ?)                  ON CONFLICT (group_uuid, target) DO UPDATE SET state = 'pending',                  attempts = 0, not_before = NULL, error = NULL, result = NULL,                  kind = excluded.kind, provider = excluded.provider, payload = excluded.payload,                  updated_at = excluded.updated_at                  WHERE state IN ('done', 'failed', 'cancelled')",
            )
            .bind(&task.group_uuid)
            .bind(&task.kind)
            .bind(&task.provider)
            .bind(&task.target)
            .bind(task.payload.to_string())
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
        tx.commit().await?;
        Ok(added)
    }

    /// Interrupted tasks (app closed midway): they go back to the queue, without counting the
    /// attempt.
    pub async fn reset_interrupted(&self) -> Result<u64, StoreError> {
        Ok(sqlx::query(
            "UPDATE tasks SET state = 'pending', attempts = max(attempts - 1, 0), updated_at = ? \
             WHERE state = 'running'",
        )
        .bind(time::now())
        .execute(&self.pool)
        .await?
        .rows_affected())
    }

    /// Takes the provider's next task that can already run and marks it as `running`.
    pub async fn claim(&self, provider: &str) -> Result<Option<Task>, StoreError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE tasks SET state = 'running', attempts = attempts + 1, updated_at = ? \
             WHERE id = (SELECT id FROM tasks WHERE provider = ? AND state = 'pending' \
                 AND (not_before IS NULL OR not_before <= ?) ORDER BY id LIMIT 1) \
             RETURNING {COLUMNS}"
        )))
        .bind(time::now())
        .bind(provider)
        .bind(now_ms())
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(read_task).transpose()
    }

    /// When the provider's next postponed task can run (ms since 1970).
    pub async fn next_not_before(&self, provider: &str) -> Result<Option<i64>, StoreError> {
        Ok(sqlx::query_scalar(
            "SELECT min(not_before) FROM tasks WHERE provider = ? AND state = 'pending' \
             AND not_before > ?",
        )
        .bind(provider)
        .bind(now_ms())
        .fetch_one(&self.pool)
        .await?)
    }

    async fn finish_running(
        &self,
        id: i64,
        state: TaskState,
        error: Option<&str>,
        result: Option<&Value>,
        not_before: Option<i64>,
        attempts_delta: i64,
    ) -> Result<bool, StoreError> {
        Ok(sqlx::query(
            "UPDATE tasks SET state = ?, error = ?, result = coalesce(?, result), not_before = ?, \
             attempts = max(attempts + ?, 0), updated_at = ? WHERE id = ? AND state = 'running'",
        )
        .bind(state.as_str())
        .bind(error)
        .bind(result.map(Value::to_string))
        .bind(not_before)
        .bind(attempts_delta)
        .bind(time::now())
        .bind(id)
        .execute(&self.pool)
        .await?
        .rows_affected()
            > 0)
    }

    /// Finished well. Returns `false` if the task was no longer running (it was canceled).
    pub async fn complete(&self, id: i64, result: &Value) -> Result<bool, StoreError> {
        self.finish_running(id, TaskState::Done, None, Some(result), None, 0)
            .await
    }

    /// Temporary failure: goes back to the queue, to run from `not_before` on.
    pub async fn retry_later(
        &self,
        id: i64,
        not_before: i64,
        error: &str,
    ) -> Result<bool, StoreError> {
        self.finish_running(
            id,
            TaskState::Pending,
            Some(error),
            None,
            Some(not_before),
            0,
        )
        .await
    }

    /// Permanent failure.
    pub async fn fail(&self, id: i64, error: &str) -> Result<bool, StoreError> {
        self.finish_running(id, TaskState::Failed, Some(error), None, None, 0)
            .await
    }

    /// Interrupted because the executor stopped (project closed): goes back to the queue without
    /// counting the attempt.
    pub async fn release(&self, id: i64) -> Result<bool, StoreError> {
        self.finish_running(id, TaskState::Pending, None, None, None, -1)
            .await
    }

    /// Interrupted by a cancellation.
    pub async fn mark_cancelled(&self, id: i64) -> Result<bool, StoreError> {
        self.finish_running(id, TaskState::Cancelled, None, None, None, 0)
            .await
    }

    /// Cancels the group's tasks that have not started yet. The running ones are interrupted by the
    /// executor.
    pub async fn cancel_pending(&self, group_uuid: &str) -> Result<u64, StoreError> {
        Ok(sqlx::query(
            "UPDATE tasks SET state = 'cancelled', updated_at = ? \
             WHERE group_uuid = ? AND state = 'pending'",
        )
        .bind(time::now())
        .bind(group_uuid)
        .execute(&self.pool)
        .await?
        .rows_affected())
    }

    /// Puts the group's failed or canceled tasks back in the queue ("reprocess only pending", as on
    /// the web).
    pub async fn retry_group(&self, group_uuid: &str) -> Result<u64, StoreError> {
        Ok(sqlx::query(
            "UPDATE tasks SET state = 'pending', attempts = 0, error = NULL, not_before = NULL, \
             updated_at = ? WHERE group_uuid = ? AND state IN ('failed', 'cancelled')",
        )
        .bind(time::now())
        .bind(group_uuid)
        .execute(&self.pool)
        .await?
        .rows_affected())
    }

    /// Deletes the whole group (the screening was deleted). Does not touch the running ones: cancel
    /// first.
    pub async fn delete_group(&self, group_uuid: &str) -> Result<u64, StoreError> {
        Ok(
            sqlx::query("DELETE FROM tasks WHERE group_uuid = ? AND state <> 'running'")
                .bind(group_uuid)
                .execute(&self.pool)
                .await?
                .rows_affected(),
        )
    }

    pub async fn task(&self, id: i64) -> Result<Task, StoreError> {
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM tasks WHERE id = ?"
        )))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(StoreError::NotFound)?;
        read_task(&row)
    }

    /// The group's tasks, in queue order.
    pub async fn group_tasks(&self, group_uuid: &str) -> Result<Vec<Task>, StoreError> {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {COLUMNS} FROM tasks WHERE group_uuid = ? ORDER BY id"
        )))
        .bind(group_uuid)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(read_task).collect()
    }

    /// The groups with their counts, from the most recent to the oldest.
    pub async fn groups(&self) -> Result<Vec<TaskGroup>, StoreError> {
        let rows = sqlx::query(
            "SELECT group_uuid, min(kind) AS kind, min(provider) AS provider, \
                 sum(state = 'pending') AS pending, sum(state = 'running') AS running, \
                 sum(state = 'done') AS done, sum(state = 'failed') AS failed, \
                 sum(state = 'cancelled') AS cancelled, \
                 (SELECT error FROM tasks e WHERE e.group_uuid = t.group_uuid \
                     AND e.state = 'failed' ORDER BY e.updated_at DESC LIMIT 1) AS last_error \
             FROM tasks t GROUP BY group_uuid ORDER BY max(id) DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                let n = |col: &str| -> Result<u32, StoreError> {
                    Ok(row.try_get::<i64, _>(col)?.max(0) as u32)
                };
                Ok(TaskGroup {
                    group_uuid: row.try_get("group_uuid")?,
                    kind: row.try_get("kind")?,
                    provider: row.try_get("provider")?,
                    counts: TaskCounts {
                        pending: n("pending")?,
                        running: n("running")?,
                        done: n("done")?,
                        failed: n("failed")?,
                        cancelled: n("cancelled")?,
                    },
                    last_error: row.try_get("last_error")?,
                })
            })
            .collect()
    }

    pub async fn group(&self, group_uuid: &str) -> Result<Option<TaskGroup>, StoreError> {
        Ok(self
            .groups()
            .await?
            .into_iter()
            .find(|g| g.group_uuid == group_uuid))
    }
}
