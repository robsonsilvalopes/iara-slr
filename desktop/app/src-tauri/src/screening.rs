//! Commands for the initial (Phase 4) and final (Phase 5) selections: human and AI screenings,
//! study decisions, sample calibration, exchange of screenings between reviewers, and the
//! spreadsheets.

use std::path::PathBuf;

use alr_domain::calibration::{Agreement, CalibrationSettings};
use alr_domain::screening::{Origin, ScreeningInput, ScreeningPhase};
use alr_domain::studies::Study;
use alr_io::{write_xlsx, write_xlsx_sheets, Table};
use alr_jobs::screening_task;
use alr_store::{
    parse_screening_file, screening_file_name, CalibrationState, CriteriaPhase, IncludeNaOutcome,
    NewScreening, ProjectStore, ScreenedStudy, Screening, ScreeningImportResult, ScreeningSummary,
    StudyCriteria, StudyScreening,
};
use serde::Serialize;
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

/// Queues the studies of an AI screening. With `only_pending`, only those without a decision; tasks
/// that already finished go back to the queue. Returns how many were queued.
async fn enqueue(state: &AppState, screening: &str, only_pending: bool) -> CommandResult<u64> {
    let (targets, provider, phase) = {
        let guard = state.project.lock().await;
        let store = store_of(&guard)?;
        let sc = store.screening(screening).await?.screening;
        let Some(provider) = sc.kind.provider() else {
            return Ok(0);
        };
        (
            store.screening_targets(screening, only_pending).await?,
            provider,
            sc.phase,
        )
    };
    if targets.is_empty() {
        return Ok(0);
    }
    let tasks: Vec<_> = targets
        .iter()
        .map(|study| screening_task(phase, screening, study, provider.as_str()))
        .collect();
    with_executor(state, async |e| Ok(e.requeue(&tasks).await?)).await
}

// ---------------------------------------------------------------- screenings

#[tauri::command]
pub async fn list_screenings(
    state: State<'_, AppState>,
    phase: ScreeningPhase,
) -> CommandResult<Vec<ScreeningSummary>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.screenings(phase).await?)
}

/// Creates the screening; an AI one starts running right away, as on the web.
#[tauri::command]
pub async fn add_screening(
    state: State<'_, AppState>,
    phase: ScreeningPhase,
    input: ScreeningInput,
) -> CommandResult<Screening> {
    let (model_name, model_reasoning) = match (input.kind.provider(), &input.model_id) {
        (Some(provider), Some(id)) => match state.models().find(provider, id) {
            Some(m) => (Some(m.name.clone()), m.model_json.get("reasoning").cloned()),
            None => (None, None),
        },
        _ => (None, None),
    };
    let screening = {
        let guard = state.project.lock().await;
        store_of(&guard)?
            .add_screening(
                phase,
                NewScreening {
                    input,
                    model_name,
                    model_reasoning,
                },
            )
            .await?
    };
    if screening.kind.is_ai() {
        enqueue(&state, &screening.uuid, false).await?;
    }
    Ok(screening)
}

#[tauri::command]
pub async fn update_screening_date(
    state: State<'_, AppState>,
    uuid: String,
    date: String,
) -> CommandResult<Screening> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?
        .update_screening_date(&uuid, &date)
        .await?)
}

/// Deletes the screening: its tasks leave the queue first.
#[tauri::command]
pub async fn delete_screening(state: State<'_, AppState>, uuid: String) -> CommandResult<()> {
    with_executor(&state, async |e| {
        e.cancel_group(&uuid).await?;
        e.store().delete_group(&uuid).await?;
        Ok(())
    })
    .await?;
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.delete_screening(&uuid).await?)
}

/// Runs the AI screening again: on every study or only on those without a decision.
#[tauri::command]
pub async fn process_screening(
    state: State<'_, AppState>,
    uuid: String,
    only_pending: bool,
) -> CommandResult<u64> {
    enqueue(&state, &uuid, only_pending).await
}

#[tauri::command]
pub async fn set_screening_decision(
    state: State<'_, AppState>,
    screening: String,
    study: String,
    status: Option<bool>,
    criteria: Vec<String>,
) -> CommandResult<()> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?
        .set_screening_decision(&screening, &study, status, &criteria)
        .await?)
}

