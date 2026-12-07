<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api } from "./api";
  import { app } from "./app.svelte";
  import { errorText, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type { SearchString, StudyFilePreview, StudyImportResult } from "./types";
  import Modal from "./Modal.svelte";

  let { onclose, onimported }: { onclose: () => void; onimported: () => void } = $props();

  let strings = $state<SearchString[]>([]);
  let searchString = $state("");
  let file = $state<string | null>(null);
  let preview = $state<StudyFilePreview | null>(null);
  let result = $state<StudyImportResult | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    api
      .listSearchStrings()
      .then((list) => {
        strings = list;
        if (list.length === 1 && list[0]) searchString = list[0].uuid;
      })
      .catch((err) => (error = errorText(err)));
  });

  async function chooseFile() {
    error = null;
    result = null;
    const picked = await open({
      title: t("import.chooseFile"),
      filters: [
        { name: t("import.filterAll"), extensions: ["xlsx", "xls", "xlsm", "ods", "csv", "bib", "bibtex", "ris", "txt"] },
        { name: "Excel / ODS / CSV", extensions: ["xlsx", "xls", "xlsm", "ods", "csv"] },
        { name: "BibTeX / RIS", extensions: ["bib", "bibtex", "ris", "txt"] },
      ],
    });
    if (typeof picked !== "string") return;
    busy = true;
    try {
      preview = await api.previewStudyFile(picked);
      file = picked;
    } catch (err) {
      preview = null;
      file = null;
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function doImport() {
    if (!file || !searchString) return;
    busy = true;
    error = null;
    try {
      result = await api.importStudyFile(file, searchString);
      onimported();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  function goToStrings() {
    app.step = "searchStrings";
    onclose();
  }

  const kindLabel = (k: StudyFilePreview["kind"]) => t(`import.kind.${k}` as MessageKey);
</script>

<Modal title={t("import.title")} {onclose} width={760}>
  <p class="hint">{t("import.hint")}</p>

  {#if strings.length === 0}
    <p class="warning">
      {t("import.noStrings")}
      <button class="btn link" onclick={goToStrings}>{t("import.goToStrings")}</button>
    </p>
  {:else}
    <label class="field">
      <span>{t("import.database")}</span>
      <select bind:value={searchString} disabled={!!result}>
        <option value="" disabled>{t("import.chooseDatabase")}</option>
        {#each strings as s (s.uuid)}
          <option value={s.uuid}>{s.database}</option>
        {/each}
      </select>
      <small>{t("import.databaseHint")}</small>
    </label>
  {/if}

  <div class="actions">
    <button class="btn" onclick={chooseFile} disabled={busy || !!result}>{t("import.chooseFile")}</button>
    {#if file}<span class="mono muted">{file}</span>{/if}
  </div>

  {#if preview && !result}
    <p>
      <strong>{kindLabel(preview.kind)}</strong> ·
      {t("import.found", { count: preview.count })}
      {#if preview.problems.length > 0}
        · <span class="warning">{t("import.problems", { count: preview.problems.length })}</span>
      {/if}
    </p>
    {#if preview.columns.length > 0}
      <p class="hint">
        {t("import.columns")}
        {preview.columns.map((c) => t(`import.column.${c}` as MessageKey)).join(", ")}
      </p>
    {/if}
    {#if preview.sample.length > 0}
      <table>
        <thead>
          <tr>
            <th>{t("studies.col.title")}</th>
            <th>{t("studies.col.year")}</th>
            <th>{t("studies.col.doi")}</th>
          </tr>
        </thead>
        <tbody>
          {#each preview.sample as s, i (i)}
            <tr>
              <td>{s.name}</td>
              <td>{s.year ?? ""}</td>
              <td class="mono">{s.doi ?? ""}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if preview.count > preview.sample.length}
        <p class="hint">{t("import.more", { count: preview.count - preview.sample.length })}</p>
      {/if}
    {/if}
    {#if preview.problems.length > 0}
      <details>
        <summary>{t("import.problems", { count: preview.problems.length })}</summary>
        <ul>
          {#each preview.problems as p (p.row)}
            <li>{t("import.rowProblem", { row: p.row, problem: t(`import.issue.${p.issue}` as MessageKey) })}</li>
          {/each}
        </ul>
      </details>
    {/if}
  {/if}

  {#if result}
    <p class="ok">{t("import.done", { imported: result.imported, skipped: result.skipped })}</p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#snippet footer()}
    {#if result}
      <button class="btn primary" onclick={onclose}>{t("common.close")}</button>
    {:else}
      <button class="btn" onclick={onclose}>{t("common.cancel")}</button>
      <button
        class="btn primary"
        onclick={doImport}
        disabled={busy || !preview || preview.count === 0 || !searchString}
      >
        {busy ? t("import.importing") : t("import.import", { count: preview?.count ?? 0 })}
      </button>
    {/if}
  {/snippet}
</Modal>

<style>
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.85rem;
  }

  th,
  td {
    text-align: left;
    padding: 0.35rem 0.5rem;
    border-bottom: 1px solid var(--border);
    vertical-align: top;
  }

  th {
    background: var(--surface-2);
  }

  details ul {
    margin: 0.4rem 0 0;
    font-size: 0.85rem;
  }
</style>
