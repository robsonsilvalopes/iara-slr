//! Texto dos PDFs em Markdown (Fase 2c): o que falta converter, onde gravar e as falhas.
//!
//! `studies.md_path` é gravado sem passar pelo registro de alterações (como na web, que não
//! mexe no `updated_at`): o Markdown sai do PDF e é refeito em cada computador.

use std::path::Path;

use alr_domain::studies::Study;
use serde::Serialize;

use crate::studies::remove_file;
use crate::{time, ProjectStore, StoreError};

/// Um PDF esperando conversão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownJob {
    pub uuid: String,
    pub custom_id: String,
    /// Caminho do PDF, relativo à pasta do projeto.
    pub pdf_path: String,
}

/// Por que um PDF não virou Markdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownFailure {
    /// Sem camada de texto (escaneado).
    NoText,
    Encrypted,
    Unreadable,
    /// O arquivo sumiu da pasta do projeto.
    Missing,
}

impl MarkdownFailure {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoText => "noText",
            Self::Encrypted => "encrypted",
            Self::Unreadable => "unreadable",
            Self::Missing => "missing",
        }
    }
}

/// Situação do texto dos PDFs do projeto.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkdownCounts {
    /// PDFs ainda sem Markdown e sem falha registrada.
    pub pending: u32,
    pub done: u32,
    pub failed: u32,
}

const PENDING_WHERE: &str = "s.deleted_at IS NULL AND s.pdf_path IS NOT NULL \
     AND s.md_path IS NULL AND mf.study_uuid IS NULL";
const FROM: &str = "studies s LEFT JOIN markdown_failures mf \
     ON mf.study_uuid = s.uuid AND mf.pdf_path = s.pdf_path";

/// `pdfs/abc.pdf` → `markdown/abc.md` (o mesmo nome do PDF, como o `pathFor` da web).
fn markdown_path_for(pdf_path: &str) -> String {
    let stem = Path::new(pdf_path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("markdown/{stem}.md")
}

impl ProjectStore {
    /// O próximo PDF a converter, na ordem de cadastro.
    pub async fn next_markdown_job(&self) -> Result<Option<MarkdownJob>, StoreError> {
        let row: Option<(String, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT s.uuid, s.custom_id, s.pdf_path FROM {FROM} WHERE {PENDING_WHERE} \
             ORDER BY s.rowid LIMIT 1"
        )))
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(uuid, custom_id, pdf_path)| MarkdownJob {
            uuid,
            custom_id,
            pdf_path,
        }))
    }

    pub async fn markdown_counts(&self) -> Result<MarkdownCounts, StoreError> {
        let (pending, done, failed): (i64, i64, i64) =
            sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT \
                 COALESCE(SUM(s.md_path IS NULL AND mf.study_uuid IS NULL), 0), \
                 COALESCE(SUM(s.md_path IS NOT NULL), 0), \
                 COALESCE(SUM(s.md_path IS NULL AND mf.study_uuid IS NOT NULL), 0) \
             FROM {FROM} WHERE s.deleted_at IS NULL AND s.pdf_path IS NOT NULL"
            )))
            .fetch_one(&self.pool)
            .await?;
        let n = |v: i64| u32::try_from(v).unwrap_or(u32::MAX);
        Ok(MarkdownCounts {
            pending: n(pending),
            done: n(done),
            failed: n(failed),
        })
    }

    /// Grava o Markdown do PDF do trabalho. Devolve `false` (e não grava nada) se, enquanto a
    /// conversão rodava, o PDF foi trocado ou removido, ou o estudo foi excluído.
    pub async fn save_markdown(
        &self,
        job: &MarkdownJob,
        markdown: &str,
    ) -> Result<bool, StoreError> {
        let rel = markdown_path_for(&job.pdf_path);
        let path = self.root().join(&rel);
        let temp = path.with_extension("md.tmp");
        std::fs::write(&temp, markdown)?;
        std::fs::rename(&temp, &path)?;

        let saved = sqlx::query(
            "UPDATE studies SET md_path = ? \
             WHERE uuid = ? AND pdf_path = ? AND deleted_at IS NULL",
        )
        .bind(&rel)
        .bind(&job.uuid)
        .bind(&job.pdf_path)
        .execute(&self.pool)
        .await?
        .rows_affected()
            > 0;
        if saved {
            sqlx::query("DELETE FROM markdown_failures WHERE study_uuid = ?")
                .bind(&job.uuid)
                .execute(&self.pool)
                .await?;
        } else {
            remove_file(self.root(), Some(&rel));
        }
        Ok(saved)
    }

    /// Registra que o PDF do trabalho não virou Markdown (não é tentado de novo sozinho).
    pub async fn record_markdown_failure(
        &self,
        job: &MarkdownJob,
        failure: MarkdownFailure,
        detail: Option<&str>,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO markdown_failures (study_uuid, pdf_path, reason, detail, failed_at) \
             SELECT uuid, pdf_path, ?, ?, ? FROM studies \
             WHERE uuid = ? AND pdf_path = ? AND deleted_at IS NULL \
             ON CONFLICT (study_uuid) DO UPDATE SET pdf_path = excluded.pdf_path, \
                 reason = excluded.reason, detail = excluded.detail, failed_at = excluded.failed_at",
        )
        .bind(failure.as_str())
        .bind(detail)
        .bind(time::now())
        .bind(&job.uuid)
        .bind(&job.pdf_path)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// O Markdown do estudo.
    pub async fn study_markdown(&self, uuid: &str) -> Result<String, StoreError> {
        let study = self.study(uuid).await?;
        let rel = study.md_path.ok_or(StoreError::NotFound)?;
        match std::fs::read_to_string(self.root().join(rel)) {
            Ok(text) => Ok(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(StoreError::NotFound),
            Err(e) => Err(e.into()),
        }
    }

    /// Descarta o Markdown e a falha do estudo, para converter o PDF de novo.
    pub async fn reset_markdown(&self, uuid: &str) -> Result<Study, StoreError> {
        let study = self.study(uuid).await?;
        sqlx::query("DELETE FROM markdown_failures WHERE study_uuid = ?")
            .bind(uuid)
            .execute(&self.pool)
            .await?;
        sqlx::query("UPDATE studies SET md_path = NULL WHERE uuid = ?")
            .bind(uuid)
            .execute(&self.pool)
            .await?;
        remove_file(self.root(), study.md_path.as_deref());
        self.study(uuid).await
    }

    /// Apaga todas as falhas registradas: os PDFs voltam para a fila.
    pub async fn retry_markdown_failures(&self) -> Result<u64, StoreError> {
        Ok(sqlx::query("DELETE FROM markdown_failures")
            .execute(&self.pool)
            .await?
            .rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::markdown_path_for;

    #[test]
    fn markdown_lives_next_to_the_pdf_name() {
        assert_eq!(markdown_path_for("pdfs/0193.pdf"), "markdown/0193.md");
    }
}
