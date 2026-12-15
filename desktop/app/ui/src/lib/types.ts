// Types mirrored from the Rust commands (app/src-tauri/src/commands.rs).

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
  | {
      kind: "initialSelection";
      total: number;
      included: number;
      excluded: number;
      unclassified: number;
      calibration: CalibrationStage | null;
    }
  | {
      kind: "finalSelection";
      total: number;
      included: number;
      excluded: number;
      unclassified: number;
    }
  | { kind: "extraction"; runs: number; total: number }
  | { kind: "quality"; runs: number; assessed: number; total: number }
  | { kind: "report"; answered: number; total: number }
  | { kind: "prisma"; answered: number; total: number }
  | { kind: "notYetAvailable" };

export type CalibrationStage =
  | { stage: "noSample" }
  | { stage: "sample"; decided: number; size: number }
  | { stage: "approved" }
  | { stage: "consolidated"; pending: number };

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

// ---------------------------------------------------------------- planning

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
  /** `null` keeps the current answer in an update. */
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

/** Same JSON as the web (snake_case). */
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

// ---------------------------------------------------------------- studies (Phase 2)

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
  /** Why the PDF did not become text. */
  markdownError: MarkdownError | null;
  createdAt: string;
}

export type MarkdownError = "noText" | "encrypted" | "unreadable" | "missing";

