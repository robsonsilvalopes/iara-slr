//! Opening, creating, and changing a project.

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use alr_domain::{project::validate_name, ProjectInfo, ProjectInfoUpdate};
use serde_json::{json, Map, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqliteConnection, SqlitePool};

use crate::entity::{self, Fields};
use crate::folder::{self, FolderLock};
use crate::outbox::{self, OutboxEntry, OutboxOp};
use crate::{time, StoreError};

/// Folder format, recorded in `schema_info`. Changes only if the folder structure changes; database
/// changes use migrations.
pub const FORMAT: &str = "alrproj-1";

/// Tables of the runs (those that have an `executor`).
pub(crate) const RUN_TABLES: [&str; 4] = [
    "initial_screenings",
    "final_screenings",
    "extractions",
    "quality_assessments",
];

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Who is making the changes: the local reviewer (profile in the Settings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub uuid: String,
    pub name: String,
    pub initials: Option<String>,
}

/// Open project. Holds the folder lock while it exists (or while there is a copy from `shared()`,
/// used by the background sync).
#[derive(Debug)]
pub struct ProjectStore {
    root: PathBuf,
    pub(crate) pool: SqlitePool,
    pub(crate) actor: Actor,
    /// Uuid of this installation of the app (`ALR-Client-Id`): executor of the AI runs created here
    /// (`client:<uuid>`).
    pub(crate) installation: Option<String>,
    _lock: std::sync::Arc<FolderLock>,
}

const PROJECT_COLUMNS: &str = "uuid, name, description, objective, research_time_interval, area, \
     type_of_publication, quality_assessment, sample_calibration, created_at, updated_at, server_rev";

impl ProjectStore {
    /// Creates `<parent>/<name>.alrproj` with a new project.
    pub async fn create(parent: &Path, name: &str, actor: Actor) -> Result<Self, StoreError> {
        let name = validate_name(name)?;
        let root = parent.join(folder::folder_name_for(&name)?);
        folder::create_layout(&root)?;

        let result = Self::create_in(&root, &name, actor).await;
        if result.is_err() {
            // Does not leave a half-made folder behind.
            if let Err(e) = std::fs::remove_dir_all(&root) {
                tracing::warn!(path = %root.display(), error = %e, "could not remove the incomplete folder");
            }
        }
        result
    }

    async fn create_in(root: &Path, name: &str, actor: Actor) -> Result<Self, StoreError> {
        let lock = FolderLock::acquire(root)?;
        migrate(root, true).await?;
        let pool = connect(root, false).await?;

        let store = Self {
            root: root.to_path_buf(),
            pool,
            actor,
            installation: None,
            _lock: std::sync::Arc::new(lock),
        };

        let mut tx = store.pool.begin_with("BEGIN IMMEDIATE").await?;
        let now = time::now();
        sqlx::query(
            "INSERT INTO schema_info (key, value) VALUES ('format', ?), ('created_with', ?)",
        )
        .bind(FORMAT)
        .bind(env!("CARGO_PKG_VERSION"))
        .execute(&mut *tx)
        .await?;
        upsert_reviewer(&mut tx, &store.actor).await?;

        let uuid = entity::new_uuid();
        sqlx::query(
            "INSERT INTO project (id, uuid, name, created_at, updated_at, updated_by) \
             VALUES (1, ?, ?, ?, ?, ?)",
        )
        .bind(&uuid)
        .bind(name)
        .bind(&now)
        .bind(&now)
        .bind(&store.actor.uuid)
        .execute(&mut *tx)
        .await?;

        let fields = object(json!({
            "name": name,
            "quality_assessment": false,
            "sample_calibration": false,
        }));
        outbox::record(
            &mut tx,
            "project",
            &uuid,
            OutboxOp::Insert,
            &fields,
            None,
            &store.actor.uuid,
        )
        .await?;
        tx.commit().await?;

        tracing::info!(path = %root.display(), "project created");
        Ok(store)
    }

