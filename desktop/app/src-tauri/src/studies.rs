//! Comandos do corpus de estudos (Fase 2): tabela, cadastro, importação de planilhas e
//! exportações BibTeX/RIS, PDFs e remoção de duplicados.

use std::path::{Path, PathBuf};

use alr_domain::bibliography::{self, BibFormat, BibRecord};
use alr_domain::studies::{map_columns, method, sheet_row, Column, RowIssue, Study, StudyInput};
use alr_io::{read_sheet, read_text, write_xlsx, IoError, Table, SHEET_EXTENSIONS};
use alr_store::{
    AutoDuplicatesResult, BulkPdfResult, CriteriaPhase, DuplicateMatch, ProjectStore,
    StudyCriteria, StudyImport, StudyPage, StudyQuery,
};
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

/// Tamanho máximo de um arquivo de estudos (a web aceita 10 MiB; no desktop sobra folga).
const MAX_STUDY_FILE_BYTES: u64 = 50 * 1024 * 1024;
/// Linhas mostradas na prévia da importação.
const PREVIEW_ROWS: usize = 5;

fn store_of(guard: &Option<ProjectStore>) -> CommandResult<&ProjectStore> {
    guard.as_ref().ok_or_else(CommandError::no_project)
}

impl From<IoError> for CommandError {
    fn from(err: IoError) -> Self {
        let code = match &err {
            IoError::Io(_) => "io",
            IoError::Spreadsheet(_) | IoError::EmptyWorkbook => "unreadableSheet",
            IoError::UnsupportedFormat => "unsupportedFile",
            IoError::Xlsx(_) => "xlsxWrite",
        };
        tracing::warn!(error = %err, "erro de arquivo de estudos");
        Self::new(code, err.to_string())
    }
}

// ---------------------------------------------------------------- tabela e cadastro

#[tauri::command]
pub async fn study_page(state: State<'_, AppState>, query: StudyQuery) -> CommandResult<StudyPage> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.study_page(&query).await?)
}

#[tauri::command]
pub async fn study_uuids(
    state: State<'_, AppState>,
    query: StudyQuery,
) -> CommandResult<Vec<String>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.study_uuids(&query).await?)
}

#[tauri::command]
pub async fn study_databases(state: State<'_, AppState>) -> CommandResult<Vec<String>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.study_databases().await?)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyDetail {
    pub study: Study,
    pub duplicates_criteria: StudyCriteria,
}

#[tauri::command]
pub async fn get_study(state: State<'_, AppState>, uuid: String) -> CommandResult<StudyDetail> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    Ok(StudyDetail {
        study: store.study(&uuid).await?,
        duplicates_criteria: store
            .study_criteria(&uuid, CriteriaPhase::Duplicates)
            .await?,
    })
}

#[tauri::command]
pub async fn save_study(
    state: State<'_, AppState>,
    uuid: Option<String>,
    input: StudyInput,
) -> CommandResult<Study> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    Ok(match uuid {
        Some(uuid) => store.update_study(&uuid, input).await?,
        None => store.add_study(input).await?,
    })
}

#[tauri::command]
pub async fn delete_study(state: State<'_, AppState>, uuid: String) -> CommandResult<()> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.delete_study(&uuid).await?)
}

// ---------------------------------------------------------------- importação

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StudyFileKind {
    Sheet,
    Bibtex,
    Ris,
}

