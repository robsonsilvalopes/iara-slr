//! Report and PRISMA 2020 commands (Phase 7): the report data, the flow with adjustments, the
//! checklist, and the exports (SVG, PNG, XLSX, and the HTML report).

use std::collections::HashMap;
use std::path::PathBuf;

use alr_domain::prisma::{Answer, FlowAdjustments, CITATION, STATUSES};
use alr_io::{write_checklist_xlsx, ChecklistLine};
use alr_store::{report_file_name, PrismaView, ProjectReport, ProjectStore};
use tauri::State;

use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

fn store_of(guard: &Option<ProjectStore>) -> CommandResult<&ProjectStore> {
    guard.as_ref().ok_or_else(CommandError::no_project)
}

fn io(e: impl std::fmt::Display) -> CommandError {
    CommandError::new("io", e.to_string())
}

#[tauri::command]
pub async fn project_report(state: State<'_, AppState>) -> CommandResult<ProjectReport> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.project_report().await?)
}

#[tauri::command]
pub async fn prisma_view(state: State<'_, AppState>) -> CommandResult<PrismaView> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.prisma_view().await?)
}

#[tauri::command]
pub async fn save_prisma_flow(
    state: State<'_, AppState>,
    adjustments: FlowAdjustments,
) -> CommandResult<PrismaView> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.save_prisma_flow(adjustments).await?)
}

/// Saves the answers; returns how many items are answered.
#[tauri::command]
pub async fn save_prisma_checklist(
    state: State<'_, AppState>,
    items: HashMap<String, Answer>,
) -> CommandResult<usize> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.save_prisma_checklist(items).await?)
}

/// Where to suggest saving an export: `flowSvg`, `flowPng`, `checklist`, or `report`.
#[tauri::command]
pub async fn report_export_path(
    state: State<'_, AppState>,
    kind: String,
) -> CommandResult<PathBuf> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    let name = store.info().await?.name;
    let (prefix, ext) = match kind.as_str() {
        "flowSvg" => ("prisma-flow", "svg"),
        "flowPng" => ("prisma-flow", "png"),
        "checklist" => ("prisma-checklist", "xlsx"),
        "report" => ("report", "html"),
        _ => return Err(CommandError::new("io", "unknown export type")),
    };
    Ok(store
        .root()
        .join("exports")
        .join(report_file_name(&name, prefix, ext)))
}

/// The diagram with the project name at the top, like the web's "Download SVG".
#[tauri::command]
pub async fn export_prisma_svg(state: State<'_, AppState>, path: PathBuf) -> CommandResult<()> {
    let svg = {
        let guard = state.project.lock().await;
        store_of(&guard)?.prisma_svg(true).await?
    };
    tokio::fs::write(&path, svg).await.map_err(io)
}

#[tauri::command]
pub async fn export_prisma_checklist(
    state: State<'_, AppState>,
    path: PathBuf,
) -> CommandResult<()> {
    let (name, rows) = {
        let guard = state.project.lock().await;
        let store = store_of(&guard)?;
        (store.info().await?.name, store.prisma_checklist().await?)
    };
    tokio::task::spawn_blocking(move || {
        let lines: Vec<ChecklistLine> = rows
            .iter()
            .map(|r| ChecklistLine {
                section: r.section,
                topic: if r.show_topic { r.topic } else { "" },
                id: r.id,
                text: r.text,
                status: STATUSES
                    .iter()
                    .find(|(k, _)| *k == r.status)
                    .map_or("", |(_, v)| v),
                location: &r.location,
                notes: &r.notes,
                suggestion: r.suggestion.as_deref().unwrap_or(""),
            })
            .collect();
        write_checklist_xlsx(
            &path,
            &format!("PRISMA 2020 checklist — {name}"),
            &lines,
            CITATION,
        )
    })
    .await
    .map_err(io)?
    .map_err(io)
}

/// Writes a file built by the interface (the diagram's PNG, the HTML report) to the path chosen in
/// the save dialog.
#[tauri::command]
pub async fn write_export_file(path: PathBuf, contents: Vec<u8>) -> CommandResult<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(ext.as_str(), "png" | "html" | "htm" | "svg") {
        return Err(CommandError::new("io", "file type not allowed"));
    }
    tokio::fs::write(&path, contents).await.map_err(io)
}