    /// Creates the folder of a project that will be downloaded from the server: the database has no
    /// project row until the first pull brings it. If the pull fails, the caller deletes the
    /// folder.
    pub async fn create_clone(parent: &Path, name: &str, actor: Actor) -> Result<Self, StoreError> {
        let name = validate_name(name)?;
        let root = parent.join(folder::folder_name_for(&name)?);
        folder::create_layout(&root)?;
        let result = async {
            let lock = FolderLock::acquire(&root)?;
            migrate(&root, true).await?;
            let pool = connect(&root, false).await?;
            let store = Self {
                root: root.clone(),
                pool,
                actor,
                installation: None,
                _lock: std::sync::Arc::new(lock),
            };
            let mut tx = store.pool.begin_with("BEGIN IMMEDIATE").await?;
            sqlx::query(
                "INSERT INTO schema_info (key, value) VALUES ('format', ?), ('created_with', ?)",
            )
            .bind(FORMAT)
            .bind(env!("CARGO_PKG_VERSION"))
            .execute(&mut *tx)
            .await?;
            upsert_reviewer(&mut tx, &store.actor).await?;
            tx.commit().await?;
            Ok::<_, StoreError>(store)
        }
        .await;
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&root);
        }
        result
    }

    /// Deletes the folder of a clone that did not finish.
    pub async fn discard(self) {
        let root = self.root.clone();
        self.close().await;
        if let Err(e) = std::fs::remove_dir_all(&root) {
            tracing::warn!(path = %root.display(), error = %e, "clone folder not deleted");
        }
    }

    /// Opens an existing `.alrproj` folder, applying pending migrations.
    pub async fn open(root: &Path, actor: Actor) -> Result<Self, StoreError> {
        if !folder::is_project_folder(root) {
            return Err(StoreError::NotAProject(root.to_path_buf()));
        }
        let lock = FolderLock::acquire(root)?;
        let pool = connect(root, false).await?;

        let format: Option<String> =
            sqlx::query_scalar("SELECT value FROM schema_info WHERE key = 'format'")
                .fetch_optional(&pool)
                .await
                .map_err(|_| StoreError::NotAProject(root.to_path_buf()))?;
        if format.as_deref() != Some(FORMAT) {
            return Err(StoreError::NotAProject(root.to_path_buf()));
        }

        migrate(root, false).await?;
        folder::ensure_subfolders(root)?;

        let store = Self {
            root: root.to_path_buf(),
            pool,
            actor,
            installation: None,
            _lock: std::sync::Arc::new(lock),
        };
        let mut tx = store.pool.begin_with("BEGIN IMMEDIATE").await?;
        upsert_reviewer(&mut tx, &store.actor).await?;
        tx.commit().await?;
        store.hash_missing_pdfs().await?;

        tracing::info!(path = %root.display(), "project opened");
        Ok(store)
    }

    /// Provides the uuid of this installation. AI runs created without a link to a server, and
    /// still without an executor, become this installation's.
    pub async fn set_installation(&mut self, installation: &str) -> Result<(), StoreError> {
        self.installation = Some(installation.to_string());
        let linked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sync_link)")
            .fetch_one(&self.pool)
            .await?;
        if linked {
            return Ok(());
        }
        let executor = format!("client:{installation}");
        for table in RUN_TABLES {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE {table} SET executor = ? WHERE executor IS NULL AND kind <> 'human'"
            )))
            .bind(&executor)
            .execute(&self.pool)
            .await?;
        }
        Ok(())
    }

    /// Another reference to the same open project (same database and same lock), for long jobs that
    /// cannot hold the window's project, such as the sync.
    pub fn shared(&self) -> ProjectStore {
        ProjectStore {
            root: self.root.clone(),
            pool: self.pool.clone(),
            actor: self.actor.clone(),
            installation: self.installation.clone(),
            _lock: self._lock.clone(),
        }
    }

    pub fn installation(&self) -> Option<&str> {
        self.installation.as_deref()
    }

    /// Executor of a new run: this installation for AI runs.
    pub(crate) fn executor_for(&self, ai: bool) -> Option<String> {
        match (&self.installation, ai) {
            (Some(id), true) => Some(format!("client:{id}")),
            _ => None,
        }
    }

    /// Only the executor processes an AI run (section 2 of the contract).
    pub(crate) async fn ensure_executor(
        &self,
        conn: &mut SqliteConnection,
        table: &str,
        uuid: &str,
    ) -> Result<(), StoreError> {
        let executor: Option<Option<String>> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT executor FROM {table} WHERE uuid = ? AND deleted_at IS NULL"
        )))
        .bind(uuid)
        .fetch_optional(&mut *conn)
        .await?;
        let executor = executor.ok_or(StoreError::NotFound)?;
        match executor {
            None => Ok(()),
            Some(e) if Some(e.as_str()) == self.executor_for(true).as_deref() => Ok(()),
            Some(e) if e == "server" => Err(StoreError::NotExecutor(
                "this run is processed by the web version's queue".into(),
            )),
            Some(_) => Err(StoreError::NotExecutor(
                "this run is processed on the computer of the person responsible for it".into(),
            )),
        }
    }

    /// Computes the hash of the PDFs that do not have one yet (projects from before Phase 8). Does
    /// not add to the outbox: the hash only travels when the project is linked, together with the
    /// whole study.
    async fn hash_missing_pdfs(&self) -> Result<(), StoreError> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT uuid, pdf_path FROM studies WHERE pdf_path IS NOT NULL AND pdf_sha256 IS NULL",
        )
        .fetch_all(&self.pool)
        .await?;
        for (uuid, rel) in rows {
            match crate::files::hash_file(&self.root.join(&rel)) {
                Ok((hash, size)) => {
                    sqlx::query("UPDATE studies SET pdf_sha256 = ?, pdf_size = ? WHERE uuid = ?")
                        .bind(hash)
                        .bind(i64::try_from(size).unwrap_or(i64::MAX))
                        .bind(&uuid)
                        .execute(&self.pool)
                        .await?;
                }
                Err(e) => tracing::warn!(study = %uuid, error = %e, "PDF without a hash"),
            }
        }
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    /// Closes the database (WAL checkpoint) and releases the lock.
    pub async fn close(self) {
        self.pool.close().await;
        tracing::info!(path = %self.root.display(), "project closed");
    }

    pub async fn info(&self) -> Result<ProjectInfo, StoreError> {
        let mut conn = self.pool.acquire().await?;
        read_info(&mut conn).await
    }

    /// Changes the general information. Only the fields that changed go to `sync_outbox`.
    pub async fn update_info(&self, update: ProjectInfoUpdate) -> Result<ProjectInfo, StoreError> {
        let u = update.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let uuid = read_info(&mut tx).await?.uuid;
        let fields: Fields = vec![
            ("name", json!(u.name)),
            ("description", json!(u.description)),
            ("objective", json!(u.objective)),
            ("research_time_interval", json!(u.research_time_interval)),
            ("area", json!(u.area)),
            ("type_of_publication", json!(u.type_of_publication)),
            ("quality_assessment", json!(u.quality_assessment)),
            ("sample_calibration", json!(u.sample_calibration)),
        ];
        entity::update(&mut tx, entity::PROJECT, &uuid, &fields, &self.actor.uuid).await?;
        let info = read_info(&mut tx).await?;
        tx.commit().await?;
        Ok(info)
    }

    /// Local changes not yet sent to a server.
    pub async fn pending_changes(&self) -> Result<i64, StoreError> {
        Ok(sqlx::query_scalar("SELECT COUNT(*) FROM sync_outbox")
            .fetch_one(&self.pool)
            .await?)
    }

    pub async fn outbox(&self) -> Result<Vec<OutboxEntry>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        outbox::list(&mut conn).await
    }
}

