//! Study corpus: table with filters, entry form, import, PDFs, and duplicate removal.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use alr_domain::studies::{
    self, flag_duplicates, kept_duplicate_doi, matching_fields, method, next_study_id,
    study_databases, DupFields, MatchField, ProjectKeys, Study, StudyInput, StudyRow,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqliteConnection};

use crate::entity::{self, Entity, Fields};
use crate::planning::list_search_strings;
use crate::{ProjectStore, StoreError};

/// Text of the exclusion criterion created by the automatic duplicate removal (the same as the
/// web's).
pub const DUPLICATE_CRITERION: &str = "Duplicate Study";

/// Phase of the criteria marked on a study.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CriteriaPhase {
    Duplicates,
    Initial,
    Final,
}

impl CriteriaPhase {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            CriteriaPhase::Duplicates => "duplicates",
            CriteriaPhase::Initial => "initial",
            CriteriaPhase::Final => "final",
        }
    }
}

/// Filter by decision: included, excluded, or still undecided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusFilter {
    Include,
    Exclude,
    Na,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SortKey {
    #[default]
    CustomId,
    Name,
    Year,
    Doi,
    Database,
    DuplicatesStatus,
    InitialStatus,
    FinalStatus,
    ScreeningStatus,
}

/// Sample calibration views in the initial selection table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CalibrationFilter {
    Sample,
    Rest,
    /// Studies of the sample on which the first two human screenings disagree.
    Divergent,
    /// Flagged by the calibration for human review and still undecided.
    Review,
    /// Decided by the AI in the consolidation.
    Ai,
}

/// Query of the studies table.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StudyQuery {
    /// Searches in title, code, abstract, and keywords.
    pub search: String,
    /// Database name; `"__none"` = studies without a database.
    pub database: Option<String>,
    pub duplicates: Option<StatusFilter>,
    pub has_pdf: Option<bool>,
    /// Only the studies with a repeated title, DOI, or link.
    pub only_flagged: bool,
    /// Initial selection table: only the studies kept after the duplicates.
    pub initial_phase: bool,
    pub initial: Option<StatusFilter>,
    pub calibration: Option<CalibrationFilter>,
    /// Final selection table: only the studies included in the initial selection; the screening of
    /// the column is a final one.
    #[serde(default)]
    pub final_phase: bool,
    #[serde(default)]
    pub final_decision: Option<StatusFilter>,
    /// Screening whose decision appears (and can be filtered) in the table.
    pub screening: Option<String>,
    pub screening_status: Option<StatusFilter>,
    pub sort: SortKey,
    pub descending: bool,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyPage {
    /// Studies of the project.
    pub total: u32,
    /// Studies that pass the filters.
    pub filtered: u32,
    pub offset: u32,
    pub rows: Vec<StudyRow>,
}

/// Database access for the open-access PDF search, which runs in the queue.
#[derive(Clone)]
pub struct PdfJobs {
    pool: sqlx::SqlitePool,
    root: PathBuf,
    actor: String,
}

/// What the search needs to know about a study.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfTargetInfo {
    pub doi: Option<String>,
    pub has_pdf: bool,
}

impl PdfJobs {
    /// The study's DOI and whether it already has a PDF; `None` if the study was deleted.
    pub async fn target(&self, uuid: &str) -> Result<Option<PdfTargetInfo>, StoreError> {
        let row: Option<(Option<String>, bool)> = sqlx::query_as(
            "SELECT doi, pdf_path IS NOT NULL FROM studies WHERE uuid = ? AND deleted_at IS NULL",
        )
        .bind(uuid)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(doi, has_pdf)| PdfTargetInfo { doi, has_pdf }))
    }

    /// Saves a downloaded file as the study's PDF, only if the study has no PDF yet: a PDF uploaded
    /// by hand while the search was running stays. `None` = it already had one.
    pub async fn attach(&self, uuid: &str, bytes: &[u8]) -> Result<Option<Study>, StoreError> {
        let root = self.root.as_path();
        let rel = format!("pdfs/{}.pdf", entity::new_uuid());
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let current = get_study(&mut tx, uuid).await?;
        if current.pdf_path.is_some() {
            return Ok(None);
        }
        std::fs::create_dir_all(root.join("pdfs"))?;
        std::fs::write(root.join(&rel), bytes)?;
        let fields: Fields = vec![
            ("pdf_path", json!(rel)),
            ("md_path", Value::Null),
            ("pdf_sha256", json!(crate::files::sha256_hex(bytes))),
            ("pdf_size", json!(bytes.len())),
        ];
        if let Err(e) = entity::update(&mut tx, entity::STUDIES, uuid, &fields, &self.actor).await {
            remove_file(root, Some(&rel));
            return Err(e);
        }
        sqlx::query("DELETE FROM markdown_failures WHERE study_uuid = ?")
            .bind(uuid)
            .execute(&mut *tx)
            .await?;
        let study = get_study(&mut tx, uuid).await?;
        if let Err(e) = tx.commit().await {
            remove_file(root, Some(&rel));
            return Err(e.into());
        }
        Ok(Some(study))
    }
}

/// Final selection studies by PDF and DOI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenAccessCounts {
    pub final_selection: usize,
    pub with_pdf: usize,
    /// Without a PDF and with a DOI: those the search looks for.
    pub searchable: usize,
    pub without_doi: usize,
}

