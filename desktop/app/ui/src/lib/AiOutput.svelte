<script lang="ts">
  import { t } from "../i18n/index.svelte";
  import { formatCost, formatNumber } from "./models";
  import type { NumberedItem, StudyScreening } from "./types";

  interface Props {
    result: StudyScreening;
    inclusion: NumberedItem[];
    exclusion: NumberedItem[];
  }

  let { result, inclusion, exclusion }: Props = $props();

  let showRaw = $state(false);
  let showPrompt = $state(false);

  const byCode = $derived(
    new Map(
      [...inclusion.map((c) => ({ ...c, kind: "ic" })), ...exclusion.map((c) => ({ ...c, kind: "ec" }))].map(
        (c) => [c.customId.trim().toUpperCase(), c],
      ),
    ),
  );

  /** Scores 6 and 7 count as "applies" (the same rules as the web). */
  function level(score: number): "strong" | "weak" | "none" {
    return score >= 6 ? "strong" : score >= 4 ? "weak" : "none";
  }
</script>

<div class="ai">
  {#if result.error}
    <p class="error">{t("initial.aiError", { error: result.error })}</p>
  {/if}

  {#if result.scores.length > 0}
    <table class="likert">
      <thead>
        <tr>
          <th>{t("initial.criterion")}</th>
          <th class="score">{t("initial.score")}</th>
        </tr>
      </thead>
      <tbody>
        {#each result.scores as s, i (`${s.id}-${i}`)}
          {@const c = byCode.get(s.id)}
          <tr>
            <td title={c?.text ?? ""}>
              <strong>{s.id}</strong>
              <span class="muted">{c ? c.text : t("initial.unknownCriterion")}</span>
            </td>
            <td class="score">
              <span class="bar {level(s.score)}" style:--w="{Math.max(0, Math.min(7, s.score)) / 7}" aria-hidden="true"></span>
              <span class="value">{s.score}/7</span>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  {#if result.content && result.scores.length === 0}
    <pre class="content">{result.content}</pre>
  {/if}

  <p class="meta muted">
    {#if result.totalTokens !== null}{t("initial.tokens", { count: formatNumber(result.totalTokens) })}{/if}
    {#if result.cost !== null} · {formatCost(result.cost)}{/if}
    {#if result.durationMs !== null} · {(result.durationMs / 1000).toFixed(1)} s{/if}
  </p>

  <div class="more">
    {#if result.outputAi}
      <button class="btn link" onclick={() => (showRaw = !showRaw)}>
        {showRaw ? t("initial.hideRaw") : t("initial.showRaw")}
      </button>
    {/if}
    {#if result.inputAi}
      <button class="btn link" onclick={() => (showPrompt = !showPrompt)}>
        {showPrompt ? t("initial.hidePrompt") : t("initial.showPrompt")}
      </button>
    {/if}
  </div>
  {#if showRaw && result.content}
    <pre class="content">{result.content}</pre>
  {/if}
  {#if showRaw}
    <pre class="raw">{result.outputAi}</pre>
  {/if}
  {#if showPrompt}
    <pre class="raw">{result.inputAi}</pre>
  {/if}
</div>

<style>
  .ai {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    font-size: 0.88rem;
  }

  .likert {
    width: 100%;
    border-collapse: collapse;
  }

  .likert th {
    text-align: left;
    font-size: 0.78rem;
    color: var(--text-muted);
    font-weight: 600;
    padding: 0.15rem 0.3rem;
  }

  .likert td {
    padding: 0.2rem 0.3rem;
    border-top: 1px solid var(--surface-2);
    vertical-align: middle;
  }

  .likert td:first-child {
    max-width: 0;
    width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .likert .muted {
    margin-left: 0.3rem;
  }

  .score {
    width: 7.5rem;
    white-space: nowrap;
  }

  .bar {
    display: inline-block;
    width: 4rem;
    height: 0.5rem;
    border-radius: 999px;
    background: linear-gradient(
      to right,
      var(--c) calc(var(--w) * 100%),
      var(--surface-2) calc(var(--w) * 100%)
    );
    --c: var(--text-muted);
    vertical-align: middle;
  }

  .bar.strong {
    --c: var(--accent);
  }

  .bar.weak {
    --c: #c98a00;
  }

  .value {
    margin-left: 0.3rem;
    font-variant-numeric: tabular-nums;
  }

  pre {
    margin: 0;
    padding: 0.5rem;
    background: var(--surface-2);
    border-radius: var(--radius);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 16rem;
    overflow: auto;
    font-size: 0.8rem;
  }

  .meta {
    font-size: 0.8rem;
  }

  .more {
    display: flex;
    gap: 0.8rem;
  }

  .more .btn {
    padding-inline: 0;
  }
</style>
