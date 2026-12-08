import { invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  AvailableModel,
  AutoDuplicatesResult,
  BulkPdfResult,
  CatalogView,
  CommandError,
  CopyableTemplate,
  DuplicateMatch,
  FrameworkDefinition,
  FrameworkInput,
  FrameworkView,
  ImportPreview,
  ImportResult,
  MarkdownStatus,
  ModelTest,
  ModelTestResult,
  NumberedInput,
  NumberedItem,
  NumberedKind,
  OllamaView,
  ProjectInfoUpdate,
  ProjectView,
  Provider,
  RecentView,
  SearchImportResult,
  SearchItem,
  SearchResultPage,
  SearchString,
  SearchStringInput,
  SecretKey,
  Section,
  SettingsUpdate,
  SettingsView,
  Study,
  StudyDetail,
  StudyFilePreview,
  StudyImportResult,
  StudyInput,
  StudyPage,
  StudyQuery,
  TaskGroup,
  Template,
  TemplateInput,
  TemplateType,
  TemplateTypeInfo,
} from "./types";

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),

  getSettings: () => invoke<SettingsView>("get_settings"),
  saveSettings: (update: SettingsUpdate) => invoke<SettingsView>("save_settings", { update }),
  setSecret: (key: SecretKey, value: string) => invoke<SettingsView>("set_secret", { key, value }),
  deleteSecret: (key: SecretKey) => invoke<SettingsView>("delete_secret", { key }),

  listRecent: () => invoke<RecentView[]>("list_recent"),
  forgetRecent: (path: string) => invoke<RecentView[]>("forget_recent", { path }),

  createProject: (parent: string, name: string) =>
    invoke<ProjectView>("create_project", { parent, name }),
  openProject: (path: string) => invoke<ProjectView>("open_project", { path }),
  closeProject: () => invoke<void>("close_project"),
  currentProject: () => invoke<ProjectView | null>("current_project"),
  updateProjectInfo: (update: ProjectInfoUpdate) =>
    invoke<ProjectView>("update_project_info", { update }),
  refreshProject: () => invoke<ProjectView>("refresh_project"),

  listNumbered: (kind: NumberedKind) => invoke<NumberedItem[]>("list_numbered", { kind }),
  saveNumbered: (kind: NumberedKind, uuid: string | null, input: NumberedInput) =>
    invoke<NumberedItem[]>("save_numbered", { kind, uuid, input }),
  deleteNumbered: (kind: NumberedKind, uuid: string) =>
    invoke<NumberedItem[]>("delete_numbered", { kind, uuid }),

  listSearchStrings: () => invoke<SearchString[]>("list_search_strings"),
  saveSearchString: (uuid: string | null, input: SearchStringInput) =>
    invoke<SearchString[]>("save_search_string", { uuid, input }),
  deleteSearchString: (uuid: string) => invoke<SearchString[]>("delete_search_string", { uuid }),

  templateTypes: () => invoke<TemplateTypeInfo[]>("template_types"),
  listTemplates: () => invoke<Template[]>("list_templates"),
  saveTemplate: (uuid: string | null, input: TemplateInput) =>
    invoke<Template[]>("save_template", { uuid, input }),
  deleteTemplate: (uuid: string) => invoke<Template[]>("delete_template", { uuid }),
  copyableTemplates: (kind: TemplateType, extra: string | null) =>
    invoke<CopyableTemplate[]>("copyable_templates", { kind, extra }),
  copyTemplate: (projectPath: string, uuid: string) =>
    invoke<Template[]>("copy_template", { projectPath, uuid }),

  frameworkDefinitions: () => invoke<FrameworkDefinition[]>("framework_definitions"),
  getFramework: () => invoke<FrameworkView>("get_framework"),
  saveFramework: (input: FrameworkInput) => invoke<FrameworkView>("save_framework", { input }),

  exportDefaultPath: () => invoke<string>("export_default_path"),
  exportPlanning: (sections: Section[], path: string) =>
    invoke<string>("export_planning", { sections, path }),
  importPreview: (path: string) => invoke<ImportPreview>("import_preview", { path }),
  importPlanning: (path: string, sections: Section[]) =>
    invoke<ImportResult>("import_planning", { path, sections }),
  createProjectFromExport: (parent: string, name: string, file: string) =>
    invoke<ImportResult>("create_project_from_export", { parent, name, file }),

  studyPage: (query: StudyQuery) => invoke<StudyPage>("study_page", { query }),
  studyUuids: (query: StudyQuery) => invoke<string[]>("study_uuids", { query }),
  studyDatabases: () => invoke<string[]>("study_databases"),
  getStudy: (uuid: string) => invoke<StudyDetail>("get_study", { uuid }),
  saveStudy: (uuid: string | null, input: StudyInput) =>
    invoke<Study>("save_study", { uuid, input }),
  deleteStudy: (uuid: string) => invoke<void>("delete_study", { uuid }),
  previewStudyFile: (path: string) => invoke<StudyFilePreview>("preview_study_file", { path }),
  importStudyFile: (path: string, searchStringUuid: string) =>
    invoke<StudyImportResult>("import_study_file", { path, searchStringUuid }),
  attachStudyPdf: (uuid: string, path: string) =>
    invoke<Study>("attach_study_pdf", { uuid, path }),
  removeStudyPdf: (uuid: string) => invoke<Study>("remove_study_pdf", { uuid }),
  openStudyPdf: (uuid: string) => invoke<void>("open_study_pdf", { uuid }),
  attachPdfsByName: (paths: string[]) => invoke<BulkPdfResult>("attach_pdfs_by_name", { paths }),
  markdownStatus: () => invoke<MarkdownStatus>("markdown_status"),
  studyMarkdown: (uuid: string) => invoke<string>("study_markdown", { uuid }),
  regenerateMarkdown: (uuid: string) => invoke<Study>("regenerate_markdown", { uuid }),
  retryMarkdownFailures: () => invoke<MarkdownStatus>("retry_markdown_failures"),

  openRouterCatalog: (refresh: boolean) => invoke<CatalogView>("openrouter_catalog", { refresh }),
  ollamaModels: () => invoke<OllamaView>("ollama_models"),
  availableModels: () => invoke<AvailableModel[]>("available_models"),
  addAvailableModel: (provider: Provider, modelId: string) =>
    invoke<AvailableModel[]>("add_available_model", { provider, modelId }),
  removeAvailableModel: (provider: Provider, modelId: string) =>
    invoke<AvailableModel[]>("remove_available_model", { provider, modelId }),
  testModel: (test: ModelTest) => invoke<ModelTestResult>("test_model", { test }),

  taskGroups: () => invoke<TaskGroup[]>("task_groups"),
  cancelTaskGroup: (groupUuid: string) => invoke<number>("cancel_task_group", { groupUuid }),
  retryTaskGroup: (groupUuid: string) => invoke<number>("retry_task_group", { groupUuid }),
  searchDatabase: (searchStringUuid: string, query: string, page: number) =>
    invoke<SearchResultPage>("search_database", { searchStringUuid, query, page }),
  importSearchResults: (searchStringUuid: string, items: SearchItem[]) =>
    invoke<SearchImportResult>("import_search_results", { searchStringUuid, items }),
  setDuplicatesDecision: (uuid: string, status: boolean | null, criteria: string[]) =>
    invoke<Study>("set_duplicates_decision", { uuid, status, criteria }),
  autoRemoveDuplicates: () => invoke<AutoDuplicatesResult>("auto_remove_duplicates"),
  includeUnclassified: () => invoke<number>("include_unclassified"),
  duplicateMatches: (uuid: string) => invoke<DuplicateMatch[]>("duplicate_matches", { uuid }),
  includedExportPath: () => invoke<string>("included_export_path"),
  exportIncludedStudies: (path: string) => invoke<number>("export_included_studies", { path }),
};

export function isCommandError(value: unknown): value is CommandError {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as CommandError).code === "string" &&
    typeof (value as CommandError).message === "string"
  );
}
