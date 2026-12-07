<script lang="ts">
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api } from "./api";
  import { showProject } from "./app.svelte";
  import { errorText, formatDate, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import { SECTIONS, type ImportPreview, type ImportResult, type ProjectView, type Section } from "./types";
  import Modal from "./Modal.svelte";

  let { project, onclose }: { project: ProjectView; onclose: () => void } = $props();

  let mode = $state<"export" | "import">("export");
  let busy = $state(false);
  let error = $state<string | null>(null);

  // Exportar
  let exportSections = $state<Section[]>([...SECTIONS]);
  let exportedTo = $state<string | null>(null);

  // Importar
  let file = $state<string | null>(null);
  let preview = $state<ImportPreview | null>(null);
  let importSections = $state<Section[]>([]);
  let result = $state<ImportResult | null>(null);

  const sectionLabel = (s: Section) => t(`section.${s}` as MessageKey);

  function switchMode(next: "export" | "import") {
    mode = next;
    error = null;
  }

  async function doExport() {
    error = null;
    try {
      const defaultPath = await api.exportDefaultPath();
      const path = await save({
        title: t("exchange.exportTitle"),
        defaultPath,
        filters: [{ name: "JSON", extensions: ["json"] }],
      });
      if (!path) return;
      busy = true;
      exportedTo = await api.exportPlanning(exportSections, path);
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function chooseFile() {
    error = null;
    result = null;
    const picked = await open({
      title: t("exchange.chooseFile"),
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (typeof picked !== "string") return;
    try {
      preview = await api.importPreview(picked);
      file = picked;
      importSections = preview.sections.map((s) => s.section);
    } catch (err) {
      preview = null;
      file = null;
      error = errorText(err);
    }
  }

  async function doImport() {
    if (!file) return;
    busy = true;
    error = null;
    try {
      result = await api.importPlanning(file, importSections);
      showProject(result.project);
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  function resultText(r: ImportResult["summary"][number]["result"]): string {
    return r.kind === "updated"
      ? t("exchange.updated")
      : t("exchange.counts", { imported: r.imported, skipped: r.skipped });
  }
</script>

<Modal title={t("exchange.title")} {onclose}>
  <div class="tabs" role="tablist">
    <button role="tab" aria-selected={mode === "export"} class:active={mode === "export"} onclick={() => switchMode("export")}>
      {t("exchange.export")}
    </button>
    <button role="tab" aria-selected={mode === "import"} class:active={mode === "import"} onclick={() => switchMode("import")}>
      {t("exchange.import")}
    </button>
  </div>

  {#if mode === "export"}
    <p class="hint">{t("exchange.exportHint")}</p>
    <fieldset>
      {#each SECTIONS as section (section)}
        <label class="check">
          <input type="checkbox" value={section} bind:group={exportSections} />
          <span>{sectionLabel(section)}</span>
        </label>
      {/each}
    </fieldset>
    {#if exportedTo}
      <p class="ok">
        {t("exchange.exported")}
        <button class="btn link" onclick={() => exportedTo && revealItemInDir(exportedTo)}>{t("exchange.showFile")}</button>
      </p>
    {/if}
  {:else}
    <p class="hint">{t("exchange.importHint", { project: project.info.name })}</p>
    <div class="actions">
      <button class="btn" onclick={chooseFile}>{t("exchange.chooseFile")}</button>
      {#if file}<span class="mono muted">{file}</span>{/if}
    </div>
    {#if preview && !result}
      <p class="hint">
        {#if preview.projectName}{t("exchange.from", { name: preview.projectName })}{/if}
        {#if preview.exportedAt} · {formatDate(preview.exportedAt)}{/if}
      </p>
      {#if preview.sections.length === 0}
        <p class="error">{t("error.nothingToImport")}</p>
      {:else}
        <fieldset>
          {#each preview.sections as s (s.section)}
            <label class="check">
              <input type="checkbox" value={s.section} bind:group={importSections} />
              <span>
                {sectionLabel(s.section)}
                {#if s.count !== null}<span class="tag">{s.count}</span>{/if}
              </span>
            </label>
          {/each}
        </fieldset>
        <small class="hint">{t("exchange.importRules")}</small>
      {/if}
    {/if}
    {#if result}
      <ul class="summary">
        {#each result.summary as s (s.section)}
          <li><strong>{sectionLabel(s.section)}:</strong> {resultText(s.result)}</li>
        {/each}
      </ul>
    {/if}
  {/if}

  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}

  {#snippet footer()}
    <button class="btn" onclick={onclose}>{t("common.close")}</button>
    {#if mode === "export"}
      <button class="btn primary" disabled={busy || exportSections.length === 0} onclick={doExport}>
        {t("exchange.exportButton")}
      </button>
    {:else if preview && !result}
      <button class="btn primary" disabled={busy || importSections.length === 0} onclick={doImport}>
        {busy ? t("exchange.importing") : t("exchange.importButton")}
      </button>
    {/if}
  {/snippet}
</Modal>

<style>
  .tabs {
    display: flex;
    gap: 0.25rem;
    border-bottom: 1px solid var(--border);
  }

  .tabs button {
    padding: 0.4rem 0.9rem;
    border: none;
    border-bottom: 2px solid transparent;
    background: none;
    cursor: pointer;
    margin-bottom: -1px;
  }

  .tabs button.active {
    border-bottom-color: var(--accent);
    color: var(--accent);
    font-weight: 600;
  }

  fieldset {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.6rem 0.9rem;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    margin: 0;
  }

  .check {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    cursor: pointer;
  }

  .summary {
    margin: 0;
    padding-left: 1.1rem;
  }
</style>
