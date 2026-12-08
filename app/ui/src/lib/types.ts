// Tipos espelhados dos comandos Rust (app/src-tauri/src/commands.rs).

export type SecretKey =
  | "openRouterApiKey"
  | "ieeeApiKey"
  | "scopusApiKey"
  | "scopusInstToken"
  | "pubmedApiKey"
  | "coreApiKey";

export interface AppInfo {
  version: string;
  configDir: string;
  logDir: string;
  projectFormat: string;
}

export interface ReviewerProfile {
  uuid: string;
  name: string;
  initials: string | null;
}

export interface SettingsView {
  reviewer: ReviewerProfile;
  ollamaUrl: string;
  contactEmail: string | null;
  language: string | null;
  secrets: { key: SecretKey; saved: boolean }[];
  secretStoreError: string | null;
}

export interface SettingsUpdate {
  reviewerName: string;
  reviewerInitials: string | null;
  ollamaUrl: string;
  contactEmail: string | null;
  language: string | null;
}

export interface RecentView {
  path: string;
  name: string;
  lastOpened: string;
  available: boolean;
}

export interface ProjectInfo {
  uuid: string;
  name: string;
  description: string | null;
  objective: string | null;
  researchTimeInterval: string | null;
  area: string | null;
  typeOfPublication: string | null;
  qualityAssessment: boolean;
  sampleCalibration: boolean;
  createdAt: string;
  updatedAt: string;
}

export type ProjectInfoUpdate = Omit<ProjectInfo, "uuid" | "createdAt" | "updatedAt">;

export type StepGroup = "planning" | "conducting" | "reporting";

export interface ReviewStep {
  key: string;
  group: StepGroup;
  availableInPhase: number;
  optionalQuality: boolean;
}

export type TemplateType = "initial" | "final" | "extraction" | "quality";

export type StepDetail =
  | { kind: "complete" }
  | { kind: "missingInfo"; fields: string[] }
  | { kind: "noFramework" }
  | { kind: "framework"; name: string; pending: number }
  | { kind: "count"; count: number }
  | { kind: "templates"; counts: [TemplateType, number][] }
  | { kind: "duplicates"; total: number; unclassified: number; removed: number }
  | { kind: "notYetAvailable" };

export interface StepStatus extends ReviewStep {
  done: boolean;
  detail: StepDetail;
}

export interface ProjectView {
  path: string;
  info: ProjectInfo;
  pendingChanges: number;
  steps: StepStatus[];
}

// ---------------------------------------------------------------- planejamento

export type NumberedKind = "researchQuestion" | "inclusionCriterion" | "exclusionCriterion";

export interface NumberedItem {
  uuid: string;
  customId: string;
  text: string;
  answer: string | null;
}

export interface NumberedInput {
  customId: string | null;
  text: string;
  /** `null` mantém a resposta atual numa alteração. */
  answer: string | null;
}

export type ApiSource = "ieee" | "scopus" | "openalex" | "pubmed";

export interface SearchString {
  uuid: string;
  database: string;
  apiSource: ApiSource | null;
  string: string;
}

export type SearchStringInput = Omit<SearchString, "uuid">;

export interface Template {
  uuid: string;
  name: string;
  type: TemplateType;
  template: string;
  missingVariable: string | null;
}

export interface TemplateInput {
  name: string;
  type: TemplateType;
  template: string;
}

export interface TemplateTypeInfo {
  type: TemplateType;
  variables: string[];
  requiredVariable: string | null;
  example: string;
}

export interface CopyableTemplate {
  projectPath: string;
  projectName: string;
  uuid: string;
  name: string;
  template: string;
}

export interface FrameworkDefinition {
  key: string;
  name: string;
  typicalUse: string;
  elements: { key: string; label: string; search: boolean }[];
}

/** Mesmo JSON da web (snake_case). */
export interface FrameworkElement {
  key: string;
  label: string;
  description: string;
  keywords: string[];
  not_applicable: boolean;
  search: boolean;
}

export interface ProjectFramework {
  framework: string | null;
  elements: FrameworkElement[];
  dateLimit: boolean;
  dateFrom: string | null;
  dateTo: string | null;
}