/// Criteria marked on a study in a phase.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyCriteria {
    pub inclusion: Vec<String>,
    pub exclusion: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateMatch {
    pub uuid: String,
    pub custom_id: String,
    pub name: String,
    pub doi: Option<String>,
    pub link: Option<String>,
    pub fields: Vec<MatchField>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoDuplicatesResult {
    pub excluded: u32,
    pub kept: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignedPdf {
    pub file: String,
    pub uuid: String,
    pub custom_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnassignedPdf {
    pub file: String,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BulkPdfResult {
    pub assigned: Vec<AssignedPdf>,
    pub unassigned: Vec<UnassignedPdf>,
}

/// Row of the spreadsheet of studies included in the duplicate removal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncludedStudy {
    pub custom_id: String,
    pub name: String,
    pub doi: Option<String>,
    pub abstract_text: Option<String>,
    pub link: Option<String>,
}

/// A study to import, already validated, and where it came from.
#[derive(Debug, Clone)]
pub struct StudyImport {
    pub studies: Vec<StudyInput>,
    pub search_string_uuid: Option<String>,
    pub registration_method: String,
}

fn study_fields(input: &StudyInput) -> Fields {
    vec![
        ("custom_id", json!(input.custom_id)),
        ("name", json!(input.name)),
        ("year", json!(input.year)),
        ("authors", json!(input.authors)),
        ("document_type", json!(input.document_type)),
        ("journal_conference", json!(input.journal_conference)),
        ("tags", json!(input.tags)),
        ("notes", json!(input.notes)),
        ("doi", json!(input.doi)),
        ("keywords", json!(input.keywords)),
        ("source", json!(input.source)),
        ("abstract", json!(input.abstract_text)),
        ("link", json!(input.link)),
        ("duplicates_status", json!(input.duplicates_status)),
        ("initial_status", json!(input.initial_status)),
        ("final_status", json!(input.final_status)),
        ("extraction_status", json!(input.extraction_status)),
    ]
}

const STUDY_COLUMNS: &str = "s.uuid, s.custom_id, s.name, s.year, s.authors, s.document_type, \
     s.journal_conference, s.tags, s.notes, s.doi, s.keywords, s.source, \
     ss.uuid, COALESCE(ss.database, NULLIF(s.source, '')), s.abstract, s.link, \
     s.registration_method, s.duplicates_status, s.initial_status, s.final_status, \
     s.extraction_status, s.pdf_path, s.md_path, s.created_at, mf.reason";

/// Joins the linked search string, if it still exists (deleting the string unlinks the study, like
/// the web's `nullOnDelete`), and the conversion failure of the current PDF, if any.
const STUDY_FROM: &str = "studies s LEFT JOIN search_strings ss \
     ON ss.uuid = s.search_string_uuid AND ss.deleted_at IS NULL \
     LEFT JOIN markdown_failures mf ON mf.study_uuid = s.uuid AND mf.pdf_path = s.pdf_path";

fn read_study(row: &SqliteRow) -> Result<Study, sqlx::Error> {
    Ok(Study {
        uuid: row.try_get(0)?,
        custom_id: row.try_get(1)?,
        name: row.try_get(2)?,
        year: row.try_get(3)?,
        authors: row.try_get(4)?,
        document_type: row.try_get(5)?,
        journal_conference: row.try_get(6)?,
        tags: row.try_get(7)?,
        notes: row.try_get(8)?,
        doi: row.try_get(9)?,
        keywords: row.try_get(10)?,
        source: row.try_get(11)?,
        search_string_uuid: row.try_get(12)?,
        database: row.try_get(13)?,
        abstract_text: row.try_get(14)?,
        link: row.try_get(15)?,
        registration_method: row.try_get(16)?,
        duplicates_status: row.try_get(17)?,
        initial_status: row.try_get(18)?,
        final_status: row.try_get(19)?,
        extraction_status: row.try_get(20)?,
        pdf_path: row.try_get(21)?,
        md_path: row.try_get(22)?,
        created_at: row.try_get(23)?,
        markdown_error: row.try_get(24)?,
    })
}

pub(crate) async fn get_study(
    conn: &mut SqliteConnection,
    uuid: &str,
) -> Result<Study, StoreError> {
    let sql = format!(
        "SELECT {STUDY_COLUMNS} FROM {STUDY_FROM} WHERE s.uuid = ? AND s.deleted_at IS NULL"
    );
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(uuid)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(StoreError::NotFound)?;
    Ok(read_study(&row)?)
}

/// Two required texts and three optional ones, as several queries read the studies.
type TextRow = (String, String, String, Option<String>, Option<String>);
/// uuid, code, title, DOI, and duplicate decision.
type PdfTarget = (String, String, String, Option<String>, Option<bool>);

/// Title, DOI, and link of every study, in creation order.
async fn dup_fields(
    conn: &mut SqliteConnection,
) -> Result<Vec<(String, String, DupFields)>, StoreError> {
    let rows: Vec<TextRow> = sqlx::query_as(
        "SELECT uuid, custom_id, name, doi, link FROM studies \
         WHERE deleted_at IS NULL ORDER BY rowid",
    )
    .fetch_all(conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(uuid, custom_id, name, doi, link)| {
            (
                uuid,
                custom_id,
                DupFields {
                    name: Some(name),
                    doi,
                    link,
                },
            )
        })
        .collect())
}

async fn flagged_uuids(conn: &mut SqliteConnection) -> Result<HashSet<String>, StoreError> {
    let all = dup_fields(conn).await?;
    let fields: Vec<DupFields> = all.iter().map(|(_, _, f)| f.clone()).collect();
    Ok(all
        .into_iter()
        .zip(flag_duplicates(&fields))
        .filter(|(_, flagged)| *flagged)
        .map(|((uuid, _, _), _)| uuid)
        .collect())
}

pub(crate) fn order_by(sort: SortKey, descending: bool) -> String {
    let dir = if descending { "DESC" } else { "ASC" };
    let key = match sort {
        SortKey::CustomId => format!(
            "CASE WHEN s.custom_id GLOB 'S[0-9]*' AND substr(s.custom_id, 2) NOT GLOB '*[^0-9]*' \
             THEN 0 ELSE 1 END {dir}, CAST(substr(s.custom_id, 2) AS INTEGER) {dir}, \
             s.custom_id COLLATE NOCASE {dir}"
        ),
        SortKey::Name => format!("s.name COLLATE NOCASE {dir}"),
        SortKey::Year => format!("s.year IS NULL, s.year {dir}"),
        SortKey::Doi => format!("s.doi IS NULL, s.doi COLLATE NOCASE {dir}"),
        SortKey::Database => {
            format!("COALESCE(ss.database, NULLIF(s.source, '')) COLLATE NOCASE {dir}")
        }
        SortKey::DuplicatesStatus => format!("s.duplicates_status {dir}"),
        SortKey::InitialStatus => format!("s.initial_status {dir}"),
        SortKey::FinalStatus => format!("s.final_status {dir}"),
        SortKey::ScreeningStatus => format!("isr.status {dir}"),
    };
    format!("{key}, s.rowid {dir}")
}

pub(crate) fn like_pattern(search: &str) -> String {
    let escaped = search
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

pub(crate) fn status_clause(column: &str, filter: StatusFilter) -> String {
    match filter {
        StatusFilter::Include => format!("{column} = 1"),
        StatusFilter::Exclude => format!("{column} = 0"),
        StatusFilter::Na => format!("{column} IS NULL"),
    }
}

/// Next number of `S<n>` to use, from the existing codes.
struct IdCounter(u64);

impl IdCounter {
    fn number(id: &str) -> Option<u64> {
        let digits = id.strip_prefix(studies::STUDY_PREFIX)?;
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| digits.parse().ok())
            .flatten()
    }

    async fn load(conn: &mut SqliteConnection) -> Result<Self, StoreError> {
        let ids: Vec<String> =
            sqlx::query_scalar("SELECT custom_id FROM studies WHERE deleted_at IS NULL")
                .fetch_all(conn)
                .await?;
        let next = next_study_id(ids.iter().map(String::as_str));
        Ok(Self(Self::number(&next).unwrap_or(1)))
    }

    fn see(&mut self, id: &str) {
        if let Some(n) = Self::number(id) {
            self.0 = self.0.max(n + 1);
        }
    }

    fn take(&mut self) -> String {
        let id = format!("{}{}", studies::STUDY_PREFIX, self.0);
        self.0 += 1;
        id
    }
}

/// Source of an initial selection decision given by a person (`Study::humanOrigin`).
fn human_origin(previous: Option<&str>, status: Option<bool>) -> Option<&'static str> {
    match status {
        None => (previous == Some("review")).then_some("review"),
        Some(_) => match previous {
            Some("ai" | "review" | "reviewed") => Some("reviewed"),
            _ => Some("human"),
        },
    }
}

fn criteria_entity(inclusion: bool) -> Entity {
    if inclusion {
        entity::STUDY_INCLUSION_CRITERIA
    } else {
        entity::STUDY_EXCLUSION_CRITERIA
    }
}

async fn criteria_rows(
    conn: &mut SqliteConnection,
    inclusion: bool,
    study: &str,
    phase: CriteriaPhase,
) -> Result<Vec<(String, String)>, StoreError> {
    let (table, criteria) = if inclusion {
        ("study_inclusion_criteria", "inclusion_criteria")
    } else {
        ("study_exclusion_criteria", "exclusion_criteria")
    };
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT p.uuid, p.criterion_uuid FROM {table} p \
         JOIN {criteria} c ON c.uuid = p.criterion_uuid AND c.deleted_at IS NULL \
         WHERE p.study_uuid = ? AND p.type = ? AND p.deleted_at IS NULL ORDER BY c.rowid"
    )))
    .bind(study)
    .bind(phase.as_str())
    .fetch_all(conn)
    .await?)
}