#[tauri::command]
pub async fn study_screenings(
    state: State<'_, AppState>,
    phase: ScreeningPhase,
    study: String,
) -> CommandResult<Vec<StudyScreening>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.study_screenings(phase, &study).await?)
}

/// The studies of a screening with its decision and criteria (the screening's screen).
#[tauri::command]
pub async fn screening_studies(
    state: State<'_, AppState>,
    uuid: String,
) -> CommandResult<Vec<ScreenedStudy>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.screening_studies(&uuid).await?)
}

#[tauri::command]
pub async fn compare_screenings(
    state: State<'_, AppState>,
    first: String,
    second: String,
) -> CommandResult<Agreement> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?
        .compare_screenings(&first, &second)
        .await?)
}

// ---------------------------------------------------------------- study decision

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitialDetail {
    pub study: Study,
    pub criteria: StudyCriteria,
    pub origin: Option<Origin>,
    pub comment: Option<String>,
}

async fn initial_detail(store: &ProjectStore, uuid: &str) -> CommandResult<InitialDetail> {
    let (origin, comment) = store.initial_note(uuid).await?;
    Ok(InitialDetail {
        study: store.study(uuid).await?,
        criteria: store.study_criteria(uuid, CriteriaPhase::Initial).await?,
        origin,
        comment,
    })
}

#[tauri::command]
pub async fn get_initial_study(
    state: State<'_, AppState>,
    uuid: String,
) -> CommandResult<InitialDetail> {
    let guard = state.project.lock().await;
    initial_detail(store_of(&guard)?, &uuid).await
}

#[tauri::command]
pub async fn set_initial_decision(
    state: State<'_, AppState>,
    uuid: String,
    status: Option<bool>,
    criteria: Vec<String>,
    comment: Option<String>,
) -> CommandResult<InitialDetail> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    store
        .set_initial_decision(&uuid, status, &criteria, comment.as_deref())
        .await?;
    initial_detail(store, &uuid).await
}

#[tauri::command]
pub async fn include_initial_na(
    state: State<'_, AppState>,
    confirm_flagged: bool,
) -> CommandResult<IncludeNaOutcome> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?
        .include_initial_na(confirm_flagged)
        .await?)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinalDetail {
    pub study: Study,
    pub criteria: StudyCriteria,
    pub comment: Option<String>,
}

async fn final_detail(store: &ProjectStore, uuid: &str) -> CommandResult<FinalDetail> {
    Ok(FinalDetail {
        study: store.study(uuid).await?,
        criteria: store.study_criteria(uuid, CriteriaPhase::Final).await?,
        comment: store.final_note(uuid).await?,
    })
}

#[tauri::command]
pub async fn get_final_study(
    state: State<'_, AppState>,
    uuid: String,
) -> CommandResult<FinalDetail> {
    let guard = state.project.lock().await;
    final_detail(store_of(&guard)?, &uuid).await
}

#[tauri::command]
pub async fn set_final_decision(
    state: State<'_, AppState>,
    uuid: String,
    status: Option<bool>,
    criteria: Vec<String>,
    comment: Option<String>,
) -> CommandResult<FinalDetail> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    store
        .set_final_decision(&uuid, status, &criteria, comment.as_deref())
        .await?;
    final_detail(store, &uuid).await
}

// ---------------------------------------------------------------- calibration

#[tauri::command]
pub async fn calibration_state(state: State<'_, AppState>) -> CommandResult<CalibrationState> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.calibration_state().await?)
}

#[tauri::command]
pub async fn draw_calibration(
    state: State<'_, AppState>,
    fraction: f64,
    seed: Option<i64>,
) -> CommandResult<CalibrationState> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.draw_calibration(fraction, seed).await?)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Enlarged {
    pub added: usize,
    pub state: CalibrationState,
}

#[tauri::command]
pub async fn enlarge_calibration(
    state: State<'_, AppState>,
    fraction: f64,
) -> CommandResult<Enlarged> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    let added = store.enlarge_calibration(fraction).await?;
    Ok(Enlarged {
        added,
        state: store.calibration_state().await?,
    })
}

