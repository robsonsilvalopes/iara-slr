<script lang="ts">
  import { api } from "../../lib/api";
  import { errorText, t } from "../../i18n/index.svelte";
  import type { MessageKey } from "../../i18n/pt-BR";
  import { formatCost, formatNumber } from "../../lib/models";
  import type { NumberedItem, ScreenedStudy, ScreeningSummary } from "../../lib/types";
  import StudyReader from "./StudyReader.svelte";

  interface Props {
    screening: ScreeningSummary;
    inclusion: NumberedItem[];
    exclusion: NumberedItem[];
    /** Goes up when the queue saves answers: the list reloads. */
    version: number;
    onback: () => void;
    onchanged: () => void;
  }

  let { screening, inclusion, exclusion, version, onback, onchanged }: Props = $props();

  type Filter = "" | "pending" | "include" | "exclude" | "unparsed";

  let studies = $state<ScreenedStudy[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let search = $state("");
  let filter = $state<Filter>("");
  let reading = $state<{ start: string; order: string[] } | null>(null);
  let localVersion = $state(0);
  let last = $state<string | null>(null);

  $effect(() => {
    void version;
    void localVersion;
    const uuid = screening.uuid;
    api
      .screeningStudies(uuid)
      .then((list) => {
        studies = list;
        loaded = true;
      })
      .catch((err) => (error = errorText(err)));
  });

  function matches(s: ScreenedStudy, f: Filter): boolean {
    switch (f) {
      case "pending":
        return !s.answered;
      case "include":
        return s.status === true;
      case "exclude":
        return s.status === false;
      case "unparsed":
        return s.unparsed;
      default:
        return true;
    }
  }

  const visible = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return studies.filter(
      (s) => matches(s, filter) && (!q || s.customId.toLowerCase().includes(q) || s.name.toLowerCase().includes(q)),
    );
  });

  const counts = $derived({
    pending: studies.filter((s) => !s.answered).length,
    include: studies.filter((s) => s.status === true).length,
    exclude: studies.filter((s) => s.status === false).length,
    unparsed: studies.filter((s) => s.unparsed).length,
  });

  function open(s: ScreenedStudy) {
    last = s.uuid;
    reading = { start: s.uuid, order: visible.map((x) => x.uuid) };
  }

  function codes(ids: string[], list: NumberedItem[]): string {
    return ids
      .map((id) => list.find((c) => c.uuid === id)?.customId)
      .filter(Boolean)
      .join(", ");
  }

  function statusText(s: ScreenedStudy): string {
    if (!s.answered) return t("initial.pending");
    if (s.status === null) return t("initial.unparsed");
    return s.status ? t("decision.include") : t("decision.exclude");
  }

  const meta = $derived(
    [
      screening.modelName,
      screening.templateName,
      screening.temperature !== null ? `T${screening.temperature}` : null,
      screening.reasoningEffort,
      screening.reviewerName,
      screening.date,
    ]
      .filter(Boolean)
      .join(" · "),
  );
</script>

