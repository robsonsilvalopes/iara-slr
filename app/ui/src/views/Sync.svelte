<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { api } from "../lib/api";
  import { openSettings, refreshProject } from "../lib/app.svelte";
  import { errorText, formatDate, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type {
    Resolution,
    ServerView,
    SyncConflict,
    SyncHistoryEntry,
    SyncPreferences,
    SyncReport,
    SyncStage,
    SyncStatus,
  } from "../lib/types";

  let status = $state<SyncStatus | null>(null);
  let servers = $state<ServerView[]>([]);
  let serverId = $state("");
  let conflicts = $state<SyncConflict[]>([]);
  let history = $state<SyncHistoryEntry[]>([]);
  let prefs = $state<SyncPreferences | null>(null);
  let stage = $state<SyncStage | null>(null);
  let report = $state<SyncReport | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let unlisten: UnlistenFn[] = [];

  const connected = $derived(servers.filter((s) => s.connected));
  const link = $derived(status?.state.link ?? null);
  const running = $derived(busy || (status?.running ?? false));

  onMount(async () => {
    unlisten.push(
      await listen<SyncStage>("sync-progress", (e) => (stage = e.payload)),
      await listen("sync-changed", () => void load()),
    );
    try {
      const view = await api.listServers();
      servers = view.servers;
      serverId = servers.find((s) => s.connected)?.id ?? "";
    } catch (err) {
      error = errorText(err);
    }
    await load();
  });

  onDestroy(() => unlisten.forEach((u) => u()));

  async function load() {
    try {
      status = await api.syncStatus();
      if (status.state.link) {
        const l = status.state.link;
        if (!busy) {
          prefs = {
            mode: l.mode,
            intervalMinutes: l.intervalMinutes,
            syncPdfs: l.syncPdfs,
            omitAiIo: l.omitAiIo,
          };
        }
        [conflicts, history] = await Promise.all([api.syncConflicts(), api.syncHistory()]);
      } else {
        conflicts = [];
        history = await api.syncHistory();
      }
      if (!status.running) stage = null;
    } catch (err) {
      error = errorText(err);
    }
  }

  async function act(action: () => Promise<SyncReport | null>) {
    busy = true;
    error = null;
    report = null;
    stage = { stage: "connecting" };
    try {
      report = await action();
      await refreshProject();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
      stage = null;
      await load();
    }
  }

  async function savePrefs() {
    if (!prefs) return;
    error = null;
    try {
      status = await api.setSyncPreferences($state.snapshot(prefs));
    } catch (err) {
      error = errorText(err);
    }
  }

  async function resolve(conflict: SyncConflict, resolution: Resolution) {
    error = null;
    try {
      conflicts = await api.resolveSyncConflict(conflict.id, resolution);
      await refreshProject();
      status = await api.syncStatus();
    } catch (err) {
      error = errorText(err);
    }
  }

  async function unlink() {
    if (!confirm(t("sync.unlinkConfirm"))) return;
    error = null;
    try {
      await api.unlinkProject();
      report = null;
      await load();
    } catch (err) {
      error = errorText(err);
    }
  }

  function stageText(s: SyncStage): string {
    switch (s.stage) {
      case "connecting":
        return t("sync.stage.connecting");
      case "uploading":
        return t("sync.stage.uploading", { done: s.done, total: s.total });
      case "pushing":
        return t("sync.stage.pushing", { count: s.sent });
      case "pulling":
        return t("sync.stage.pulling", { count: s.received });
      case "downloading":
        return t("sync.stage.downloading", { done: s.done, total: s.total });
    }
  }

  function reportText(r: { pushed: number; pulled: number; conflicts: number; uploaded: number; downloaded: number }): string {
    return t("sync.report", {
      pushed: r.pushed,
      pulled: r.pulled,
      conflicts: r.conflicts,
      files: r.uploaded + r.downloaded,
    });
  }

  function value(v: unknown): string {
    if (v === null || v === undefined || v === "") return t("sync.empty");
    if (typeof v === "string") return v;
    return JSON.stringify(v);
  }

  function entityName(entity: string): string {
    const key = `sync.entity.${entity}` as MessageKey;
    const text = t(key);
    return text === key ? entity : text;
  }
</script>

<div class="page sync">
  <h1>{t("sync.title")}</h1>

  {#if status && !link}
    <section class="card">
      <h2>{t("sync.notLinkedTitle")}</h2>
      <p class="hint">{t("sync.notLinkedHint")}</p>
      {#if connected.length === 0}
        <p class="muted">{t("sync.noServer")}</p>
        <div><button class="btn" onclick={openSettings}>{t("sync.openSettings")}</button></div>
      {:else}
        <div class="row">
          <label class="field">
            <span>{t("sync.server")}</span>
            <select bind:value={serverId}>
              {#each connected as s (s.id)}
                <option value={s.id}>{s.name} · {s.account?.name}</option>
              {/each}
            </select>
          </label>
          <button
            class="btn primary"
            disabled={running || !serverId}
            onclick={() => act(() => api.linkProject(serverId))}
          >
            {t("sync.link")}
          </button>
        </div>
      {/if}
    </section>
  {/if}

  {#if status && link}
    <section class="card">
      <div class="row spread">
        <div class="who">
          <strong>{status.server?.name ?? link.serverUrl}</strong>
          <span class="mono muted">{link.serverUrl}</span>
          {#if status.server && !status.server.connected}
            <span class="error">{t("sync.serverDisconnected")}</span>
          {:else if !status.server}
            <span class="error">{t("sync.serverMissing")}</span>
          {/if}
          <span class="muted">
            {link.lastSyncAt
              ? t("sync.lastSync", { date: formatDate(link.lastSyncAt) })
              : t("sync.neverSynced")}
            {#if link.role} · {t(link.role === "owner" ? "sync.roleOwner" : "sync.roleCollaborator")}{/if}
          </span>
        </div>
        <button
          class="btn primary"
          disabled={running || !status.server?.connected}
          onclick={() => act(() => api.syncNow())}
        >
          {running ? t("sync.syncing") : t("sync.syncNow")}
        </button>
      </div>

      <ul class="facts">
        <li class:warn={status.state.pending > 0}>
          {t("sync.pending", { count: status.state.pending })}
        </li>
        <li class:bad={status.state.conflicts > 0}>
          {t("sync.conflictsCount", { count: status.state.conflicts })}
        </li>
        {#if status.state.missingPdfs > 0}
          <li>{t("sync.missingPdfs", { count: status.state.missingPdfs })}</li>
        {/if}
      </ul>

      {#if stage && running}
        <p class="hint" aria-live="polite">{stageText(stage)}</p>
      {/if}
      {#if report}
        <p class="ok">{reportText(report)}</p>
        {#each report.problems as p, i (i)}<p class="hint">{p}</p>{/each}
      {/if}
      {#if !running && status.last?.error}
        <p class="error">{t("sync.lastError", { error: status.last.error })}</p>
      {/if}
    </section>
  {/if}

  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if link && conflicts.length > 0}
    <section class="card">
      <h2>{t("sync.conflicts")}</h2>
      <p class="hint">{t("sync.conflictsHint")}</p>
      <ul class="conflicts">
        {#each conflicts as c (c.id)}
          <li>
            <div class="what">
              <strong>{entityName(c.entity)}: {c.label}</strong>
              {#if c.kind === "fields"}
                <span class="muted">{t("sync.field", { field: c.field ?? "" })}</span>
              {/if}
              <span class="muted">
                {t("sync.changedBy", {
                  name: c.remoteUpdatedByName ?? c.remoteUpdatedBy ?? "?",
                  date: c.remoteUpdatedAt ? formatDate(c.remoteUpdatedAt) : "?",
                })}
              </span>
            </div>
            {#if c.kind === "fields"}
              <div class="values">
                <div>
                  <span class="label">{t("sync.local")}</span>
                  <p>{value(c.localValue)}</p>
                </div>
                <div>
                  <span class="label">{t("sync.remote")}</span>
                  <p>{value(c.remoteValue)}</p>
                </div>
              </div>
              <div class="buttons">
                <button class="btn" onclick={() => resolve(c, "local")}>{t("sync.keepLocal")}</button>
                <button class="btn" onclick={() => resolve(c, "remote")}>{t("sync.keepRemote")}</button>
              </div>
            {:else if c.kind === "deletedRemotely"}
              <p>{t("sync.deletedRemotely")}</p>
              <div class="buttons">
                <button class="btn" onclick={() => resolve(c, "restore")}>{t("sync.restore")}</button>
                <button class="btn" onclick={() => resolve(c, "remote")}>{t("sync.acceptDelete")}</button>
              </div>
            {:else}
              <p>{t("sync.editedRemotely")}</p>
              <div class="buttons">
                <button class="btn" onclick={() => resolve(c, "local")}>{t("sync.keepDelete")}</button>
                <button class="btn" onclick={() => resolve(c, "remote")}>{t("sync.keepRemoteEdit")}</button>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if link && status && status.state.errors.length > 0}
    <section class="card">
      <h2>{t("sync.errors")}</h2>
      <p class="hint">{t("sync.errorsHint")}</p>
      <ul class="plain">
        {#each status.state.errors as e (e.entity + e.entityUuid)}
          <li><strong>{entityName(e.entity)}</strong> <span class="mono muted">{e.entityUuid}</span>: {e.error}</li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if link && prefs}
    <section class="card">
      <h2>{t("sync.preferences")}</h2>
      <div class="grid">
        <label class="field">
          <span>{t("sync.mode")}</span>
          <select bind:value={prefs.mode} onchange={savePrefs}>
            <option value="manual">{t("sync.modeManual")}</option>
            <option value="auto">{t("sync.modeAuto")}</option>
            <option value="paused">{t("sync.modePaused")}</option>
          </select>
        </label>
        <label class="field">
          <span>{t("sync.interval")}</span>
          <input
            type="number"
            min="1"
            max="1440"
            bind:value={prefs.intervalMinutes}
            onchange={savePrefs}
            disabled={prefs.mode !== "auto"}
          />
        </label>
      </div>
      <label class="check">
        <input type="checkbox" bind:checked={prefs.syncPdfs} onchange={savePrefs} />
        {t("sync.syncPdfs")}
      </label>
      <label class="check">
        <input type="checkbox" bind:checked={prefs.omitAiIo} onchange={savePrefs} />
        {t("sync.omitAiIo")}
      </label>
      <p class="hint">{t("sync.executorNote")}</p>
    </section>
  {/if}

  {#if history.length > 0}
    <section class="card">
      <h2>{t("sync.history")}</h2>
      <table>
        <thead>
          <tr>
            <th>{t("sync.when")}</th>
            <th>{t("sync.kind")}</th>
            <th>{t("sync.result")}</th>
          </tr>
        </thead>
        <tbody>
          {#each history as h (h.id)}
            <tr>
              <td>{formatDate(h.startedAt)}</td>
              <td>{t(`sync.kind.${h.kind}` as MessageKey)}</td>
              <td>
                {#if h.error}
                  <span class="error">{h.error}</span>
                {:else}
                  {reportText(h)}
                {/if}
                {#each h.problems as p, i (i)}<div class="hint">{p}</div>{/each}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/if}

  {#if link}
    <section class="card">
      <h2>{t("sync.unlink")}</h2>
      <p class="hint">{t("sync.unlinkHint")}</p>
      <div><button class="btn danger" disabled={running} onclick={unlink}>{t("sync.unlink")}</button></div>
    </section>
  {/if}
</div>

<style>
  .sync {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    max-width: 900px;
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  .row {
    display: flex;
    gap: 1rem;
    align-items: flex-end;
  }

  .row.spread {
    justify-content: space-between;
    align-items: flex-start;
  }

  .who {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
  }

  .facts {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    gap: 1.25rem;
    flex-wrap: wrap;
  }

  .facts .warn {
    color: var(--accent);
  }

  .facts .bad {
    color: var(--danger);
    font-weight: 600;
  }

  .conflicts {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  .conflicts li {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.75rem;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .what {
    display: flex;
    flex-direction: column;
    gap: 0.1rem;
  }

  .values {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.75rem;
  }

  .values p {
    margin: 0.2rem 0 0;
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 10rem;
    overflow-y: auto;
    background: var(--surface-2);
    padding: 0.4rem 0.5rem;
    border-radius: 6px;
  }

  .label {
    font-size: 0.75rem;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .buttons {
    display: flex;
    gap: 0.5rem;
  }

  .grid {
    display: grid;
    grid-template-columns: 1fr 160px;
    gap: 1rem;
  }

  .check {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }

  .plain {
    margin: 0;
    padding-left: 1.1rem;
  }

  table {
    width: 100%;
    border-collapse: collapse;
  }

  th,
  td {
    text-align: left;
    padding: 0.35rem 0.5rem;
    border-bottom: 1px solid var(--border);
    vertical-align: top;
  }

  .ok {
    color: var(--ok);
  }

  .error {
    color: var(--danger);
  }
</style>
