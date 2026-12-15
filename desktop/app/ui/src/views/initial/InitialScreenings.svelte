<script lang="ts">
  import { ask, open, save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api } from "../../lib/api";
  import { refreshProject, showError } from "../../lib/app.svelte";
  import { errorText, t } from "../../i18n/index.svelte";
  import type { MessageKey } from "../../i18n/pt-BR";
  import { formatCost, formatNumber } from "../../lib/models";
  import type { Agreement, NumberedItem, ScreeningPhase, ScreeningSummary, TaskGroup } from "../../lib/types";
  import ScreeningDialog from "../../lib/ScreeningDialog.svelte";
  import ScreeningView from "./ScreeningView.svelte";

  interface Props {
    /** Initial or final selection (the final one has no sample). */
    phase?: ScreeningPhase;
    screenings: ScreeningSummary[];
    groups: TaskGroup[];
    calibrationEnabled: boolean;
    inclusion: NumberedItem[];
    exclusion: NumberedItem[];
    /** Goes up when the queue saves answers: the open screening reloads. */
    version: number;
    onchanged: () => void;
  }

  let { phase = "initial", screenings, groups, calibrationEnabled, inclusion, exclusion, version, onchanged }: Props =
    $props();

  /** Screening open on its own screen, or null (the list). */
  let opened = $state<string | null>(null);
  const openScreening = $derived(screenings.find((s) => s.uuid === opened) ?? null);

  let creating = $state(false);
  let sampleDrawn = $state(false);
  let message = $state<string | null>(null);
  let error = $state<string | null>(null);
  let editingDate = $state<string | null>(null);
  let dateValue = $state("");
  let first = $state("");
  let second = $state("");
  let agreement = $state<Agreement | null>(null);

  $effect(() => {
    if (!calibrationEnabled || phase !== "initial") return;
    api
      .calibrationState()
      .then((s) => (sampleDrawn = s.calibration !== null))
      .catch(showError);
  });

  function groupOf(uuid: string): TaskGroup | undefined {
    return groups.find((g) => g.groupUuid === uuid);
  }

  function running(uuid: string): boolean {
    const g = groupOf(uuid);
    return !!g && g.counts.pending + g.counts.running > 0;
  }

  function percent(s: ScreeningSummary): number {
    return s.progress.total === 0 ? 0 : Math.round((s.progress.answered / s.progress.total) * 100);
  }

  async function run(action: () => Promise<void>) {
    error = null;
    message = null;
    try {
      await action();
    } catch (err) {
      error = errorText(err);
    }
  }

  function process(s: ScreeningSummary, onlyPending: boolean) {
    return run(async () => {
      if (!onlyPending) {
        const sure = await ask(t("screening.confirmReprocess", { name: s.name }), {
          title: t("screening.processAll"),
          kind: "warning",
        });
        if (!sure) return;
      }
      const n = await api.processScreening(s.uuid, onlyPending);
      message = t("screening.queued", { count: n });
      onchanged();
    });
  }

  function cancel(s: ScreeningSummary) {
    return run(async () => {
      await api.cancelTaskGroup(s.uuid);
      onchanged();
    });
  }

  function remove(s: ScreeningSummary) {
    return run(async () => {
      const sure = await ask(t("screening.confirmDelete", { name: s.name }), {
        title: t("common.delete"),
        kind: "warning",
      });
      if (!sure) return;
      await api.deleteScreening(s.uuid);
      if (first === s.uuid) first = "";
      if (second === s.uuid) second = "";
      agreement = null;
      await refreshProject();
      onchanged();
    });
  }

  function startDate(s: ScreeningSummary) {
    editingDate = s.uuid;
    dateValue = s.date;
  }

  function saveDate(s: ScreeningSummary) {
    return run(async () => {
      await api.updateScreeningDate(s.uuid, dateValue);
      editingDate = null;
      onchanged();
    });
  }

  function exportXlsx(s: ScreeningSummary) {
    return run(async () => {
      const defaultPath = await api.screeningExportPath("screeningXlsx", s.uuid);
      const path = await save({
        title: t("screening.exportXlsx"),
        defaultPath,
        filters: [{ name: "Excel", extensions: ["xlsx"] }],
      });
      if (!path) return;
      const n = await api.exportScreeningXlsx(s.uuid, path);
      message = t("screening.exported", { count: n });
      await revealItemInDir(path);
    });
  }

  function exportFile(s: ScreeningSummary) {
    return run(async () => {
      const defaultPath = await api.screeningExportPath("screeningFile", s.uuid);
      const path = await save({
        title: t("screening.exportFile"),
        defaultPath,
        filters: [{ name: "IARA-SLR", extensions: ["json"] }],
      });
      if (!path) return;
      const n = await api.exportScreeningFile(s.uuid, path);
      message = t("screening.exported", { count: n });
      await revealItemInDir(path);
    });
  }

  function importFile() {
    return run(async () => {
      const path = await open({
        title: t("screening.importFile"),
        multiple: false,
        filters: [{ name: "IARA-SLR", extensions: ["json"] }],
      });
      if (typeof path !== "string") return;
      const r = await api.importScreeningFile(path);
      const parts = [
        t(r.updated ? "screening.importUpdated" : "screening.importCreated", { name: r.screening.name, count: r.matched }),
      ];
      if (r.unmatched.length) parts.push(t("screening.importUnmatched", { count: r.unmatched.length }));
      if (r.missingCriteria.length)
        parts.push(t("screening.importMissingCriteria", { codes: r.missingCriteria.join(", ") }));
      message = parts.join(" ");
      await refreshProject();
      onchanged();
    });
  }

  function compare() {
    return run(async () => {
      agreement = await api.compareScreenings(first, second);
    });
  }

  function kappaText(k: number | null): string {
    return k === null ? "—" : k.toFixed(3);
  }
