//! Commands for data extraction and quality assessment (Phase 6): fields and questions, human and
//! AI extractions and assessments, what each study got, and the spreadsheets.

use std::path::PathBuf;

use alr_domain::extraction::{ExtractionField, FieldInput};
use alr_domain::quality::QuestionInput;
use alr_domain::screening::ScreeningInput;
use alr_io::{write_xlsx, write_xlsx_sheets, Table};
use alr_jobs::run_task;
use alr_store::{
    run_export_name, ExtractionDetail, FieldView, NewRun, ProjectStore, QualityDetail,
    QuestionView, Run, RunPhase, RunStudy, RunSummary, ScoreInput, ValueInput,
};
use serde_json::Value;
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;
use crate::tasks::with_executor;

fn store_of(guard: &Option<ProjectStore>) -> CommandResult<&ProjectStore> {
    guard.as_ref().ok_or_else(CommandError::no_project)
}

fn io(e: impl std::fmt::Display) -> CommandError {
    CommandError::new("io", e.to_string())
}

/// Queues the studies of an AI run: all of them or only those without an answer. Returns how many
/// were queued.
async fn enqueue(state: &AppState, run: &str, only_pending: bool) -> CommandResult<u64> {
    let (targets, provider, phase) = {
        let guard = state.project.lock().await;
        let store = store_of(&guard)?;
        let r = store.run(run).await?.run;
        let Some(provider) = r.kind.provider() else {
            return Ok(0);
        };
        (
            store.run_targets(run, only_pending).await?,
            provider,
            r.phase,
        )
    };
    if targets.is_empty() {
        return Ok(0);
    }
    let tasks: Vec<_> = targets
        .iter()
        .map(|study| run_task(phase, run, study, provider.as_str()))
        .collect();
    with_executor(state, async |e| Ok(e.requeue(&tasks).await?)).await
}

// ---------------------------------------------------------------- extraction fields

#[tauri::command]
pub async fn list_extraction_fields(state: State<'_, AppState>) -> CommandResult<Vec<FieldView>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.extraction_fields().await?)
}

#[tauri::command]
pub async fn add_extraction_field(
    state: State<'_, AppState>,
    input: FieldInput,
) -> CommandResult<ExtractionField> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.add_extraction_field(input).await?)
}

#[tauri::command]
pub async fn update_extraction_field(
    state: State<'_, AppState>,
    uuid: String,
    input: FieldInput,
) -> CommandResult<ExtractionField> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?
        .update_extraction_field(&uuid, input)
        .await?)
}

#[tauri::command]
pub async fn delete_extraction_field(
    state: State<'_, AppState>,
    uuid: String,
) -> CommandResult<()> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.delete_extraction_field(&uuid).await?)
}

// ---------------------------------------------------------------- quality questions

#[tauri::command]
pub async fn list_quality_questions(
    state: State<'_, AppState>,
) -> CommandResult<Vec<QuestionView>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.quality_question_views().await?)
}

#[tauri::command]
pub async fn add_quality_question(
    state: State<'_, AppState>,
    input: QuestionInput,
) -> CommandResult<String> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.add_quality_question(input).await?)
}

#[tauri::command]
pub async fn update_quality_question(
    state: State<'_, AppState>,
    uuid: String,
    input: QuestionInput,
) -> CommandResult<()> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?
        .update_quality_question(&uuid, input)
        .await?)
}

#[tauri::command]
pub async fn delete_quality_question(
    state: State<'_, AppState>,
    uuid: String,
) -> CommandResult<()> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.delete_quality_question(&uuid).await?)
}

// ---------------------------------------------------------------- extractions and assessments

#[tauri::command]
pub async fn list_runs(
    state: State<'_, AppState>,
    phase: RunPhase,
) -> CommandResult<Vec<RunSummary>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.runs(phase).await?)
}

#[tauri::command]
pub async fn get_run(state: State<'_, AppState>, uuid: String) -> CommandResult<RunSummary> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.run(&uuid).await?)
}

/// Creates the extraction or assessment; an AI one starts running right away, as on the web.
#[tauri::command]
pub async fn add_run(
    state: State<'_, AppState>,
    phase: RunPhase,
    input: ScreeningInput,
) -> CommandResult<Run> {
    let model_name = match (input.kind.provider(), &input.model_id) {
        (Some(provider), Some(id)) => state.models().find(provider, id).map(|m| m.name.clone()),
        _ => None,
    };
    let run = {
        let guard = state.project.lock().await;
        store_of(&guard)?
            .add_run(phase, NewRun { input, model_name })
            .await?
    };
    if run.kind.is_ai() {
        enqueue(&state, &run.uuid, false).await?;
    }
    Ok(run)
}

