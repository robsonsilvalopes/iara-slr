import { invoke } from "@tauri-apps/api/core";
import type {
  AppInfo,
  CommandError,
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
};

export function isCommandError(value: unknown): value is CommandError {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as CommandError).code === "string" &&
    typeof (value as CommandError).message === "string"
  );
}