</script>

{#if openScreening}
  <ScreeningView
    screening={openScreening}
    {inclusion}
    {exclusion}
    {version}
    onback={() => (opened = null)}
    {onchanged}
  />
{:else}
<div class="wrap">
  <div class="actions">
    <button class="btn primary" onclick={() => (creating = true)}>{t("screening.new")}</button>
    <button class="btn" onclick={importFile}>{t("screening.importFile")}</button>
  </div>

  {#if message}
    <p class="ok" role="status">{message} <button class="btn link" onclick={() => (message = null)}>{t("common.dismiss")}</button></p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if phase === "final"}
    <p class="hint">{t("final.screeningsHint")}</p>
  {/if}

  {#if screenings.length === 0}
    <p class="empty">{t("screening.empty")}</p>
  {:else}
    <ul class="items">
      {#each screenings as s (s.uuid)}
        {@const g = groupOf(s.uuid)}
        {@const busy = running(s.uuid)}
        <li class="item">
          <div class="body">
            <div class="head">
              <button class="btn link name" onclick={() => (opened = s.uuid)}>#{s.number} {s.name}</button>
              <span class="tag">{t(`screening.kind.${s.kind}` as MessageKey)}</span>
              {#if s.scope !== "all"}<span class="tag">{t(`screening.scope.${s.scope}` as MessageKey)}</span>{/if}
            </div>
            <p class="hint">
              {[s.modelName, s.templateName, s.temperature !== null ? `T${s.temperature}` : null, s.reasoningEffort, s.reviewerName]
                .filter(Boolean)
                .join(" · ")}
            </p>
            <div class="progress" aria-label={t("screening.progress")}>
              <span class="fill" style:width="{percent(s)}%"></span>
            </div>
            <p class="stats">
              {t("screening.answered", { count: s.progress.answered, total: s.progress.total })}
              · <span class="in">{t("duplicates.included", { count: s.progress.included })}</span>
              · <span class="out">{t("duplicates.excluded", { count: s.progress.excluded })}</span>
              {#if s.progress.unparsed > 0} · <span class="warn">{t("screening.unparsed", { count: s.progress.unparsed })}</span>{/if}
              {#if s.kind !== "human"}
                · {t("initial.tokens", { count: formatNumber(s.progress.tokens) })} · {formatCost(s.progress.cost)}
              {/if}
            </p>
            {#if g && s.kind !== "human"}
              <p class="hint">
                {t("screening.queue", { pending: g.counts.pending + g.counts.running, failed: g.counts.failed })}
                {#if g.lastError}<span class="error-inline" title={g.lastError}>— {g.lastError.slice(0, 120)}</span>{/if}
              </p>
            {/if}
            {#if editingDate === s.uuid}
              <div class="date-edit">
                <input type="date" bind:value={dateValue} aria-label={t("screening.date")} />
                <button class="btn" onclick={() => saveDate(s)}>{t("common.save")}</button>
                <button class="btn link" onclick={() => (editingDate = null)}>{t("common.cancel")}</button>
              </div>
            {:else}
              <p class="hint">{t("screening.date")}: {s.date}</p>
            {/if}
          </div>
          <div class="tools">
            <button class="btn link" onclick={() => (opened = s.uuid)}>{t("screening.open")}</button>
            {#if s.kind !== "human"}
              {#if busy}
                <button class="btn link" onclick={() => cancel(s)}>{t("screening.cancel")}</button>
              {:else}
                <button class="btn link" onclick={() => process(s, true)}>{t("screening.processPending")}</button>
                <button class="btn link" onclick={() => process(s, false)}>{t("screening.processAll")}</button>
              {/if}
            {/if}
            <button class="btn link" onclick={() => exportXlsx(s)}>{t("screening.exportXlsx")}</button>
            <button class="btn link" onclick={() => exportFile(s)}>{t("screening.exportFile")}</button>
            <button class="btn link" onclick={() => startDate(s)}>{t("screening.editDate")}</button>
            <button class="btn link danger" onclick={() => remove(s)}>{t("common.delete")}</button>
          </div>
        </li>
      {/each}
    </ul>

    {#if screenings.length >= 2}
      <section class="compare">
        <h2>{t("screening.compare")}</h2>
        <p class="hint">{t("screening.compareHint")}</p>
        <div class="row">
          <select bind:value={first} aria-label={t("screening.compareFirst")}>
            <option value="">{t("screening.choose")}</option>
            {#each screenings as s (s.uuid)}<option value={s.uuid}>#{s.number} {s.name}</option>{/each}
          </select>
          <select bind:value={second} aria-label={t("screening.compareSecond")}>
            <option value="">{t("screening.choose")}</option>
            {#each screenings as s (s.uuid)}<option value={s.uuid}>#{s.number} {s.name}</option>{/each}
          </select>
          <button class="btn" onclick={compare} disabled={!first || !second || first === second}>{t("screening.compareRun")}</button>
        </div>
        {#if agreement}
          <p class="kappa">
            <strong>κ = {kappaText(agreement.kappa)}</strong>
            <span class="muted">{t("screening.compared", { count: agreement.compared })}</span>
          </p>
          <table class="matrix">
            <thead>
              <tr><th></th><th>{t("screening.secondInclude")}</th><th>{t("screening.secondExclude")}</th></tr>
            </thead>
            <tbody>
              <tr><th>{t("screening.firstInclude")}</th><td>{agreement.counts.tp}</td><td>{agreement.counts.fn}</td></tr>
              <tr><th>{t("screening.firstExclude")}</th><td>{agreement.counts.fp}</td><td>{agreement.counts.tn}</td></tr>
            </tbody>
          </table>
          <p class="hint">{t("screening.divergent", { count: agreement.divergent.length })}</p>
        {/if}
      </section>
    {/if}
  {/if}
</div>

{/if}

{#if creating}
  <ScreeningDialog
    {phase}
    {sampleDrawn}
    onclose={() => (creating = false)}
    oncreated={(s) => {
      creating = false;
      message = t("screening.created", { name: s.name });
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
    text-align: left;
    white-space: normal;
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

  .in {
    color: var(--ok);
  }

  .out {
    color: var(--danger);
  }

  .warn {
    color: #9a6a00;
  }

  .error-inline {
    color: var(--danger);
  }

  .date-edit {
    display: flex;
    gap: 0.4rem;
    align-items: center;
  }

  .date-edit input {
    width: auto;
  }

  .compare {
    border-top: 1px solid var(--border);
    padding-top: 0.8rem;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .compare h2 {
    font-size: 1.05rem;
  }

  .row {
    display: flex;
    gap: 0.5rem;
    flex-wrap: wrap;
  }

  .row select {
    width: auto;
    max-width: 20rem;
  }

  .kappa {
    display: flex;
    gap: 0.8rem;
    align-items: baseline;
  }

  .matrix {
    border-collapse: collapse;
    width: auto;
    max-width: 28rem;
  }

  .matrix th,
  .matrix td {
    border: 1px solid var(--border);
    padding: 0.25rem 0.7rem;
    text-align: center;
    font-size: 0.9rem;
  }
</style>