/// Leaves exactly the given criteria marked (only writes what changes).
pub(crate) async fn set_criteria(
    conn: &mut SqliteConnection,
    inclusion: bool,
    study: &str,
    phase: CriteriaPhase,
    wanted: &[String],
    actor: &str,
) -> Result<(), StoreError> {
    let current = criteria_rows(conn, inclusion, study, phase).await?;
    let e = criteria_entity(inclusion);
    for (pivot, criterion) in &current {
        if !wanted.contains(criterion) {
            entity::soft_delete(conn, e, pivot, actor).await?;
        }
    }
    let table = if inclusion {
        "inclusion_criteria"
    } else {
        "exclusion_criteria"
    };
    for criterion in wanted {
        if current.iter().any(|(_, c)| c == criterion) {
            continue;
        }
        let exists: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT uuid FROM {table} WHERE uuid = ? AND deleted_at IS NULL"
        )))
        .bind(criterion)
        .fetch_optional(&mut *conn)
        .await?;
        if exists.is_none() {
            return Err(StoreError::NotFound);
        }
        let fields: Fields = vec![
            ("study_uuid", json!(study)),
            ("criterion_uuid", json!(criterion)),
            ("type", json!(phase.as_str())),
        ];
        entity::insert(conn, e, &fields, actor).await?;
    }
    Ok(())
}

