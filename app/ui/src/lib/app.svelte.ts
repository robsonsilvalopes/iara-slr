import { api } from "./api";
import { errorText, setLanguage } from "../i18n/index.svelte";
import type { AppInfo, ProjectView, SearchStringInput, SettingsView } from "./types";

export type View = "home" | "project" | "settings";

interface AppState {
  view: View;
  /** Para onde "Voltar" leva a partir das Configurações. */
  returnTo: Exclude<View, "settings">;
  project: ProjectView | null;
  settings: SettingsView | null;
  info: AppInfo | null;
  error: string | null;
  ready: boolean;
  /** Etapa aberta no projeto. */
  step: string;
  /** String de busca vinda dos rascunhos do framework, para a tela de strings abrir preenchida. */
  draftSearchString: SearchStringInput | null;
}

export const app = $state<AppState>({
  view: "home",
  returnTo: "home",
  project: null,
  settings: null,
  info: null,
  error: null,
  ready: false,
  step: "projectInfo",
  draftSearchString: null,
});

export async function boot(): Promise<void> {
  try {
    const [settings, info, project] = await Promise.all([
      api.getSettings(),
      api.appInfo(),
      api.currentProject(),
    ]);
    applySettings(settings);
    app.info = info;
    if (project) showProject(project);
  } catch (err) {
    showError(err);
  } finally {
    app.ready = true;
  }
}

export function applySettings(settings: SettingsView): void {
  app.settings = settings;
  setLanguage(settings.language);
}

export function showProject(project: ProjectView): void {
  if (app.project?.info.uuid !== project.info.uuid) app.step = "projectInfo";
  app.project = project;
  app.view = "project";
  document.title = `${project.info.name} · AI LitReview`;
}

export async function closeProject(): Promise<void> {
  try {
    await api.closeProject();
  } catch (err) {
    showError(err);
  }
  app.project = null;
  app.view = "home";
  document.title = "AI LitReview";
}

export function openSettings(): void {
  if (app.view !== "settings") app.returnTo = app.view;
  app.view = "settings";
}

export function leaveSettings(): void {
  app.view = app.returnTo === "project" && app.project ? "project" : "home";
}

export function showError(err: unknown): void {
  console.error(err);
  app.error = errorText(err);
}

/** Atualiza o estado das etapas depois de uma alteração no planejamento. */
export async function refreshProject(): Promise<void> {
  try {
    app.project = await api.refreshProject();
  } catch (err) {
    showError(err);
  }
}
