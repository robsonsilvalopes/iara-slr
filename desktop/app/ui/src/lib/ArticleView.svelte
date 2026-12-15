<script lang="ts">
  import { api } from "./api";
  import { errorText, t } from "../i18n/index.svelte";
  import { highlight, jump as jumpTo, type EvidenceField, type EvidenceResult } from "./evidence";
  import { renderMarkdown } from "./markdownView";

  interface Props {
    /** Study whose text (Markdown extracted from the PDF) is shown. */
    study: string;
    /** Passages quoted by the AI, one group per field or question. */
    fields: EvidenceField[];
    /** How many passages of each field were found in the text. */
    onresults?: (results: Record<string, EvidenceResult>) => void;
    /** The text does not exist (still being extracted, or it failed): the message to show instead. */
    missing?: string | null;
  }

  let { study, fields, onresults, missing = null }: Props = $props();

  let text = $state<string | null>(null);
  let error = $state<string | null>(null);
  let results = $state<Record<string, EvidenceResult>>({});
  let showMarks = $state(true);
  let article = $state<HTMLDivElement | null>(null);
  let positions: Record<string, number> = {};

  $effect(() => {
    const uuid = study;
    let cancelled = false;
    text = null;
    error = null;
    if (missing) return;
    api
      .studyMarkdown(uuid)
      .then((md) => {
        if (!cancelled) text = md;
      })
      .catch((err) => {
        if (!cancelled) error = errorText(err);
      });
    return () => {
      cancelled = true;
    };
  });

  // Rebuilds the article and redoes the highlights when the text or the passages change.
  $effect(() => {
    const root = article;
    const md = text;
    const groups = fields;
    if (!root || md === null) return;
    renderMarkdown(root, md);
    const found = highlight(root, groups);
    positions = {};
    results = found;
    onresults?.(found);
  });

  const withQuotes = $derived(fields.filter((f) => f.quotes.length > 0));

  /** Scrolls to a passage of the field: the given one or, on each call, the next one. */
  export function jump(fieldId: string, quoteIndex?: number): boolean {
    if (!article) return false;
    showMarks = true;
    return jumpTo(article, fieldId, positions, quoteIndex);
  }
</script>

<div class="article-view">
  {#if withQuotes.length > 0 && text}
    <div class="legend">
      <label class="toggle">
        <input type="checkbox" bind:checked={showMarks} />
        {t("evidence.toggle")}
      </label>
      {#each withQuotes as f (f.id)}
        {@const r = results[f.id] ?? { found: 0, total: f.quotes.length }}
        <button
          type="button"
          class="chip"
          style:--evidence-color={f.color}
          disabled={r.found === 0}
          title={r.found === 0 ? t("evidence.notFound") : t("evidence.next")}
          onclick={() => jump(f.id)}
        >
          <span class="swatch"></span>
          <span>{f.label}</span>
          <span class="muted">{r.found}/{r.total}</span>
        </button>
      {/each}
    </div>
  {/if}

  <div class="body">
    {#if missing}
      <p class="muted">{missing}</p>
    {:else if error}
      <p class="error" role="alert">{error}</p>
    {:else if text === null}
      <p class="muted">{t("common.loading")}</p>
    {:else if text.trim() === ""}
      <p class="muted">{t("final.articlePending")}</p>
    {/if}
    <div class="doc" class:marks-off={!showMarks} bind:this={article}></div>
  </div>
</div>

<style>
  .article-view {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    align-items: center;
    padding: 0.45rem 0.8rem;
    border-bottom: 1px solid var(--border);
    font-size: 0.8rem;
  }

  .toggle {
    display: flex;
    gap: 0.3rem;
    align-items: center;
    margin-right: 0.4rem;
  }

  .toggle input {
    width: auto;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    border: 1px solid var(--border);
    border-radius: 1rem;
    padding: 0.1rem 0.6rem;
    background: transparent;
    color: inherit;
    cursor: pointer;
    font-size: inherit;
  }

  .chip:disabled {
    opacity: 0.55;
    cursor: default;
  }

  .swatch {
    width: 0.75rem;
    height: 0.75rem;
    border-radius: 50%;
    flex: none;
    background-color: var(--evidence-color);
  }

  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.8rem 1.2rem;
  }

  .doc {
    font-size: 0.93rem;
    line-height: 1.6;
    word-break: break-word;
  }

  .doc :global(h1),
  .doc :global(h2),
  .doc :global(h3),
  .doc :global(h4) {
    margin: 1rem 0 0.4rem;
    line-height: 1.3;
  }

  .doc :global(h1) {
    font-size: 1.3rem;
  }

  .doc :global(h2) {
    font-size: 1.15rem;
  }

  .doc :global(h3),
  .doc :global(h4),
  .doc :global(h5),
  .doc :global(h6) {
    font-size: 1rem;
  }

  .doc :global(p) {
    margin: 0 0 0.6rem;
  }

  .doc :global(table) {
    border-collapse: collapse;
    margin: 0.5rem 0 0.8rem;
    font-size: 0.85rem;
  }

  .doc :global(th),
  .doc :global(td) {
    border: 1px solid var(--border);
    padding: 0.2rem 0.45rem;
    vertical-align: top;
  }

  .doc :global(pre) {
    white-space: pre-wrap;
    background: var(--bg);
    padding: 0.5rem;
    border-radius: var(--radius);
  }

  .doc :global(mark.evidence-mark) {
    padding: 0 1px;
    border-radius: 2px;
    color: inherit;
    background-color: color-mix(in srgb, var(--evidence-color) 28%, transparent);
    box-shadow: inset 0 -2px 0 var(--evidence-color);
  }

  .doc :global(mark.evidence-mark mark.evidence-mark) {
    box-shadow:
      inset 0 -2px 0 var(--evidence-color),
      0 2px 0 var(--evidence-color);
  }

  .doc :global(mark.evidence-flash) {
    outline: 2px solid var(--evidence-color);
    outline-offset: 1px;
  }

  .doc.marks-off :global(mark.evidence-mark) {
    background-color: transparent;
    box-shadow: none;
  }
</style>
