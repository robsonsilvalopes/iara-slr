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
