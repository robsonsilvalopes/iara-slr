<script lang="ts">
  import { onMount } from "svelte";
  import { app, boot, openModels, openSettings } from "./lib/app.svelte";
  import { checkForUpdates, installUpdate, updates } from "./lib/updates.svelte";
  import { t } from "./i18n/index.svelte";
  import Home from "./views/Home.svelte";
  import Models from "./views/Models.svelte";
  import Project from "./views/Project.svelte";
  import Settings from "./views/Settings.svelte";

  onMount(async () => {
    await boot();
    // In development there is no release to compare with.
    if (import.meta.env.PROD) void checkForUpdates(true);
  });

  const percent = $derived(
    updates.total ? Math.min(100, Math.round((updates.downloaded / updates.total) * 100)) : null,
  );
</script>

<div class="shell">
  <header class="topbar">
    <div class="brand">
      <svg viewBox="0 0 1024 1024" aria-hidden="true">
        <rect x="64" y="64" width="896" height="896" rx="200" fill="#1f4e79" />
        <rect x="310" y="290" width="380" height="480" rx="36" fill="#fff" />
        <circle cx="660" cy="660" r="120" fill="none" stroke="#f2b134" stroke-width="56" />
      </svg>
      <span>{t("app.name")}</span>
      {#if app.project && app.view !== "home"}
        <span class="sep">/</span>
        <span class="project-name">{app.project.info.name}</span>
      {/if}
    </div>
    <div class="top-actions">
      {#if app.view !== "models"}
        <button class="btn link" onclick={openModels}>{t("nav.models")}</button>
      {/if}
      {#if app.view !== "settings"}
        <button class="btn link" onclick={openSettings}>{t("nav.settings")}</button>
      {/if}
    </div>
  </header>

  {#if updates.available && !updates.dismissed}
    <div class="update" role="status">
      {#if updates.installing}
        <span>
          {percent === null
            ? t("update.downloading")
            : t("update.downloadingPercent", { percent })}
        </span>
      {:else}
        <span>{t("update.available", { version: updates.available.version })}</span>
        <button class="btn primary" onclick={installUpdate}>{t("update.install")}</button>
        <button class="btn link" onclick={() => (updates.dismissed = true)}>
          {t("update.later")}
        </button>
      {/if}
    </div>
  {/if}

  {#if app.error}
    <div class="error" role="alert">
      <strong>{t("error.title")}:</strong>
      <span>{app.error}</span>
      <button class="btn link" onclick={() => (app.error = null)}>{t("common.dismiss")}</button>
    </div>
  {/if}

  <main>
    {#if !app.ready}
      <!-- loading -->
    {:else if app.view === "settings"}
      <Settings />
    {:else if app.view === "models"}
      <Models />
    {:else if app.view === "project" && app.project}
      <Project project={app.project} />
    {:else}
      <Home />
    {/if}
  </main>
</div>

<style>
  .shell {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0.5rem 1rem;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-weight: 600;
    min-width: 0;
  }

  .brand svg {
    width: 22px;
    height: 22px;
    flex: none;
  }

  .top-actions {
    display: flex;
    gap: 0.25rem;
  }

  .sep {
    color: var(--text-muted);
  }

  .project-name {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .update {
    display: flex;
    gap: 0.75rem;
    align-items: center;
    padding: 0.5rem 1rem;
    background: var(--accent-soft);
    border-bottom: 1px solid var(--border);
  }

  .update span {
    flex: 1;
  }

  .error {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    padding: 0.6rem 1rem;
    background: var(--danger-soft);
    color: var(--danger);
    border-bottom: 1px solid var(--border);
  }

  .error span {
    flex: 1;
  }

  main {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
</style>
