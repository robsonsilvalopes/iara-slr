import { invoke } from "@tauri-apps/api/core";
import type {
  FlowAdjustments,
  PrismaView,
  ProjectReport,
  ReportExportKind,
  ExtractionDetail,
  ExtractionField,
  FieldInput,
  FieldView,
  QualityDetail,
  QuestionInput,
  QuestionView,
  Run,
  RunPhase,
  RunStudy,
  RunSummary,
  Agreement,
  CalibrationSettings,
  CalibrationState,
  IncludeNaOutcome,
  FinalDetail,
  InitialDetail,
  OpenAccessStatus,
  Screening,
  ScreeningPhase,
  ScreeningImportResult,
  ScreeningInput,
  ScreeningSummary,
  ScreenedStudy,
  StudyScreening,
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
  RemoteProject,
  Resolution,
  ServersView,
  ServerTest,
  SyncConflict,
  SyncDefaults,
  SyncHistoryEntry,
  SyncPreferences,
  SyncReport,
  SyncStatus,
} from "./types";

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),

  listServers: () => invoke<ServersView>("list_servers"),
  addServer: (name: string, url: string) => invoke<ServersView>("add_server", { name, url }),
  removeServer: (id: string) => invoke<ServersView>("remove_server", { id }),
  saveSyncDefaults: (defaults: SyncDefaults) =>
    invoke<ServersView>("save_sync_defaults", { defaults }),
  testServer: (id: string) => invoke<ServerTest>("test_server", { id }),
  connectServer: (id: string) => invoke<ServersView>("connect_server", { id }),
  cancelConnect: () => invoke<void>("cancel_connect"),
  disconnectServer: (id: string) => invoke<ServersView>("disconnect_server", { id }),
  remoteProjects: (id: string) => invoke<RemoteProject[]>("remote_projects", { id }),
  cloneRemoteProject: (id: string, projectUuid: string, parent: string) =>
    invoke<ProjectView>("clone_remote_project", { id, projectUuid, parent }),
  syncStatus: () => invoke<SyncStatus>("sync_status"),
  linkProject: (id: string) => invoke<SyncReport>("link_project", { id }),
  syncNow: () => invoke<SyncReport | null>("sync_now"),
  setSyncPreferences: (prefs: SyncPreferences) =>
    invoke<SyncStatus>("set_sync_preferences", { prefs }),
  unlinkProject: () => invoke<void>("unlink_project"),
  syncConflicts: () => invoke<SyncConflict[]>("sync_conflicts"),
  resolveSyncConflict: (id: number, resolution: Resolution) =>
    invoke<SyncConflict[]>("resolve_sync_conflict", { input: { id, resolution } }),
  syncHistory: () => invoke<SyncHistoryEntry[]>("sync_history"),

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

  listScreenings: (phase: ScreeningPhase) => invoke<ScreeningSummary[]>("list_screenings", { phase }),
  addScreening: (phase: ScreeningPhase, input: ScreeningInput) =>
    invoke<Screening>("add_screening", { phase, input }),
  updateScreeningDate: (uuid: string, date: string) =>
    invoke<Screening>("update_screening_date", { uuid, date }),
  deleteScreening: (uuid: string) => invoke<void>("delete_screening", { uuid }),
  processScreening: (uuid: string, onlyPending: boolean) =>
    invoke<number>("process_screening", { uuid, onlyPending }),
  setScreeningDecision: (screening: string, study: string, status: boolean | null, criteria: string[]) =>
    invoke<void>("set_screening_decision", { screening, study, status, criteria }),
  screeningStudies: (uuid: string) => invoke<ScreenedStudy[]>("screening_studies", { uuid }),
  studyScreenings: (phase: ScreeningPhase, study: string) =>
    invoke<StudyScreening[]>("study_screenings", { phase, study }),
  compareScreenings: (first: string, second: string) =>
    invoke<Agreement>("compare_screenings", { first, second }),
  getInitialStudy: (uuid: string) => invoke<InitialDetail>("get_initial_study", { uuid }),
  setInitialDecision: (uuid: string, status: boolean | null, criteria: string[], comment: string | null) =>
    invoke<InitialDetail>("set_initial_decision", { uuid, status, criteria, comment }),
  includeInitialNa: (confirmFlagged: boolean) =>
    invoke<IncludeNaOutcome>("include_initial_na", { confirmFlagged }),
  calibrationState: () => invoke<CalibrationState>("calibration_state"),
  drawCalibration: (fraction: number, seed: number | null) =>
    invoke<CalibrationState>("draw_calibration", { fraction, seed }),
  enlargeCalibration: (fraction: number) =>
    invoke<{ added: number; state: CalibrationState }>("enlarge_calibration", { fraction }),
  deleteCalibration: () => invoke<CalibrationState>("delete_calibration"),
  saveCalibrationSettings: (settings: CalibrationSettings) =>
    invoke<CalibrationState>("save_calibration_settings", { settings }),
  applyCalibration: (screening: string, confirmBorderline: boolean, runs: number) =>
    invoke<CalibrationState>("apply_calibration", { screening, confirmBorderline, runs }),
  consolidateCalibration: () => invoke<CalibrationState>("consolidate_calibration"),
  screeningExportPath: (
    kind: "screeningXlsx" | "screeningFile" | "initialIncluded" | "finalIncluded",
    screening: string | null,
  ) =>
    invoke<string>("screening_export_path", { kind, screening }),
  exportScreeningXlsx: (uuid: string, path: string) =>
    invoke<number>("export_screening_xlsx", { uuid, path }),
  exportInitialIncluded: (path: string) => invoke<number>("export_initial_included", { path }),
  getFinalStudy: (uuid: string) => invoke<FinalDetail>("get_final_study", { uuid }),
  setFinalDecision: (uuid: string, status: boolean | null, criteria: string[], comment: string | null) =>
    invoke<FinalDetail>("set_final_decision", { uuid, status, criteria, comment }),
  exportFinalIncluded: (path: string) => invoke<number>("export_final_included", { path }),
  openAccessStatus: () => invoke<OpenAccessStatus>("open_access_status"),
  startOpenAccessSearch: () => invoke<number>("start_open_access_search"),
  cancelOpenAccessSearch: () => invoke<number>("cancel_open_access_search"),
  studyPdfBytes: (uuid: string) => invoke<ArrayBuffer>("study_pdf_bytes", { uuid }),
  listExtractionFields: () => invoke<FieldView[]>("list_extraction_fields"),
  addExtractionField: (input: FieldInput) => invoke<ExtractionField>("add_extraction_field", { input }),
  updateExtractionField: (uuid: string, input: FieldInput) =>
    invoke<ExtractionField>("update_extraction_field", { uuid, input }),
  deleteExtractionField: (uuid: string) => invoke<void>("delete_extraction_field", { uuid }),
  listQualityQuestions: () => invoke<QuestionView[]>("list_quality_questions"),
  addQualityQuestion: (input: QuestionInput) => invoke<string>("add_quality_question", { input }),
  updateQualityQuestion: (uuid: string, input: QuestionInput) =>
    invoke<void>("update_quality_question", { uuid, input }),
  deleteQualityQuestion: (uuid: string) => invoke<void>("delete_quality_question", { uuid }),
  listRuns: (phase: RunPhase) => invoke<RunSummary[]>("list_runs", { phase }),
  getRun: (uuid: string) => invoke<RunSummary>("get_run", { uuid }),
  addRun: (phase: RunPhase, input: ScreeningInput) => invoke<Run>("add_run", { phase, input }),
  deleteRun: (uuid: string) => invoke<void>("delete_run", { uuid }),
  processRun: (uuid: string, onlyPending: boolean) => invoke<number>("process_run", { uuid, onlyPending }),
  runStudies: (uuid: string) => invoke<RunStudy[]>("run_studies", { uuid }),
  getExtractionStudy: (run: string, study: string) =>
    invoke<ExtractionDetail>("get_extraction_study", { run, study }),
  saveExtractionValues: (run: string, study: string, values: { field: string; value: string | null }[]) =>
    invoke<void>("save_extraction_values", { run, study, values }),
  getQualityStudy: (run: string, study: string) => invoke<QualityDetail>("get_quality_study", { run, study }),
  saveQualityScores: (
    run: string,
    study: string,
    scores: { question: string; score: number | null; justification: string | null }[],
  ) => invoke<number>("save_quality_scores", { run, study, scores }),
  runExportPath: (uuid: string) => invoke<string>("run_export_path", { uuid }),
  exportRun: (uuid: string, path: string) => invoke<number>("export_run", { uuid, path }),
  projectReport: () => invoke<ProjectReport>("project_report"),
  prismaView: () => invoke<PrismaView>("prisma_view"),
  savePrismaFlow: (adjustments: FlowAdjustments) => invoke<PrismaView>("save_prisma_flow", { adjustments }),
  savePrismaChecklist: (items: Record<string, { status: string; location: string; notes: string }>) =>
    invoke<number>("save_prisma_checklist", { items }),
  reportExportPath: (kind: ReportExportKind) => invoke<string>("report_export_path", { kind }),
  exportPrismaSvg: (path: string) => invoke<void>("export_prisma_svg", { path }),
  exportPrismaChecklist: (path: string) => invoke<void>("export_prisma_checklist", { path }),
  writeExportFile: (path: string, contents: Uint8Array) =>
    invoke<void>("write_export_file", { path, contents: Array.from(contents) }),
  exportScreeningFile: (uuid: string, path: string) =>
    invoke<number>("export_screening_file", { uuid, path }),
  importScreeningFile: (path: string) =>
    invoke<ScreeningImportResult>("import_screening_file", { path }),
};

export function isCommandError(value: unknown): value is CommandError {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as CommandError).code === "string" &&
    typeof (value as CommandError).message === "string"
  );
}
