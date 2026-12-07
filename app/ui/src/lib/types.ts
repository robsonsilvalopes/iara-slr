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

export interface ProjectView {
  path: string;
  info: ProjectInfo;
  pendingChanges: number;
  steps: ReviewStep[];
}

export interface CommandError {
  code: string;
  message: string;
}
