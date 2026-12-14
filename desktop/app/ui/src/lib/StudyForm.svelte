<script lang="ts">
  import { ask, open } from "@tauri-apps/plugin-dialog";
  import { api } from "./api";
  import { focusOnMount } from "./focus";
  import { errorText, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type { DuplicateMatch, Study, StudyInput } from "./types";
  import { onMarkdownStatus } from "./markdown";
  import MarkdownViewer from "./MarkdownViewer.svelte";
  import Modal from "./Modal.svelte";

  interface Props {
    /** `null`: estudo novo. */
    uuid: string | null;
    onclose: () => void;
    /** Algo mudou (salvo, apagado, PDF trocado). */
    onchange: () => void;
  }

  let { uuid, onclose, onchange }: Props = $props();

  type Status = "" | "1" | "0";
  const STATUS_FIELDS = ["duplicatesStatus", "initialStatus", "finalStatus", "extractionStatus"] as const;

  let study = $state<Study | null>(null);
  let matches = $state<DuplicateMatch[]>([]);
  let form = $state({
    customId: "",
    name: "",
    year: "",
    authors: "",
    documentType: "",
    journalConference: "",
    tags: "",
    notes: "",
    doi: "",
    link: "",
    keywords: "",
    source: "",
    abstract: "",
  });
  let statuses = $state<Record<(typeof STATUS_FIELDS)[number], Status>>({
    duplicatesStatus: "",
    initialStatus: "",
    finalStatus: "",
    extractionStatus: "",
  });
  /** PDF escolhido para um estudo novo; é anexado depois de salvar. */
  let pendingPdf = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let viewingText = $state(false);

  const toStatus = (v: boolean | null): Status => (v === null ? "" : v ? "1" : "0");
  const fromStatus = (v: Status): boolean | null => (v === "" ? null : v === "1");
  const text = (v: string): string | null => (v.trim() === "" ? null : v);

  function fill(s: Study) {
    study = s;
    form = {
      customId: s.customId,
      name: s.name,
      year: s.year?.toString() ?? "",
      authors: s.authors ?? "",
      documentType: s.documentType ?? "",
      journalConference: s.journalConference ?? "",
      tags: s.tags ?? "",
      notes: s.notes ?? "",
      doi: s.doi ?? "",
      link: s.link ?? "",
      keywords: s.keywords ?? "",
      source: s.source ?? "",
      abstract: s.abstract ?? "",
    };
    for (const f of STATUS_FIELDS) statuses[f] = toStatus(s[f]);
  }

  /** Só a parte do PDF: o resto do formulário pode estar sendo editado. */
  async function refreshPdf() {
    if (!uuid || !study) return;
    try {
      const fresh = (await api.getStudy(uuid)).study;
      study = { ...study, pdfPath: fresh.pdfPath, mdPath: fresh.mdPath, markdownError: fresh.markdownError };
    } catch {
      // O estudo pode ter sido apagado; o formulário mostra o erro ao salvar.
    }
  }

  /** O texto do PDF é extraído em segundo plano: atualiza quando a fila andar. */
  const converting = $derived(!!study?.pdfPath && !study.mdPath && !study.markdownError);
  $effect(() => {
    if (!converting) return;
    const unlisten = onMarkdownStatus(() => void refreshPdf());
    return () => void unlisten.then((stop) => stop());
  });

  async function regenerateText() {
    if (!uuid) return;
    try {
      const fresh = await api.regenerateMarkdown(uuid);
      if (study) study = { ...study, mdPath: fresh.mdPath, markdownError: fresh.markdownError };
    } catch (err) {
      error = errorText(err);
    }
  }

  $effect(() => {
    if (!uuid) return;
    api
      .getStudy(uuid)
      .then((detail) => fill(detail.study))
      .catch((err) => (error = errorText(err)));
    api
      .duplicateMatches(uuid)
      .then((m) => (matches = m))
      .catch(() => (matches = []));
  });

  function input(): StudyInput {
    const year = form.year.trim();
    return {
      customId: text(form.customId),
      name: form.name,
      year: year === "" ? null : Number(year),
      authors: text(form.authors),
      documentType: text(form.documentType),
      journalConference: text(form.journalConference),
      tags: text(form.tags),
      notes: text(form.notes),
      doi: text(form.doi),
      keywords: text(form.keywords),
      source: text(form.source),
      abstract: text(form.abstract),
      link: text(form.link),
      duplicatesStatus: fromStatus(statuses.duplicatesStatus),
      initialStatus: fromStatus(statuses.initialStatus),
      finalStatus: fromStatus(statuses.finalStatus),
      extractionStatus: fromStatus(statuses.extractionStatus),
    };
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (form.year.trim() !== "" && !/^\d{4}$/.test(form.year.trim())) {
      error = t("error.invalidYear");
      return;
    }
    busy = true;
    error = null;
    try {
      const saved = await api.saveStudy(uuid, input());
      if (pendingPdf) await api.attachStudyPdf(saved.uuid, pendingPdf);
      onchange();
      onclose();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function choosePdf(): Promise<string | null> {
    const picked = await open({
      title: t("studies.choosePdf"),
      filters: [{ name: "PDF", extensions: ["pdf"] }],
    });
    return typeof picked === "string" ? picked : null;
  }

  async function attach() {
    const path = await choosePdf();
    if (!path) return;
    if (!uuid) {
      pendingPdf = path;
      return;
    }
    try {
      fill(await api.attachStudyPdf(uuid, path));
      onchange();
    } catch (err) {
      error = errorText(err);
    }
  }

  async function removePdf() {
    if (!uuid) return;
    const confirmed = await ask(t("studies.confirmRemovePdf"), { title: t("studies.pdf"), kind: "warning" });
    if (!confirmed) return;
    try {
      fill(await api.removeStudyPdf(uuid));
      onchange();
    } catch (err) {
      error = errorText(err);
    }
  }

  async function openPdf() {
    if (!uuid) return;
    try {
      await api.openStudyPdf(uuid);
    } catch (err) {
      error = errorText(err);
    }
  }

  async function remove() {
    if (!uuid || !study) return;
    const confirmed = await ask(t("studies.confirmDelete", { code: study.customId, name: study.name }), {
      title: t("studies.delete"),
      kind: "warning",
    });
    if (!confirmed) return;
    try {
      await api.deleteStudy(uuid);
      onchange();
      onclose();
    } catch (err) {
      error = errorText(err);
    }
  }

  const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;
</script>

<Modal title={uuid ? t("studies.edit") : t("studies.add")} {onclose} width={820}>
  <form id="study-form" class="grid" onsubmit={save}>
    <label class="field">
      <span>{t("studies.field.customId")}</span>
      <input type="text" bind:value={form.customId} maxlength="30" placeholder={t("studies.customIdAuto")} />
    </label>
    <label class="field">
      <span>{t("studies.field.year")}</span>
      <input type="text" inputmode="numeric" bind:value={form.year} maxlength="4" placeholder="2024" />
    </label>
    <label class="field wide">
      <span>{t("studies.field.name")}</span>
      <input type="text" bind:value={form.name} maxlength="255" required use:focusOnMount />
    </label>
    <label class="field wide">
      <span>{t("studies.field.authors")}</span>
      <input type="text" bind:value={form.authors} />
    </label>
    <label class="field">
      <span>{t("studies.field.documentType")}</span>
      <input type="text" bind:value={form.documentType} maxlength="255" />
    </label>
    <label class="field">
      <span>{t("studies.field.journalConference")}</span>
      <input type="text" bind:value={form.journalConference} maxlength="255" />
    </label>
    <label class="field">
      <span>{t("studies.field.doi")}</span>
      <input type="text" bind:value={form.doi} maxlength="255" />
    </label>
    <label class="field">
      <span>{t("studies.field.link")}</span>
      <input type="url" bind:value={form.link} maxlength="500" placeholder="https://" />
    </label>
    <label class="field">
      <span>{t("studies.field.source")}</span>
      <input type="text" bind:value={form.source} />
      {#if study?.searchStringUuid}<small>{t("studies.linkedDatabase", { name: study.database ?? "" })}</small>{/if}
    </label>
    <label class="field">
      <span>{t("studies.field.keywords")}</span>
      <input type="text" bind:value={form.keywords} />
    </label>
    <label class="field wide">
      <span>{t("studies.field.abstract")}</span>
      <textarea bind:value={form.abstract} rows="5"></textarea>
    </label>
    <label class="field">
      <span>{t("studies.field.tags")}</span>
      <textarea bind:value={form.tags} rows="2"></textarea>
    </label>
    <label class="field">
      <span>{t("studies.field.notes")}</span>
      <textarea bind:value={form.notes} rows="2"></textarea>
    </label>

    <fieldset class="wide statuses">
      <legend>{t("studies.statuses")}</legend>
      {#each STATUS_FIELDS as f (f)}
        <label class="field">
          <span>{t(`studies.field.${f}` as MessageKey)}</span>
          <select bind:value={statuses[f]}>
            <option value="">{t("decision.na")}</option>
            <option value="1">{t("decision.include")}</option>
            <option value="0">{t("decision.exclude")}</option>
          </select>
        </label>
      {/each}
    </fieldset>

    <fieldset class="wide">
      <legend>{t("studies.pdf")}</legend>
      <div class="actions">
        {#if study?.pdfPath}
          <span class="ok">{t("studies.hasPdf")}</span>
          <button type="button" class="btn" onclick={openPdf}>{t("studies.openPdf")}</button>
          <button type="button" class="btn" onclick={attach}>{t("studies.replacePdf")}</button>
          <button type="button" class="btn link danger" onclick={removePdf}>{t("studies.removePdf")}</button>
        {:else if pendingPdf}
          <span class="mono">{fileName(pendingPdf)}</span>
          <button type="button" class="btn link" onclick={() => (pendingPdf = null)}>{t("common.remove")}</button>
        {:else}
          <span class="muted">{t("studies.noPdf")}</span>
          <button type="button" class="btn" onclick={attach}>{t("studies.attachPdf")}</button>
        {/if}
      </div>
      {#if study?.pdfPath}
        <div class="actions text-row">
          <span class="label">{t("markdown.label")}:</span>
          {#if study.mdPath}
            <span class="ok">{t("markdown.ready")}</span>
            <button type="button" class="btn" onclick={() => (viewingText = true)}>{t("markdown.view")}</button>
            <button type="button" class="btn link" onclick={regenerateText}>{t("markdown.regenerate")}</button>
          {:else if study.markdownError}
            <span class="warning">{t(`markdown.error.${study.markdownError}` as MessageKey)}</span>
            <button type="button" class="btn link" onclick={regenerateText}>{t("markdown.retry")}</button>
          {:else}
            <span class="muted">{t("markdown.converting")}</span>
          {/if}
        </div>
      {/if}
    </fieldset>

    {#if matches.length > 0}
      <fieldset class="wide">
        <legend>{t("studies.possibleDuplicates", { count: matches.length })}</legend>
        <ul class="matches">
          {#each matches as m (m.uuid)}
            <li>
              <strong>{m.customId}</strong> {m.name}
              <span class="tag">{m.fields.map((f) => t(`match.${f}` as MessageKey)).join(", ")}</span>
            </li>
          {/each}
        </ul>
      </fieldset>
    {/if}

    {#if study}
      <p class="wide hint">
        {t("studies.origin", { method: study.registrationMethod ?? "—" })}
      </p>
    {/if}
    {#if error}<p class="wide error" role="alert">{error}</p>{/if}
  </form>

  {#snippet footer()}
    {#if uuid}
      <button type="button" class="btn link danger left" onclick={remove}>{t("studies.delete")}</button>
    {/if}
    <button type="button" class="btn" onclick={onclose}>{t("common.cancel")}</button>
    <button type="submit" form="study-form" class="btn primary" disabled={busy || !form.name.trim()}>
      {busy ? t("common.saving") : t("common.save")}
    </button>
  {/snippet}
</Modal>

{#if viewingText && uuid && study}
  <MarkdownViewer {uuid} code={study.customId} onclose={() => (viewingText = false)} />
{/if}

<style>
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.75rem 1rem;
  }

  .wide {
    grid-column: 1 / -1;
  }

  fieldset {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.6rem 0.8rem 0.8rem;
    margin: 0;
  }

  legend {
    font-weight: 600;
    font-size: 0.9rem;
    padding: 0 0.3rem;
  }

  .statuses {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 0.75rem;
  }

  .matches {
    margin: 0;
    padding-left: 1.1rem;
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    font-size: 0.9rem;
  }

  .left {
    margin-right: auto;
  }

  .text-row {
    margin-top: 0.5rem;
  }

  .text-row .label {
    font-size: 0.9rem;
    font-weight: 600;
  }
</style>
