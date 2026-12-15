<script lang="ts">
  import { untrack } from "svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api } from "../../lib/api";
  import { refreshProject, showError } from "../../lib/app.svelte";
  import { errorText, t } from "../../i18n/index.svelte";
  import type { MessageKey } from "../../i18n/pt-BR";
  import type { NumberedItem, Screening, Study, StudyScreening } from "../../lib/types";
  import AiOutput from "../../lib/AiOutput.svelte";
  import ArticleView from "../../lib/ArticleView.svelte";
  import { articleMissing } from "../../lib/articleState";
  import PdfViewer from "../../lib/PdfViewer.svelte";

  interface Props {
    screening: Screening;
    /** The studies in the order of the list when the reader opened (previous / next). */
    order: string[];
    start: string;
    inclusion: NumberedItem[];
    exclusion: NumberedItem[];
    onclose: () => void;
    onchanged: () => void;
  }

  let { screening, order, start, inclusion, exclusion, onclose, onchanged }: Props = $props();

  type Reader = "abstract" | "pdf" | "article";
  type Decision = "include" | "exclude" | "na";

  const isHuman = $derived(screening.kind === "human");
  const isFinal = $derived(screening.phase === "final");

  let dialog: HTMLDialogElement;
  let current = $state(untrack(() => start));
  let study = $state<Study | null>(null);
  let result = $state<StudyScreening | null>(null);
  let reader = $state<Reader>("abstract");
  let decision = $state<Decision>("na");
  let criteria = $state<string[]>([]);
  let dirty = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let message = $state<string | null>(null);

  const position = $derived(order.indexOf(current));

  $effect(() => {
    dialog.showModal();
  });

  async function load(uuid: string) {
    error = null;
    try {
      const [detail, results] = await Promise.all([api.getStudy(uuid), api.studyScreenings(screening.phase, uuid)]);
      if (current !== uuid) return;
      const changed = study?.uuid !== uuid;
      study = detail.study;
      result = results.find((r) => r.screening.uuid === screening.uuid) ?? null;
      if (changed) {
        // In the final selection the article is read; in the initial one, the abstract.
        if (!detail.study.pdfPath) reader = "abstract";
        else if (isFinal && reader === "abstract") reader = detail.study.mdPath ? "article" : "pdf";
      }
      const status = result?.status ?? null;
      decision = status === true ? "include" : status === false ? "exclude" : "na";
      criteria =
        status === true ? (result?.criteria.inclusion ?? []) : status === false ? (result?.criteria.exclusion ?? []) : [];
      dirty = false;
    } catch (err) {
      error = errorText(err);
    }
  }

  $effect(() => {
    void load(current);
  });

  function go(delta: number) {
    const next = order[position + delta];
    if (!next) return;
    message = null;
    current = next;
  }

  function setDecision(next: Decision) {
    if (next !== decision) criteria = [];
    decision = next;
    dirty = true;
  }

  async function save(andNext: boolean) {
    busy = true;
    error = null;
    message = null;
    try {
      const status = decision === "include" ? true : decision === "exclude" ? false : null;
      await api.setScreeningDecision(screening.uuid, current, status, decision === "na" ? [] : criteria);
      dirty = false;
      onchanged();
      void refreshProject();
      if (andNext && position < order.length - 1) go(1);
      else {
        message = t("run.saved");
        await load(current);
      }
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function openDoi(doi: string) {
    try {
      await openUrl(`https://doi.org/${encodeURIComponent(doi.trim()).replace(/%2F/g, "/")}`);
    } catch (err) {
      showError(err);
    }
  }

  function codes(ids: string[], list: NumberedItem[]): string {
    return ids
      .map((id) => list.find((c) => c.uuid === id)?.customId)
      .filter(Boolean)
      .join(", ");
  }

  function statusLabel(r: StudyScreening | null): string {
    if (!r || !r.answered) return t("initial.pending");
    if (r.status === null) return r.error ? t("initial.failed") : t("initial.unparsed");
    return r.status ? t("decision.include") : t("decision.exclude");
  }

  function keydown(event: KeyboardEvent) {
    const el = event.target as HTMLElement;
    const typing = ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName) && (el as HTMLInputElement).type !== "radio" && (el as HTMLInputElement).type !== "checkbox";
    if (isHuman && event.ctrlKey && event.key === "Enter") {
      event.preventDefault();
      void save(true);
    } else if (event.altKey && event.key === "ArrowRight") {
      event.preventDefault();
      go(1);
    } else if (event.altKey && event.key === "ArrowLeft") {
      event.preventDefault();
      go(-1);
    } else if (!typing && (event.key === "j" || event.key === "k")) {
      event.preventDefault();
      go(event.key === "j" ? 1 : -1);
    }
  }
</script>

<dialog
  bind:this={dialog}
  class="reader"
  aria-label={study?.name ?? screening.name}
  oncancel={(e) => {
    e.preventDefault();
    onclose();
  }}
  onkeydown={keydown}
>
  <header class="top">
    <button class="btn" onclick={onclose}>← {t("reader.back")}</button>
    <div class="where">
      <strong>#{screening.number} {screening.name}</strong>
      <span class="tag">{t(`screening.kind.${screening.kind}` as MessageKey)}</span>
    </div>
    <div class="nav">
      <button class="btn" onclick={() => go(-1)} disabled={position <= 0} title="Alt+←">← {t("duplicates.prev")}</button>
      <span class="muted">{position + 1} / {order.length}</span>
      <button class="btn" onclick={() => go(1)} disabled={position >= order.length - 1} title="Alt+→">{t("duplicates.next")} →</button>
    </div>
  </header>

  <div class="body">
    <section class="text" aria-label={t("reader.text")}>
      {#if study}
        <div class="title">
          <span class="code">{study.customId}</span>
          <h2>{study.name}</h2>
        </div>
        <div class="tabs" role="tablist">
          <button role="tab" aria-selected={reader === "abstract"} class:active={reader === "abstract"} onclick={() => (reader = "abstract")}>{t("reader.abstract")}</button>
          <button role="tab" aria-selected={reader === "article"} class:active={reader === "article"} onclick={() => (reader = "article")} disabled={!study.pdfPath} title={study.pdfPath ? "" : t("final.noPdf")}>{t("final.tab.article")}</button>
          <button role="tab" aria-selected={reader === "pdf"} class:active={reader === "pdf"} onclick={() => (reader = "pdf")} disabled={!study.pdfPath} title={study.pdfPath ? "" : t("final.noPdf")}>PDF</button>
        </div>
        <div class="pane">
          {#if reader === "pdf" && study.pdfPath}
            {#key study.uuid}
              <PdfViewer study={study.uuid} />
            {/key}
          {:else if reader === "article" && study.pdfPath}
            {#key study.uuid}
              <ArticleView study={study.uuid} fields={[]} missing={articleMissing(study)} />
            {/key}
          {:else}
            <div class="abstract-pane">
              <p class="meta">{[study.authors, study.year, study.journalConference].filter(Boolean).join(" · ")}</p>
              {#if study.doi}
                <p><button class="btn link" onclick={() => openDoi(study?.doi ?? "")}>DOI: {study.doi}</button></p>
              {/if}
              {#if study.keywords}<p class="meta"><strong>{t("studies.field.keywords")}:</strong> {study.keywords}</p>{/if}
              <p class="abstract">{study.abstract ?? t("duplicates.noAbstract")}</p>
            </div>
          {/if}
        </div>
      {:else if error}
        <p class="error" role="alert">{error}</p>
      {:else}
        <p class="muted">{t("common.loading")}</p>
      {/if}
    </section>

    <aside class="side" aria-label={t("reader.decision")}>
      <div class="side-scroll">
        <div class="state">
          <span class="muted">{t("reader.status")}</span>
          <span class="badge" class:in={result?.status === true} class:out={result?.status === false}>{statusLabel(result)}</span>
        </div>

        {#if isHuman}
          <div class="choices" role="radiogroup" aria-label={t("initial.col.decision")}>
            {#each ["include", "exclude", "na"] as const as d (d)}
              <label class="choice {d}" class:on={decision === d}>
                <input type="radio" name="reader-decision" value={d} checked={decision === d} onchange={() => setDecision(d)} />
                {t(`decision.${d}` as MessageKey)}
              </label>
            {/each}
          </div>
          {#if decision !== "na"}
            {@const list = decision === "include" ? inclusion : exclusion}
            <fieldset>
              <legend>{decision === "include" ? t("step.inclusionCriteria") : t("step.exclusionCriteria")}</legend>
              {#if list.length === 0}<p class="hint">{t("duplicates.noCriteria")}</p>{/if}
              {#each list as c (c.uuid)}
                <label class="check">
                  <input type="checkbox" value={c.uuid} bind:group={criteria} onchange={() => (dirty = true)} />
                  <span><strong>{c.customId}</strong> {c.text}</span>
                </label>
              {/each}
            </fieldset>
          {/if}
        {:else if result}
          {#if result.criteria.inclusion.length || result.criteria.exclusion.length}
            <p class="hint">
              {t("reader.criteria")}: {[codes(result.criteria.inclusion, inclusion), codes(result.criteria.exclusion, exclusion)].filter(Boolean).join(", ")}
            </p>
          {/if}
          {#if result.answered || result.error}
            <AiOutput {result} {inclusion} {exclusion} />
          {:else}
            <p class="hint">{t("reader.aiPending")}</p>
          {/if}
        {/if}
      </div>

      {#if isHuman}
        <div class="side-footer">
          {#if error}<p class="error" role="alert">{error}</p>{/if}
          {#if message}<p class="ok" role="status">{message}</p>{/if}
          <div class="actions">
            <button class="btn" onclick={() => save(false)} disabled={busy}>{t("common.save")}</button>
            <button class="btn primary" onclick={() => save(true)} disabled={busy} title="Ctrl+Enter">{t("duplicates.saveNext")}</button>
          </div>
          {#if dirty}<p class="muted small">{t("run.unsaved")}</p>{/if}
        </div>
      {/if}
    </aside>
  </div>
</dialog>

<style>
  dialog.reader {
    position: fixed;
    inset: 0;
    width: 100vw;
    height: 100vh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: none;
    background: var(--bg);
    color: var(--text);
  }

  dialog.reader[open] {
    display: flex;
    flex-direction: column;
  }

  .top {
    flex: none;
    display: flex;
    align-items: center;
    gap: 1rem;
    padding: 0.45rem 0.8rem;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }

  .where {
    flex: 1;
    min-width: 0;
    display: flex;
    gap: 0.5rem;
    align-items: center;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .nav {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }

  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr) clamp(300px, 28vw, 420px);
    gap: 0.6rem;
    padding: 0.6rem;
  }

  .text,
  .side {
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .title {
    flex: none;
    display: flex;
    gap: 0.6rem;
    align-items: baseline;
    padding: 0.5rem 0.9rem 0.2rem;
  }

  .title h2 {
    font-size: 1rem;
    line-height: 1.3;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .code {
    flex: none;
    font-weight: 700;
    color: var(--accent);
  }

  .tabs {
    flex: none;
    display: flex;
    gap: 0.2rem;
    padding: 0 0.5rem;
    border-bottom: 1px solid var(--border);
  }

  .tabs button {
    padding: 0.35rem 0.8rem;
    border: none;
    border-bottom: 2px solid transparent;
    background: none;
    cursor: pointer;
    margin-bottom: -1px;
    color: inherit;
  }

  .tabs button.active {
    border-bottom-color: var(--accent);
    color: var(--accent);
    font-weight: 600;
  }

  .tabs button:disabled {
    opacity: 0.5;
    cursor: default;
  }

  .pane {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .abstract-pane {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.8rem 1.1rem;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .meta {
    color: var(--text-muted);
    font-size: 0.9rem;
  }

  .abstract {
    white-space: pre-wrap;
    line-height: 1.6;
    max-width: 75ch;
  }

  .side-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.7rem 0.8rem;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }

  .state {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  .badge {
    padding: 0.1rem 0.55rem;
    border-radius: 999px;
    background: var(--surface-2);
    font-size: 0.85rem;
    font-weight: 600;
  }

  .badge.in {
    background: color-mix(in srgb, var(--ok) 18%, transparent);
    color: var(--ok);
  }

  .badge.out {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .choices {
    display: flex;
    gap: 0.35rem;
  }

  .choice {
    flex: 1;
    text-align: center;
    padding: 0.4rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    cursor: pointer;
    font-weight: 600;
  }

  .choice input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }

  .choice:focus-within {
    outline: 2px solid var(--focus);
  }

  .choice.on.include {
    background: color-mix(in srgb, var(--ok) 18%, transparent);
    border-color: var(--ok);
    color: var(--ok);
  }

  .choice.on.exclude {
    background: var(--danger-soft);
    border-color: var(--danger);
    color: var(--danger);
  }

  .choice.on.na {
    background: var(--surface-2);
    border-color: var(--text-muted);
  }

  fieldset {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.4rem 0.6rem;
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
  }

  .check {
    display: flex;
    gap: 0.4rem;
    align-items: flex-start;
    font-size: 0.9rem;
    cursor: pointer;
  }

  .check input {
    width: auto;
    margin-top: 0.2rem;
  }

  .side-footer {
    flex: none;
    padding: 0.5rem 0.8rem;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
  }

  .small {
    font-size: 0.8rem;
  }
</style>
