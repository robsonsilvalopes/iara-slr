<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api } from "./api";
  import { errorText, t } from "../i18n/index.svelte";
  import type { BulkPdfResult, StudyRow } from "./types";
  import Modal from "./Modal.svelte";

  let { onclose, onchange }: { onclose: () => void; onchange: () => void } = $props();

  let result = $state<BulkPdfResult | null>(null);
  /** Código digitado para cada PDF sem estudo, pelo caminho do arquivo. */
  let codes = $state<Record<string, string>>({});
  let options = $state<StudyRow[]>([]);
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function choose() {
    error = null;
    const picked = await open({
      title: t("bulk.choose"),
      multiple: true,
      filters: [{ name: "PDF", extensions: ["pdf"] }],
    });
    const paths = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
    if (paths.length === 0) return;
    busy = true;
    try {
      result = await api.attachPdfsByName(paths);
      codes = {};
      if (result.assigned.length > 0) onchange();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  let timer: ReturnType<typeof setTimeout> | undefined;
  function lookup(value: string) {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      try {
        const page = await api.studyPage({
          search: value,
          database: null,
          duplicates: null,
          hasPdf: null,
          onlyFlagged: false,
          sort: "customId",
          descending: false,
          offset: 0,
          limit: 20,
        });
        options = page.rows;
      } catch {
        options = [];
      }
    }, 200);
  }

  async function assign(file: { file: string; path: string }) {
    const code = (codes[file.path] ?? "").trim().toLowerCase();
    error = null;
    try {
      const page = await api.studyPage({
        search: code,
        database: null,
        duplicates: null,
        hasPdf: null,
        onlyFlagged: false,
        sort: "customId",
        descending: false,
        offset: 0,
        limit: 50,
      });
      const study = page.rows.find((r) => r.customId.toLowerCase() === code);
      if (!study) {
        error = t("bulk.unknownCode", { code: codes[file.path] ?? "" });
        return;
      }
      await api.attachStudyPdf(study.uuid, file.path);
      if (result) {
        result.unassigned = result.unassigned.filter((u) => u.path !== file.path);
        result.assigned = [...result.assigned, { file: file.file, uuid: study.uuid, customId: study.customId, name: study.name }];
      }
      onchange();
    } catch (err) {
      error = errorText(err);
    }
  }
</script>

<datalist id="study-codes">
  {#each options as o (o.uuid)}
    <option value={o.customId}>{o.name}</option>
  {/each}
</datalist>

<Modal title={t("bulk.title")} {onclose} width={720}>
  <p class="hint">{t("bulk.hint")}</p>
  <div class="actions">
    <button class="btn primary" onclick={choose} disabled={busy}>{busy ? t("bulk.copying") : t("bulk.choose")}</button>
  </div>

  {#if result}
    <p class="ok">{t("bulk.assigned", { count: result.assigned.length })}</p>
    {#if result.assigned.length > 0}
      <details>
        <summary>{t("bulk.assignedList")}</summary>
        <ul class="list">
          {#each result.assigned as a (a.file + a.uuid)}
            <li><span class="mono">{a.file}</span> → <strong>{a.customId}</strong> {a.name}</li>
          {/each}
        </ul>
      </details>
    {/if}
    {#if result.unassigned.length > 0}
      <p class="warning">{t("bulk.unassigned", { count: result.unassigned.length })}</p>
      <ul class="list">
        {#each result.unassigned as u (u.path)}
          <li class="row">
            <span class="mono file">{u.file}</span>
            <input
              type="text"
              list="study-codes"
              placeholder={t("bulk.codePlaceholder")}
              bind:value={codes[u.path]}
              oninput={(e) => lookup(e.currentTarget.value)}
            />
            <button class="btn" onclick={() => assign(u)} disabled={!codes[u.path]?.trim()}>{t("bulk.assign")}</button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#snippet footer()}
    <button class="btn primary" onclick={onclose}>{t("common.close")}</button>
  {/snippet}
</Modal>

<style>
  .list {
    margin: 0.3rem 0 0;
    padding-left: 1.1rem;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    font-size: 0.9rem;
  }

  .row {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }

  .row .file {
    flex: 1;
    min-width: 0;
  }

  .row input {
    width: 10rem;
  }
</style>