pub(crate) fn options(root: &Path, create: bool) -> Result<SqliteConnectOptions, StoreError> {
    let db = folder::db_path(root);
    // The path goes in as a `filename`, not in a URL, to accept accents and spaces.
    Ok(SqliteConnectOptions::from_str("sqlite:")?
        .filename(&db)
        .create_if_missing(create)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5)))
}

/// Applies the pending migrations on a connection of its own with foreign keys off: recreating a
/// table (to change a CHECK) requires it, and the PRAGMA has no effect inside the transaction in
/// which sqlx runs each migration. In the end, no reference may have been broken.
async fn migrate(root: &Path, create: bool) -> Result<(), StoreError> {
    // A pool with a single connection (the `Migrator` over a loose connection does not produce a
    // `Send` future).
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options(root, create)?.foreign_keys(false))
        .await?;
    let result = async {
        MIGRATOR.run(&pool).await?;
        let broken = sqlx::query("PRAGMA foreign_key_check")
            .fetch_optional(&pool)
            .await?;
        let broken: Option<String> = broken.map(|r| r.try_get(0)).transpose()?;
        match broken {
            Some(table) => Err(StoreError::Corrupt(format!(
                "broken references in {table} after updating the database"
            ))),
            None => Ok(()),
        }
    }
    .await;
    pool.close().await;
    result
}

