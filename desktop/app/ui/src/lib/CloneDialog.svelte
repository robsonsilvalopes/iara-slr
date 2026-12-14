<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api } from "./api";
  import { errorText, formatDate, t } from "../i18n/index.svelte";
  import type { ProjectView, RemoteProject, ServerView, SyncStage } from "./types";
  import Modal from "./Modal.svelte";

  interface Props {
    initialParent: string;
    onclose: () => void;
    oncloned: (project: ProjectView) => void;
    onsettings: () => void;
  }

  let { initialParent, onclose, oncloned, onsettings }: Props = $props();

  let servers = $state<ServerView[] | null>(null);
  let serverId = $state("");
  let projects = $state<RemoteProject[] | null>(null);
  let chosen = $state("");
  let parent = $state(untrack(() => initialParent));
  let error = $state<string | null>(null);
  let loading = $state(false);
  let busy = $state(false);
  let stage = $state<SyncStage | null>(null);
  let unlisten: UnlistenFn | null = null;

  const canClone = $derived(!busy && !!serverId && !!chosen && parent.length > 0);

  onMount(async () => {
    unlisten = await listen<SyncStage>("sync-progress", (e) => (stage = e.payload));
    try {
      servers = (await api.listServers()).servers.filter((s) => s.connected);
      serverId = servers[0]?.id ?? "";
      if (serverId) await loadProjects();
    } catch (err) {
      error = errorText(err);
    }
  });

  onDestroy(() => unlisten?.());

  async function loadProjects() {
    loading = true;
    error = null;
    projects = null;
    chosen = "";
    try {
      projects = await api.remoteProjects(serverId);
    } catch (err) {
      error = errorText(err);
    } finally {
      loading = false;
    }
  }

  async function chooseParent() {
    const picked = await open({
      directory: true,
      title: t("newProject.chooseLocation"),
      defaultPath: parent || undefined,
    });
    if (typeof picked === "string") parent = picked;
  }

  async function clone(event: SubmitEvent) {
    event.preventDefault();
    if (!canClone) return;
    busy = true;
    error = null;
    stage = { stage: "connecting" };
    try {
      oncloned(await api.cloneRemoteProject(serverId, chosen, parent));
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
      stage = null;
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
</script>

<Modal title={t("clone.title")} onclose={() => !busy && onclose()} width={640}>
  <form id="clone-project" onsubmit={clone}>
    {#if servers && servers.length === 0}
      <p class="muted">{t("sync.noServer")}</p>
      <div><button type="button" class="btn" onclick={onsettings}>{t("sync.openSettings")}</button></div>
    {:else if servers}
      <label class="field">
        <span>{t("sync.server")}</span>
        <select bind:value={serverId} onchange={loadProjects} disabled={busy}>
          {#each servers as s (s.id)}
            <option value={s.id}>{s.name} · {s.account?.name}</option>
          {/each}
        </select>
      </label>

      <div class="field">
        <span>{t("clone.project")}</span>
        {#if loading}
          <p class="muted">{t("common.loading")}</p>
        {:else if projects && projects.length === 0}
          <p class="muted">{t("clone.none")}</p>
        {:else if projects}
          <ul class="projects">
            {#each projects as p (p.uuid)}
              <li>
                <label class:selected={chosen === p.uuid}>
                  <input type="radio" name="remote" value={p.uuid} bind:group={chosen} disabled={busy} />
                  <span class="name">{p.name}</span>
                  <span class="muted">
                    {p.role === "owner" ? t("sync.roleOwner") : t("clone.ownedBy", { name: p.owner.name })}
                    · {formatDate(p.updatedAt)}
                  </span>
                </label>
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      <div class="field">
        <span>{t("newProject.location")}</span>
        <div class="row">
          <input type="text" value={parent} readonly aria-label={t("newProject.location")} />
          <button type="button" class="btn" onclick={chooseParent} disabled={busy}>
            {t("newProject.choose")}
          </button>
        </div>
      </div>
      {#if stage && busy}<p class="hint" aria-live="polite">{stageText(stage)}</p>{/if}
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </form>

  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose} disabled={busy}>{t("common.cancel")}</button>
    <button type="submit" form="clone-project" class="btn primary" disabled={!canClone}>
      {busy ? t("clone.cloning") : t("clone.submit")}
    </button>
  {/snippet}
</Modal>

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  .row {
    display: flex;
    gap: 0.5rem;
  }

  .projects {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 16rem;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .projects label {
    display: grid;
    grid-template-columns: auto 1fr;
    column-gap: 0.5rem;
    padding: 0.5rem 0.6rem;
    cursor: pointer;
  }

  .projects label.selected {
    background: var(--accent-soft);
  }

  .projects .muted {
    grid-column: 2;
    font-size: 0.85rem;
  }

  .name {
    font-weight: 600;
  }

  .error {
    color: var(--danger);
  }
</style>
