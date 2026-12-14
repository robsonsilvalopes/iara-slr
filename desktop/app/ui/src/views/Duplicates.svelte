<script lang="ts">
  import { ask, save } from "@tauri-apps/plugin-dialog";
  import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api } from "../lib/api";
  import { app, refreshProject, showError } from "../lib/app.svelte";
  import { errorText, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type {
    DuplicateMatch,
    NumberedItem,
    SortKey,
    StatusFilter,
    StudyDetail,
    StudyQuery,
  } from "../lib/types";
  import StudyTable from "../lib/StudyTable.svelte";

  type Decision = "include" | "exclude" | "na";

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
  let decisionFilter = $state<StatusFilter | "">("");
  let version = $state(0);
  let total = $state(0);
  let filtered = $state(0);
  let table: StudyTable;

  let inclusion = $state<NumberedItem[]>([]);
  let exclusion = $state<NumberedItem[]>([]);

  /** Ordem da tabela, para "anterior" e "próximo". */
  let order = $state<string[]>([]);
  let selected = $state<string | null>(null);
  let detail = $state<StudyDetail | null>(null);
  let matches = $state<DuplicateMatch[]>([]);
  let decision = $state<Decision>("na");
  let criteria = $state<string[]>([]);
  let busy = $state(false);
  let message = $state<string | null>(null);
  let error = $state<string | null>(null);

  const counts = $derived.by(() => {
    const step = app.project?.steps.find((s) => s.key === "duplicates");
    return step?.detail.kind === "duplicates" ? step.detail : null;
  });

  $effect(() => {
    Promise.all([api.listNumbered("inclusionCriterion"), api.listNumbered("exclusionCriterion")])
      .then(([inc, exc]) => {
        inclusion = inc;
        exclusion = exc;
      })
      .catch(showError);
  });

  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const value = search;
    clearTimeout(timer);
    timer = setTimeout(() => (query.search = value), 250);
  });

  $effect(() => {
    query.duplicates = decisionFilter === "" ? null : decisionFilter;
  });

  // A ordem para navegar acompanha os filtros e as mudanças.
  $effect(() => {
    const q = { ...query, offset: 0, limit: 0 };
    void version;
    api
      .studyUuids(q)
      .then((list) => (order = list))
      .catch(showError);
  });

  function sortBy(key: SortKey) {
    if (query.sort === key) query.descending = !query.descending;
    else {
      query.sort = key;
      query.descending = false;
    }
  }

  async function select(uuid: string) {
    selected = uuid;
    error = null;
    try {
      const [d, m] = await Promise.all([api.getStudy(uuid), api.duplicateMatches(uuid)]);
      detail = d;
      matches = m;
      const status = d.study.duplicatesStatus;
      decision = status === true ? "include" : status === false ? "exclude" : "na";
      criteria = status === true ? d.duplicatesCriteria.inclusion : status === false ? d.duplicatesCriteria.exclusion : [];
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
      await api.setDuplicatesDecision(selected, status, decision === "na" ? [] : criteria);
      version += 1;
      await refreshProject();
      const next = andNext ? order[position + 1] : undefined;
      await select(next ?? selected);
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function autoRemove() {
    const confirmed = await ask(t("duplicates.confirmAuto"), { title: t("duplicates.auto"), kind: "warning" });
    if (!confirmed) return;
    try {
      const r = await api.autoRemoveDuplicates();
      message = t("duplicates.autoDone", { excluded: r.excluded, kept: r.kept });
      version += 1;
      const exc = await api.listNumbered("exclusionCriterion");
      exclusion = exc;
      await refreshProject();
      if (selected) await select(selected);
    } catch (err) {
      showError(err);
    }
  }

  async function includeNa() {
    const n = counts?.unclassified ?? 0;
    const confirmed = await ask(t("duplicates.confirmIncludeNa", { count: n }), {
      title: t("duplicates.includeNa"),
      kind: "info",
    });
    if (!confirmed) return;
    try {
      const included = await api.includeUnclassified();
      message = t("duplicates.includeNaDone", { count: included });
      version += 1;
      await refreshProject();
      if (selected) await select(selected);
    } catch (err) {
      showError(err);
    }
  }

  async function exportIncluded() {
    try {
      const defaultPath = await api.includedExportPath();
      const path = await save({
        title: t("duplicates.export"),
        defaultPath,
        filters: [{ name: "Excel", extensions: ["xlsx"] }],
      });
      if (!path) return;
      const n = await api.exportIncludedStudies(path);
      message = t("duplicates.exported", { count: n });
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

  async function openLink(link: string) {
    try {
      await openUrl(link);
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

  function keydown(event: KeyboardEvent) {
    const target = event.target as HTMLElement;
    if (!selected || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)) return;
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

<div class="page fill">
  <div class="page-head">
    <div>
      <h1>{t("step.duplicates")}</h1>
      <p class="lead">{t("duplicates.lead")}</p>
    </div>
    <div class="actions wrap">
      <button class="btn" onclick={exportIncluded}>{t("duplicates.export")}</button>
      <button class="btn" onclick={includeNa} disabled={!counts?.unclassified}>{t("duplicates.includeNa")}</button>
      <button class="btn primary" onclick={autoRemove} disabled={!counts?.total}>{t("duplicates.auto")}</button>
    </div>
  </div>

  {#if counts}
    <p class="summary">
      <span class="tag in">{t("duplicates.included", { count: counts.total - counts.unclassified - counts.removed })}</span>
      <span class="tag out">{t("duplicates.excluded", { count: counts.removed })}</span>
      <span class="tag">{t("duplicates.unclassified", { count: counts.unclassified })}</span>
    </p>
  {/if}
  {#if message}
    <p class="ok" role="status">{message} <button class="btn link" onclick={() => (message = null)}>{t("common.dismiss")}</button></p>
  {/if}

  <div class="filters">
    <input type="search" class="search" placeholder={t("studies.search")} bind:value={search} aria-label={t("studies.search")} />
    <select bind:value={decisionFilter} aria-label={t("studies.col.duplicates")}>
      <option value="">{t("duplicates.all")}</option>
      <option value="include">{t("decision.include")}</option>
      <option value="exclude">{t("decision.exclude")}</option>
      <option value="na">{t("decision.na")}</option>
    </select>
    <label class="check">
      <input type="checkbox" bind:checked={query.onlyFlagged} />
      {t("duplicates.onlyFlagged")}
    </label>
    <span class="count muted">
      {filtered === total ? t("studies.count", { count: total }) : t("studies.countFiltered", { count: filtered, total })}
    </span>
  </div>

  <div class="split">
    <StudyTable
      bind:this={table}
      {query}
      {version}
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
      <aside class="panel" aria-label={t("duplicates.panel")}>
        <div class="nav">
          <button class="btn" onclick={() => move(-1)} disabled={position <= 0}>← {t("duplicates.prev")}</button>
          <span class="muted">{position >= 0 ? `${position + 1} / ${order.length}` : ""}</span>
          <button class="btn" onclick={() => move(1)} disabled={position < 0 || position >= order.length - 1}>{t("duplicates.next")} →</button>
        </div>

        <div class="scroll">
          <p class="code">{s.customId}</p>
          <h2>{s.name}</h2>
          <p class="meta">
            {[s.authors, s.year, s.journalConference].filter(Boolean).join(" · ")}
          </p>
          <p class="links">
            {#if s.doi}<button class="btn link" onclick={() => openDoi(s.doi ?? "")}>DOI: {s.doi}</button>{/if}
            {#if s.link}<button class="btn link" onclick={() => openLink(s.link ?? "")}>{t("studies.field.link")}</button>{/if}
            {#if s.pdfPath}<button class="btn link" onclick={openPdf}>{t("studies.openPdf")}</button>{/if}
            {#if s.database}<span class="tag">{s.database}</span>{/if}
          </p>

          {#if matches.length > 0}
            <div class="matches">
              <strong>{t("studies.possibleDuplicates", { count: matches.length })}</strong>
              <ul>
                {#each matches as m (m.uuid)}
                  <li>
                    <button class="btn link" onclick={() => select(m.uuid)}>{m.customId}</button>
                    {m.name}
                    <span class="tag">{m.fields.map((f) => t(`match.${f}` as MessageKey)).join(", ")}</span>
                  </li>
                {/each}
              </ul>
            </div>
          {/if}

          <h3>{t("studies.field.abstract")}</h3>
          <p class="abstract">{s.abstract ?? t("duplicates.noAbstract")}</p>
        </div>

        <div class="decide">
          <div class="choices" role="radiogroup" aria-label={t("studies.col.duplicates")}>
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
  .fill {
    max-width: none;
    height: 100%;
    min-height: 460px;
  }

  .wrap {
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .summary {
    display: flex;
    gap: 0.5rem;
  }

  .tag.in {
    background: color-mix(in srgb, var(--ok) 18%, transparent);
    color: var(--ok);
  }

  .tag.out {
    background: var(--danger-soft);
    color: var(--danger);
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

  .check {
    display: flex;
    gap: 0.4rem;
    align-items: flex-start;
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
    width: 400px;
    flex: none;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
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
  }

  .meta {
    color: var(--text-muted);
    font-size: 0.9rem;
  }

  .links {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    align-items: center;
  }

  .links .btn {
    padding-inline: 0;
    margin-right: 0.6rem;
    white-space: normal;
    text-align: left;
    word-break: break-all;
  }

  .matches {
    background: color-mix(in srgb, #f2b134 14%, transparent);
    border-radius: var(--radius);
    padding: 0.5rem 0.7rem;
    font-size: 0.9rem;
  }

  .matches ul {
    margin: 0.3rem 0 0;
    padding-left: 1rem;
  }

  .abstract {
    white-space: pre-wrap;
    font-size: 0.92rem;
  }

  .decide {
    border-top: 1px solid var(--border);
    padding: 0.8rem 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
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
    max-height: 11rem;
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
</style>