export interface FrameworkInput {
  framework: string | null;
  elements: Record<string, unknown>[];
  dateLimit: boolean;
  dateFrom: string | null;
  dateTo: string | null;
}

export type Syntax = "generic" | "scopus" | "ieee" | "pubmed" | "openalex";

export type DateNote =
  | { kind: "scopusYears"; years: string; wholeYears: boolean }
  | { kind: "pubmedRange" }
  | { kind: "ieeeFilter"; years: string; wholeYears: boolean }
  | { kind: "openalexFilter"; from: string; to: string }
  | { kind: "generic"; from: string; to: string };

export interface SearchDrafts {
  drafts: { syntax: Syntax; text: string; dateNote: DateNote | null }[];
  used: string[];
  skipped: string[];
  dateRange: { from: string; to: string } | null;
}

export interface FrameworkView {
  framework: ProjectFramework;
  text: string;
  drafts: SearchDrafts;
}

export type Section =
  | "protocol"
  | "question_framework"
  | "search_strings"
  | "research_questions"
  | "inclusion_criteria"
  | "exclusion_criteria"
  | "prompt_templates"
  | "quality_assessment"
  | "sample_calibration";

export const SECTIONS: Section[] = [
  "protocol",
  "question_framework",
  "search_strings",
  "research_questions",
  "inclusion_criteria",
  "exclusion_criteria",
  "prompt_templates",
  "quality_assessment",
  "sample_calibration",
];

export interface ImportPreview {
  projectName: string | null;
  exportedAt: string | null;
  sections: { section: Section; count: number | null }[];
}

export type SectionResult = { kind: "updated" } | { kind: "counts"; imported: number; skipped: number };

export interface ImportResult {
  summary: { section: Section; result: SectionResult }[];
  project: ProjectView;
}

export interface CommandError {
  code: string;
  message: string;
}

// ---------------------------------------------------------------- estudos (Fase 2)

export interface Study {
  uuid: string;
  customId: string;
  name: string;
  year: number | null;
  authors: string | null;
  documentType: string | null;
  journalConference: string | null;
  tags: string | null;
  notes: string | null;
  doi: string | null;
  keywords: string | null;
  source: string | null;
  searchStringUuid: string | null;
  database: string | null;
  abstract: string | null;
  link: string | null;
  registrationMethod: string | null;
  duplicatesStatus: boolean | null;
  initialStatus: boolean | null;
  finalStatus: boolean | null;
  extractionStatus: boolean | null;
  pdfPath: string | null;
  mdPath: string | null;
  /** Por que o PDF não virou texto. */
  markdownError: MarkdownError | null;
  createdAt: string;
}

export type MarkdownError = "noText" | "encrypted" | "unreadable" | "missing";

/** Situação da extração do texto dos PDFs do projeto (evento `markdown-status`). */
export interface MarkdownStatus {
  pending: number;
  done: number;
  failed: number;
  /** Código do estudo em conversão. */
  current: string | null;
  /** O conversor (PDFium) não está disponível. */
  unavailable: boolean;
}

export interface StudyRow {
  uuid: string;
  customId: string;
  name: string;
  year: number | null;
  authors: string | null;
  doi: string | null;
  link: string | null;
  database: string | null;
  duplicatesStatus: boolean | null;
  initialStatus: boolean | null;
  finalStatus: boolean | null;
  hasPdf: boolean;
  duplicate: boolean;
}

export interface StudyInput {
  customId: string | null;
  name: string;
  year: number | null;
  authors: string | null;
  documentType: string | null;
  journalConference: string | null;
  tags: string | null;
  notes: string | null;
  doi: string | null;
  keywords: string | null;
  source: string | null;
  abstract: string | null;
  link: string | null;
  duplicatesStatus: boolean | null;
  initialStatus: boolean | null;
  finalStatus: boolean | null;
  extractionStatus: boolean | null;
}

export type StatusFilter = "include" | "exclude" | "na";
export type SortKey = "customId" | "name" | "year" | "doi" | "database" | "duplicatesStatus";