pub(crate) fn remove_file(root: &Path, relative: Option<&str>) {
    if let Some(rel) = relative {
        let path = root.join(rel);
        if let Err(e) = std::fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(path = %path.display(), error = %e, "old file not removed");
            }
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl ProjectStore {
    // ------------------------------------------------------------ table

    pub async fn study_page(&self, q: &StudyQuery) -> Result<StudyPage, StoreError> {
        let flags = if q.initial_phase || q.calibration.is_some() {
            self.calibration_flags().await?
        } else {
            crate::CalibrationFlags::default()
        };
        // The screening's uuid goes into the JOIN already validated (parameters only go to the
        // WHERE).
        let screening = match q.screening.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(u) => Some(
                uuid::Uuid::parse_str(u)
                    .map_err(|_| StoreError::NotFound)?
                    .to_string(),
            ),
        };
        let rows_table = if q.final_phase {
            "final_screening_studies"
        } else {
            "initial_screening_studies"
        };
        let from = format!(
            "{STUDY_FROM} LEFT JOIN {rows_table} isr ON isr.study_uuid = s.uuid \
             AND isr.deleted_at IS NULL AND isr.screening_uuid = '{}'",
            screening.as_deref().unwrap_or("")
        );
        let mut conn = self.pool.acquire().await?;
        let flagged = flagged_uuids(&mut conn).await?;

        let mut clauses = vec!["s.deleted_at IS NULL".to_string()];
        let mut binds: Vec<Value> = Vec::new();
        let search = q.search.trim();
        if !search.is_empty() {
            clauses.push(
                "(s.name LIKE ? ESCAPE '\\' OR s.custom_id LIKE ? ESCAPE '\\' \
                 OR s.abstract LIKE ? ESCAPE '\\' OR s.keywords LIKE ? ESCAPE '\\')"
                    .into(),
            );
            let pattern = like_pattern(search);
            binds.extend(std::iter::repeat_n(json!(pattern), 4));
        }
        match q.database.as_deref().map(str::trim) {
            None | Some("") => {}
            Some("__none") => {
                clauses.push("ss.uuid IS NULL AND COALESCE(s.source, '') = ''".into());
            }
            Some(db) => {
                clauses.push(
                    "((ss.uuid IS NOT NULL AND ss.database = ? COLLATE NOCASE) \
                     OR (ss.uuid IS NULL AND s.source = ? COLLATE NOCASE))"
                        .into(),
                );
                binds.push(json!(db));
                binds.push(json!(db));
            }
        }
        if let Some(f) = q.duplicates {
            clauses.push(status_clause("s.duplicates_status", f));
        }
        match q.has_pdf {
            Some(true) => clauses.push("s.pdf_path IS NOT NULL".into()),
            Some(false) => clauses.push("s.pdf_path IS NULL".into()),
            None => {}
        }
        if q.only_flagged {
            clauses.push("s.uuid IN (SELECT value FROM json_each(?))".into());
            binds.push(json!(json!(flagged.iter().collect::<Vec<_>>()).to_string()));
        }
        if q.initial_phase {
            clauses.push("s.duplicates_status = 1".into());
        }
        if let Some(f) = q.initial {
            clauses.push(status_clause("s.initial_status", f));
        }
        if q.final_phase {
            clauses.push("s.initial_status = 1".into());
        }
        if let Some(f) = q.final_decision {
            clauses.push(status_clause("s.final_status", f));
        }
        let in_list = |set: &HashSet<String>| json!(set.iter().collect::<Vec<_>>()).to_string();
        match q.calibration {
            None => {}
            Some(CalibrationFilter::Sample) => {
                clauses.push("s.uuid IN (SELECT value FROM json_each(?))".into());
                binds.push(json!(in_list(&flags.sample)));
            }
            Some(CalibrationFilter::Rest) => {
                clauses.push("s.uuid NOT IN (SELECT value FROM json_each(?))".into());
                binds.push(json!(in_list(&flags.sample)));
            }
            Some(CalibrationFilter::Divergent) => {
                clauses.push("s.uuid IN (SELECT value FROM json_each(?))".into());
                binds.push(json!(in_list(&flags.divergent)));
            }
            Some(CalibrationFilter::Review) => {
                clauses.push("s.initial_origin = 'review' AND s.initial_status IS NULL".into());
            }
            Some(CalibrationFilter::Ai) => clauses.push("s.initial_origin = 'ai'".into()),
        }
        if screening.is_some() {
            if let Some(f) = q.screening_status {
                clauses.push(status_clause("isr.status", f));
            }
        }
        let where_sql = clauses.join(" AND ");

        let total: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM studies WHERE deleted_at IS NULL")
                .fetch_one(&mut *conn)
                .await?;

        let count_sql = format!("SELECT COUNT(*) FROM {from} WHERE {where_sql}");
        let mut count_query = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(count_sql));
        for b in &binds {
            count_query = count_query.bind(b.as_str().unwrap_or_default().to_string());
        }
        let filtered = count_query.fetch_one(&mut *conn).await?;

        let limit = if q.limit == 0 { 100 } else { q.limit.min(1000) };
        let sql = format!(
            "SELECT s.uuid, s.custom_id, s.name, s.year, s.authors, s.doi, s.link, \
             COALESCE(ss.database, NULLIF(s.source, '')), s.duplicates_status, \
             s.initial_status, s.final_status, s.pdf_path IS NOT NULL, s.initial_origin, \
             isr.status, isr.uuid IS NOT NULL AND (isr.status IS NOT NULL OR isr.output_ai IS NOT NULL) \
             FROM {from} WHERE {where_sql} ORDER BY {} LIMIT ? OFFSET ?",
            order_by(q.sort, q.descending)
        );
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
        for b in &binds {
            query = query.bind(b.as_str().unwrap_or_default().to_string());
        }
        let rows = query
            .bind(i64::from(limit))
            .bind(i64::from(q.offset))
            .fetch_all(&mut *conn)
            .await?;
        let rows = rows
            .iter()
            .map(|r| {
                let uuid: String = r.try_get(0)?;
                let divergent = flags.divergent.contains(&uuid);
                let in_sample = flags.sample.contains(&uuid);
                Ok(StudyRow {
                    duplicate: flagged.contains(&uuid),
                    uuid,
                    custom_id: r.try_get(1)?,
                    name: r.try_get(2)?,
                    year: r.try_get(3)?,
                    authors: r.try_get(4)?,
                    doi: r.try_get(5)?,
                    link: r.try_get(6)?,
                    database: r.try_get(7)?,
                    duplicates_status: r.try_get(8)?,
                    initial_status: r.try_get(9)?,
                    final_status: r.try_get(10)?,
                    has_pdf: r.try_get(11)?,
                    initial_origin: r.try_get(12)?,
                    screening_status: r.try_get(13)?,
                    screening_answered: r.try_get(14)?,
                    divergent,
                    in_sample,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;

        Ok(StudyPage {
            total: u32::try_from(total).unwrap_or(0),
            filtered: u32::try_from(filtered).unwrap_or(0),
            offset: q.offset,
            rows,
        })
    }

    /// Databases for the table filter.
    pub async fn study_databases(&self) -> Result<Vec<String>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let strings = list_search_strings(&mut conn).await?;
        let sources: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT DISTINCT s.source FROM {STUDY_FROM} \
             WHERE s.deleted_at IS NULL AND ss.uuid IS NULL AND COALESCE(s.source, '') <> ''"
        )))
        .fetch_all(&mut *conn)
        .await?;
        Ok(study_databases(
            strings.into_iter().map(|s| s.database),
            sources,
        ))
    }

    pub async fn study(&self, uuid: &str) -> Result<Study, StoreError> {
        let mut conn = self.pool.acquire().await?;
        get_study(&mut conn, uuid).await
    }

    /// Uuids of the studies in table order, to navigate from one study to the next.
    pub async fn study_uuids(&self, q: &StudyQuery) -> Result<Vec<String>, StoreError> {
        let q = StudyQuery {
            offset: 0,
            limit: 1000,
            ..q.clone()
        };
        let mut out = Vec::new();
        let mut offset = 0;
        loop {
            let page = self
                .study_page(&StudyQuery {
                    offset,
                    ..q.clone()
                })
                .await?;
            let n = u32::try_from(page.rows.len()).unwrap_or(0);
            out.extend(page.rows.into_iter().map(|r| r.uuid));
            if n < q.limit {
                break;
            }
            offset += n;
        }
        Ok(out)
    }

    // ------------------------------------------------------------ entry form

    pub async fn add_study(&self, input: StudyInput) -> Result<Study, StoreError> {
        let mut input = input.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if input.custom_id.is_none() {
            input.custom_id = Some(IdCounter::load(&mut tx).await?.take());
        }
        let mut fields = study_fields(&input);
        fields.push(("registration_method", json!(method::MANUAL)));
        if input.initial_status.is_some() {
            fields.push((
                "initial_origin",
                json!(human_origin(None, input.initial_status)),
            ));
        }
        let uuid = entity::insert(&mut tx, entity::STUDIES, &fields, &self.actor.uuid).await?;
        let study = get_study(&mut tx, &uuid).await?;
        tx.commit().await?;
        Ok(study)
    }

    /// A cleared code gets the next free one.
    pub async fn update_study(&self, uuid: &str, input: StudyInput) -> Result<Study, StoreError> {
        let mut input = input.normalized()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let current = get_study(&mut tx, uuid).await?;
        if input.custom_id.is_none() {
            input.custom_id = Some(IdCounter::load(&mut tx).await?.take());
        }
        let mut fields = study_fields(&input);
        if input.initial_status != current.initial_status {
            let previous: Option<String> =
                sqlx::query_scalar("SELECT initial_origin FROM studies WHERE uuid = ?")
                    .bind(uuid)
                    .fetch_one(&mut *tx)
                    .await?;
            fields.push((
                "initial_origin",
                json!(human_origin(previous.as_deref(), input.initial_status)),
            ));
        }
        entity::update(&mut tx, entity::STUDIES, uuid, &fields, &self.actor.uuid).await?;
        let study = get_study(&mut tx, uuid).await?;
        tx.commit().await?;
        Ok(study)
    }

    /// Deletes the study (with a tombstone), the criteria marked on it, and its files.
    pub async fn delete_study(&self, uuid: &str) -> Result<(), StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let study = get_study(&mut tx, uuid).await?;
        for inclusion in [true, false] {
            let table = criteria_entity(inclusion).table;
            let pivots: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT uuid FROM {table} WHERE study_uuid = ? AND deleted_at IS NULL"
            )))
            .bind(uuid)
            .fetch_all(&mut *tx)
            .await?;
            for pivot in pivots {
                entity::soft_delete(
                    &mut tx,
                    criteria_entity(inclusion),
                    &pivot,
                    &self.actor.uuid,
                )
                .await?;
            }
        }
        entity::soft_delete(&mut tx, entity::STUDIES, uuid, &self.actor.uuid).await?;
        tx.commit().await?;
        remove_file(self.root(), study.pdf_path.as_deref());
        remove_file(self.root(), study.md_path.as_deref());
        Ok(())
    }

    /// Imports studies from a file or a search, in one transaction. Studies without a code get the
    /// next `S<n>`; the database is that of the chosen search string.
    pub async fn import_studies(&self, import: StudyImport) -> Result<u32, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let database = match &import.search_string_uuid {
            Some(ss) => Some(
                list_search_strings(&mut tx)
                    .await?
                    .into_iter()
                    .find(|s| &s.uuid == ss)
                    .ok_or(StoreError::NotFound)?
                    .database,
            ),
            None => None,
        };
        let mut ids = IdCounter::load(&mut tx).await?;
        let mut imported = 0;
        for mut study in import.studies {
            match &study.custom_id {
                Some(id) => ids.see(id),
                None => study.custom_id = Some(ids.take()),
            }
            if database.is_some() {
                study.source.clone_from(&database);
            }
            let mut fields = study_fields(&study);
            fields.push(("search_string_uuid", json!(import.search_string_uuid)));
            fields.push(("registration_method", json!(import.registration_method)));
            if study.initial_status.is_some() {
                fields.push(("initial_origin", json!("human")));
            }
            entity::insert(&mut tx, entity::STUDIES, &fields, &self.actor.uuid).await?;
            imported += 1;
        }
        tx.commit().await?;
        Ok(imported)
    }

    /// DOIs and titles of the studies, so that the database search can flag what the project
    /// already has.
    pub async fn project_keys(&self) -> Result<ProjectKeys, StoreError> {
        let rows: Vec<(Option<String>, Option<String>)> =
            sqlx::query_as("SELECT doi, name FROM studies WHERE deleted_at IS NULL")
                .fetch_all(&self.pool)
                .await?;
        Ok(ProjectKeys::new(rows))
    }

    // ------------------------------------------------------------ PDFs

    /// Absolute path of the study's PDF.
    pub async fn study_pdf(&self, uuid: &str) -> Result<PathBuf, StoreError> {
        let study = self.study(uuid).await?;
        let rel = study.pdf_path.ok_or(StoreError::NotFound)?;
        Ok(self.root().join(rel))
    }

    async fn set_pdf(
        conn: &mut SqliteConnection,
        root: &Path,
        actor: &str,
        uuid: &str,
        source: Option<&Path>,
    ) -> Result<Study, StoreError> {
        let current = get_study(conn, uuid).await?;
        let (new_rel, hash) = match source {
            Some(src) => {
                let rel = format!("pdfs/{}.pdf", entity::new_uuid());
                std::fs::copy(src, root.join(&rel))?;
                let hash = match crate::files::hash_file(&root.join(&rel)) {
                    Ok(h) => h,
                    Err(e) => {
                        remove_file(root, Some(&rel));
                        return Err(e.into());
                    }
                };
                (Some(rel), Some(hash))
            }
            None => (None, None),
        };
        let fields: Fields = vec![
            ("pdf_path", json!(new_rel)),
            ("md_path", Value::Null),
            ("pdf_sha256", json!(hash.as_ref().map(|h| &h.0))),
            ("pdf_size", json!(hash.as_ref().map(|h| h.1))),
        ];
        if let Err(e) = entity::update(conn, entity::STUDIES, uuid, &fields, actor).await {
            remove_file(root, new_rel.as_deref());
            return Err(e);
        }
        // The conversion failure was the previous PDF's.
        sqlx::query("DELETE FROM markdown_failures WHERE study_uuid = ?")
            .bind(uuid)
            .execute(&mut *conn)
            .await?;
        remove_file(root, current.pdf_path.as_deref());
        remove_file(root, current.md_path.as_deref());
        get_study(conn, uuid).await
    }

    /// Attaches or replaces the PDF (the copy goes into `pdfs/`); the old Markdown is discarded.
    pub async fn attach_pdf(&self, uuid: &str, source: &Path) -> Result<Study, StoreError> {
        let mut conn = self.pool.acquire().await?;
        Self::set_pdf(&mut conn, self.root(), &self.actor.uuid, uuid, Some(source)).await
    }

    /// Database access for the open-access PDF search tasks.
    pub fn pdf_jobs(&self) -> PdfJobs {
        PdfJobs {
            pool: self.pool.clone(),
            root: self.root().to_path_buf(),
            actor: self.actor.uuid.clone(),
        }
    }

    /// Final selection studies (included in the initial one) by PDF and DOI, for the PDF search
    /// window (`openAccessPdfCounts`).
    pub async fn open_access_counts(&self) -> Result<OpenAccessCounts, StoreError> {
        let rows: Vec<(Option<String>, bool)> = sqlx::query_as(
            "SELECT doi, pdf_path IS NOT NULL FROM studies              WHERE deleted_at IS NULL AND initial_status = 1",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut counts = OpenAccessCounts {
            final_selection: rows.len(),
            ..Default::default()
        };
        for (doi, has_pdf) in rows {
            if has_pdf {
                counts.with_pdf += 1;
            } else if alr_domain::studies::bare_doi(doi.as_deref()).is_some() {
                counts.searchable += 1;
            } else {
                counts.without_doi += 1;
            }
        }
        Ok(counts)
    }

    /// Studies to look for: in the final selection, without a PDF and with a valid DOI, in natural
    /// order.
    pub async fn open_access_targets(&self) -> Result<Vec<String>, StoreError> {
        let rows: Vec<(String, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT s.uuid, s.doi FROM studies s WHERE s.deleted_at IS NULL              AND s.initial_status = 1 AND s.pdf_path IS NULL ORDER BY {}",
            order_by(crate::SortKey::CustomId, false)
        )))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .filter(|(_, doi)| alr_domain::studies::bare_doi(doi.as_deref()).is_some())
            .map(|(uuid, _)| uuid)
            .collect())
    }

    pub async fn remove_pdf(&self, uuid: &str) -> Result<Study, StoreError> {
        let mut conn = self.pool.acquire().await?;
        Self::set_pdf(&mut conn, self.root(), &self.actor.uuid, uuid, None).await
    }

    /// Bulk upload (`bulkUpload`): each file goes to the study whose code is the file name without
    /// the extension (S1.pdf → S1, case-insensitive). A file with the code of an excluded duplicate
    /// goes to the kept record. The others come back unassigned.
    pub async fn attach_pdfs_by_name(
        &self,
        files: &[PathBuf],
    ) -> Result<BulkPdfResult, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let studies: Vec<PdfTarget> = sqlx::query_as(
            "SELECT uuid, custom_id, name, doi, duplicates_status FROM studies \
                 WHERE deleted_at IS NULL ORDER BY rowid",
        )
        .fetch_all(&mut *conn)
        .await?;
        let mut result = BulkPdfResult::default();
        for file in files {
            let stem = file
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let Some(found) = studies
                .iter()
                .find(|(_, id, ..)| id.to_lowercase() == stem.to_lowercase())
            else {
                result.unassigned.push(UnassignedPdf {
                    file: file_name(file),
                    path: file.to_string_lossy().into_owned(),
                });
                continue;
            };
            let kept = if found.4 == Some(false) {
                let doi = kept_duplicate_doi(found.3.as_deref());
                studies.iter().find(|(_, _, name, d, status)| {
                    *status == Some(true)
                        && match &doi {
                            Some(doi) => d
                                .as_deref()
                                .is_some_and(|d| d.to_lowercase() == doi.to_lowercase()),
                            None => name.to_lowercase() == found.2.to_lowercase(),
                        }
                })
            } else {
                None
            };
            let target = kept.unwrap_or(found);
            let study = Self::set_pdf(
                &mut conn,
                self.root(),
                &self.actor.uuid,
                &target.0,
                Some(file),
            )
            .await?;
            result.assigned.push(AssignedPdf {
                file: file_name(file),
                uuid: study.uuid,
                custom_id: study.custom_id,
                name: study.name,
            });
        }
        Ok(result)
    }

    // ------------------------------------------------------------ duplicates

    pub async fn study_criteria(
        &self,
        uuid: &str,
        phase: CriteriaPhase,
    ) -> Result<StudyCriteria, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let ids = |rows: Vec<(String, String)>| rows.into_iter().map(|(_, c)| c).collect();
        Ok(StudyCriteria {
            inclusion: ids(criteria_rows(&mut conn, true, uuid, phase).await?),
            exclusion: ids(criteria_rows(&mut conn, false, uuid, phase).await?),
        })
    }

    /// Duplicate removal decision (`updateDuplicatesStatus`): include with inclusion criteria,
    /// exclude with exclusion criteria, or go back to "undecided" without criteria.
    pub async fn set_duplicates_decision(
        &self,
        uuid: &str,
        status: Option<bool>,
        criteria: &[String],
    ) -> Result<Study, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        get_study(&mut tx, uuid).await?;
        entity::update(
            &mut tx,
            entity::STUDIES,
            uuid,
            &[("duplicates_status", json!(status))],
            &self.actor.uuid,
        )
        .await?;
        let actor = &self.actor.uuid;
        let phase = CriteriaPhase::Duplicates;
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

    /// "Remove duplicates" (`deleteDuplicates`): marks as excluded the studies that repeat the
    /// title, DOI, or link of an earlier one, with the exclusion criterion "Duplicate Study"
    /// (created if it does not exist).
    pub async fn auto_remove_duplicates(&self) -> Result<AutoDuplicatesResult, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let actor = self.actor.uuid.clone();
        let criterion: Option<String> = sqlx::query_scalar(
            "SELECT uuid FROM exclusion_criteria \
             WHERE exclusion_criteria = ? AND deleted_at IS NULL ORDER BY rowid LIMIT 1",
        )
        .bind(DUPLICATE_CRITERION)
        .fetch_optional(&mut *tx)
        .await?;
        let criterion = match criterion {
            Some(c) => c,
            None => {
                let codes: Vec<String> = sqlx::query_scalar(
                    "SELECT custom_id FROM exclusion_criteria WHERE deleted_at IS NULL",
                )
                .fetch_all(&mut *tx)
                .await?;
                let code = alr_domain::planning::next_custom_id(
                    alr_domain::planning::NumberedKind::ExclusionCriterion.prefix(),
                    codes.iter().map(String::as_str),
                    false,
                );
                crate::planning::insert_numbered(
                    &mut tx,
                    alr_domain::planning::NumberedKind::ExclusionCriterion,
                    &code,
                    DUPLICATE_CRITERION,
                    None,
                    &actor,
                )
                .await?
            }
        };

        let all = dup_fields(&mut tx).await?;
        let fields: Vec<DupFields> = all.iter().map(|(_, _, f)| f.clone()).collect();
        let marks = studies::auto_duplicates(&fields);
        let mut excluded = 0;
        for ((uuid, _, _), duplicate) in all.iter().zip(&marks) {
            if !duplicate {
                continue;
            }
            entity::update(
                &mut tx,
                entity::STUDIES,
                uuid,
                &[("duplicates_status", json!(false))],
                &actor,
            )
            .await?;
            let current = criteria_rows(&mut tx, false, uuid, CriteriaPhase::Duplicates).await?;
            if !current.iter().any(|(_, c)| *c == criterion) {
                let pivot: Fields = vec![
                    ("study_uuid", json!(uuid)),
                    ("criterion_uuid", json!(criterion)),
                    ("type", json!(CriteriaPhase::Duplicates.as_str())),
                ];
                entity::insert(&mut tx, entity::STUDY_EXCLUSION_CRITERIA, &pivot, &actor).await?;
            }
            excluded += 1;
        }
        tx.commit().await?;
        let total = u32::try_from(all.len()).unwrap_or(0);
        Ok(AutoDuplicatesResult {
            excluded,
            kept: total - excluded,
        })
    }

    /// "Include N/A" (`includeNa`): the undecided studies become included.
    pub async fn include_unclassified(&self) -> Result<u32, StoreError> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let uuids: Vec<String> = sqlx::query_scalar(
            "SELECT uuid FROM studies WHERE deleted_at IS NULL AND duplicates_status IS NULL",
        )
        .fetch_all(&mut *tx)
        .await?;
        for uuid in &uuids {
            entity::update(
                &mut tx,
                entity::STUDIES,
                uuid,
                &[("duplicates_status", json!(true))],
                &self.actor.uuid,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(u32::try_from(uuids.len()).unwrap_or(0))
    }

    /// Other studies with the same title, link, or DOI.
    pub async fn duplicate_matches(&self, uuid: &str) -> Result<Vec<DuplicateMatch>, StoreError> {
        let mut conn = self.pool.acquire().await?;
        let all = dup_fields(&mut conn).await?;
        let (_, _, target) = all
            .iter()
            .find(|(u, _, _)| u == uuid)
            .ok_or(StoreError::NotFound)?
            .clone();
        Ok(all
            .into_iter()
            .filter(|(u, _, _)| u != uuid)
            .filter_map(|(u, custom_id, f)| {
                let fields = matching_fields(&target, &f);
                (!fields.is_empty()).then(|| DuplicateMatch {
                    uuid: u,
                    custom_id,
                    name: f.name.unwrap_or_default(),
                    doi: f.doi,
                    link: f.link,
                    fields,
                })
            })
            .collect())
    }

    /// Studies included in the duplicate removal, for the spreadsheet (`downloadIncluded`).
    pub async fn included_after_duplicates(&self) -> Result<Vec<IncludedStudy>, StoreError> {
        type Included = (
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        // Same natural order as the table: S2 before S10.
        let sql = format!(
            "SELECT s.custom_id, s.name, s.doi, s.abstract, s.link FROM studies s \
             WHERE s.deleted_at IS NULL AND s.duplicates_status = 1 ORDER BY {}",
            order_by(SortKey::CustomId, false)
        );
        let rows: Vec<Included> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(
                |(custom_id, name, doi, abstract_text, link)| IncludedStudy {
                    custom_id,
                    name,
                    doi,
                    abstract_text,
                    link,
                },
            )
            .collect())
    }

    /// Counts for the "Studies" and "Duplicates" steps: total, included, excluded, undecided.
    pub(crate) async fn corpus_counts(&self) -> Result<(usize, usize, usize, usize), StoreError> {
        let (total, yes, no): (i64, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT COUNT(*), SUM(duplicates_status = 1), SUM(duplicates_status = 0) \
             FROM studies WHERE deleted_at IS NULL",
        )
        .fetch_one(&self.pool)
        .await?;
        let n = |v: i64| usize::try_from(v).unwrap_or(0);
        let (yes, no) = (n(yes.unwrap_or(0)), n(no.unwrap_or(0)));
        let total = n(total);
        Ok((total, yes, no, total - yes - no))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_of_human_decisions() {
        assert_eq!(human_origin(None, Some(true)), Some("human"));
        assert_eq!(human_origin(Some("ai"), Some(false)), Some("reviewed"));
        assert_eq!(human_origin(Some("review"), None), Some("review"));
        assert_eq!(human_origin(Some("human"), None), None);
    }

    #[test]
    fn id_counter_follows_explicit_codes() {
        let mut ids = IdCounter(3);
        assert_eq!(ids.take(), "S3");
        ids.see("S10");
        ids.see("X99");
        assert_eq!(ids.take(), "S11");
    }
}
