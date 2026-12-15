<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api } from "../lib/api";
  import { openSettings, showError, showProject } from "../lib/app.svelte";
  import { formatDate, t } from "../i18n/index.svelte";
  import type { RecentView } from "../lib/types";
  import NewProjectDialog from "../lib/NewProjectDialog.svelte";
  import CloneDialog from "../lib/CloneDialog.svelte";

  let recent = $state<RecentView[]>([]);
  let creating = $state(false);
  let cloning = $state(false);
  let busy = $state(false);

  /** Parent folder of the most recent project, suggested for the next one. */
  const suggestedParent = $derived.by(() => {
    const path = recent.find((r) => r.available)?.path;
    if (!path) return "";
    const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
    return cut > 0 ? path.slice(0, cut) : "";
  });

  onMount(async () => {
    try {
      recent = await api.listRecent();
    } catch (err) {
      showError(err);
    }
  });

  async function openPath(path: string) {
    busy = true;
    try {
      showProject(await api.openProject(path));
    } catch (err) {
      showError(err);
      recent = await api.listRecent().catch(() => recent);
    } finally {
      busy = false;
    }
  }

  async function chooseAndOpen() {
    const path = await open({ directory: true, title: t("openProject.dialogTitle") });
    if (typeof path === "string") await openPath(path);
  }

  async function forget(path: string) {
    try {
      recent = await api.forgetRecent(path);
    } catch (err) {
      showError(err);
    }
  }
</script>

<div class="home">
  <section class="hero">
    <h1>{t("app.name")}</h1>
    <p lang="en">{t("app.fullName")}</p>
    <p class="muted">{t("app.tagline")}</p>
    <div class="actions">
      <button class="btn primary" onclick={() => (creating = true)} disabled={busy}>
        {t("home.newProject")}
      </button>
      <button class="btn" onclick={chooseAndOpen} disabled={busy}>{t("home.openProject")}</button>
      <button class="btn" onclick={() => (cloning = true)} disabled={busy}>{t("home.cloneProject")}</button>
    </div>
  </section>

  <section class="recent">
    <h2>{t("home.recent")}</h2>
    {#if recent.length === 0}
      <p class="muted">{t("home.noRecent")}</p>
    {:else}
      <ul>
        {#each recent as item (item.path)}
          <li class:missing={!item.available}>
            <button
              class="open"
              onclick={() => openPath(item.path)}
              disabled={busy || !item.available}
            >
              <span class="name">{item.name}</span>
              <span class="path mono">{item.path}</span>
              <span class="meta">
                {#if item.available}
                  {t("home.lastOpened", { date: formatDate(item.lastOpened) })}
                {:else}
                  {t("home.missing")}
                {/if}
              </span>
            </button>
            <button class="btn link" onclick={() => forget(item.path)} title={t("home.forget")}>
              {t("home.forget")}
            </button>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>

{#if cloning}
  <CloneDialog
    initialParent={suggestedParent}
    onclose={() => (cloning = false)}
    onsettings={() => {
      cloning = false;
      openSettings();
    }}
    oncloned={(project) => {
      cloning = false;
      showProject(project);
    }}
  />
{/if}

{#if creating}
  <NewProjectDialog
    initialParent={suggestedParent}
    onclose={() => (creating = false)}
    oncreated={(project) => {
      creating = false;
      showProject(project);
    }}
  />
{/if}

<style>
  .home {
    max-width: 820px;
    margin: 0 auto;
    padding: 2.5rem 1.5rem;
    display: flex;
    flex-direction: column;
    gap: 2.5rem;
  }

  .hero {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .actions {
    display: flex;
    gap: 0.6rem;
    margin-top: 1rem;
  }

  .recent {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  li {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding-right: 0.5rem;
  }

  .open {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 0.15rem;
    text-align: left;
    background: none;
    border: none;
    padding: 0.75rem 1rem;
    cursor: pointer;
    border-radius: var(--radius);
  }

  .open:hover:not(:disabled) .name {
    color: var(--accent);
  }

  .open:disabled {
    cursor: default;
  }

  .name {
    font-weight: 600;
  }

  .path {
    color: var(--text-muted);
  }

  .meta {
    color: var(--text-muted);
    font-size: 0.85rem;
  }

  li.missing .name {
    text-decoration: line-through;
    color: var(--text-muted);
  }
</style>