/// Deletes the run: its tasks leave the queue first.
#[tauri::command]
pub async fn delete_run(state: State<'_, AppState>, uuid: String) -> CommandResult<()> {
    with_executor(&state, async |e| {
        e.cancel_group(&uuid).await?;
        e.store().delete_group(&uuid).await?;
        Ok(())
    })
    .await?;
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.delete_run(&uuid).await?)
}

/// Runs the AI again: on every study or only on those without an answer.
#[tauri::command]
pub async fn process_run(
    state: State<'_, AppState>,
    uuid: String,
    only_pending: bool,
) -> CommandResult<u64> {
    enqueue(&state, &uuid, only_pending).await
}

#[tauri::command]
pub async fn run_studies(state: State<'_, AppState>, uuid: String) -> CommandResult<Vec<RunStudy>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.run_studies(&uuid).await?)
}

#[tauri::command]
pub async fn get_extraction_study(
    state: State<'_, AppState>,
    run: String,
    study: String,
) -> CommandResult<ExtractionDetail> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.extraction_detail(&run, &study).await?)
}

#[tauri::command]
pub async fn save_extraction_values(
    state: State<'_, AppState>,
    run: String,
    study: String,
    values: Vec<ValueInput>,
) -> CommandResult<()> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?
        .save_extraction_values(&run, &study, &values)
        .await?)
}

#[tauri::command]
pub async fn get_quality_study(
    state: State<'_, AppState>,
    run: String,
    study: String,
) -> CommandResult<QualityDetail> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.quality_detail(&run, &study).await?)
}

/// Saves the person's scores and returns the study's total.
#[tauri::command]
pub async fn save_quality_scores(
    state: State<'_, AppState>,
    run: String,
    study: String,
    scores: Vec<ScoreInput>,
) -> CommandResult<f64> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?
        .save_quality_scores(&run, &study, &scores)
        .await?)
}

/// Suggested path for the run's spreadsheet, in the project's `exports/` folder.
#[tauri::command]
pub async fn run_export_path(state: State<'_, AppState>, uuid: String) -> CommandResult<PathBuf> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    let run = store.run(&uuid).await?.run;
    Ok(store.root().join("exports").join(run_export_name(&run)))
}

fn cell(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// The run's spreadsheet: for extraction, the "Extraction Data" sheet (`downloadExtractionData`);
/// for quality, "Quality assessment" and "Questions" (`download`). Returns how many studies.
#[tauri::command]
pub async fn export_run(
    state: State<'_, AppState>,
    uuid: String,
    path: PathBuf,
) -> CommandResult<usize> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    let phase = store.run(&uuid).await?.run.phase;
    match phase {
        RunPhase::Extraction => {
            let sheet = store.extraction_sheet(&uuid).await?;
            drop(guard);
            let count = sheet.rows.len();
            tokio::task::spawn_blocking(move || {
                let headers: Vec<&str> = sheet.headers.iter().map(String::as_str).collect();
                write_xlsx(
                    &path,
                    &Table {
                        sheet: "Extraction Data",
                        headers: &headers,
                        rows: sheet.rows,
                        wrapped: &[(1, 50.0)],
                        numeric: &[],
                    },
                )
            })
            .await
            .map_err(io)?
            .map_err(io)?;
            Ok(count)
        }
        RunPhase::Quality => {
            let sheet = store.quality_sheet(&uuid).await?;
            drop(guard);
            let count = sheet.rows.len();
            let questions = (sheet.headers.len() - 4) / 2;
            tokio::task::spawn_blocking(move || {
                let headers: Vec<&str> = sheet.headers.iter().map(String::as_str).collect();
                let numeric: Vec<u16> = (2..(4 + questions))
                    .filter_map(|c| u16::try_from(c).ok())
                    .collect();
                let rows = sheet
                    .rows
                    .iter()
                    .map(|r| r.iter().map(cell).collect())
                    .collect();
                let legend_headers: Vec<String> = sheet.legend[0].iter().map(cell).collect();
                let legend_headers: Vec<&str> = legend_headers.iter().map(String::as_str).collect();
                let legend = sheet.legend[1..]
                    .iter()
                    .map(|r| r.iter().map(cell).collect())
                    .collect();
                write_xlsx_sheets(
                    &path,
                    &[
                        Table {
                            sheet: "Quality assessment",
                            headers: &headers,
                            rows,
                            wrapped: &[(1, 50.0)],
                            numeric: &numeric,
                        },
                        Table {
                            sheet: "Questions",
                            headers: &legend_headers,
                            rows: legend,
                            wrapped: &[],
                            numeric: &[3],
                        },
                    ],
                )
            })
            .await
            .map_err(io)?
            .map_err(io)?;
            Ok(count)
        }
    }
}
