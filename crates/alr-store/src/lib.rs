//! Armazenamento de um projeto do AI LitReview.
//!
//! Um projeto é uma pasta `<nome>.alrproj` (seção 3.3 do plano):
//!
//! ```text
//! Minha RSL.alrproj/
//! ├── project.db      SQLite (WAL)
//! ├── .lock           impede abrir o mesmo projeto em duas janelas ou dois processos
//! ├── pdfs/
//! ├── markdown/
//! └── exports/
//! ```

mod calibration;
mod entity;
mod error;
mod exchange;
mod extraction;
mod files;
mod folder;
mod markdown;
mod outbox;
mod planning;
mod quality;
mod report;
mod runs;
mod screening;
mod screening_exchange;
mod store;
mod studies;
mod sync;
#[cfg(test)]
mod sync_contract;
mod tasks;
mod time;

pub use calibration::{
    CalibrationFlags, CalibrationState, CalibrationStep, CalibrationView, ConfigView,
    HumanAgreement, HumanScreening, ReferenceSummary, RestScreening,
};
pub use error::StoreError;
pub use exchange::{export_file_name, report_file_name, to_pretty_json, ImportedSection};
pub use extraction::{ExtractionDetail, ExtractionSheet, FieldView, ValueInput};
pub use files::{hash_file, sha256_hex};
pub use folder::{folder_name_for, is_project_folder, PROJECT_EXTENSION};
pub use markdown::{MarkdownCounts, MarkdownFailure, MarkdownJob};
pub use outbox::{OutboxEntry, OutboxOp};
pub use planning::templates_of;
pub use quality::{QualityDetail, QualitySheet, QuestionView, ScoreInput};
pub use report::{
    CalibrationReport, DecisionPaths, PhaseCriteria, PrismaView, ProjectReport, ReportExtraction,
    ReportRunStudy, ReportStudy, SankeyNumbers,
};
pub use runs::{
    run_export_name, NewRun, Run, RunJobs, RunOutcome, RunPhase, RunPrepared, RunProgress,
    RunReply, RunStudy, RunSummary, RunWork,
};
pub use screening::{
    FinalIncluded, IncludeNaOutcome, InitialIncluded, NewScreening, Prepared, ScreenedRow,
    ScreenedStudy, Screening, ScreeningJobs, ScreeningOutcome, ScreeningProgress, ScreeningSummary,
    ScreeningWork, StudyScreening,
};
pub use screening_exchange::{
    parse_screening_file, screening_file_name, FileStudy, ScreeningFile, ScreeningImportResult,
    SCREENING_FILE_EXTENSION,
};
pub use store::{Actor, ProjectStore, FORMAT};
pub use studies::{
    AssignedPdf, AutoDuplicatesResult, BulkPdfResult, CalibrationFilter, CriteriaPhase,
    DuplicateMatch, IncludedStudy, OpenAccessCounts, PdfJobs, PdfTargetInfo, SortKey, StatusFilter,
    StudyCriteria, StudyImport, StudyPage, StudyQuery, UnassignedPdf, DUPLICATE_CRITERION,
};
pub use sync::{
    ApplyOutcome, BatchItem, MissingPdf, OutboxError, PullSession, PushBatch, PushOutcome,
    Resolution, SyncConflict, SyncHistoryEntry, SyncLink, SyncMode, SyncPreferences, SyncState,
    UploadItem,
};
pub use tasks::{now_ms, NewTask, Task, TaskCounts, TaskGroup, TaskState, TaskStore};
