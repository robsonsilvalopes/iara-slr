import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { app, closeProject } from "./app.svelte";
import { errorText } from "../i18n/index.svelte";

interface UpdateState {
  available: Update | null;
  checking: boolean;
  /** The last manual check found no new version. */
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
 * Looks for a new version in the GitHub Releases. When the app opens (`silent`), errors only go to
 * the console: having no network or no published release is no cause for alarm.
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
    console.warn("update check failed", err);
    if (!silent) updates.error = errorText(err);
  } finally {
    updates.checking = false;
  }
}

/** Downloads, installs, and restarts. Closes the project first, which syncs it and releases the folder lock. */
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
