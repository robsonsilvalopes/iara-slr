//! Abrir, criar e alterar um projeto.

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

/// Formato da pasta, gravado em `schema_info`. Muda só se a estrutura de pastas mudar;
/// mudanças no banco usam migrations.
pub const FORMAT: &str = "alrproj-1";

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Quem está fazendo as alterações: o revisor local (perfil das Configurações).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub uuid: String,
    pub name: String,
    pub initials: Option<String>,
}

/// Projeto aberto. Segura a trava da pasta enquanto existir.
#[derive(Debug)]
pub struct ProjectStore {
    root: PathBuf,
    pub(crate) pool: SqlitePool,
    pub(crate) actor: Actor,
    _lock: FolderLock,
}

const PROJECT_COLUMNS: &str = "uuid, name, description, objective, research_time_interval, area, \
     type_of_publication, quality_assessment, sample_calibration, created_at, updated_at, server_rev";

impl ProjectStore {
    /// Cria `<parent>/<nome>.alrproj` com um projeto novo.
    pub async fn create(parent: &Path, name: &str, actor: Actor) -> Result<Self, StoreError> {
        let name = validate_name(name)?;
        let root = parent.join(folder::folder_name_for(&name)?);
        folder::create_layout(&root)?;

        let result = Self::create_in(&root, &name, actor).await;
        if result.is_err() {
            // Não deixa uma pasta pela metade para trás.
            if let Err(e) = std::fs::remove_dir_all(&root) {
                tracing::warn!(path = %root.display(), error = %e, "não foi possível remover a pasta incompleta");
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
            _lock: lock,
        };

        let mut tx = store.pool.begin().await?;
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

        tracing::info!(path = %root.display(), "projeto criado");
        Ok(store)
    }

    /// Abre uma pasta `.alrproj` existente, aplicando migrations pendentes.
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
            _lock: lock,
        };
        let mut tx = store.pool.begin().await?;
        upsert_reviewer(&mut tx, &store.actor).await?;
        tx.commit().await?;

        tracing::info!(path = %root.display(), "projeto aberto");
        Ok(store)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    /// Fecha o banco (checkpoint do WAL) e solta a trava.
    pub async fn close(self) {
        self.pool.close().await;
        tracing::info!(path = %self.root.display(), "projeto fechado");
    }

    pub async fn info(&self) -> Result<ProjectInfo, StoreError> {
        let mut conn = self.pool.acquire().await?;
        read_info(&mut conn).await
    }

    /// Altera as informações gerais. Só os campos que mudaram vão para a `sync_outbox`.
    pub async fn update_info(&self, update: ProjectInfoUpdate) -> Result<ProjectInfo, StoreError> {
        let u = update.normalized()?;
        let mut tx = self.pool.begin().await?;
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

    /// Alterações locais ainda não enviadas a um servidor.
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

fn options(root: &Path, create: bool) -> Result<SqliteConnectOptions, StoreError> {
    let db = folder::db_path(root);
    // O caminho entra como `filename`, não em URL, para aceitar acentos e espaços.
    Ok(SqliteConnectOptions::from_str("sqlite:")?
        .filename(&db)
        .create_if_missing(create)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5)))
}

/// Aplica as migrations pendentes numa conexão própria com as chaves estrangeiras desligadas:
/// recriar uma tabela (para mudar um CHECK) exige isso, e o PRAGMA não vale dentro da transação
/// em que o sqlx roda cada migration. No fim, nenhuma referência pode ter ficado quebrada.
async fn migrate(root: &Path, create: bool) -> Result<(), StoreError> {
    // Um pool de uma conexão só (o `Migrator` sobre uma conexão solta não gera um futuro `Send`).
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
                "referências quebradas em {table} depois de atualizar o banco"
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
            outbox::record(
                conn,
                "reviewer",
                &actor.uuid,
                OutboxOp::Update,
                &fields,
                server_rev,
                &actor.uuid,
            )
            .await
        }
        Some(_) => Ok(()),
    }
}

pub(crate) async fn read_info(conn: &mut SqliteConnection) -> Result<ProjectInfo, StoreError> {
    let row = sqlx::query(&format!(
        "SELECT {PROJECT_COLUMNS} FROM project WHERE id = 1 AND deleted_at IS NULL"
    ))
    .fetch_optional(conn)
    .await?
    .ok_or_else(|| StoreError::Corrupt("a linha do projeto não existe".into()))?;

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
