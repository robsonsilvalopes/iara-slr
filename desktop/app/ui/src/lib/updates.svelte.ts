import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { app, closeProject } from "./app.svelte";
import { errorText } from "../i18n/index.svelte";

interface UpdateState {
  available: Update | null;
  checking: boolean;
  /** A última verificação manual não achou versão nova. */
  upToDate: boolean;
  installing: boolean;
  downloaded: number;
  total: number | null;
  error: string | null;
  dismissed: boolean;
}

export const updates = $state<UpdateState>({
  available: null,
  checking: false,
  upToDate: false,
  installing: false,
  downloaded: 0,
  total: null,
  error: null,
  dismissed: false,
});

/**
 * Procura uma versão nova nas Releases do GitHub. Na abertura do app (`silent`) os erros
 * ficam só no console: sem rede ou sem release publicada não é motivo para alarme.
 */
export async function checkForUpdates(silent: boolean): Promise<void> {
  if (updates.checking || updates.installing) return;
  updates.checking = true;
  updates.error = null;
  updates.upToDate = false;
  try {
    const update = await check();
    updates.available = update;
    updates.upToDate = !update;
    if (update) updates.dismissed = false;
  } catch (err) {
    console.warn("verificação de atualização falhou", err);
    if (!silent) updates.error = errorText(err);
  } finally {
    updates.checking = false;
  }
}

/** Baixa, instala e reinicia. Fecha o projeto antes, o que sincroniza e solta a trava da pasta. */
export async function installUpdate(): Promise<void> {
  const update = updates.available;
  if (!update || updates.installing) return;
  updates.installing = true;
  updates.error = null;
  updates.downloaded = 0;
  updates.total = null;
  try {
    if (app.project) await closeProject();
    await update.downloadAndInstall((event) => {
      if (event.event === "Started") updates.total = event.data.contentLength ?? null;
      else if (event.event === "Progress") updates.downloaded += event.data.chunkLength;
    });
    await relaunch();
  } catch (err) {
    updates.error = errorText(err);
    updates.installing = false;
  }
}
