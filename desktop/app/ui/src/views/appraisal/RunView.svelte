<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { api } from "../../lib/api";
  import { refreshProject } from "../../lib/app.svelte";
  import { errorText, t } from "../../i18n/index.svelte";
  import type { MessageKey } from "../../i18n/pt-BR";
  import { colorFor, type EvidenceField, type EvidenceResult } from "../../lib/evidence";
  import { formatCost, formatNumber } from "../../lib/models";
  import type {
    ExtractionDetail,
    FieldView,
    QualityDetail,
    QuestionView,
    RunReply,
    RunSummary,
    RunStudy,
    Study,
  } from "../../lib/types";
  import ArticleView from "../../lib/ArticleView.svelte";
  import { articleMissing } from "../../lib/articleState";
  import PdfViewer from "../../lib/PdfViewer.svelte";

  interface Props {
    run: RunSummary;
    fields: FieldView[];
    questions: QuestionView[];
    /** Goes up when the queue saves answers: the list and the open study reload. */
    version: number;
    onback: () => void;
    onchanged: () => void;
  }

  let { run, fields, questions, version, onback, onchanged }: Props = $props();

  const isExtraction = $derived(run.phase === "extraction");

  type Filter = "" | "pending" | "done";
  type Reader = "article" | "pdf";

  let studies = $state<RunStudy[]>([]);
  let search = $state("");
  let filter = $state<Filter>("");
  let selected = $state<string | null>(null);
  let study = $state<Study | null>(null);
  let reply = $state<RunReply | null>(null);
  /** Extraction values being edited, by field. */
  let values = $state<Record<string, string>>({});
  /** Scores being edited, by question: the score as text ("" = no score) and the justification. */
  let scores = $state<Record<string, { score: string; justification: string }>>({});
  let dirty = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let message = $state<string | null>(null);
  let reader = $state<Reader>("article");
  /** The PDF opened by itself for lack of text, not by choice. */
  let autoPdf = false;
  let results = $state<Record<string, EvidenceResult>>({});
  let showRaw = $state(false);
  let showPrompt = $state(false);
  let articleView = $state<ArticleView | null>(null);
  let dialog: HTMLDialogElement;

  $effect(() => {
    dialog.showModal();
  });

  async function close() {
    if (dirty && !(await ask(t("run.discard"), { title: t("run.unsaved"), kind: "warning" }))) return;
    onback();
  }

  $effect(() => {
    void version;
    const uuid = run.uuid;
    api
      .runStudies(uuid)
      .then((list) => {
        studies = list;
        if (selected === null && list[0]) selected = list[0].uuid;
      })
      .catch((err) => (error = errorText(err)));
  });

  const visible = $derived(
    studies.filter((s) => {
      if (filter === "pending" && s.done) return false;
      if (filter === "done" && !s.done) return false;
      const q = search.trim().toLowerCase();
      return !q || s.customId.toLowerCase().includes(q) || s.name.toLowerCase().includes(q);
    }),
  );
  const position = $derived(visible.findIndex((s) => s.uuid === selected));
  const doneCount = $derived(studies.filter((s) => s.done).length);

  function fill(detail: ExtractionDetail | QualityDetail) {
    // Without extracted text, the article has nothing to show: open on the PDF, and go back to the
    // article on the next study that has it.
    if (study?.uuid !== detail.study.uuid) {
      if (!detail.study.mdPath && reader === "article") {
        reader = "pdf";
        autoPdf = true;
      } else if (detail.study.mdPath && autoPdf) {
        reader = "article";
        autoPdf = false;
      }
    }
    study = detail.study;
    reply = detail.reply;
    if ("values" in detail) {
      values = Object.fromEntries(fields.map((f) => [f.uuid, detail.values[f.uuid] ?? ""]));
    } else {
      scores = Object.fromEntries(
        questions.map((q) => {
          const a = detail.scores[q.uuid];
          return [q.uuid, { score: a?.score != null ? String(a.score) : "", justification: a?.justification ?? "" }];
        }),
      );
    }
    dirty = false;
  }

  async function load(uuid: string) {
    error = null;
    try {
      const detail = isExtraction
        ? await api.getExtractionStudy(run.uuid, uuid)
        : await api.getQualityStudy(run.uuid, uuid);
      if (selected === uuid) fill(detail);
    } catch (err) {
      error = errorText(err);
    }
  }

  // Opens the chosen study; the queue saving an answer reloads the open one, if it is not being
  // edited.
  let loadedFor = "";
  $effect(() => {
    const uuid = selected;
    void version;
    if (!uuid) return;
    const key = `${uuid}:${version}`;
    if (key === loadedFor) return;
    const sameStudy = loadedFor.startsWith(`${uuid}:`);
    loadedFor = key;
    if (sameStudy && dirty) return;
    if (!sameStudy) {
      showRaw = false;
      showPrompt = false;
      results = {};
    }
    void load(uuid);
  });

  async function choose(uuid: string) {
    if (uuid === selected) return;
    if (dirty && !(await ask(t("run.discard"), { title: t("run.unsaved"), kind: "warning" }))) return;
    message = null;
    selected = uuid;
  }

  function move(delta: number) {
    const next = visible[position + delta];
    if (next) void choose(next.uuid);
  }

  async function saveStudy(andNext: boolean) {
    if (!selected) return;
    busy = true;
    error = null;
    message = null;
    try {
      if (isExtraction) {
        await api.saveExtractionValues(
          run.uuid,
          selected,
          fields.map((f) => ({ field: f.uuid, value: values[f.uuid] ?? "" })),
        );
        message = t("run.saved");
      } else {
        const total = await api.saveQualityScores(
          run.uuid,
          selected,
          questions.map((q) => {
            const s = scores[q.uuid];
            return {
              question: q.uuid,
              score: s && s.score !== "" ? Number(s.score) : null,
              justification: s?.justification.trim() || null,
            };
          }),
        );
        message = t("run.savedTotal", { total: formatScore(total) });
      }
      dirty = false;
      onchanged();
      void refreshProject();
      if (andNext) {
        const next = visible[position + 1];
        if (next) selected = next.uuid;
      }
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  function formatScore(n: number): string {
    return Number.isInteger(n) ? String(n) : String(Math.round(n * 100) / 100);
  }

  const evidenceFields = $derived<EvidenceField[]>(
    isExtraction
      ? fields.map((f, i) => ({
          id: f.uuid,
          label: `${f.customId} - ${f.name}`,
          color: colorFor(i),
          quotes: reply?.evidence[f.uuid] ?? [],
        }))
      : questions.map((q, i) => ({
          id: q.uuid,
          label: q.customId,
          color: colorFor(i),
          quotes: reply?.evidence[q.uuid] ?? [],
        })),
  );

  function colorOf(uuid: string): string {
    return evidenceFields.find((f) => f.id === uuid)?.color ?? "transparent";
  }

  function quotesOf(uuid: string): string[] {
    return reply?.evidence[uuid] ?? [];
  }

  function showInArticle(uuid: string, quote?: number) {
    reader = "article";
    autoPdf = false;
    // The tab may have just opened: wait for the article to mount.
    setTimeout(() => articleView?.jump(uuid, quote), 50);
  }

  const total = $derived.by(() => {
    if (isExtraction) return null;
    let sum = 0;
    let any = false;
    for (const q of questions) {
      const s = scores[q.uuid];
      if (s && s.score !== "") {
        sum += Number(s.score);
        any = true;
      }
    }
    return any ? sum : null;
  });
  const maxTotal = $derived(questions.reduce((sum, q) => sum + q.maxScore, 0));

  function keydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement | null;
    if (target && ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)) return;
    if (event.altKey && (event.key === "ArrowDown" || event.key === "ArrowRight")) {
      event.preventDefault();
      move(1);
    } else if (event.altKey && (event.key === "ArrowUp" || event.key === "ArrowLeft")) {
      event.preventDefault();
      move(-1);
    }
  }