async fn connect(root: &Path, create: bool) -> Result<SqlitePool, StoreError> {
    Ok(SqlitePoolOptions::new()
        .max_connections(4)
        .connect_with(options(root, create)?)
        .await?)
}

pub(crate) async fn upsert_reviewer(
    conn: &mut SqliteConnection,
    actor: &Actor,
) -> Result<(), StoreError> {
    let existing: Option<(String, Option<String>, Option<i64>)> =
        sqlx::query_as("SELECT name, initials, server_rev FROM reviewers WHERE uuid = ?")
            .bind(&actor.uuid)
            .fetch_optional(&mut *conn)
            .await?;
    let now = time::now();

    match existing {
        None => {
            sqlx::query(
                "INSERT INTO reviewers (uuid, name, initials, created_at, updated_at, updated_by) \
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(&actor.uuid)
            .bind(&actor.name)
            .bind(&actor.initials)
            .bind(&now)
            .bind(&now)
            .bind(&actor.uuid)
            .execute(&mut *conn)
            .await?;
            let fields = object(json!({ "name": actor.name, "initials": actor.initials }));
            outbox::record(
                conn,
                "reviewer",
                &actor.uuid,
                OutboxOp::Insert,
                &fields,
                None,
                &actor.uuid,
            )
            .await
        }
        Some((name, initials, server_rev)) if name != actor.name || initials != actor.initials => {
            let base = object(json!({ "name": name, "initials": initials }));
            sqlx::query(
                "UPDATE reviewers SET name = ?, initials = ?, updated_at = ?, updated_by = ? \
                 WHERE uuid = ?",
            )
            .bind(&actor.name)
            .bind(&actor.initials)
            .bind(&now)
            .bind(&actor.uuid)
            .bind(&actor.uuid)
            .execute(&mut *conn)
            .await?;
            let fields = object(json!({ "name": actor.name, "initials": actor.initials }));
            outbox::record_with_base(
                conn,
                "reviewer",
                &actor.uuid,
                OutboxOp::Update,
                &fields,
                Some(&base),
                server_rev,
                &actor.uuid,
            )
            .await
        }
        Some(_) => Ok(()),
    }
}

pub(crate) async fn read_info(conn: &mut SqliteConnection) -> Result<ProjectInfo, StoreError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {PROJECT_COLUMNS} FROM project WHERE id = 1 AND deleted_at IS NULL"
    )))
    .fetch_optional(conn)
    .await?
    .ok_or_else(|| StoreError::Corrupt("the project row does not exist".into()))?;

    Ok(ProjectInfo {
        uuid: row.try_get("uuid")?,
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        objective: row.try_get("objective")?,
        research_time_interval: row.try_get("research_time_interval")?,
        area: row.try_get("area")?,
        type_of_publication: row.try_get("type_of_publication")?,
        quality_assessment: row.try_get("quality_assessment")?,
        sample_calibration: row.try_get("sample_calibration")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

pub(crate) fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}