#[tauri::command]
pub async fn delete_calibration(state: State<'_, AppState>) -> CommandResult<CalibrationState> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    store.delete_calibration().await?;
    Ok(store.calibration_state().await?)
}

#[tauri::command]
pub async fn save_calibration_settings(
    state: State<'_, AppState>,
    settings: CalibrationSettings,
) -> CommandResult<CalibrationState> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    store.save_calibration_settings(settings).await?;
    Ok(store.calibration_state().await?)
}

/// Applies the configuration to the rest and queues the runs.
#[tauri::command]
pub async fn apply_calibration(
    state: State<'_, AppState>,
    screening: String,
    confirm_borderline: bool,
    runs: u32,
) -> CommandResult<CalibrationState> {
    let created = {
        let guard = state.project.lock().await;
        store_of(&guard)?
            .apply_calibration(&screening, confirm_borderline, runs)
            .await?
    };
    for uuid in &created {
        enqueue(&state, uuid, false).await?;
    }
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.calibration_state().await?)
}

#[tauri::command]
pub async fn consolidate_calibration(
    state: State<'_, AppState>,
) -> CommandResult<CalibrationState> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    store.consolidate_calibration().await?;
    Ok(store.calibration_state().await?)
}

// ---------------------------------------------------------------- files

fn stamp() -> String {
    jiff::ZonedDateTime::now()
        .strftime("%Y-%m-%d_%H%M%S")
        .to_string()
}

/// Suggested path for a file in the project's `exports/` folder.
#[tauri::command]
pub async fn screening_export_path(
    state: State<'_, AppState>,
    kind: String,
    screening: Option<String>,
) -> CommandResult<PathBuf> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    let name = match (kind.as_str(), screening) {
        ("screeningXlsx", Some(uuid)) => {
            let sc = store.screening(&uuid).await?.screening;
            format!(
                "{}_screening_{}_studies_{}.xlsx",
                sc.phase.as_str(),
                sc.number,
                stamp()
            )
        }
        ("screeningFile", Some(uuid)) => {
            screening_file_name(&store.screening(&uuid).await?.screening.name)
        }
        ("initialIncluded", _) => format!("initial_selection_{}.xlsx", stamp()),
        ("finalIncluded", _) => format!("final_selection_{}.xlsx", stamp()),
        _ => return Err(CommandError::new("notFound", "export type")),
    };
    Ok(store.root().join("exports").join(name))
}

