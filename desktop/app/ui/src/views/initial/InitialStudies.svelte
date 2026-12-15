<script lang="ts">
  import { untrack } from "svelte";
  import { ask, save } from "@tauri-apps/plugin-dialog";
  import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api } from "../../lib/api";
  import { app, refreshProject, showError } from "../../lib/app.svelte";
  import { errorText, t } from "../../i18n/index.svelte";
  import type { MessageKey } from "../../i18n/pt-BR";
  import type {
    CalibrationFilter,
    FinalDetail,
    InitialDetail,
    NumberedItem,
    ScreeningPhase,
    ScreeningSummary,
    SortKey,
    StatusFilter,
    StudyQuery,
    StudyScreening,
  } from "../../lib/types";
  import AiOutput from "../../lib/AiOutput.svelte";
  import PdfViewer from "../../lib/PdfViewer.svelte";
  import StudyTable from "../../lib/StudyTable.svelte";

  interface Props {
    inclusion: NumberedItem[];
    exclusion: NumberedItem[];
    screenings: ScreeningSummary[];
    calibrationEnabled: boolean;
    /** Changes when the queue saves answers: reloads the table and the open study. */
    version: number;
    onchanged: () => void;
    /** "final": final selection (studies included in the initial one), with a PDF and article reader. */
    phase?: ScreeningPhase;
  }

  let { inclusion, exclusion, screenings, calibrationEnabled, version, onchanged, phase = "initial" }: Props = $props();

  const isFinal = $derived(phase === "final");
  /** Panel tab in the final selection; "data" = study data and decisions. */
  type Reader = "data" | "pdf" | "article";
  let reader = $state<Reader>("data");
  let article = $state<string | null>(null);
  let articleError = $state<string | null>(null);

  type Decision = "include" | "exclude" | "na";
  /** "study" = the study's own decision; otherwise, the uuid of a human screening. */
  type Target = string;

  let search = $state("");
  let query = $state<Omit<StudyQuery, "offset" | "limit">>({
    search: "",
    database: null,
    duplicates: null,
    hasPdf: null,
    onlyFlagged: false,
    initialPhase: untrack(() => phase === "initial"),
    initial: null,
    calibration: null,
    finalPhase: untrack(() => phase === "final"),
    finalDecision: null,
    screening: null,
    screeningStatus: null,
    sort: "customId",
    descending: false,
  });
  let decisionFilter = $state<StatusFilter | "">("");
  let calibrationFilter = $state<CalibrationFilter | "">("");
  let screeningFilter = $state<StatusFilter | "">("");
  let localVersion = $state(0);
  const tableVersion = $derived(version + localVersion);
  let total = $state(0);
  let filtered = $state(0);
  let table: StudyTable;

  let order = $state<string[]>([]);
  let selected = $state<string | null>(null);
  let detail = $state<InitialDetail | FinalDetail | null>(null);
  let results = $state<StudyScreening[]>([]);
  let target = $state<Target>("study");
  let decision = $state<Decision>("na");
  let criteria = $state<string[]>([]);
  let comment = $state("");
  let busy = $state(false);
  let message = $state<string | null>(null);
  let error = $state<string | null>(null);
  let expanded = $state<Record<string, boolean>>({});

  const counts = $derived.by(() => {
    const key = phase === "final" ? "finalSelection" : "initialSelection";
    const step = app.project?.steps.find((s) => s.key === key);
    if (step?.detail.kind === "finalSelection") return { ...step.detail, calibration: null };
    return step?.detail.kind === "initialSelection" ? step.detail : null;
  });

  const humanTargets = $derived(results.filter((r) => r.screening.kind === "human" && r.inScope));

  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const value = search;
    clearTimeout(timer);
    timer = setTimeout(() => (query.search = value), 250);
  });

  $effect(() => {
    query.initialPhase = phase === "initial";
    query.finalPhase = phase === "final";
    const value = decisionFilter === "" ? null : decisionFilter;
    if (phase === "final") query.finalDecision = value;
    else query.initial = value;
    query.calibration = calibrationFilter === "" || phase === "final" ? null : calibrationFilter;
    query.screeningStatus = screeningFilter === "" || !query.screening ? null : screeningFilter;
  });

  $effect(() => {
    const q = { ...query, offset: 0, limit: 0 };
    void tableVersion;
    api
      .studyUuids(q)
      .then((list) => (order = list))
      .catch(showError);
  });

  // The queue saved answers: the open study shows the new ones.
  $effect(() => {
    void version;
    const uuid = selected;
    if (uuid) void loadResults(uuid);
  });

  function sortBy(key: SortKey) {
    if (query.sort === key) query.descending = !query.descending;
    else {
      query.sort = key;
      query.descending = false;
    }
  }

  async function loadResults(uuid: string) {
    try {
      const r = await api.studyScreenings(phase, uuid);
      if (selected === uuid) results = r;
    } catch (err) {
      showError(err);
    }
  }

  function applyTarget() {
    if (!detail) return;
    if (target === "study") {
      const status = studyStatus(detail);
      decision = status === true ? "include" : status === false ? "exclude" : "na";
      criteria = status === true ? detail.criteria.inclusion : status === false ? detail.criteria.exclusion : [];
      comment = detail.comment ?? "";
    } else {
      const r = results.find((x) => x.screening.uuid === target);
      const status = r?.status ?? null;
      decision = status === true ? "include" : status === false ? "exclude" : "na";
      criteria = status === true ? (r?.criteria.inclusion ?? []) : status === false ? (r?.criteria.exclusion ?? []) : [];
    }
  }

  function studyStatus(d: InitialDetail | FinalDetail): boolean | null {
    return phase === "final" ? d.study.finalStatus : d.study.initialStatus;
  }

  async function select(uuid: string) {
    const changedStudy = selected !== uuid;
    selected = uuid;
    error = null;
    try {
      const load = phase === "final" ? api.getFinalStudy(uuid) : api.getInitialStudy(uuid);
      const [d, r] = await Promise.all([load, api.studyScreenings(phase, uuid)]);
      detail = d;
      if (changedStudy) {
        article = null;
        articleError = null;
        if (reader === "pdf" && !d.study.pdfPath) reader = "data";
        if (reader === "article") void loadArticle(uuid);
      }
      results = r;
      if (target !== "study" && !r.some((x) => x.screening.uuid === target && x.inScope)) target = "study";
      applyTarget();
      const index = order.indexOf(uuid);
      if (index >= 0) table?.reveal(index);
    } catch (err) {
      error = errorText(err);
    }
  }

  function setDecision(next: Decision) {
    if (next !== decision) criteria = [];
    decision = next;
  }

  const position = $derived(selected ? order.indexOf(selected) : -1);

  function move(step: number) {
    const next = order[position + step];
    if (next) void select(next);
  }

  async function saveDecision(andNext: boolean) {
    if (!selected) return;
    busy = true;
    error = null;
    try {
      const status = decision === "include" ? true : decision === "exclude" ? false : null;
      const list = decision === "na" ? [] : criteria;
      if (target === "study") {
        if (phase === "final") await api.setFinalDecision(selected, status, list, comment);
        else await api.setInitialDecision(selected, status, list, comment);
        await refreshProject();
      } else {
        await api.setScreeningDecision(target, selected, status, list);
      }
      localVersion += 1;
      onchanged();
      const next = andNext ? order[position + 1] : undefined;
      await select(next ?? selected);
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function includeNa() {
    const n = counts?.unclassified ?? 0;
    const confirmed = await ask(t("initial.confirmIncludeNa", { count: n }), {
      title: t("initial.includeNa"),
      kind: "info",
    });
    if (!confirmed) return;
    try {
      let outcome = await api.includeInitialNa(false);
      if (outcome.outcome === "needsConfirmation") {
        const sure = await ask(t("initial.confirmFlagged", { count: outcome.pending }), {
          title: t("initial.includeNa"),
          kind: "warning",
        });
        if (!sure) return;
        outcome = await api.includeInitialNa(true);
      }
      if (outcome.outcome === "included") message = t("initial.includeNaDone", { count: outcome.count });
      localVersion += 1;
      await refreshProject();
      onchanged();
      if (selected) await select(selected);
    } catch (err) {
      showError(err);
    }
  }

  async function exportIncluded() {
    try {
      const defaultPath = await api.screeningExportPath(phase === "final" ? "finalIncluded" : "initialIncluded", null);
      const path = await save({
        title: t("initial.export"),
        defaultPath,
        filters: [{ name: "Excel", extensions: ["xlsx"] }],
      });
      if (!path) return;
      const n = phase === "final" ? await api.exportFinalIncluded(path) : await api.exportInitialIncluded(path);
      message = t("initial.exported", { count: n });
      await revealItemInDir(path);
    } catch (err) {
      showError(err);
    }
  }

  async function openDoi(doi: string) {
    try {
      await openUrl(`https://doi.org/${encodeURIComponent(doi.trim()).replace(/%2F/g, "/")}`);
    } catch (err) {
      showError(err);
    }
  }

  async function openPdf() {
    if (!selected) return;
    try {
      await api.openStudyPdf(selected);
    } catch (err) {
      showError(err);
    }
  }

  function originText(d: InitialDetail | FinalDetail): string {
    const origin = "origin" in d ? d.origin : null;
    return origin ? t(`origin.${origin}` as MessageKey) : "";
  }

  async function loadArticle(uuid: string) {
    articleError = null;
    try {
      const text = await api.studyMarkdown(uuid);
      if (selected === uuid) article = text;
    } catch (err) {
      if (selected === uuid) articleError = errorText(err);
    }
  }

  function showReader(next: Reader) {
    reader = next;
    if (next === "article" && article === null && selected) void loadArticle(selected);
  }

  function codes(ids: string[], list: NumberedItem[]): string {
    return ids
      .map((id) => list.find((c) => c.uuid === id)?.customId)
      .filter(Boolean)
      .join(", ");
  }

  function statusLabel(r: StudyScreening): string {
    if (!r.answered) return r.inScope ? t("initial.pending") : t("initial.outOfScope");
    if (r.status === null) return r.error ? t("initial.failed") : t("initial.unparsed");
    return r.status ? t("decision.include") : t("decision.exclude");
  }

  function keydown(event: KeyboardEvent) {
    const el = event.target as HTMLElement;
    if (!selected || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName)) return;
    if (event.key === "ArrowDown" || event.key === "j") {
      event.preventDefault();
      move(1);
    } else if (event.key === "ArrowUp" || event.key === "k") {
      event.preventDefault();
      move(-1);
    }
  }
</script>

<svelte:window onkeydown={keydown} />

<div class="wrap">
  <div class="bar">
    {#if counts}
      <p class="summary">
        <span class="tag in">{t("duplicates.included", { count: counts.included })}</span>
        <span class="tag out">{t("duplicates.excluded", { count: counts.excluded })}</span>
        <span class="tag">{t("duplicates.unclassified", { count: counts.unclassified })}</span>
        {#if counts.calibration?.stage === "consolidated" && counts.calibration.pending > 0}
          <span class="tag review">{t("initial.pendingReview", { count: counts.calibration.pending })}</span>
        {/if}
      </p>
    {/if}
    <div class="actions">
      <button class="btn" onclick={exportIncluded}>{t("initial.export")}</button>
      {#if !isFinal}
        <button class="btn" onclick={includeNa} disabled={!counts?.unclassified}>{t("initial.includeNa")}</button>
      {/if}
    </div>
  </div>
  {#if message}
    <p class="ok" role="status">{message} <button class="btn link" onclick={() => (message = null)}>{t("common.dismiss")}</button></p>
  {/if}

  <div class="filters">
    <input type="search" class="search" placeholder={t("studies.search")} bind:value={search} aria-label={t("studies.search")} />
    <select bind:value={decisionFilter} aria-label={t("initial.col.decision")}>
      <option value="">{t("initial.allDecisions")}</option>
      <option value="include">{t("decision.include")}</option>
      <option value="exclude">{t("decision.exclude")}</option>
      <option value="na">{t("decision.na")}</option>
    </select>
    {#if calibrationEnabled && !isFinal}
      <select bind:value={calibrationFilter} aria-label={t("initial.calibrationFilter")}>
        <option value="">{t("initial.calibration.all")}</option>
        {#each ["sample", "rest", "divergent", "review", "ai"] as const as f (f)}
          <option value={f}>{t(`initial.calibration.${f}` as MessageKey)}</option>
        {/each}
      </select>
    {/if}
    <select bind:value={query.screening} aria-label={t("initial.showScreening")}>
      <option value={null}>{t("initial.noScreeningColumn")}</option>
      {#each screenings as s (s.uuid)}
        <option value={s.uuid}>#{s.number} {s.name}</option>
      {/each}
    </select>
    {#if query.screening}
      <select bind:value={screeningFilter} aria-label={t("initial.col.screening")}>
        <option value="">{t("initial.allDecisions")}</option>
        <option value="include">{t("decision.include")}</option>
        <option value="exclude">{t("decision.exclude")}</option>
        <option value="na">{t("decision.na")}</option>
      </select>
    {/if}
    <span class="count muted">
      {filtered === total ? t("studies.count", { count: total }) : t("studies.countFiltered", { count: filtered, total })}
    </span>
  </div>

  <div class="split">
    <StudyTable
      bind:this={table}
      mode={phase}
      {query}
      version={tableVersion}
      {selected}
      onopen={(row) => select(row.uuid)}
      onsort={sortBy}
      onstats={(tot, fil) => {
        total = tot;
        filtered = fil;
      }}
    />

    {#if detail}
      {@const s = detail.study}
      <aside class="panel" class:reading={isFinal && reader !== "data"} aria-label={t("initial.panel")}>
        <div class="nav">
          <button class="btn" onclick={() => move(-1)} disabled={position <= 0}>← {t("duplicates.prev")}</button>
          <span class="muted">{position >= 0 ? `${position + 1} / ${order.length}` : ""}</span>
          <button class="btn" onclick={() => move(1)} disabled={position < 0 || position >= order.length - 1}>{t("duplicates.next")} →</button>
        </div>

        {#if isFinal}
          <div class="reader-tabs" role="tablist">
            <button role="tab" aria-selected={reader === "data"} class:active={reader === "data"} onclick={() => showReader("data")}>{t("final.tab.data")}</button>
            <button role="tab" aria-selected={reader === "pdf"} class:active={reader === "pdf"} onclick={() => showReader("pdf")} disabled={!s.pdfPath} title={s.pdfPath ? "" : t("final.noPdf")}>PDF</button>
            <button role="tab" aria-selected={reader === "article"} class:active={reader === "article"} onclick={() => showReader("article")} disabled={!s.pdfPath}>{t("final.tab.article")}</button>
          </div>
        {/if}

        {#if isFinal && reader === "pdf" && s.pdfPath}
          {#key s.uuid}
            <PdfViewer study={s.uuid} />
          {/key}
        {:else if isFinal && reader === "article"}
          <div class="scroll">
            <p class="hint">{t("final.articleHint")}</p>
            {#if articleError}
              <p class="error" role="alert">{articleError}</p>
            {:else if article === null}
              <p class="muted">{t("common.loading")}</p>
            {:else if article.trim() === ""}
              <p class="muted">{s.markdownError ? t(`markdown.error.${s.markdownError}` as MessageKey) : t("final.articlePending")}</p>
            {:else}
              <pre class="article">{article}</pre>
            {/if}
          </div>
        {:else}
        <div class="scroll">
          <p class="code">
            {s.customId}
            {#if originText(detail)}<span class="tag">{originText(detail)}</span>{/if}
          </p>
          <h2>{s.name}</h2>
          <p class="meta">{[s.authors, s.year, s.journalConference].filter(Boolean).join(" · ")}</p>
          <p class="links">
            {#if s.doi}<button class="btn link" onclick={() => openDoi(s.doi ?? "")}>DOI: {s.doi}</button>{/if}
            {#if s.pdfPath}<button class="btn link" onclick={openPdf}>{t("studies.openPdf")}</button>{/if}
          </p>

          <h3>{t("studies.field.abstract")}</h3>
          <p class="abstract">{s.abstract ?? t("duplicates.noAbstract")}</p>

          {#if results.length > 0}
            <h3>{t("initial.screeningsOfStudy")}</h3>
            <ul class="results">
              {#each results as r (r.screening.uuid)}
                <li class:out-of-scope={!r.inScope}>
                  <div class="r-head">
                    <span class="r-name">#{r.screening.number} {r.screening.name}</span>
                    <span class="badge" class:in={r.status === true} class:out={r.status === false} class:warn={r.answered && r.status === null}>
                      {statusLabel(r)}
                    </span>
                  </div>
                  <p class="r-meta muted">
                    {t(`screening.kind.${r.screening.kind}` as MessageKey)}
                    {#if r.screening.modelName} · {r.screening.modelName}{/if}
                    {#if r.screening.temperature !== null} · T{r.screening.temperature}{/if}
                    {#if r.screening.reasoningEffort} · {r.screening.reasoningEffort}{/if}
                    {#if r.screening.reviewerName} · {r.screening.reviewerName}{/if}
                  </p>
                  {#if r.criteria.inclusion.length || r.criteria.exclusion.length}
                    <p class="r-meta">
                      {codes(r.criteria.inclusion, inclusion)}{r.criteria.inclusion.length && r.criteria.exclusion.length ? ", " : ""}{codes(r.criteria.exclusion, exclusion)}
                    </p>
                  {/if}
                  {#if r.screening.kind !== "human" && r.answered}
                    <button class="btn link" onclick={() => (expanded[r.screening.uuid] = !expanded[r.screening.uuid])}>
                      {expanded[r.screening.uuid] ? t("initial.hideAi") : t("initial.showAi")}
                    </button>
                    {#if expanded[r.screening.uuid]}
                      <AiOutput result={r} {inclusion} {exclusion} />
                    {/if}
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        </div>
        {/if}

        <div class="decide">
          {#if humanTargets.length > 0}
            <label class="field target">
              <span>{t("initial.decideFor")}</span>
              <select bind:value={target} onchange={applyTarget}>
                <option value="study">{t("initial.studyDecision")}</option>
                {#each humanTargets as r (r.screening.uuid)}
                  <option value={r.screening.uuid}>#{r.screening.number} {r.screening.name}</option>
                {/each}
              </select>
            </label>
          {/if}
          <div class="choices" role="radiogroup" aria-label={t("initial.col.decision")}>
            {#each ["include", "exclude", "na"] as const as d (d)}
              <label class="choice {d}" class:on={decision === d}>
                <input type="radio" name="decision" value={d} checked={decision === d} onchange={() => setDecision(d)} />
                {t(`decision.${d}` as MessageKey)}
              </label>
            {/each}
          </div>
          {#if decision !== "na"}
            {@const list = decision === "include" ? inclusion : exclusion}
            <fieldset>
              <legend>{decision === "include" ? t("step.inclusionCriteria") : t("step.exclusionCriteria")}</legend>
              {#if list.length === 0}
                <p class="hint">{t("duplicates.noCriteria")}</p>
              {/if}
              {#each list as c (c.uuid)}
                <label class="check">
                  <input type="checkbox" value={c.uuid} bind:group={criteria} />
                  <span><strong>{c.customId}</strong> {c.text}</span>
                </label>
              {/each}
            </fieldset>
          {/if}
          {#if target === "study"}
            <label class="field">
              <span>{t("initial.comment")}</span>
              <textarea rows="2" bind:value={comment} maxlength="5000"></textarea>
            </label>
          {/if}
          {#if error}<p class="error" role="alert">{error}</p>{/if}
          <div class="actions">
            <button class="btn" onclick={() => saveDecision(false)} disabled={busy}>{t("common.save")}</button>
            <button class="btn primary" onclick={() => saveDecision(true)} disabled={busy}>{t("duplicates.saveNext")}</button>
          </div>
        </div>
      </aside>
    {/if}
  </div>
</div>

<style>
  .wrap {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  .bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 1rem;
    flex-wrap: wrap;
  }

  .summary {
    display: flex;
    gap: 0.5rem;
    flex-wrap: wrap;
  }

  .tag.in {
    background: color-mix(in srgb, var(--ok) 18%, transparent);
    color: var(--ok);
  }

  .tag.out {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .tag.review {
    background: color-mix(in srgb, #f2b134 22%, transparent);
    color: #9a6a00;
  }

  .filters {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    flex-wrap: wrap;
  }

  .filters .search {
    flex: 1;
    min-width: 12rem;
  }

  .filters select {
    width: auto;
    max-width: 16rem;
  }

  .count {
    margin-left: auto;
    font-size: 0.9rem;
  }

  .split {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 1rem;
  }

  .panel {
    width: 440px;
    flex: none;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .panel.reading {
    width: min(62%, 980px);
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

  .article {
    margin: 0;
    white-space: pre-wrap;
    word-break: break-word;
    font-family: inherit;
    font-size: 0.92rem;
    line-height: 1.55;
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
    gap: 0.5rem;
  }

  .code {
    font-weight: 700;
    color: var(--accent);
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }

  .meta {
    color: var(--text-muted);
    font-size: 0.9rem;
  }

  .links .btn {
    padding-inline: 0;
    margin-right: 0.6rem;
    white-space: normal;
    text-align: left;
    word-break: break-all;
  }

  .abstract {
    white-space: pre-wrap;
    font-size: 0.92rem;
  }

  .results {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .results li {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.45rem 0.6rem;
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }

  .results li.out-of-scope {
    opacity: 0.6;
  }

  .results .btn.link {
    padding-inline: 0;
    align-self: flex-start;
  }

  .r-head {
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
    align-items: center;
  }

  .r-name {
    font-weight: 600;
    font-size: 0.9rem;
  }

  .r-meta {
    font-size: 0.8rem;
  }

  .badge {
    flex: none;
    font-size: 0.78rem;
    padding: 0.05rem 0.5rem;
    border-radius: 999px;
    background: var(--surface-2);
    color: var(--text-muted);
  }

  .badge.in {
    background: color-mix(in srgb, var(--ok) 18%, transparent);
    color: var(--ok);
  }

  .badge.out {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .badge.warn {
    background: color-mix(in srgb, #f2b134 22%, transparent);
    color: #9a6a00;
  }

  .decide {
    border-top: 1px solid var(--border);
    padding: 0.8rem 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }

  .target select {
    width: 100%;
  }

  .choices {
    display: flex;
    gap: 0.4rem;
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

  .choice.include.on {
    background: color-mix(in srgb, var(--ok) 18%, transparent);
    border-color: var(--ok);
    color: var(--ok);
  }

  .choice.exclude.on {
    background: var(--danger-soft);
    border-color: var(--danger);
    color: var(--danger);
  }

  .choice.na.on {
    background: var(--surface-2);
    border-color: var(--text-muted);
  }

  fieldset {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    margin: 0;
    padding: 0.4rem 0.7rem 0.6rem;
    max-height: 9rem;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    font-size: 0.9rem;
  }

  legend {
    font-weight: 600;
    padding: 0 0.3rem;
  }

  .check {
    display: flex;
    gap: 0.4rem;
    align-items: flex-start;
  }
</style>
