//! Comandos do planejamento (Fase 1): listas numeradas, strings de busca, templates,
//! framework da pergunta e exportação/importação do JSON da web.

use std::path::{Path, PathBuf};

use alr_domain::exchange::{self, Preview, Section};
use alr_domain::framework::{self, DefinitionView, FrameworkInput, ProjectFramework, SearchDrafts};
use alr_domain::planning::{
    NumberedInput, NumberedItem, NumberedKind, SearchString, SearchStringInput,
};
use alr_domain::templates::{missing_required_variable, Template, TemplateInput, TemplateType};
use alr_store::{ImportedSection, ProjectStore};
use serde::Serialize;
use serde_json::{Map, Value};
use tauri::State;

use crate::commands::{project_view, replace_open_project, ProjectView};
use crate::error::{CommandError, CommandResult};
use crate::state::AppState;

/// Tamanho máximo do arquivo de importação, como na web (10 MiB).
const MAX_IMPORT_BYTES: u64 = 10 * 1024 * 1024;

fn store_of(guard: &Option<ProjectStore>) -> CommandResult<&ProjectStore> {
    guard.as_ref().ok_or_else(CommandError::no_project)
}

// ---------------------------------------------------------------- listas numeradas

#[tauri::command]
pub async fn list_numbered(
    state: State<'_, AppState>,
    kind: NumberedKind,
) -> CommandResult<Vec<NumberedItem>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.numbered_items(kind).await?)
}

#[tauri::command]
pub async fn save_numbered(
    state: State<'_, AppState>,
    kind: NumberedKind,
    uuid: Option<String>,
    input: NumberedInput,
) -> CommandResult<Vec<NumberedItem>> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    match uuid {
        Some(uuid) => store.update_numbered(kind, &uuid, input).await?,
        None => store.add_numbered(kind, input).await?,
    };
    Ok(store.numbered_items(kind).await?)
}

#[tauri::command]
pub async fn delete_numbered(
    state: State<'_, AppState>,
    kind: NumberedKind,
    uuid: String,
) -> CommandResult<Vec<NumberedItem>> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    store.delete_numbered(kind, &uuid).await?;
    Ok(store.numbered_items(kind).await?)
}

// ---------------------------------------------------------------- strings de busca

#[tauri::command]
pub async fn list_search_strings(state: State<'_, AppState>) -> CommandResult<Vec<SearchString>> {
    let guard = state.project.lock().await;
    Ok(store_of(&guard)?.search_strings().await?)
}

#[tauri::command]
pub async fn save_search_string(
    state: State<'_, AppState>,
    uuid: Option<String>,
    input: SearchStringInput,
) -> CommandResult<Vec<SearchString>> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    match uuid {
        Some(uuid) => store.update_search_string(&uuid, input).await?,
        None => store.add_search_string(input).await?,
    };
    Ok(store.search_strings().await?)
}

#[tauri::command]
pub async fn delete_search_string(
    state: State<'_, AppState>,
    uuid: String,
) -> CommandResult<Vec<SearchString>> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    store.delete_search_string(&uuid).await?;
    Ok(store.search_strings().await?)
}

// ---------------------------------------------------------------- templates

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateTypeInfo {
    #[serde(rename = "type")]
    kind: TemplateType,
    variables: &'static [&'static str],
    required_variable: Option<&'static str>,
    example: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateView {
    #[serde(flatten)]
    template: Template,
    /// Variável obrigatória que falta (a web avisa, sem bloquear).
    missing_variable: Option<&'static str>,
}

fn template_views(templates: Vec<Template>) -> Vec<TemplateView> {
    templates
        .into_iter()
        .map(|t| TemplateView {
            missing_variable: missing_required_variable(t.kind, &t.template),
            template: t,
        })
        .collect()
}

#[tauri::command]
pub fn template_types() -> Vec<TemplateTypeInfo> {
    TemplateType::ALL
        .into_iter()
        .map(|kind| TemplateTypeInfo {
            kind,
            variables: kind.variables(),
            required_variable: kind.required_variable(),
            example: kind.example(),
        })
        .collect()
}