impl StudyFileKind {
    fn method(self) -> &'static str {
        match self {
            StudyFileKind::Sheet => method::SPREADSHEET,
            StudyFileKind::Bibtex => BibFormat::Bibtex.registration_method(),
            StudyFileKind::Ris => BibFormat::Ris.registration_method(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowProblem {
    /// Linha da planilha (1 = cabeçalho) ou posição da referência no arquivo.
    pub row: usize,
    pub issue: RowIssue,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyFilePreview {
    pub kind: StudyFileKind,
    pub count: usize,
    pub sample: Vec<StudyInput>,
    pub problems: Vec<RowProblem>,
    /// Campos reconhecidos nos cabeçalhos da planilha.
    pub columns: Vec<Column>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StudyImportResult {
    pub imported: u32,
    pub skipped: usize,
    pub problems: Vec<RowProblem>,
}

struct ParsedFile {
    kind: StudyFileKind,
    studies: Vec<StudyInput>,
    problems: Vec<RowProblem>,
    columns: Vec<Column>,
}

fn bib_to_input(r: BibRecord) -> StudyInput {
    StudyInput {
        name: r.name,
        authors: r.authors,
        year: r.year,
        doi: r.doi,
        keywords: r.keywords,
        abstract_text: r.abstract_text,
        link: r.link,
        journal_conference: r.journal_conference,
        document_type: r.document_type,
        ..Default::default()
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Lê um arquivo de estudos: planilha (Excel, ODS, CSV) ou exportação BibTeX/RIS.
fn parse_study_file(path: &Path) -> CommandResult<ParsedFile> {
    if std::fs::metadata(path).map_err(IoError::from)?.len() > MAX_STUDY_FILE_BYTES {
        return Err(CommandError::new(
            "studyFileTooLarge",
            "arquivo maior que 50 MiB",
        ));
    }
    let ext = extension(path);
    if SHEET_EXTENSIONS.contains(&ext.as_str()) {
        let rows = read_sheet(path)?;
        if rows.len() < 2 {
            return Err(CommandError::new(
                "emptySheet",
                "a planilha está vazia ou não tem linhas de dados",
            ));
        }
        let columns = map_columns(&rows[0]);
        if !columns.contains_key(&Column::Name) {
            return Err(CommandError::new(
                "noTitleColumn",
                "a planilha não tem a coluna \"name\" ou \"title\"",
            ));
        }
        let mut studies = Vec::new();
        let mut problems = Vec::new();
        for (i, row) in rows.iter().enumerate().skip(1) {
            match sheet_row(&columns, row) {
                Ok(Some(s)) => studies.push(s),
                Ok(None) => {}
                Err(issue) => problems.push(RowProblem { row: i + 1, issue }),
            }
        }
        let mut mapped: Vec<Column> = columns.into_keys().collect();
        mapped.sort_by_key(|c| format!("{c:?}"));
        return Ok(ParsedFile {
            kind: StudyFileKind::Sheet,
            studies,
            problems,
            columns: mapped,
        });
    }
    if !matches!(ext.as_str(), "bib" | "bibtex" | "ris" | "txt") {
        return Err(CommandError::new(
            "unsupportedFile",
            "use uma planilha (.xlsx, .xls, .ods, .csv) ou uma exportação BibTeX (.bib) ou RIS (.ris)",
        ));
    }
    let content = read_text(path)?;
    let format = bibliography::detect_format(&content, &ext).ok_or_else(|| {
        CommandError::new(
            "notBibliography",
            "o arquivo não é uma exportação BibTeX ou RIS",
        )
    })?;
    let records = bibliography::parse(&content, format);
    if records.is_empty() {
        return Err(CommandError::new(
            "noReferences",
            "nenhuma referência com título foi encontrada no arquivo",
        ));
    }
    Ok(ParsedFile {
        kind: match format {
            BibFormat::Bibtex => StudyFileKind::Bibtex,
            BibFormat::Ris => StudyFileKind::Ris,
        },
        studies: records.into_iter().map(bib_to_input).collect(),
        problems: Vec::new(),
        columns: Vec::new(),
    })
}

async fn parse_in_background(path: PathBuf) -> CommandResult<ParsedFile> {
    tokio::task::spawn_blocking(move || parse_study_file(&path))
        .await
        .map_err(|e| CommandError::new("io", e.to_string()))?
}

#[tauri::command]
pub async fn preview_study_file(path: PathBuf) -> CommandResult<StudyFilePreview> {
    let parsed = parse_in_background(path).await?;
    Ok(StudyFilePreview {
        kind: parsed.kind,
        count: parsed.studies.len(),
        sample: parsed.studies.into_iter().take(PREVIEW_ROWS).collect(),
        problems: parsed.problems,
        columns: parsed.columns,
    })
}

/// Importa o arquivo vinculando cada estudo à string de busca (base) de onde ele veio.
#[tauri::command]
pub async fn import_study_file(
    state: State<'_, AppState>,
    path: PathBuf,
    search_string_uuid: String,
) -> CommandResult<StudyImportResult> {
    let parsed = parse_in_background(path).await?;
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    let imported = store
        .import_studies(StudyImport {
            studies: parsed.studies,
            search_string_uuid: Some(search_string_uuid),
            registration_method: parsed.kind.method().to_string(),
        })
        .await?;
    Ok(StudyImportResult {
        imported,
        skipped: parsed.problems.len(),
        problems: parsed.problems,
    })
}

// ---------------------------------------------------------------- PDFs

fn check_pdf(path: &Path) -> CommandResult<()> {
    if extension(path) != "pdf" {
        return Err(CommandError::new("notAPdf", "o arquivo não é um PDF"));
    }
    Ok(())
}

#[tauri::command]
pub async fn attach_study_pdf(
    state: State<'_, AppState>,
    uuid: String,
    path: PathBuf,
) -> CommandResult<Study> {
    check_pdf(&path)?;
    let study = {
        let guard = state.project.lock().await;
        store_of(&guard)?.attach_pdf(&uuid, &path).await?
    };
    state.markdown.wake();
    Ok(study)
}

#[tauri::command]
pub async fn remove_study_pdf(state: State<'_, AppState>, uuid: String) -> CommandResult<Study> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.remove_pdf(&uuid).await?)
}

#[tauri::command]
pub async fn open_study_pdf(
    app: AppHandle,
    state: State<'_, AppState>,
    uuid: String,
) -> CommandResult<()> {
    let path = {
        let guard = state.project.lock().await;
        store_of(&guard)?.study_pdf(&uuid).await?
    };
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| CommandError::new("openFailed", e.to_string()))
}

#[tauri::command]
pub async fn attach_pdfs_by_name(
    state: State<'_, AppState>,
    paths: Vec<PathBuf>,
) -> CommandResult<BulkPdfResult> {
    let paths: Vec<PathBuf> = paths
        .into_iter()
        .filter(|p| extension(p) == "pdf")
        .collect();
    let result = {
        let guard = state.project.lock().await;
        store_of(&guard)?.attach_pdfs_by_name(&paths).await?
    };
    state.markdown.wake();
    Ok(result)
}

// ---------------------------------------------------------------- duplicados

#[tauri::command]
pub async fn set_duplicates_decision(
    state: State<'_, AppState>,
    uuid: String,
    status: Option<bool>,
    criteria: Vec<String>,
) -> CommandResult<Study> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?
        .set_duplicates_decision(&uuid, status, &criteria)
        .await?)
}

#[tauri::command]
pub async fn auto_remove_duplicates(
    state: State<'_, AppState>,
) -> CommandResult<AutoDuplicatesResult> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.auto_remove_duplicates().await?)
}

#[tauri::command]
pub async fn include_unclassified(state: State<'_, AppState>) -> CommandResult<u32> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.include_unclassified().await?)
}

#[tauri::command]
pub async fn duplicate_matches(
    state: State<'_, AppState>,
    uuid: String,
) -> CommandResult<Vec<DuplicateMatch>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.duplicate_matches(&uuid).await?)
}

