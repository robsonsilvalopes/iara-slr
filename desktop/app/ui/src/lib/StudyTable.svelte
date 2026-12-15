<script lang="ts">
  import { api } from "./api";
  import { showError } from "./app.svelte";
  import { t } from "../i18n/index.svelte";
  import type { SortKey, StudyQuery, StudyRow } from "./types";

  type Filters = Omit<StudyQuery, "offset" | "limit">;

  interface Props {
    query: Filters;
    /** Changes to reload the rows while keeping the scroll position. */
    version?: number;
    selected?: string | null;
    onopen: (row: StudyRow) => void;
    onsort: (key: SortKey) => void;
    onstats?: (total: number, filtered: number) => void;
    /** "initial": the decision column is the initial selection's, with the source and sample marks. */
    /** "final": the decision column is the final selection's. */
    mode?: "duplicates" | "initial" | "final";
  }

  let { query, version = 0, selected = null, onopen, onsort, onstats, mode = "duplicates" }: Props =
    $props();

  const ROW = 40;
  const CHUNK = 200;
  const OVERSCAN = 10;

  let chunks = $state<Record<number, StudyRow[]>>({});
  let filtered = $state(0);
  let loaded = $state(false);
  let scrollTop = $state(0);
  let height = $state(400);
  let body: HTMLDivElement;
  let generation = 0;
  const loading = new Set<number>();

  async function load(index: number, gen: number) {
    if (loading.has(index)) return;
    loading.add(index);
    try {
      const page = await api.studyPage({ ...query, offset: index * CHUNK, limit: CHUNK });
      if (gen !== generation) return;
      chunks[index] = page.rows;
      filtered = page.filtered;
      loaded = true;
      onstats?.(page.total, page.filtered);
    } catch (err) {
      showError(err);
    } finally {
      loading.delete(index);
    }
  }

  // Filters or version changed: start again from the first block.
  $effect(() => {
    JSON.stringify(query);
    void version;
    generation += 1;
    loading.clear();
    chunks = {};
    void load(0, generation);
  });

  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW) - OVERSCAN));
  const last = $derived(Math.min(filtered, Math.ceil((scrollTop + height) / ROW) + OVERSCAN));
  const HEAD = 37;

  // Loads the blocks that the visible area reaches.
  $effect(() => {
    if (!loaded) return;
    const gen = generation;
    for (let c = Math.floor(first / CHUNK); c <= Math.floor(Math.max(last - 1, 0) / CHUNK); c++) {
      if (!chunks[c]) void load(c, gen);
    }
  });

  const visible = $derived(
    Array.from({ length: Math.max(0, last - first) }, (_, i) => {
      const index = first + i;
      return { index, row: chunks[Math.floor(index / CHUNK)]?.[index % CHUNK] ?? null };
    }),
  );

  /** Scrolls the selected row into the visible area when it changes by navigation. */
  export function reveal(index: number) {
    if (!body) return;
    const top = index * ROW;
    if (top < body.scrollTop) body.scrollTop = top;
    else if (top + ROW + HEAD > body.scrollTop + body.clientHeight)
      body.scrollTop = top + ROW + HEAD - body.clientHeight;
  }

  const columns = $derived.by(() => {
    const cols: { key: SortKey | null; label: () => string; cls: string }[] = [
      { key: "customId", label: () => t("studies.col.id"), cls: "id" },
      { key: "name", label: () => t("studies.col.title"), cls: "title" },
      { key: "year", label: () => t("studies.col.year"), cls: "year" },
    ];
    if (mode === "initial" || mode === "final") {
      if (query.screening) {
        cols.push({ key: "screeningStatus", label: () => t("initial.col.screening"), cls: "status" });
      }
      if (mode === "final") cols.push({ key: "finalStatus", label: () => t("initial.col.decision"), cls: "status wide" });
      else cols.push({ key: "initialStatus", label: () => t("initial.col.decision"), cls: "status wide" });
    } else {
      cols.push(
        { key: "doi", label: () => t("studies.col.doi"), cls: "doi" },
        { key: "database", label: () => t("studies.col.database"), cls: "db" },
        { key: "duplicatesStatus", label: () => t("studies.col.duplicates"), cls: "status" },
      );
    }
    return cols;
  });

  function originMark(origin: string | null): string {
    if (origin === "ai") return t("origin.short.ai");
    if (origin === "review") return t("origin.short.review");
    if (origin === "reviewed") return t("origin.short.reviewed");
    if (origin === "na_bulk") return t("origin.short.naBulk");
    return "";
  }

  function statusText(s: boolean | null): string {
    return s === true ? t("decision.include") : s === false ? t("decision.exclude") : t("decision.na");
  }

  function keydown(event: KeyboardEvent, row: StudyRow) {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onopen(row);
    }
  }
