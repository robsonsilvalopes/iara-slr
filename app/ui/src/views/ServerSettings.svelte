<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../lib/api";
  import { errorText, formatDate, t } from "../i18n/index.svelte";
  import type { ServersView, ServerTest, SyncDefaults } from "../lib/types";

  let view = $state<ServersView | null>(null);
  let error = $state<string | null>(null);
  let name = $state("");
  let url = $state("");
  let busy = $state<string | null>(null);
  let connecting = $state<string | null>(null);
  let tests = $state<Record<string, ServerTest | string>>({});
  let defaults = $state<SyncDefaults | null>(null);
  let defaultsSaved = $state(false);

  onMount(load);

  async function load() {
    try {
      view = await api.listServers();
      defaults = { ...view.defaults };
    } catch (err) {
      error = errorText(err);
    }
  }

  async function run(key: string, action: () => Promise<ServersView>) {
    busy = key;
    error = null;
    try {
      view = await action();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = null;
    }
  }

  async function add(event: SubmitEvent) {
    event.preventDefault();
    await run("add", () => api.addServer(name, url));
    if (!error) {
      name = "";
      url = "";
    }
  }

  async function test(id: string) {
    busy = `test:${id}`;
    try {
      tests[id] = await api.testServer(id);
    } catch (err) {
      tests[id] = errorText(err);
    } finally {
      busy = null;
    }
  }

  async function connect(id: string) {
    connecting = id;
    await run(`connect:${id}`, () => api.connectServer(id));
    connecting = null;
  }

  async function cancel() {
    await api.cancelConnect().catch(() => {});
  }

  async function remove(id: string, label: string) {
    if (!confirm(t("server.removeConfirm", { name: label }))) return;
    await run(`remove:${id}`, () => api.removeServer(id));
  }

  async function saveDefaults() {
    if (!defaults) return;
    defaultsSaved = false;
    await run("defaults", () => api.saveSyncDefaults($state.snapshot(defaults!)));
    if (!error) defaultsSaved = true;
  }

  function testText(result: ServerTest | string): string {
    if (typeof result === "string") return result;
    if (result.serverName) {
      return t(result.compatible ? "server.testOk" : "server.testIncompatible", {
        name: result.serverName,
        version: result.serverVersion ?? "",
        account: result.account ?? "",
      });
    }
    return result.reachable ? t("server.testReachable") : t("server.testNoApi");
  }
</script>

<section class="card">
  <h2>{t("server.title")}</h2>
  <p class="hint">{t("server.hint")}</p>

  {#if view}
    {#if view.servers.length === 0}
      <p class="muted">{t("server.none")}</p>
    {:else}
      <ul class="servers">
        {#each view.servers as server (server.id)}
          <li>
            <div class="row">
              <div class="who">
                <strong>{server.name}</strong>
                <span class="mono muted">{server.url}</span>
                {#if server.connected && server.account}
                  <span class="ok">
                    {t("server.connectedAs", {
                      name: server.account.name,
                      date: formatDate(server.account.connectedAt),
                    })}
                  </span>
                {:else}
                  <span class="muted">{t("server.notConnected")}</span>
                {/if}
              </div>
              <div class="buttons">
                <button class="btn" disabled={!!busy} onclick={() => test(server.id)}>
                  {busy === `test:${server.id}` ? t("server.testing") : t("server.test")}
                </button>
                {#if server.connected}
                  <button
                    class="btn"
                    disabled={!!busy}
                    onclick={() => run(`disconnect:${server.id}`, () => api.disconnectServer(server.id))}
                  >
                    {t("server.disconnect")}
                  </button>
                {:else if connecting === server.id}
                  <button class="btn" onclick={cancel}>{t("common.cancel")}</button>
                {:else}
                  <button class="btn primary" disabled={!!busy} onclick={() => connect(server.id)}>
                    {t("server.connect")}
                  </button>
                {/if}
                <button
                  class="btn link danger"
                  disabled={!!busy}
                  onclick={() => remove(server.id, server.name)}
                >
                  {t("common.remove")}
                </button>
              </div>
            </div>
            {#if connecting === server.id}
              <p class="hint">{t("server.waitingBrowser")}</p>
            {/if}
            {#if tests[server.id]}
              <p class="hint">{testText(tests[server.id]!)}</p>
            {/if}
          </li>
        {/each}
      </ul>
      {#if view.servers.some((s) => s.connected)}
        <p class="hint">{t("server.disconnectNote")}</p>
      {/if}
    {/if}

    <form class="add" onsubmit={add}>
      <label class="field">
        <span>{t("server.name")}</span>
        <input type="text" bind:value={name} placeholder={t("server.namePlaceholder")} required />
      </label>
      <label class="field">
        <span>{t("server.url")}</span>
        <input type="url" bind:value={url} placeholder="https://" required />
      </label>
      <button type="submit" class="btn" disabled={!!busy}>{t("server.add")}</button>
    </form>

    {#if defaults}
      <div class="defaults">
        <h3>{t("server.defaults")}</h3>
        <div class="grid">
          <label class="field">
            <span>{t("sync.mode")}</span>
            <select bind:value={defaults.mode}>
              <option value="manual">{t("sync.modeManual")}</option>
              <option value="auto">{t("sync.modeAuto")}</option>
              <option value="paused">{t("sync.modePaused")}</option>
            </select>
          </label>
          <label class="field">
            <span>{t("sync.interval")}</span>
            <input type="number" min="1" max="1440" bind:value={defaults.intervalMinutes} />
          </label>
        </div>
        <label class="check">
          <input type="checkbox" bind:checked={defaults.syncPdfs} />
          {t("sync.syncPdfs")}
        </label>
        <label class="check">
          <input type="checkbox" bind:checked={defaults.omitAiIo} />
          {t("sync.omitAiIo")}
        </label>
        <div class="buttons">
          <button class="btn" disabled={!!busy} onclick={saveDefaults}>{t("common.save")}</button>
          {#if defaultsSaved}<span class="ok">{t("common.saved")}</span>{/if}
        </div>
      </div>
    {/if}

    <p class="hint">
      {t("server.installation")} <span class="mono">{view.installationId}</span>
    </p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: 0.9rem;
  }

  .servers {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  .servers li {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.75rem;
  }

  .row {
    display: flex;
    gap: 1rem;
    justify-content: space-between;
    align-items: flex-start;
  }

  .who {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    min-width: 0;
  }

  .buttons {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    flex-wrap: wrap;
  }

  .add {
    display: grid;
    grid-template-columns: 1fr 2fr auto;
    gap: 0.75rem;
    align-items: end;
  }

  .defaults {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    border-top: 1px solid var(--border);
    padding-top: 0.9rem;
  }

  .defaults h3 {
    font-size: 1rem;
    margin: 0;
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

  .ok {
    color: var(--ok);
  }

  .error {
    color: var(--danger);
  }

  input[type="number"] {
    width: 100%;
    padding: 0.45rem 0.6rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
</style>