/// Caminho sugerido para a planilha de incluídos, na pasta `exports/` do projeto.
#[tauri::command]
pub async fn included_export_path(state: State<'_, AppState>) -> CommandResult<PathBuf> {
    let guard = state.project.lock().await;
    let root = store_of(&guard)?.root().to_path_buf();
    let stamp = jiff::ZonedDateTime::now().strftime("%Y-%m-%d_%H%M%S");
    Ok(root
        .join("exports")
        .join(format!("included_studies_{stamp}.xlsx")))
}

/// Planilha dos estudos incluídos na remoção de duplicados (`downloadIncluded`).
#[tauri::command]
pub async fn export_included_studies(
    state: State<'_, AppState>,
    path: PathBuf,
) -> CommandResult<usize> {
    let studies = {
        let guard = state.project.lock().await;
        store_of(&guard)?.included_after_duplicates().await?
    };
    let na = |v: Option<String>| v.unwrap_or_else(|| "N/A".into());
    let rows: Vec<Vec<String>> = studies
        .into_iter()
        .map(|s| {
            vec![
                s.custom_id,
                s.name,
                na(s.doi),
                na(s.abstract_text),
                na(s.link),
            ]
        })
        .collect();
    let count = rows.len();
    tokio::task::spawn_blocking(move || {
        write_xlsx(
            &path,
            &Table {
                sheet: "Included Studies",
                headers: &["ID", "Title", "DOI", "Abstract", "Link"],
                rows,
                wrapped: &[(3, 60.0)],
                numeric: &[],
            },
        )
    })
    .await
    .map_err(|e| CommandError::new("io", e.to_string()))??;
    Ok(count)
}