</script>

<dialog
  bind:this={dialog}
  class="run"
  aria-label={`#${run.number} ${run.name}`}
  oncancel={(e) => {
    e.preventDefault();
    void close();
  }}
  onkeydown={keydown}
>
  <div class="head">
    <button class="btn" onclick={close}>← {t("run.back")}</button>
    <div class="title">
      <strong>#{run.number} {run.name}</strong>
      <span class="tag">{t(`screening.kind.${run.kind}` as MessageKey)}</span>
      <span class="muted">{t("run.done", { count: doneCount, total: studies.length })}</span>
    </div>
  </div>

  <div class="split">
    <aside class="list" aria-label={t("run.studies")}>
      <div class="filters">
        <input type="search" placeholder={t("screening.search")} bind:value={search} aria-label={t("screening.search")} />
        <select bind:value={filter} aria-label={t("run.filter")}>
          <option value="">{t("run.filter.all")}</option>
          <option value="pending">{t("run.filter.pending")}</option>
          <option value="done">{t("run.filter.done")}</option>
        </select>
      </div>
      {#if studies.length === 0}
        <p class="empty">{t("run.noStudies")}</p>
      {/if}
      <ul>
        {#each visible as s (s.uuid)}
          <li>
            <button class:active={s.uuid === selected} onclick={() => choose(s.uuid)}>
              <span class="mark" class:done={s.done}>{s.done ? "✓" : ""}</span>
              <span class="name">
                <span class="code">{s.customId}</span>
                {s.name}
              </span>
              {#if !isExtraction && s.total !== null}<span class="tag">{formatScore(s.total)}</span>{/if}
              {#if !s.hasPdf}<span class="nopdf" title={t("final.noPdf")}>∅</span>{/if}
            </button>
          </li>
        {/each}
      </ul>
    </aside>

    <section class="form" aria-label={t("run.data")}>
      {#if study}
        <div class="nav">
          <button class="btn" onclick={() => move(-1)} disabled={position <= 0}>← {t("duplicates.prev")}</button>
          <span class="muted">{position >= 0 ? `${position + 1} / ${visible.length}` : ""}</span>
          <button class="btn" onclick={() => move(1)} disabled={position < 0 || position >= visible.length - 1}>{t("duplicates.next")} →</button>
        </div>
        <div class="scroll">
          <p class="code">{study.customId}{study.year ? ` · ${study.year}` : ""}</p>
          <h2>{study.name}</h2>
          {#if study.authors}<p class="muted small">{study.authors}</p>{/if}

          {#if reply?.error}
            <p class="error">{t("initial.aiError", { error: reply.error })}</p>
          {:else if run.kind !== "human" && !reply?.answered}
            <p class="warning">{study.pdfPath ? t("run.aiPending") : t("run.noFullText")}</p>
          {/if}

          {#if isExtraction}
            {#each fields as f (f.uuid)}
              {@const quotes = quotesOf(f.uuid)}
              {@const r = results[f.uuid]}
              <div class="entry">
                <div class="label">
                  <span class="swatch" style:--evidence-color={colorOf(f.uuid)}></span>
                  <label for="field-{f.uuid}"><strong>{f.customId}</strong> - {f.name}</label>
                </div>
                {#if f.note}<p class="hint">{f.note}</p>{/if}
                {#if f.input === "yesNo"}
                  <select id="field-{f.uuid}" bind:value={values[f.uuid]} onchange={() => (dirty = true)}>
                    <option value="">—</option>
                    {#if values[f.uuid] && !["Yes", "No", "N/A"].includes(values[f.uuid] ?? "")}
                      <option value={values[f.uuid]}>{values[f.uuid]}</option>
                    {/if}
                    <option value="Yes">Yes</option>
                    <option value="No">No</option>
                    <option value="N/A">N/A</option>
                  </select>
                {:else if f.input === "number"}
                  <input id="field-{f.uuid}" bind:value={values[f.uuid]} inputmode="decimal" oninput={() => (dirty = true)} />
                {:else}
                  <textarea id="field-{f.uuid}" bind:value={values[f.uuid]} rows="2" oninput={() => (dirty = true)}></textarea>
                {/if}
                {#if f.value}<p class="hint">{t("fields.value")}: {f.value}</p>{/if}
                {@render passages(f.uuid, quotes, r)}
              </div>
            {/each}
          {:else}
            <p class="total">
              {t("run.total")}: <strong>{total === null ? "—" : formatScore(total)}</strong>
              <span class="muted">/ {formatScore(maxTotal)}</span>
            </p>
            {#each questions as q (q.uuid)}
              {@const quotes = quotesOf(q.uuid)}
              {@const r = results[q.uuid]}
              {@const s = scores[q.uuid]}
              <fieldset class="entry">
                <legend class="label">
                  <span class="swatch" style:--evidence-color={colorOf(q.uuid)}></span>
                  <span><strong>{q.customId}</strong>{q.dimension ? ` · ${q.dimension}` : ""} - {q.question}</span>
                </legend>
                {#if s}
                  <div class="choices">
                    {#each q.options as o, i (i)}
                      <label class="choice">
                        <input
                          type="radio"
                          name="q-{q.uuid}"
                          checked={s.score !== "" && Number(s.score) === o.score}
                          onchange={() => {
                            s.score = String(o.score);
                            dirty = true;
                          }}
                        />
                        <span class="mono">{q.labels[i] ?? o.score}</span>
                        {#if o.description}<span>{o.description}</span>{/if}
                      </label>
                    {/each}
                    {#if s.score !== ""}
                      <button
                        type="button"
                        class="btn link"
                        onclick={() => {
                          s.score = "";
                          dirty = true;
                        }}>{t("run.clearScore")}</button>
                    {/if}
                  </div>
                  {@render passages(q.uuid, quotes, r)}
                  <label class="field">
                    <span>{t("run.justification")}</span>
                    <textarea bind:value={s.justification} rows="2" maxlength="10000" oninput={() => (dirty = true)}></textarea>
                  </label>
                {/if}
              </fieldset>
            {/each}
          {/if}

          {#if reply && (reply.outputAi || reply.inputAi)}
            <div class="ai">
              <p class="hint">
                {#if reply.totalTokens !== null}{t("initial.tokens", { count: formatNumber(reply.totalTokens) })}{/if}
                {#if reply.cost !== null} · {formatCost(reply.cost)}{/if}
                {#if reply.durationMs !== null} · {(reply.durationMs / 1000).toFixed(1)} s{/if}
              </p>
              {#if reply.outputAi}
                <button class="btn link" onclick={() => (showRaw = !showRaw)}>{showRaw ? t("initial.hideRaw") : t("initial.showRaw")}</button>
              {/if}
              {#if reply.inputAi}
                <button class="btn link" onclick={() => (showPrompt = !showPrompt)}>{showPrompt ? t("initial.hidePrompt") : t("initial.showPrompt")}</button>
              {/if}
              {#if showRaw}<pre class="raw">{reply.outputAi}</pre>{/if}
              {#if showPrompt}<pre class="raw">{reply.inputAi}</pre>{/if}
            </div>
          {/if}
        </div>
        <div class="footer">
          {#if error}<p class="error" role="alert">{error}</p>{/if}
          {#if message}<p class="ok" role="status">{message}</p>{/if}
          <div class="actions">
            <button class="btn primary" onclick={() => saveStudy(false)} disabled={busy}>{t("common.save")}</button>
            <button class="btn" onclick={() => saveStudy(true)} disabled={busy || position >= visible.length - 1}>{t("run.saveNext")}</button>
            {#if dirty}<span class="muted small">{t("run.unsaved")}</span>{/if}
          </div>
        </div>
      {:else if error}
        <p class="error" role="alert">{error}</p>
      {/if}
    </section>

    <section class="reader" aria-label={t("final.tab.article")}>
      {#if study}
        <div class="reader-tabs" role="tablist">
          <button role="tab" aria-selected={reader === "article"} class:active={reader === "article"} onclick={() => ((reader = "article"), (autoPdf = false))}>{t("final.tab.article")}</button>
          <button role="tab" aria-selected={reader === "pdf"} class:active={reader === "pdf"} onclick={() => ((reader = "pdf"), (autoPdf = false))} disabled={!study.pdfPath} title={study.pdfPath ? "" : t("final.noPdf")}>PDF</button>
        </div>
        {#if !study.pdfPath}
          <p class="empty">{t("final.noPdf")}</p>
        {:else if reader === "pdf"}
          {#key study.uuid}
            <PdfViewer study={study.uuid} />
          {/key}
        {:else}
          {#key study.uuid}
            <ArticleView
              bind:this={articleView}
              study={study.uuid}
              fields={evidenceFields}
              missing={articleMissing(study)}
              onresults={(r) => (results = r)}
            />
          {/key}
        {/if}
      {/if}
    </section>
  </div>
</dialog>

{#snippet passages(uuid: string, quotes: string[], r: EvidenceResult | undefined)}
  {#if quotes.length > 0}
    <div class="passages">
      <button class="btn link" onclick={() => showInArticle(uuid)} disabled={!study?.pdfPath}>
        {t("evidence.show")}
        {#if r}<span class="muted">({t("evidence.found", { found: r.found, total: r.total })})</span>{/if}
      </button>
      <ol>
        {#each quotes as quote, i (i)}
          <li>
            <button class="btn link quote" onclick={() => showInArticle(uuid, i)} disabled={!study?.pdfPath}>“{quote}”</button>
          </li>
        {/each}
      </ol>
    </div>
  {/if}
{/snippet}

<style>
  /* Full screen, over the app: the columns scroll inside, the page does not. */
  dialog.run {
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

  dialog.run[open] {
    display: flex;
    flex-direction: column;
  }

  .head {
    flex: none;
    display: flex;
    gap: 0.8rem;
    align-items: center;
    padding: 0.45rem 0.8rem;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }

  .title {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
  }

  .split {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: clamp(200px, 17vw, 260px) minmax(320px, 1fr) minmax(360px, 1.3fr);
    gap: 0.6rem;
    padding: 0.6rem;
  }

  .list,
  .form,
  .reader {
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .filters {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    padding: 0.5rem;
    border-bottom: 1px solid var(--border);
  }

  .list ul {
    list-style: none;
    margin: 0;
    padding: 0.25rem;
    overflow-y: auto;
    flex: 1;
  }

  .list li button {
    display: flex;
    gap: 0.4rem;
    align-items: flex-start;
    width: 100%;
    text-align: left;
    padding: 0.35rem 0.4rem;
    border: none;
    border-radius: 6px;
    background: none;
    cursor: pointer;
    color: inherit;
    font-size: 0.85rem;
  }

  .list li button:hover {
    background: var(--surface-2);
  }

  .list li button.active {
    background: var(--accent-soft);
  }

  .list .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }

  .list .code {
    margin-right: 0.25rem;
  }

  .mark {
    flex: none;
    display: inline-grid;
    place-items: center;
    width: 0.95rem;
    height: 0.95rem;
    margin-top: 0.1rem;
    border: 1.5px solid var(--border);
    border-radius: 50%;
    font-size: 0.6rem;
    font-weight: 700;
  }

  .mark.done {
    background: var(--ok);
    border-color: var(--ok);
    color: var(--surface);
  }

  .nopdf {
    color: var(--text-muted);
  }

  .nav {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 0.5rem;
    border-bottom: 1px solid var(--border);
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.8rem 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }

  .scroll h2 {
    font-size: 1.05rem;
  }

  .small {
    font-size: 0.85rem;
  }

  .entry {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    padding: 0.55rem 0.7rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    margin: 0;
    min-width: 0;
  }

  .label {
    display: flex;
    gap: 0.45rem;
    align-items: baseline;
    padding: 0;
  }

  .swatch {
    flex: none;
    width: 0.7rem;
    height: 0.7rem;
    border-radius: 50%;
    background-color: var(--evidence-color);
  }

  .choices {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    align-items: flex-start;
  }

  .choice {
    display: flex;
    gap: 0.4rem;
    align-items: baseline;
    cursor: pointer;
  }

  .choice input {
    width: auto;
  }

  .choice .mono {
    font-weight: 600;
  }

  .passages {
    font-size: 0.85rem;
  }

  .passages ol {
    margin: 0.2rem 0 0;
    padding-left: 1.2rem;
  }

  .quote {
    text-align: left;
    font-style: italic;
    white-space: normal;
    padding: 0;
  }

  .total {
    font-size: 0.95rem;
  }

  .raw {
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 22rem;
    overflow: auto;
    padding: 0.5rem;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    font-size: 0.8rem;
  }

  .footer {
    padding: 0.5rem 0.8rem;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
  }

  .footer .actions {
    align-items: center;
  }

  .reader-tabs {
    display: flex;
    gap: 0.2rem;
    padding: 0 0.5rem;
    border-bottom: 1px solid var(--border);
  }

  .reader-tabs button {
    padding: 0.35rem 0.8rem;
    border: none;
    border-bottom: 2px solid transparent;
    background: none;
    cursor: pointer;
    margin-bottom: -1px;
    color: inherit;
  }

  .reader-tabs button.active {
    border-bottom-color: var(--accent);
    color: var(--accent);
    font-weight: 600;
  }

  .reader-tabs button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
