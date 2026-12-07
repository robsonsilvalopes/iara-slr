import { invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  CommandError,
  CopyableTemplate,
  FrameworkDefinition,
  FrameworkInput,
  FrameworkView,
  ImportPreview,
  ImportResult,
  NumberedInput,
  NumberedItem,
  NumberedKind,
  SearchString,
  SearchStringInput,
  Section,
  Template,
  TemplateInput,
  TemplateType,
  TemplateTypeInfo,
  ProjectInfoUpdate,
  ProjectView,
  RecentView,
  SecretKey,
  SettingsUpdate,
  SettingsView,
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
};

export function isCommandError(value: unknown): value is CommandError {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as CommandError).code === "string" &&
    typeof (value as CommandError).message === "string"
  );
}
