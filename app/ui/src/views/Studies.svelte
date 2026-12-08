<script lang="ts">
  import { api } from "../lib/api";
  import { refreshProject, showError } from "../lib/app.svelte";
  import { t } from "../i18n/index.svelte";
  import type { MarkdownStatus, SortKey, StudyQuery } from "../lib/types";
  import { onMarkdownStatus } from "../lib/markdown";
  import BulkPdfDialog from "../lib/BulkPdfDialog.svelte";
  import DatabaseSearchDialog from "../lib/DatabaseSearchDialog.svelte";
  import ImportStudiesDialog from "../lib/ImportStudiesDialog.svelte";
  import StudyForm from "../lib/StudyForm.svelte";
  import StudyTable from "../lib/StudyTable.svelte";

  let databases = $state<string[]>([]);
  let search = $state("");
  let query = $state<Omit<StudyQuery, "offset" | "limit">>({
    search: "",
    database: null,
    duplicates: null,
    hasPdf: null,
    onlyFlagged: false,
    sort: "customId",
    descending: false,
  });
  let pdfFilter = $state<"" | "with" | "without">("");
  let version = $state(0);
  let total = $state(0);
  let filtered = $state(0);
  /** `undefined`: fechado; `null`: estudo novo. */
  let editing = $state<string | null | undefined>(undefined);
  let importing = $state(false);
  let bulk = $state(false);
  let searching = $state(false);
  let textStatus = $state<MarkdownStatus | null>(null);

  // Extração do texto dos PDFs, em segundo plano.
  $effect(() => {
    api
      .markdownStatus()
      .then((s) => (textStatus = s))
      .catch(showError);
    const unlisten = onMarkdownStatus((s) => (textStatus = s));
    return () => void unlisten.then((stop) => stop());
  });

  const pdfTotal = $derived(textStatus ? textStatus.pending + textStatus.done + textStatus.failed : 0);

  async function retryText() {
    try {
      textStatus = await api.retryMarkdownFailures();
    } catch (err) {
      showError(err);
    }
  }

  function loadDatabases() {
    api
      .studyDatabases()
      .then((list) => (databases = list))
      .catch(showError);
  }
  $effect(loadDatabases);

  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const value = search;
    clearTimeout(timer);
    timer = setTimeout(() => (query.search = value), 250);
  });

  $effect(() => {
    query.hasPdf = pdfFilter === "" ? null : pdfFilter === "with";
  });

  function sortBy(key: SortKey) {
    if (query.sort === key) query.descending = !query.descending;
    else {
      query.sort = key;
      query.descending = false;
    }
  }

  async function changed() {
    version += 1;
    loadDatabases();
    await refreshProject();
  }
</script>

<div class="page fill">
  <div class="page-head">
    <div>
      <h1>{t("step.studies")}</h1>
      <p class="lead">{t("studies.lead")}</p>
    </div>
    <div class="actions wrap">
      <button class="btn" onclick={() => (searching = true)}>{t("search.open")}</button>
      <button class="btn" onclick={() => (bulk = true)}>{t("bulk.open")}</button>
      <button class="btn" onclick={() => (importing = true)}>{t("import.open")}</button>
      <button class="btn primary" onclick={() => (editing = null)}>{t("studies.add")}</button>
    </div>
  </div>

  <div class="filters">
    <input type="search" class="search" placeholder={t("studies.search")} bind:value={search} aria-label={t("studies.search")} />
    <select bind:value={query.database} aria-label={t("studies.col.database")}>
      <option value={null}>{t("studies.allDatabases")}</option>
      {#each databases as db (db)}
        <option value={db}>{db}</option>
      {/each}
      <option value="__none">{t("studies.noDatabase")}</option>
    </select>
    <select bind:value={pdfFilter} aria-label={t("studies.pdf")}>
      <option value="">{t("studies.pdfAll")}</option>
      <option value="with">{t("studies.pdfWith")}</option>
      <option value="without">{t("studies.pdfWithout")}</option>
    </select>
    <span class="count muted">
      {filtered === total ? t("studies.count", { count: total }) : t("studies.countFiltered", { count: filtered, total })}
    </span>
  </div>

  {#if textStatus?.unavailable && pdfTotal > 0}
    <p class="text-status warning" role="status">{t("markdown.unavailable")}</p>
  {:else if textStatus && (textStatus.pending > 0 || textStatus.failed > 0)}
    <p class="text-status" role="status">
      {#if textStatus.pending > 0}
        <span class="muted">
          {textStatus.current
            ? t("markdown.progressCurrent", { done: textStatus.done, total: pdfTotal, code: textStatus.current })
            : t("markdown.progress", { done: textStatus.done, total: pdfTotal })}
        </span>
      {/if}
      {#if textStatus.failed > 0}
        <span class="warning">{t("markdown.failedCount", { count: textStatus.failed })}</span>
        <button type="button" class="btn link" onclick={retryText}>{t("markdown.retry")}</button>
      {/if}
    </p>
  {/if}

  <StudyTable
    {query}
    {version}
    onopen={(row) => (editing = row.uuid)}
    onsort={sortBy}
    onstats={(tot, fil) => {
      total = tot;
      filtered = fil;
    }}
  />
</div>

{#if editing !== undefined}
  <StudyForm uuid={editing} onclose={() => (editing = undefined)} onchange={changed} />
{/if}
{#if importing}
  <ImportStudiesDialog onclose={() => (importing = false)} onimported={changed} />
{/if}
{#if bulk}
  <BulkPdfDialog onclose={() => (bulk = false)} onchange={changed} />
{/if}
{#if searching}
  <DatabaseSearchDialog onclose={() => (searching = false)} onimported={changed} />
{/if}

<style>
  .fill {
    max-width: none;
    height: 100%;
    min-height: 420px;
  }

  .wrap {
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .filters {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    flex-wrap: wrap;
  }

  .filters .search {
    flex: 1;
    min-width: 14rem;
    padding: 0.45rem 0.6rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .filters select {
    width: auto;
  }

  .count {
    margin-left: auto;
    font-size: 0.9rem;
  }

  .text-status {
    margin: 0;
    display: flex;
    gap: 0.6rem;
    align-items: center;
    font-size: 0.9rem;
  }
</style>