<div class="view">
  <div class="head">
    <button class="btn" onclick={onback}>← {t("screening.backToList")}</button>
    <div class="title">
      <strong>#{screening.number} {screening.name}</strong>
      <span class="tag">{t(`screening.kind.${screening.kind}` as MessageKey)}</span>
      {#if screening.scope !== "all"}<span class="tag">{t(`screening.scope.${screening.scope}` as MessageKey)}</span>{/if}
    </div>
  </div>
  <p class="hint">
    {meta}
    {#if screening.kind !== "human"}
      · {t("initial.tokens", { count: formatNumber(screening.progress.tokens) })} · {formatCost(screening.progress.cost)}
    {/if}
  </p>

  <div class="filters">
    <input type="search" class="search" placeholder={t("screening.search")} bind:value={search} aria-label={t("screening.search")} />
    <div class="chips" role="radiogroup" aria-label={t("run.filter")}>
      {#each [["", studies.length], ["pending", counts.pending], ["include", counts.include], ["exclude", counts.exclude], ["unparsed", counts.unparsed]] as const as [f, n] (f)}
        {#if f !== "unparsed" || n > 0}
          <button class="chip {f}" class:on={filter === f} onclick={() => (filter = f)}>
            {t(`screening.filter.${f || "all"}` as MessageKey)} <span class="muted">{n}</span>
          </button>
        {/if}
      {/each}
    </div>
  </div>

  {#if error}<p class="error" role="alert">{error}</p>{/if}

  <div class="table-wrap">
    {#if loaded && studies.length === 0}
      <p class="empty">{t("screening.noStudies")}</p>
    {:else}
      <table>
        <thead>
          <tr>
            <th class="c-id">ID</th>
            <th>{t("studies.field.name")}</th>
            <th class="c-year">{t("studies.field.year")}</th>
            <th class="c-status">{t("initial.col.decision")}</th>
            <th class="c-crit">{t("reader.criteria")}</th>
            <th class="c-pdf">PDF</th>
          </tr>
        </thead>
        <tbody>
          {#each visible as s (s.uuid)}
            <tr class:last={s.uuid === last} onclick={() => open(s)} title={t("screening.openStudy")}>
              <td class="c-id"><button class="btn link" onclick={(e) => { e.stopPropagation(); open(s); }}>{s.customId}</button></td>
              <td class="name">{s.name}</td>
              <td class="c-year">{s.year ?? ""}</td>
              <td class="c-status">
                <span class="badge" class:in={s.status === true} class:out={s.status === false} class:warn={s.unparsed}>{statusText(s)}</span>
              </td>
              <td class="c-crit mono">
                {[codes(s.criteria.inclusion, inclusion), codes(s.criteria.exclusion, exclusion)].filter(Boolean).join(", ")}
              </td>
              <td class="c-pdf">{s.hasPdf ? "✓" : ""}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </div>
  <p class="hint">{t("screening.readHint")}</p>
</div>

{#if reading}
  <StudyReader
    {screening}
    order={reading.order}
    start={reading.start}
    {inclusion}
    {exclusion}
    onclose={() => (reading = null)}
    onchanged={() => {
      localVersion += 1;
      onchanged();
    }}
  />
{/if}

<style>
  .view {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .head {
    display: flex;
    gap: 0.8rem;
    align-items: center;
  }

  .title {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
  }

  .filters {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    flex-wrap: wrap;
  }

  .search {
    flex: 1;
    min-width: 12rem;
    max-width: 26rem;
  }

  .chips {
    display: flex;
    gap: 0.3rem;
    flex-wrap: wrap;
  }

  .chip {
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 0.15rem 0.7rem;
    background: var(--surface);
    color: inherit;
    cursor: pointer;
    font-size: 0.85rem;
  }

  .chip.on {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }

  .table-wrap {
    flex: 1;
    min-height: 0;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.9rem;
  }

  thead th {
    position: sticky;
    top: 0;
    background: var(--surface-2);
    text-align: left;
    padding: 0.4rem 0.6rem;
    font-weight: 600;
    z-index: 1;
  }

  td {
    padding: 0.35rem 0.6rem;
    border-top: 1px solid var(--border);
    vertical-align: top;
  }

  tbody tr {
    cursor: pointer;
  }

  tbody tr:hover {
    background: var(--surface-2);
  }

  tbody tr.last {
    background: var(--accent-soft);
  }

  .c-id {
    width: 6rem;
    white-space: nowrap;
  }

  .c-id .btn {
    padding: 0;
    font-weight: 600;
  }

  .c-year {
    width: 4rem;
  }

  .c-status {
    width: 8rem;
  }

  .c-crit {
    width: 10rem;
    font-size: 0.8rem;
  }

  .c-pdf {
    width: 3rem;
    text-align: center;
  }

  .badge {
    padding: 0.05rem 0.5rem;
    border-radius: 999px;
    background: var(--surface-2);
    font-size: 0.8rem;
    font-weight: 600;
    white-space: nowrap;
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
</style>
