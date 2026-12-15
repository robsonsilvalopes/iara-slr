<script lang="ts">
  import { untrack } from "svelte";
  import { ask } from "@tauri-apps/plugin-dialog";
  import { api } from "../lib/api";
  import { focusOnMount } from "../lib/focus";
  import { app, refreshProject, showError } from "../lib/app.svelte";
  import { errorText, t } from "../i18n/index.svelte";
  import type { ApiSource, SearchString } from "../lib/types";

  const SOURCES: { value: ApiSource; label: string }[] = [
    { value: "scopus", label: "Scopus" },
    { value: "ieee", label: "IEEE Xplore" },
    { value: "pubmed", label: "PubMed" },
    { value: "openalex", label: "OpenAlex" },
  ];
  const DATABASES = [
    "Scopus",
    "IEEE Xplore",
    "PubMed",
    "OpenAlex",
    "Web of Science",
    "ACM Digital Library",
    "SpringerLink",
    "ScienceDirect",
    "ERIC",
    "Google Scholar",
  ];

  let items = $state<SearchString[]>([]);
  let loaded = $state(false);
  let editing = $state<string | null>(null);
  let form = $state({ database: "", apiSource: "" as ApiSource | "", string: "" });
  let busy = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    api
      .listSearchStrings()
      .then((list) => (items = list))
      .catch(showError)
      .finally(() => (loaded = true));
  });

  // Draft coming from the framework: opens the editor already filled in.
  untrack(() => {
    const draft = app.draftSearchString;
    if (draft) {
      app.draftSearchString = null;
      editing = "";
      form = { database: draft.database, apiSource: draft.apiSource ?? "", string: draft.string };
    }
  });

  function startNew() {
    editing = "";
    form = { database: "", apiSource: "", string: "" };
    error = null;
  }

  function startEdit(item: SearchString) {
    editing = item.uuid;
    form = { database: item.database, apiSource: item.apiSource ?? "", string: item.string };
    error = null;
  }

  // Choosing a database with an API suggests the source, if there is none yet.
  function databaseChanged() {
    if (form.apiSource) return;
    const match = SOURCES.find((s) => s.label.toLowerCase() === form.database.trim().toLowerCase());
    if (match) form.apiSource = match.value;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = null;
    try {
      items = await api.saveSearchString(editing || null, {
        database: form.database,
        apiSource: form.apiSource || null,
        string: form.string,
      });
      editing = null;
      await refreshProject();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function remove(item: SearchString) {
    const confirmed = await ask(t("searchStrings.confirmDelete", { database: item.database }), {
      title: t("step.searchStrings"),
      kind: "warning",
    });
    if (!confirmed) return;
    try {
      items = await api.deleteSearchString(item.uuid);
      if (editing === item.uuid) editing = null;
      await refreshProject();
    } catch (err) {
      showError(err);
    }
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
    } catch (err) {
      showError(err);
    }
  }
</script>

<datalist id="databases">
  {#each DATABASES as db (db)}
    <option value={db}></option>
  {/each}
</datalist>

{#snippet editor()}
  <form class="editor" onsubmit={save}>
    <div class="grid">
      <label class="field">
        <span>{t("searchStrings.database")}</span>
          <input
          type="text"
          list="databases"
          bind:value={form.database}
          onchange={databaseChanged}
          maxlength="250"
          required
          use:focusOnMount
        />
      </label>
      <label class="field">
        <span>{t("searchStrings.apiSource")}</span>
        <select bind:value={form.apiSource}>
          <option value="">{t("searchStrings.noApi")}</option>
          {#each SOURCES as s (s.value)}
            <option value={s.value}>{s.label}</option>
          {/each}
        </select>
      </label>
    </div>
    <small class="hint">{t("searchStrings.apiSourceHint")}</small>
    <label class="field">
      <span>{t("searchStrings.string")}</span>
      <textarea class="mono" bind:value={form.string} rows="5" required></textarea>
    </label>
    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}
    <div class="actions">
      <button
        type="submit"
        class="btn primary"
        disabled={busy || !form.database.trim() || !form.string.trim()}
      >
        {busy ? t("common.saving") : t("common.save")}
      </button>
      <button type="button" class="btn" onclick={() => (editing = null)}>{t("common.cancel")}</button>
    </div>
  </form>
{/snippet}

<div class="page">
  <div class="page-head">
    <div>
      <h1>{t("step.searchStrings")}</h1>
      <p class="lead">{t("searchStrings.lead")}</p>
    </div>
    <div class="actions">
      <button class="btn" onclick={() => (app.step = "questionFramework")}>
        {t("searchStrings.fromFramework")}
      </button>
      <button class="btn primary" onclick={startNew} disabled={editing === ""}>
        {t("searchStrings.add")}
      </button>
    </div>
  </div>

  {#if editing === ""}
    {@render editor()}
  {/if}

  {#if loaded && items.length === 0 && editing !== ""}
    <p class="empty">{t("searchStrings.empty")}</p>
  {/if}

  <ul class="items">
    {#each items as item (item.uuid)}
      {#if editing === item.uuid}
        <li>{@render editor()}</li>
      {:else}
        <li class="item">
          <div class="body">
            <p class="title">
              <strong>{item.database}</strong>
              {#if item.apiSource}
                <span class="tag">API: {SOURCES.find((s) => s.value === item.apiSource)?.label}</span>
              {/if}
            </p>
            <pre class="mono">{item.string}</pre>
          </div>
          <div class="tools">
            <button class="btn link" onclick={() => copy(item.string)}>{t("common.copy")}</button>
            <button class="btn link" onclick={() => startEdit(item)}>{t("common.edit")}</button>
            <button class="btn link danger" onclick={() => remove(item)}>{t("common.delete")}</button>
          </div>
        </li>
      {/if}
    {/each}
  </ul>
</div>

<style>
  .grid {
    display: grid;
    grid-template-columns: 2fr 1fr;
    gap: 0.75rem;
  }

  .title {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    margin-bottom: 0.35rem;
  }

  pre {
    margin: 0;
  }
</style>