</script>

<div class="table" role="table" aria-rowcount={filtered}>
  <div
    class="body"
    bind:this={body}
    bind:clientHeight={height}
    onscroll={() => (scrollTop = body.scrollTop)}
  >
    <div class="head" role="row">
      {#each columns as col (col.cls)}
        <div class="cell {col.cls}" role="columnheader" aria-sort={query.sort === col.key ? (query.descending ? "descending" : "ascending") : "none"}>
          {#if col.key}
            {@const key = col.key}
            <button class="sort" onclick={() => onsort(key)}>
              {col.label()}
              {#if query.sort === key}<span aria-hidden="true">{query.descending ? "▼" : "▲"}</span>{/if}
            </button>
          {:else}
            {col.label()}
          {/if}
        </div>
      {/each}
    </div>
    {#if loaded && filtered === 0}
      <p class="none">{t("studies.none")}</p>
    {/if}
    <div class="spacer" style:height="{filtered * ROW}px">
      {#each visible as { index, row } (index)}
        <div
          class="trow"
          class:selected={row && row.uuid === selected}
          class:flag={row?.duplicate}
          style:top="{index * ROW}px"
          role="row"
          tabindex={row ? 0 : -1}
          aria-rowindex={index + 1}
          onclick={() => row && onopen(row)}
          onkeydown={(e) => row && keydown(e, row)}
        >
          {#if row}
            <div class="cell id" role="cell">
              {row.customId}
              {#if row.duplicate && mode === "duplicates"}
                <span class="dup" title={t("studies.duplicateHint")} aria-label={t("studies.duplicateHint")}>⚠</span>
              {/if}
              {#if mode === "initial" && row.inSample}
                <span class="mark-sample" title={t("initial.inSample")} aria-label={t("initial.inSample")}>●</span>
              {/if}
              {#if mode === "initial" && row.divergent}
                <span class="dup" title={t("initial.divergent")} aria-label={t("initial.divergent")}>≠</span>
              {/if}
            </div>
            <div class="cell title" role="cell" title={row.name}>
              <span class="pdf" class:has={row.hasPdf} title={row.hasPdf ? t("studies.hasPdf") : t("studies.noPdf")}>PDF</span>
              <span class="text">{row.name}</span>
            </div>
            <div class="cell year" role="cell">{row.year ?? ""}</div>
            {#if mode === "initial" || mode === "final"}
              {#if query.screening}
                <div class="cell status" role="cell">
                  {#if row.screeningAnswered}
                    <span class="badge" class:in={row.screeningStatus === true} class:out={row.screeningStatus === false}>
                      {row.screeningStatus === null ? t("initial.unparsed") : statusText(row.screeningStatus)}
                    </span>
                  {:else}
                    <span class="muted">—</span>
                  {/if}
                </div>
              {/if}
              {#if mode === "final"}
                <div class="cell status wide" role="cell">
                  <span class="badge" class:in={row.finalStatus === true} class:out={row.finalStatus === false}>
                    {statusText(row.finalStatus)}
                  </span>
                </div>
              {:else}
              <div class="cell status wide" role="cell">
                <span class="badge" class:in={row.initialStatus === true} class:out={row.initialStatus === false} class:review={row.initialOrigin === "review" && row.initialStatus === null}>
                  {row.initialOrigin === "review" && row.initialStatus === null ? t("origin.short.review") : statusText(row.initialStatus)}
                </span>
                {#if originMark(row.initialOrigin) && !(row.initialOrigin === "review" && row.initialStatus === null)}
                  <span class="origin" title={t("initial.originHint")}>{originMark(row.initialOrigin)}</span>
                {/if}
              </div>
              {/if}
            {:else}
              <div class="cell doi" role="cell" title={row.doi ?? ""}>{row.doi ?? ""}</div>
              <div class="cell db" role="cell" title={row.database ?? ""}>{row.database ?? ""}</div>
              <div class="cell status" role="cell">
                <span class="badge" class:in={row.duplicatesStatus === true} class:out={row.duplicatesStatus === false}>
                  {statusText(row.duplicatesStatus)}
                </span>
              </div>
            {/if}
          {:else}
            <div class="cell placeholder" role="cell">{t("common.loading")}</div>
          {/if}
        </div>
      {/each}
    </div>
  </div>
</div>

<style>
  .table {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    overflow: hidden;
  }

  .head,
  .trow {
    display: flex;
    align-items: center;
    min-width: 46rem;
  }

  .cell {
    flex: none;
    box-sizing: border-box;
  }

  .cell.id {
    width: 5.5rem;
  }

  .cell.title {
    flex: 1 1 0;
    min-width: 12rem;
  }

  .cell.year {
    width: 4rem;
  }

  .cell.doi {
    width: 11rem;
  }

  .cell.db {
    width: 9rem;
  }

  .cell.status {
    width: 7.5rem;
  }

  .cell.status.wide {
    width: 11rem;
  }

  .mark-sample {
    color: var(--accent);
    font-size: 0.7rem;
    margin-left: 0.25rem;
  }

  .origin {
    font-size: 0.72rem;
    color: var(--text-muted);
    margin-left: 0.3rem;
  }

  .badge.review {
    background: color-mix(in srgb, #f2b134 22%, transparent);
    color: #9a6a00;
  }

  .head {
    border-bottom: 1px solid var(--border);
    background: var(--surface-2);
    font-size: 0.85rem;
    font-weight: 600;
    position: sticky;
    top: 0;
    z-index: 1;
  }

  .sort {
    justify-content: flex-start;
    text-align: left;
    border: none;
    background: none;
    padding: 0;
    font-weight: 600;
    cursor: pointer;
    display: inline-flex;
    gap: 0.25rem;
    align-items: center;
  }

  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    position: relative;
  }

  .spacer {
    position: relative;
  }

  .trow {
    position: absolute;
    left: 0;
    right: 0;
    height: 40px;
    border-bottom: 1px solid var(--surface-2);
    cursor: pointer;
  }

  .trow:hover {
    background: var(--surface-2);
  }

  .trow.flag {
    background: color-mix(in srgb, #f2b134 12%, transparent);
  }

  .trow.selected {
    background: var(--accent-soft);
    box-shadow: inset 3px 0 0 var(--accent);
  }

  .cell {
    padding: 0 0.6rem;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    font-size: 0.9rem;
  }

  .head .cell {
    padding-block: 0.5rem;
  }

  .id {
    font-weight: 600;
    color: var(--accent);
  }

  .title {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .title .text {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .pdf {
    flex: none;
    font-size: 0.65rem;
    font-weight: 700;
    padding: 0 0.3rem;
    border-radius: 4px;
    border: 1px solid var(--border);
    color: var(--text-muted);
    opacity: 0.5;
  }

  .pdf.has {
    color: var(--danger);
    border-color: var(--danger);
    opacity: 1;
  }

  .dup {
    color: #c98a00;
    margin-left: 0.2rem;
  }

  .doi,
  .db,
  .year {
    color: var(--text-muted);
  }

  .badge {
    font-size: 0.8rem;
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

  .placeholder {
    flex: 1;
    color: var(--text-muted);
  }

  .none {
    padding: 1.5rem;
    text-align: center;
    color: var(--text-muted);
  }
</style>