/** State of the text extraction of the project's PDFs (`markdown-status` event). */
export interface MarkdownStatus {
  pending: number;
  done: number;
  failed: number;
  /** Code of the study being converted. */
  current: string | null;
  /** The converter (PDFium) is not available. */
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
  initialOrigin: string | null;
  inSample: boolean;
  divergent: boolean;
  screeningStatus: boolean | null;
  screeningAnswered: boolean;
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
export type SortKey =
  | "customId"
  | "name"
  | "year"
  | "doi"
  | "database"
  | "duplicatesStatus"
  | "initialStatus"
  | "finalStatus"
  | "screeningStatus";

export type CalibrationFilter = "sample" | "rest" | "divergent" | "review" | "ai";

export interface StudyQuery {
  search: string;
  database: string | null;
  duplicates: StatusFilter | null;
  hasPdf: boolean | null;
  onlyFlagged: boolean;
  initialPhase?: boolean;
  initial?: StatusFilter | null;
  calibration?: CalibrationFilter | null;
  finalPhase?: boolean;
  finalDecision?: StatusFilter | null;
  screening?: string | null;
  screeningStatus?: StatusFilter | null;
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

// ---------------------------------------------------------------- database search (Phase 2b)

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

// ---------------------------------------------------------------- AI models (Phase 3)

export type Provider = "openRouter" | "ollama";
export type ReasoningEffort = "none" | "minimal" | "low" | "medium" | "high";

export interface EffortLevels {
  levels: ReasoningEffort[];
  default: ReasoningEffort | null;
}

/** A model of "My models". Prices in dollars per million tokens. */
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
  /** The refresh failed; the catalog is the cached one. */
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

// ---------------------------------------------------------------- task queue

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

// ---------------------------------------------------------------- initial selection

export type ScreeningKind = "human" | "openRouter" | "ollama";
export type Scope = "all" | "sample" | "rest";
export type Origin = "human" | "ai" | "review" | "reviewed" | "naBulk";

export interface ScreeningInput {
  name: string;
  kind: ScreeningKind;
  scope: Scope;
  modelId: string | null;
  templateUuid: string | null;
  temperature: number | null;
  reasoningEffort: ReasoningEffort | null;
  date: string;
}

export type ScreeningPhase = "initial" | "final";

export interface Screening {
  uuid: string;
  phase: ScreeningPhase;
  number: number;
  name: string;
  kind: ScreeningKind;
  modelId: string | null;
  modelName: string | null;
  templateUuid: string | null;
  templateName: string | null;
  temperature: number | null;
  reasoningEffort: ReasoningEffort | null;
  scope: Scope;
  calibrationUuid: string | null;
  reviewerUuid: string;
  reviewerName: string | null;
  date: string;
  createdAt: string;
}

export interface ScreeningProgress {
  total: number;
  answered: number;
  included: number;
  excluded: number;
  unparsed: number;
  cost: number;
  tokens: number;
}

export interface ScreeningSummary extends Screening {
  progress: ScreeningProgress;
}

export interface CriterionScore {
  id: string;
  score: number;
}

export interface StudyScreening {
  screening: Screening;
  inScope: boolean;
  answered: boolean;
  status: boolean | null;
  criteria: StudyCriteria;
  content: string | null;
  scores: CriterionScore[];
  error: string | null;
  inputAi: string | null;
  outputAi: string | null;
  durationMs: number | null;
  inputTokens: number | null;
  outputTokens: number | null;
  reasoningTokens: number | null;
  totalTokens: number | null;
  cost: number | null;
}

/** A study on a screening's screen, with that screening's decision and criteria. */
export interface ScreenedStudy {
  uuid: string;
  customId: string;
  name: string;
  year: number | null;
  hasPdf: boolean;
  answered: boolean;
  status: boolean | null;
  unparsed: boolean;
  criteria: StudyCriteria;
}

export interface InitialDetail {
  study: Study;
  criteria: StudyCriteria;
  origin: Origin | null;
  comment: string | null;
}

export interface FinalDetail {
  study: Study;
  criteria: StudyCriteria;
  comment: string | null;
}

export interface OpenAccessCounts {
  finalSelection: number;
  withPdf: number;
  searchable: number;
  withoutDoi: number;
}

export interface OaLink {
  url: string;
  via: string;
}

export type OaNotFound = { code: "invalidDoi" } | { code: "notOpenAccess" } | { code: "blocked"; tried: number };

export type PdfSearchResult =
  | { status: "found"; source: string; via: string; size: number }
  | { status: "notFound"; reason: OaNotFound; links: OaLink[] }
  | { status: "skipped"; reason: "alreadyHasPdf" | "uploadedMeanwhile" | "studyDeleted" };

export interface PdfSearchItem {
  study: string;
  customId: string;
  name: string;
  doi: string | null;
  state: "pending" | "running" | "done" | "failed" | "cancelled";
  result: PdfSearchResult | null;
  error: string | null;
}

export interface OpenAccessStatus {
  counts: OpenAccessCounts;
  sources: string[];
  hasEmail: boolean;
  hasCoreKey: boolean;
  search: {
    groupUuid: string;
    counts: TaskCounts;
    startedAt: string | null;
    items: PdfSearchItem[];
  } | null;
}

export type IncludeNaOutcome =
  | { outcome: "included"; count: number }
  | { outcome: "needsConfirmation"; pending: number };

export interface Counts {
  tp: number;
  fp: number;
  fn: number;
  tn: number;
}

export interface Agreement {
  kappa: number | null;
  compared: number;
  counts: Counts;
  divergent: string[];
}

export interface Metrics {
  recall: number | null;
  precision: number | null;
  kappa: number | null;
  accuracy: number | null;
}

export interface Interval {
  low: number | null;
  high: number | null;
}

export interface Ci {
  recall: Interval;
  precision: Interval;
  kappa: Interval;
  accuracy: Interval;
}

export type Seal =
  | "approved"
  | "borderline"
  | "rejected"
  | "insufficient"
  | "waitingReference"
  | "processing";

export type SealReason =
  | { kind: "below"; metric: "recall" | "kappa"; value: number | null; threshold: number }
  | { kind: "ciBelow"; metric: "recall" | "kappa"; low: number; threshold: number }
  | { kind: "nearThreshold"; metric: "recall" | "kappa"; value: number; margin: number; threshold: number }
  | { kind: "insufficient"; included: number; min: number };

export interface ConfigEvaluation {
  processed: number;
  total: number;
  unparsed: number;
  counts: Counts | null;
  metrics: Metrics | null;
  ci: Ci | null;
  seal: Seal;
  reasons: SealReason[];
}

export interface ConfigView {
  screening: Screening;
  cost: number;
  tokens: number;
  evaluation: ConfigEvaluation;
}

/** The names follow the web's JSON (snake_case). */
export interface CalibrationSettings {
  recall: number;
  kappa: number;
  min_included: number;
  margin: number;
  fraction: number;
  require_ci: boolean;
}

export type CalibrationStep = "draw" | "humans" | "ai" | "evaluate" | "apply" | "consolidate" | "done";

export interface CalibrationView {
  uuid: string;
  fraction: number;
  seed: number;
  createdAt: string;
  createdBy: string | null;
  sampleSize: number;
  restSize: number;
  reference: { decided: number; included: number; excluded: number; complete: boolean; minIncluded: number };
  humans: {
    screenings: { uuid: string; name: string; reviewer: string | null; decided: number }[];
    kappa: number | null;
    compared: number;
    divergent: number;
  };
  configs: ConfigView[];
  suggested: string | null;
  approvedScreeningUuid: string | null;
  approval: Record<string, unknown> | null;
  approvedBy: string | null;
  approvedAt: string | null;
  restScreenings: { uuid: string; name: string; current: boolean; processed: number; total: number }[];
  consolidation: Record<string, unknown> | null;
  consolidatedBy: string | null;
  consolidatedAt: string | null;
  hasScreenings: boolean;
}

export interface CalibrationState {
  enabled: boolean;
  settings: CalibrationSettings;
  eligible: number;
  pendingReview: number;
  step: CalibrationStep;
  calibration: CalibrationView | null;
}

export interface ScreeningImportResult {
  screening: Screening;
  updated: boolean;
  matched: number;
  unmatched: string[];
  missingCriteria: string[];
}

// ---------------------------------------------------------------- extraction and quality (Phase 6)

export type RunPhase = "extraction" | "quality";

export interface RunProgress {
  total: number;
  done: number;
  cost: number;
  tokens: number;
}

export interface Run {
  uuid: string;
  phase: RunPhase;
  number: number;
  name: string;
  kind: ScreeningKind;
  modelId: string | null;
  modelName: string | null;
  templateUuid: string | null;
  templateName: string | null;
  temperature: number | null;
  reviewerUuid: string;
  reviewerName: string | null;
  date: string;
  createdAt: string;
}

export interface RunSummary extends Run {
  progress: RunProgress;
}

export interface RunStudy {
  uuid: string;
  customId: string;
  name: string;
  year: number | null;
  hasPdf: boolean;
  done: boolean;
  total: number | null;
}

export interface RunReply {
  answered: boolean;
  error: string | null;
  inputAi: string | null;
  outputAi: string | null;
  /** Passages by uuid of the field or question. */
  evidence: Record<string, string[]>;
  durationMs: number | null;
  inputTokens: number | null;
  outputTokens: number | null;
  totalTokens: number | null;
  cost: number | null;
}

export type FieldInputKind = "yesNo" | "number" | "text";

export interface ExtractionField {
  uuid: string;
  customId: string;
  name: string;
  value: string | null;
  note: string | null;
}

export interface FieldView extends ExtractionField {
  input: FieldInputKind;
}

export interface FieldInput {
  customId: string | null;
  name: string;
  value: string | null;
  note: string | null;
}

export interface ExtractionDetail {
  study: Study;
  values: Record<string, string | null>;
  reply: RunReply;
}

export interface QualityOption {
  score: number;
  description: string | null;
}

export interface QuestionView {
  uuid: string;
  customId: string;
  dimension: string | null;
  question: string;
  options: QualityOption[];
  maxScore: number;
  labels: string[];
}

export interface QuestionInput {
  customId: string | null;
  dimension: string | null;
  question: string;
  options: QualityOption[];
}

export interface ScoreAnswer {
  score: number | null;
  justification: string | null;
}

export interface QualityDetail {
  study: Study;
  scores: Record<string, ScoreAnswer>;
  reply: RunReply;
}

// ---------------------------------------------------------------- report and PRISMA (Phase 7)

export interface PhaseCriteria {
  inclusion: string[];
  exclusion: string[];
}

export interface ReportStudy {
  uuid: string;
  customId: string;
  name: string;
  doi: string | null;
  abstract: string | null;
  duplicates: boolean | null;
  initial: boolean | null;
  finalStatus: boolean | null;
  /** By phase: `duplicates`, `initial`, `final`. */
  criteria: Partial<Record<"duplicates" | "initial" | "final", PhaseCriteria>>;
}

export interface DecisionPaths {
  human: number;
  aiIncluded: number;
  aiExcluded: number;
  reviewPending: number;
  reviewed: number;
  naBulk: number;
  undecided: number;
}

export interface CalibrationReport {
  eligible: number;
  settings: CalibrationSettings;
  calibration: CalibrationView;
  paths: DecisionPaths;
}

export interface ReportExtraction {
  run: RunSummary;
  studies: { customId: string; name: string; done: boolean }[];
}

export interface QualityReport {
  questions: {
    uuid: string;
    customId: string;
    dimension: string | null;
    question: string;
    /** [score, description] */
    options: [string, string | null][];
  }[];
  maxTotal: number;
  assessments: {
    name: string;
    kind: ScreeningKind;
    model: string | null;
    template: string | null;
    reviewer: string | null;
    date: string | null;
    who: string;
    studies: { customId: string; name: string; scores: (number | null)[]; assessed: boolean; total: number }[];
    assessed: number;
  }[];
}

export interface SankeyNumbers {
  total: number;
  duplicatesExcluded: number;
  passedToInitial: number;
  initialExcluded: number;
  passedToFinal: number;
  finalExcluded: number;
  passedToExtraction: number;
}

export interface ProjectReport {
  info: ProjectInfo;
  frameworkText: string;
  searchStrings: SearchString[];
  inclusion: NumberedItem[];
  exclusion: NumberedItem[];
  researchQuestions: NumberedItem[];
  reviewers: string[];
  studies: ReportStudy[];
  initialScreenings: Screening[];
  finalScreenings: Screening[];
  calibration: CalibrationReport | null;
  extractionFields: FieldView[];
  extractions: ReportExtraction[];
  quality: QualityReport | null;
  sankey: SankeyNumbers;
}

/** Web keys (snake_case), as in `project.prisma_flow`. */
export type FlowKey =
  | "registers"
  | "duplicates"
  | "automation"
  | "other_removed"
  | "screened"
  | "screening_excluded"
  | "sought"
  | "not_retrieved"
  | "assessed"
  | "assessed_excluded"
  | "included"
  | "reports_included";

export type FlowWarning =
  | { kind: "undeduplicated"; count: number }
  | { kind: "screeningPending"; count: number }
  | { kind: "assessmentPending"; count: number }
  | { kind: "notRetrieved"; count: number }
  | { kind: "multipleReasons" };

export interface Flow {
  databases: { name: string; count: number }[];
  identified: number;
  numbers: Record<FlowKey, number>;
  computed: Record<FlowKey, number>;
  adjusted: FlowKey[];
  reasons: { label: string; count: number }[];
  reasonsText: string;
  warnings: FlowWarning[];
}

export interface FlowAdjustments {
  numbers: Partial<Record<FlowKey, number>>;
  reasons_text: string;
}

export type ChecklistStatus = "" | "reported" | "not_applicable" | "not_reported";

export interface ChecklistRow {
  id: string;
  section: string;
  topic: string;
  text: string;
  showTopic: boolean;
  status: ChecklistStatus;
  location: string;
  notes: string;
  suggestion: string | null;
}

export interface PrismaView {
  flow: Flow;
  svg: string;
  adjustments: FlowAdjustments;
  checklist: ChecklistRow[];
}

export type ReportExportKind = "flowSvg" | "flowPng" | "checklist" | "report";

// ---------------------------------------------------------------- sync (Phase 8)

export type SyncModeName = "manual" | "auto" | "paused";

export interface SyncDefaults {
  mode: SyncModeName;
  intervalMinutes: number;
  syncPdfs: boolean;
  omitAiIo: boolean;
}

export interface ServerAccount {
  userUuid: string;
  name: string;
  connectedAt: string;
}

export interface ServerView {
  id: string;
  name: string;
  url: string;
  account: ServerAccount | null;
  connected: boolean;
}

export interface ServersView {
  servers: ServerView[];
  defaults: SyncDefaults;
  installationId: string;
}

export interface ServerTest {
  reachable: boolean;
  serverName: string | null;
  serverVersion: string | null;
  apiVersion: string | null;
  compatible: boolean | null;
  account: string | null;
  message: string | null;
}

export interface RemoteUser {
  uuid: string;
  name: string;
  initials: string | null;
}

export interface RemoteProject {
  uuid: string;
  name: string;
  role: "owner" | "collaborator";
  owner: RemoteUser;
  rev: number;
  updatedAt: string;
}

export interface SyncLink {
  serverUrl: string;
  projectUuid: string;
  cursor: string | null;
  linkedAt: string;
  lastSyncAt: string | null;
  mode: SyncModeName;
  intervalMinutes: number;
  syncPdfs: boolean;
  omitAiIo: boolean;
  role: string | null;
}

export interface OutboxError {
  entity: string;
  entityUuid: string;
  error: string;
}

export interface SyncState {
  link: SyncLink | null;
  pending: number;
  conflicts: number;
  errors: OutboxError[];
  missingPdfs: number;
}

export interface SyncHistoryEntry {
  id: number;
  startedAt: string;
  finishedAt: string;
  kind: "sync" | "clone" | "link";
  pushed: number;
  pulled: number;
  conflicts: number;
  uploaded: number;
  downloaded: number;
  problems: string[];
  error: string | null;
}

export interface SyncStatus {
  state: SyncState;
  server: ServerView | null;
  running: boolean;
  last: SyncHistoryEntry | null;
}

export interface SyncReport {
  pushed: number;
  pulled: number;
  conflicts: number;
  uploaded: number;
  downloaded: number;
  problems: string[];
}

export interface SyncPreferences {
  mode: SyncModeName;
  intervalMinutes: number;
  syncPdfs: boolean;
  omitAiIo: boolean;
}

export type SyncStage =
  | { stage: "connecting" }
  | { stage: "uploading"; done: number; total: number }
  | { stage: "pushing"; sent: number }
  | { stage: "pulling"; received: number }
  | { stage: "downloading"; done: number; total: number };

export interface SyncConflict {
  id: number;
  entity: string;
  entityUuid: string;
  kind: "fields" | "deletedRemotely" | "editedRemotely";
  field: string | null;
  localValue: unknown;
  remoteValue: unknown;
  remoteUpdatedBy: string | null;
  remoteUpdatedByName: string | null;
  remoteUpdatedAt: string | null;
  detectedAt: string;
  label: string;
}

export type Resolution = "local" | "remote" | "restore";