export interface StudyQuery {
  search: string;
  database: string | null;
  duplicates: StatusFilter | null;
  hasPdf: boolean | null;
  onlyFlagged: boolean;
  sort: SortKey;
  descending: boolean;
  offset: number;
  limit: number;
}

export interface StudyPage {
  total: number;
  filtered: number;
  offset: number;
  rows: StudyRow[];
}

export interface StudyCriteria {
  inclusion: string[];
  exclusion: string[];
}

export interface StudyDetail {
  study: Study;
  duplicatesCriteria: StudyCriteria;
}

export type StudyFileKind = "sheet" | "bibtex" | "ris";
export type RowIssue = "nameRequired";

export interface RowProblem {
  row: number;
  issue: RowIssue;
}

export interface StudyFilePreview {
  kind: StudyFileKind;
  count: number;
  sample: StudyInput[];
  problems: RowProblem[];
  columns: string[];
}

export interface StudyImportResult {
  imported: number;
  skipped: number;
  problems: RowProblem[];
}

export interface BulkPdfResult {
  assigned: { file: string; uuid: string; customId: string; name: string }[];
  unassigned: { file: string; path: string }[];
}

export type MatchField = "title" | "link" | "doi";

export interface DuplicateMatch {
  uuid: string;
  customId: string;
  name: string;
  doi: string | null;
  link: string | null;
  fields: MatchField[];
}

export interface AutoDuplicatesResult {
  excluded: number;
  kept: number;
}

// ---------------------------------------------------------------- busca nas bases (Fase 2b)

export interface SearchItem {
  name: string | null;
  authors: string | null;
  year: number | null;
  doi: string | null;
  keywords: string | null;
  abstract: string | null;
  link: string | null;
  journalConference: string | null;
  documentType: string | null;
}

export interface FoundStudy extends SearchItem {
  inProject: boolean;
}

export interface SearchResultPage {
  total: number;
  page: number;
  perPage: number;
  maxResults: number;
  hasMore: boolean;
  items: FoundStudy[];
}

export interface SearchImportResult {
  imported: number;
  skipped: number;
}

// ---------------------------------------------------------------- modelos de IA (Fase 3)

export type Provider = "openRouter" | "ollama";
export type ReasoningEffort = "none" | "minimal" | "low" | "medium" | "high";

export interface EffortLevels {
  levels: ReasoningEffort[];
  default: ReasoningEffort | null;
}

/** Um modelo de "Meus modelos". Preços em dólares por milhão de tokens. */
export interface AvailableModel {
  provider: Provider;
  modelId: string;
  name: string;
  priceInput: number | null;
  priceOutput: number | null;
  contextLength: number | null;
  effort: EffortLevels;
  addedAt: string;
}

export interface CatalogEntry {
  id: string;
  name: string;
  description: string;
  contextLength: number | null;
  priceInput: number | null;
  priceOutput: number | null;
  effort: EffortLevels;
  created: number | null;
}

export interface CatalogView {
  fetchedAt: string;
  models: CatalogEntry[];
  /** A atualização falhou; o catálogo é o guardado. */
  refreshError: CommandError | null;
}

export interface LocalModelEntry {
  name: string;
  size: number | null;
  modifiedAt: string | null;
  parameterSize: string | null;
  quantization: string | null;
}

export interface OllamaView {
  url: string;
  models: LocalModelEntry[];
}

export interface ModelTest {
  provider: Provider;
  modelId: string;
  prompt: string;
  temperature: number | null;
  effort: ReasoningEffort | null;
}

export interface ModelTestResult {
  content: string | null;
  inputTokens: number | null;
  outputTokens: number | null;
  reasoningTokens: number | null;
  totalTokens: number | null;
  cost: number | null;
  durationMs: number;
  model: string | null;
  raw: string;
  pretty: string;
}

// ---------------------------------------------------------------- fila de tarefas

export interface TaskCounts {
  pending: number;
  running: number;
  done: number;
  failed: number;
  cancelled: number;
}

export interface TaskGroup {
  groupUuid: string;
  kind: string;
  provider: string;
  counts: TaskCounts;
  lastError: string | null;
}
