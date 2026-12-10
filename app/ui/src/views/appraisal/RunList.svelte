<script lang="ts">
  import { ask, save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api } from "../../lib/api";
  import { refreshProject } from "../../lib/app.svelte";
  import { errorText, t } from "../../i18n/index.svelte";
  import type { MessageKey } from "../../i18n/pt-BR";
  import { formatCost, formatNumber } from "../../lib/models";
  import type { RunPhase, RunSummary, TaskGroup } from "../../lib/types";
  import ScreeningDialog from "../../lib/ScreeningDialog.svelte";

  interface Props {
    phase: RunPhase;
    runs: RunSummary[];
    groups: TaskGroup[];
    /** Por que não dá para criar (sem campos ou questões), ou null. */
    blocked: string | null;
    onopen: (run: RunSummary) => void;
    onchanged: () => void;
  }

  let { phase, runs, groups, blocked, onopen, onchanged }: Props = $props();

  let creating = $state(false);
  let message = $state<string | null>(null);
  let error = $state<string | null>(null);

  function groupOf(uuid: string): TaskGroup | undefined {
    return groups.find((g) => g.groupUuid === uuid);
  }

  function running(uuid: string): boolean {
    const g = groupOf(uuid);
    return !!g && g.counts.pending + g.counts.running > 0;
  }

  function percent(r: RunSummary): number {
    return r.progress.total === 0 ? 0 : Math.round((r.progress.done / r.progress.total) * 100);
  }

  async function act(action: () => Promise<void>) {
    error = null;
    message = null;
    try {
      await action();
    } catch (err) {
      error = errorText(err);
    }
  }

  function process(r: RunSummary, onlyPending: boolean) {
    return act(async () => {
      if (!onlyPending) {
        const sure = await ask(t("run.confirmReprocess", { name: r.name }), {
          title: t("screening.processAll"),
          kind: "warning",
        });
        if (!sure) return;
      }
      const n = await api.processRun(r.uuid, onlyPending);
      message = t("screening.queued", { count: n });
      onchanged();
    });
  }

  function cancel(r: RunSummary) {
    return act(async () => {
      await api.cancelTaskGroup(r.uuid);
      onchanged();
    });
  }

  function remove(r: RunSummary) {
    return act(async () => {
      const sure = await ask(t("run.confirmDelete", { name: r.name }), {
        title: t("common.delete"),
        kind: "warning",
      });
      if (!sure) return;
      await api.deleteRun(r.uuid);
      await refreshProject();
      onchanged();
    });
  }

  function exportXlsx(r: RunSummary) {
    return act(async () => {
      const defaultPath = await api.runExportPath(r.uuid);
      const path = await save({
        title: t("screening.exportXlsx"),
        defaultPath,
        filters: [{ name: "Excel", extensions: ["xlsx"] }],
      });
      if (!path) return;
      const n = await api.exportRun(r.uuid, path);
      message = t("screening.exported", { count: n });
      await revealItemInDir(path);
    });
  }
</script>

<div class="wrap">
  <div class="actions">
    <button class="btn primary" onclick={() => (creating = true)} disabled={!!blocked} title={blocked ?? ""}>
      {phase === "extraction" ? t("run.newExtraction") : t("run.newQuality")}
    </button>
  </div>
  {#if blocked}<p class="warning">{blocked}</p>{/if}

  {#if message}
    <p class="ok" role="status">{message} <button class="btn link" onclick={() => (message = null)}>{t("common.dismiss")}</button></p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if runs.length === 0}
    <p class="empty">{phase === "extraction" ? t("run.emptyExtraction") : t("run.emptyQuality")}</p>
  {:else}
    <ul class="items">
      {#each runs as r (r.uuid)}
        {@const g = groupOf(r.uuid)}
        {@const busy = running(r.uuid)}
        <li class="item">
          <div class="body">
            <div class="head">
              <button class="btn link name" onclick={() => onopen(r)}>#{r.number} {r.name}</button>
              <span class="tag">{t(`screening.kind.${r.kind}` as MessageKey)}</span>
            </div>
            <p class="hint">
              {[r.modelName, r.templateName, r.temperature !== null ? `T${r.temperature}` : null, r.reviewerName, r.date]
                .filter(Boolean)
                .join(" · ")}
            </p>
            <div class="progress" aria-label={t("screening.progress")}>
              <span class="fill" style:width="{percent(r)}%"></span>
            </div>
            <p class="stats">
              {t("run.done", { count: r.progress.done, total: r.progress.total })}
              {#if r.kind !== "human"}
                · {t("initial.tokens", { count: formatNumber(r.progress.tokens) })} · {formatCost(r.progress.cost)}
              {/if}
            </p>
            {#if g && r.kind !== "human"}
              <p class="hint">
                {t("screening.queue", { pending: g.counts.pending + g.counts.running, failed: g.counts.failed })}
                {#if g.lastError}<span class="error-inline" title={g.lastError}>— {g.lastError.slice(0, 120)}</span>{/if}
              </p>
            {/if}
          </div>
          <div class="tools">
            <button class="btn link" onclick={() => onopen(r)}>{t("run.open")}</button>
            {#if r.kind !== "human"}
              {#if busy}
                <button class="btn link" onclick={() => cancel(r)}>{t("screening.cancel")}</button>
              {:else}
                <button class="btn link" onclick={() => process(r, true)}>{t("screening.processPending")}</button>
                <button class="btn link" onclick={() => process(r, false)}>{t("screening.processAll")}</button>
              {/if}
            {/if}
            <button class="btn link" onclick={() => exportXlsx(r)}>{t("screening.exportXlsx")}</button>
            <button class="btn link danger" onclick={() => remove(r)}>{t("common.delete")}</button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</div>

{#if creating}
  <ScreeningDialog
    {phase}
    sampleDrawn={false}
    onclose={() => (creating = false)}
    oncreated={(r) => {
      creating = false;
      message = t("screening.created", { name: r.name });
      void refreshProject();
      onchanged();
    }}
  />
{/if}

<style>
  .wrap {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 0.8rem;
  }

  .items {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }

  .item {
    display: flex;
    gap: 1rem;
    justify-content: space-between;
    padding: 0.7rem 0.9rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .body {
    white-space: normal;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
  }

  .head {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
  }

  .name {
    font-weight: 700;
    padding: 0;
    color: inherit;
  }

  .tools {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 0.1rem;
    flex: none;
  }

  .tools .btn {
    padding-block: 0.1rem;
  }

  .progress {
    height: 0.4rem;
    border-radius: 999px;
    background: var(--surface-2);
    overflow: hidden;
    max-width: 28rem;
  }

  .progress .fill {
    display: block;
    height: 100%;
    background: var(--accent);
  }

  .stats {
    font-size: 0.9rem;
  }

  .error-inline {
    color: var(--danger);
  }
</style>