/// Spreadsheet of a screening (`downloadStudiesXls`): "Studies" sheet and "Screening" sheet with
/// the configuration.
#[tauri::command]
pub async fn export_screening_xlsx(
    state: State<'_, AppState>,
    uuid: String,
    path: PathBuf,
) -> CommandResult<usize> {
    let (sc, rows) = {
        let guard = state.project.lock().await;
        store_of(&guard)?.screening_export(&uuid).await?
    };
    let opt = |v: Option<i64>| v.map(|n| n.to_string()).unwrap_or_default();
    let preview = |v: Option<String>| v.map(|t| t.chars().take(500).collect()).unwrap_or_default();
    let studies: Vec<Vec<String>> = rows
        .into_iter()
        .map(|r| {
            vec![
                r.custom_id,
                r.title,
                match r.status {
                    None => "N/A".into(),
                    Some(true) => "Included".into(),
                    Some(false) => "Excluded".into(),
                },
                opt(r.duration_ms),
                opt(r.input_tokens),
                opt(r.output_tokens),
                opt(r.reasoning_tokens),
                opt(r.total_tokens),
                r.cost.map(|c| c.to_string()).unwrap_or_default(),
                preview(r.input_ai),
                preview(r.output_ai),
            ]
        })
        .collect();
    let count = studies.len();
    let effort = if sc.kind == alr_domain::screening::ScreeningKind::OpenRouter {
        sc.reasoning_effort
            .map(|e| e.as_str().to_string())
            .unwrap_or_else(|| "Not sent (model default)".into())
    } else {
        "-".into()
    };
    let mut config = vec![
        vec!["Name".into(), sc.name.clone()],
        vec!["Type".into(), sc.kind.web_type().into()],
        vec![
            "AI Model".into(),
            sc.model_name.clone().unwrap_or("-".into()),
        ],
        vec![
            "Template".into(),
            sc.template_name.clone().unwrap_or("-".into()),
        ],
        vec![
            "Temperature".into(),
            sc.temperature
                .map(|t| t.to_string())
                .unwrap_or("Not recorded".into()),
        ],
        vec!["Reasoning Effort".into(), effort],
        vec![
            "Responsible".into(),
            sc.reviewer_name.clone().unwrap_or("-".into()),
        ],
        vec!["Date".into(), sc.date.clone()],
    ];
    if sc.phase == ScreeningPhase::Initial {
        config.push(vec!["Scope".into(), sc.scope.as_str().into()]);
    }
    tokio::task::spawn_blocking(move || {
        write_xlsx_sheets(
            &path,
            &[
                Table {
                    sheet: "Studies",
                    headers: &[
                        "Custom ID",
                        "Title",
                        "Status",
                        "Duration (ms)",
                        "Input Tokens",
                        "Output Tokens",
                        "Reasoning Tokens",
                        "Total Tokens",
                        "Cost",
                        "Input AI (preview)",
                        "Output AI (preview)",
                    ],
                    rows: studies,
                    wrapped: &[(9, 40.0), (10, 40.0)],
                    numeric: &[],
                },
                Table {
                    sheet: "Screening",
                    headers: &[],
                    rows: config,
                    wrapped: &[],
                    numeric: &[],
                },
            ],
        )
    })
    .await
    .map_err(io)??;
    Ok(count)
}

/// Spreadsheet of the studies included in the initial selection, with the "Decision source" column.
#[tauri::command]
pub async fn export_initial_included(
    state: State<'_, AppState>,
    path: PathBuf,
) -> CommandResult<usize> {
    let studies = {
        let guard = state.project.lock().await;
        store_of(&guard)?.initial_included().await?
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
                s.decision_source,
            ]
        })
        .collect();
    let count = rows.len();
    tokio::task::spawn_blocking(move || {
        write_xlsx(
            &path,
            &Table {
                sheet: "Initial Selection",
                headers: &["ID", "Title", "DOI", "Abstract", "Link", "Decision source"],
                rows,
                wrapped: &[(3, 60.0)],
                numeric: &[],
            },
        )
    })
    .await
    .map_err(io)??;
    Ok(count)
}

/// Spreadsheet of the studies included in the final selection (`downloadFinalIncluded`).
#[tauri::command]
pub async fn export_final_included(
    state: State<'_, AppState>,
    path: PathBuf,
) -> CommandResult<usize> {
    let studies = {
        let guard = state.project.lock().await;
        store_of(&guard)?.final_included().await?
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
                sheet: "Final Selection",
                headers: &["ID", "Title", "DOI", "Abstract", "Link"],
                rows,
                wrapped: &[(3, 60.0)],
                numeric: &[],
            },
        )
    })
    .await
    .map_err(io)??;
    Ok(count)
}

/// Writes the screening's exchange file (`.alr-screening.json`).
#[tauri::command]
pub async fn export_screening_file(
    state: State<'_, AppState>,
    uuid: String,
    path: PathBuf,
) -> CommandResult<usize> {
    let file = {
        let guard = state.project.lock().await;
        store_of(&guard)?.export_screening(&uuid).await?
    };
    let count = file.studies.len();
    let text = alr_store::to_pretty_json(&serde_json::to_value(&file).map_err(io)?)?;
    tokio::fs::write(&path, text).await.map_err(io)?;
    Ok(count)
}

/// Imports another reviewer's screening.
#[tauri::command]
pub async fn import_screening_file(
    state: State<'_, AppState>,
    path: PathBuf,
) -> CommandResult<ScreeningImportResult> {
    let text = tokio::fs::read_to_string(&path).await.map_err(io)?;
    let file = parse_screening_file(&text).map_err(alr_store::StoreError::from)?;
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.import_screening(&file).await?)
}