#[tauri::command]
pub async fn list_templates(state: State<'_, AppState>) -> CommandResult<Vec<TemplateView>> {
    let guard = state.project.lock().await;
    Ok(template_views(store_of(&guard)?.templates().await?))
}

#[tauri::command]
pub async fn save_template(
    state: State<'_, AppState>,
    uuid: Option<String>,
    input: TemplateInput,
) -> CommandResult<Vec<TemplateView>> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    match uuid {
        Some(uuid) => store.update_template(&uuid, input).await?,
        None => store.add_template(input).await?,
    };
    Ok(template_views(store.templates().await?))
}

#[tauri::command]
pub async fn delete_template(
    state: State<'_, AppState>,
    uuid: String,
) -> CommandResult<Vec<TemplateView>> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    store.delete_template(&uuid).await?;
    Ok(template_views(store.templates().await?))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyableTemplate {
    project_path: String,
    project_name: String,
    uuid: String,
    name: String,
    template: String,
}

/// Templates do tipo pedido nos projetos recentes (e, se dado, num projeto escolhido pela
/// pessoa), sem o projeto aberto. Projetos que não abrem são ignorados.
#[tauri::command]
pub async fn copyable_templates(
    state: State<'_, AppState>,
    kind: TemplateType,
    extra: Option<String>,
) -> CommandResult<Vec<CopyableTemplate>> {
    let current = {
        let guard = state.project.lock().await;
        store_of(&guard)?.root().to_path_buf()
    };
    let mut projects: Vec<(PathBuf, String)> = state
        .config()
        .settings()
        .recent_projects
        .iter()
        .map(|r| (r.path.clone(), r.name.clone()))
        .collect();
    if let Some(extra) = extra {
        let path = PathBuf::from(extra);
        if !alr_store::is_project_folder(&path) {
            return Err(CommandError::new("notAProject", path.display().to_string()));
        }
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        projects.insert(0, (path, name));
    }

    let mut out = Vec::new();
    let mut seen: Vec<PathBuf> = vec![canonical(&current)];
    for (path, name) in projects {
        let key = canonical(&path);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        match alr_store::templates_of(&path).await {
            Ok(templates) => {
                out.extend(templates.into_iter().filter(|t| t.kind == kind).map(|t| {
                    CopyableTemplate {
                        project_path: path.display().to_string(),
                        project_name: name.clone(),
                        uuid: t.uuid,
                        name: t.name,
                        template: t.template,
                    }
                }))
            }
            Err(e) => tracing::warn!(path = %path.display(), error = %e, "templates not read"),
        }
    }
    out.sort_by(|a, b| {
        a.project_name
            .to_lowercase()
            .cmp(&b.project_name.to_lowercase())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

#[tauri::command]
pub async fn copy_template(
    state: State<'_, AppState>,
    project_path: String,
    uuid: String,
) -> CommandResult<Vec<TemplateView>> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    let source = PathBuf::from(project_path);
    if canonical(&source) == canonical(store.root()) {
        return Err(CommandError::new(
            "notFound",
            "the template already belongs to this project",
        ));
    }
    store.copy_template_from(&source, &uuid).await?;
    Ok(template_views(store.templates().await?))
}

// ---------------------------------------------------------------- framework

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameworkView {
    framework: ProjectFramework,
    /// Texto que entra nos prompts como `{framework}` (vazio sem elementos preenchidos).
    text: String,
    drafts: SearchDrafts,
}

fn framework_view(framework: ProjectFramework) -> FrameworkView {
    FrameworkView {
        text: framework.text(),
        drafts: framework.search_drafts(),
        framework,
    }
}

#[tauri::command]
pub fn framework_definitions() -> Vec<DefinitionView> {
    framework::definitions()
}

#[tauri::command]
pub async fn get_framework(state: State<'_, AppState>) -> CommandResult<FrameworkView> {
    let guard = state.project.lock().await;
    Ok(framework_view(store_of(&guard)?.framework().await?))
}

#[tauri::command]
pub async fn save_framework(
    state: State<'_, AppState>,
    input: FrameworkInput,
) -> CommandResult<FrameworkView> {
    let guard = state.project.lock().await;
    Ok(framework_view(
        store_of(&guard)?.save_framework(input).await?,
    ))
}

// ---------------------------------------------------------------- etapas

#[tauri::command]
pub async fn refresh_project(state: State<'_, AppState>) -> CommandResult<ProjectView> {
    let guard = state.project.lock().await;
    project_view(store_of(&guard)?).await
}

// ---------------------------------------------------------------- exportar e importar

/// Caminho sugerido para salvar: `exports/<slug>-export-AAAA-MM-DD.json` dentro do projeto.
#[tauri::command]
pub async fn export_default_path(state: State<'_, AppState>) -> CommandResult<String> {
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    let name = alr_store::export_file_name(&store.info().await?.name);
    Ok(store
        .root()
        .join("exports")
        .join(name)
        .display()
        .to_string())
}

#[tauri::command]
pub async fn export_planning(
    state: State<'_, AppState>,
    sections: Vec<Section>,
    path: String,
) -> CommandResult<String> {
    if sections.is_empty() {
        return Err(CommandError::new("noSections", "choose at least one item"));
    }
    let guard = state.project.lock().await;
    let doc = store_of(&guard)?.export_planning(&sections).await?;
    let text = alr_store::to_pretty_json(&doc)?;
    std::fs::write(&path, text).map_err(|e| CommandError::new("io", e.to_string()))?;
    tracing::info!(path = %path, "planejamento exportado");
    Ok(path)
}

fn read_export(path: &str) -> CommandResult<Map<String, Value>> {
    let meta = std::fs::metadata(path).map_err(|e| CommandError::new("io", e.to_string()))?;
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(CommandError::new(
            "fileTooLarge",
            "the file is larger than 10 MB",
        ));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|_| CommandError::new("notAnExport", "the file is not UTF-8 JSON"))?;
    Ok(
        exchange::parse(text.trim_start_matches('\u{feff}'))
            .map_err(alr_store::StoreError::from)?,
    )
}

#[tauri::command]
pub fn import_preview(path: String) -> CommandResult<Preview> {
    Ok(exchange::preview(&read_export(&path)?))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    summary: Vec<ImportedSection>,
    project: ProjectView,
}

#[tauri::command]
pub async fn import_planning(
    state: State<'_, AppState>,
    path: String,
    sections: Vec<Section>,
) -> CommandResult<ImportResult> {
    if sections.is_empty() {
        return Err(CommandError::new("noSections", "choose at least one item"));
    }
    let data = read_export(&path)?;
    let guard = state.project.lock().await;
    let store = store_of(&guard)?;
    let summary = store.import_planning(&data, &sections).await?;
    tracing::info!(path = %path, "planejamento importado");
    Ok(ImportResult {
        summary,
        project: project_view(store).await?,
    })
}

/// Cria um projeto novo com tudo o que o arquivo traz (como "New project from file" na web).
#[tauri::command]
pub async fn create_project_from_export(
    state: State<'_, AppState>,
    parent: String,
    name: String,
    file: String,
) -> CommandResult<ImportResult> {
    let data = read_export(&file)?;
    let sections: Vec<Section> = exchange::preview(&data)
        .sections
        .into_iter()
        .map(|s| s.section)
        .collect();
    if sections.is_empty() {
        return Err(alr_store::StoreError::from(exchange::ExchangeError::NothingToImport).into());
    }
    let parent = PathBuf::from(parent);
    if !parent.is_dir() {
        return Err(CommandError::new(
            "parentMissing",
            "the chosen folder does not exist",
        ));
    }
    let store = ProjectStore::create(&parent, &name, state.actor()).await?;
    let summary = match store.import_planning(&data, &sections).await {
        Ok(summary) => summary,
        Err(e) => {
            // Não deixa um projeto vazio para trás.
            let root = store.root().to_path_buf();
            store.close().await;
            if let Err(err) = std::fs::remove_dir_all(&root) {
                tracing::warn!(path = %root.display(), error = %err, "folder not removed");
            }
            return Err(e.into());
        }
    };
    let project = replace_open_project(&state, store).await?;
    Ok(ImportResult { summary, project })
}
