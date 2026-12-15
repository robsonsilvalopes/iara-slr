<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { api, isCommandError } from "../../lib/api";
  import { refreshProject, showError } from "../../lib/app.svelte";
  import { errorText, formatDate, t } from "../../i18n/index.svelte";
  import type { MessageKey } from "../../i18n/pt-BR";
  import { formatCost } from "../../lib/models";
  import type {
    CalibrationSettings,
    CalibrationState,
    CalibrationStep,
    ConfigView,
    Interval,
    ScreeningSummary,
    SealReason,
    TaskGroup,
  } from "../../lib/types";
  import ScreeningDialog from "../../lib/ScreeningDialog.svelte";

  interface Props {
    screenings: ScreeningSummary[];
    groups: TaskGroup[];
    version: number;
    onchanged: () => void;
  }

  let { screenings, groups, version, onchanged }: Props = $props();

  const STEPS: CalibrationStep[] = ["draw", "humans", "ai", "evaluate", "apply", "consolidate"];

  let calState = $state<CalibrationState | null>(null);
  let settings = $state<CalibrationSettings | null>(null);
  let drawPercent = $state("20");
  let seed = $state("");
  let enlargePercent = $state("");
  let runs = $state(1);
  let creating = $state(false);
  let busy = $state(false);
  let message = $state<string | null>(null);
  let error = $state<string | null>(null);

  const cal = $derived(calState?.calibration ?? null);
  const stepIndex = $derived(calState ? (calState.step === "done" ? STEPS.length : STEPS.indexOf(calState.step)) : 0);
  const restRunning = $derived(
    (cal?.restScreenings ?? []).some((r) => {
      const g = groups.find((x) => x.groupUuid === r.uuid);
      return !!g && g.counts.pending + g.counts.running > 0;
    }),
  );
  const restDone = $derived(
    (cal?.restScreenings ?? []).filter((r) => r.current).every((r) => r.processed >= r.total),
  );

  function load(next: CalibrationState) {
    calState = next;
    settings = { ...next.settings };
    if (!enlargePercent && next.calibration)
      enlargePercent = String(Math.round(Math.min(1, next.calibration.fraction + 0.1) * 100));
  }

  $effect(() => {
    void version;
    api.calibrationState().then(load).catch(showError);
  });

  // On opening, the fraction of the draw comes from the project settings.
  let seeded = false;
  $effect(() => {
    if (calState && !seeded) {
      seeded = true;
      drawPercent = String(Math.round(calState.settings.fraction * 100));
    }
  });

  async function run(action: () => Promise<void>) {
    busy = true;
    error = null;
    message = null;
    try {
      await action();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  function percentValue(text: string): number {
    return Number(text.trim().replace(",", ".")) / 100;
  }

  const saveSettings = () =>
    run(async () => {
      if (!settings) return;
      load(await api.saveCalibrationSettings(settings));
      message = t("calibration.settingsSaved");
    });

  const draw = () =>
    run(async () => {
      const s = seed.trim() === "" ? null : Math.trunc(Number(seed));
      load(await api.drawCalibration(percentValue(drawPercent), s));
      await refreshProject();
      onchanged();
    });

  const enlarge = () =>
    run(async () => {
      const r = await api.enlargeCalibration(percentValue(enlargePercent));
      load(r.state);
      message = t("calibration.enlarged", { count: r.added });
      await refreshProject();
      onchanged();
    });

  const removeSample = () =>
    run(async () => {
      const sure = await ask(t("calibration.confirmDelete"), { title: t("calibration.deleteSample"), kind: "warning" });
      if (!sure) return;
      load(await api.deleteCalibration());
      enlargePercent = "";
      await refreshProject();
      onchanged();
    });

  const apply = (config: ConfigView) =>
    run(async () => {
      const sure = await ask(t("calibration.confirmApply", { name: config.screening.name, count: cal?.restSize ?? 0, runs }), {
        title: t("calibration.apply"),
        kind: "info",
      });
      if (!sure) return;
      try {
        load(await api.applyCalibration(config.screening.uuid, false, runs));
      } catch (err) {
        if (!isCommandError(err) || err.code !== "borderlineNeedsConfirmation") throw err;
        const borderline = await ask(t("calibration.confirmBorderline"), { title: t("calibration.apply"), kind: "warning" });
        if (!borderline) return;
        load(await api.applyCalibration(config.screening.uuid, true, runs));
      }
      onchanged();
    });

  const consolidate = () =>
    run(async () => {
      const sure = await ask(t("calibration.confirmConsolidate"), { title: t("calibration.consolidate"), kind: "info" });
      if (!sure) return;
      load(await api.consolidateCalibration());
      await refreshProject();
      onchanged();
    });

  function pct(v: number | null | undefined): string {
    return v === null || v === undefined ? "—" : `${(v * 100).toFixed(1)}%`;
  }

  function num(v: number | null | undefined): string {
    return v === null || v === undefined ? "—" : v.toFixed(3);
  }

  function ci(i: Interval | undefined, format: (v: number | null) => string): string {
    if (!i || i.low === null || i.high === null) return "";
    return `[${format(i.low)}; ${format(i.high)}]`;
  }

  function reasonText(r: SealReason): string {
    if (r.kind === "insufficient")
      return t("calibration.reason.insufficient", { included: r.included, min: r.min });
    const metric = t(`calibration.metric.${r.metric}` as MessageKey);
    switch (r.kind) {
      case "below":
        return t("calibration.reason.below", { metric, value: num(r.value), threshold: num(r.threshold) });
      case "ciBelow":
        return t("calibration.reason.ciBelow", { metric, low: num(r.low), threshold: num(r.threshold) });
      case "nearThreshold":
        return t("calibration.reason.near", { metric, value: num(r.value), threshold: num(r.threshold) });
    }
  }

  function summaryNumber(key: string): number {
    const v = cal?.consolidation?.[key];
    return typeof v === "number" ? v : 0;
  }

  const reviewReasons = $derived.by(() => {
    const v = cal?.consolidation?.["review_reasons"];
    return v && typeof v === "object" ? Object.entries(v as Record<string, number>).filter(([, n]) => n > 0) : [];
  });

  function screeningOf(uuid: string): ScreeningSummary | undefined {
    return screenings.find((s) => s.uuid === uuid);
  }
</script>

<div class="wrap">
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if message}
    <p class="ok" role="status">{message} <button class="btn link" onclick={() => (message = null)}>{t("common.dismiss")}</button></p>
  {/if}

  {#if calState}
    <ol class="steps" aria-label={t("initial.tab.calibration")}>
      {#each STEPS as s, i (s)}
        <li class:done={i < stepIndex} class:current={i === stepIndex}>
          <span class="n">{i < stepIndex ? "✓" : i + 1}</span>
          {t(`calibration.step.${s}` as MessageKey)}
        </li>
      {/each}
    </ol>
    <p class="hint">{t(`calibration.stepHint.${calState.step}` as MessageKey)}</p>

    {#if !cal}
      <section class="card">
        <h2>{t("calibration.draw")}</h2>
        <p>{t("calibration.eligible", { count: calState.eligible })}</p>
        <div class="row">
          <label class="field small">
            <span>{t("calibration.fraction")}</span>
            <input bind:value={drawPercent} inputmode="decimal" />
          </label>
          <label class="field small">
            <span>{t("calibration.seed")}</span>
            <input bind:value={seed} inputmode="numeric" placeholder={t("calibration.seedRandom")} />
          </label>
          <button class="btn primary" onclick={draw} disabled={busy || calState.eligible === 0}>{t("calibration.drawRun")}</button>
        </div>
        <p class="hint">{t("calibration.drawHint")}</p>
      </section>
    {:else}
      <section class="card">
        <h2>{t("calibration.sample")}</h2>
        <p>
          {t("calibration.sampleInfo", {
            size: cal.sampleSize,
            rest: cal.restSize,
            fraction: pct(cal.fraction),
            seed: cal.seed,
          })}
        </p>
        <p class="hint">{t("calibration.drawnBy", { date: formatDate(cal.createdAt), name: cal.createdBy ?? "—" })}</p>
        {#if !cal.approval}
          <div class="row">
            <label class="field small">
              <span>{t("calibration.newFraction")}</span>
              <input bind:value={enlargePercent} inputmode="decimal" />
            </label>
            <button class="btn" onclick={enlarge} disabled={busy}>{t("calibration.enlarge")}</button>
            {#if !cal.hasScreenings}
              <button class="btn danger" onclick={removeSample} disabled={busy}>{t("calibration.deleteSample")}</button>
            {/if}
          </div>
        {/if}
      </section>

      <section class="card">
        <h2>{t("calibration.reference")}</h2>
        <p>
          {t("calibration.referenceInfo", {
            decided: cal.reference.decided,
            size: cal.sampleSize,
            included: cal.reference.included,
            excluded: cal.reference.excluded,
          })}
        </p>
        {#if cal.reference.included < cal.reference.minIncluded}
          <p class="warning">{t("calibration.fewIncluded", { min: cal.reference.minIncluded })}</p>
        {/if}
        <h3>{t("calibration.humans")}</h3>
        {#if cal.humans.screenings.length === 0}
          <p class="hint">{t("calibration.noHumans")}</p>
        {:else}
          <ul class="plain">
            {#each cal.humans.screenings as h (h.uuid)}
              <li>{h.name}{h.reviewer ? ` (${h.reviewer})` : ""}: {t("calibration.decided", { count: h.decided, total: cal.sampleSize })}</li>
            {/each}
          </ul>
          {#if cal.humans.screenings.length >= 2}
            <p>
              <strong>κ = {num(cal.humans.kappa)}</strong>
              <span class="muted">{t("calibration.humanAgreement", { compared: cal.humans.compared, divergent: cal.humans.divergent })}</span>
            </p>
          {/if}
        {/if}
        <p class="hint">{t("calibration.humansHint")}</p>
        {#if !cal.approval}
          <button class="btn" onclick={() => (creating = true)}>{t("calibration.newScreening")}</button>
        {/if}
      </section>

      <section class="card">
        <h2>{t("calibration.configs")}</h2>
        {#if cal.configs.length === 0}
          <p class="hint">{t("calibration.noConfigs")}</p>
        {:else}
          <div class="table-wrap">
            <table class="configs">
              <thead>
                <tr>
                  <th>{t("calibration.config")}</th>
                  <th>{t("calibration.processed")}</th>
                  <th>{t("calibration.metric.recall")}</th>
                  <th>{t("calibration.metric.precision")}</th>
                  <th>{t("calibration.metric.kappa")}</th>
                  <th>{t("calibration.metric.accuracy")}</th>
                  <th>{t("calibration.cost")}</th>
                  <th>{t("calibration.seal")}</th>
                  <th></th>
                </tr>
              </thead>
              <tbody>
                {#each cal.configs as c (c.screening.uuid)}
                  {@const e = c.evaluation}
                  {@const isSuggested = cal.suggested === c.screening.uuid}
                  {@const isApproved = cal.approvedScreeningUuid === c.screening.uuid}
                  <tr class:suggested={isSuggested} class:approved={isApproved}>
                    <td>
                      <strong>#{c.screening.number} {c.screening.name}</strong>
                      {#if isSuggested && !cal.approval}<span class="tag star">{t("calibration.suggested")}</span>{/if}
                      {#if isApproved}<span class="tag star">{t("calibration.approved")}</span>{/if}
                      <div class="hint">
                        {[c.screening.modelName, c.screening.templateName, c.screening.temperature !== null ? `T${c.screening.temperature}` : null, c.screening.reasoningEffort]
                          .filter(Boolean)
                          .join(" · ")}
                      </div>
                    </td>
                    <td>
                      {e.processed}/{e.total}
                      {#if e.unparsed > 0}<div class="hint warn">{t("screening.unparsed", { count: e.unparsed })}</div>{/if}
                    </td>
                    <td>{pct(e.metrics?.recall)}<div class="hint">{ci(e.ci?.recall, pct)}</div></td>
                    <td>{pct(e.metrics?.precision)}<div class="hint">{ci(e.ci?.precision, pct)}</div></td>
                    <td>{num(e.metrics?.kappa)}<div class="hint">{ci(e.ci?.kappa, num)}</div></td>
                    <td>{pct(e.metrics?.accuracy)}</td>
                    <td>{formatCost(c.cost)}</td>
                    <td>
                      <span class="seal {e.seal}">{t(`calibration.seal.${e.seal}` as MessageKey)}</span>
                      {#each e.reasons as r, i (i)}
                        <div class="hint">{reasonText(r)}</div>
                      {/each}
                    </td>
                    <td>
                      {#if !cal.approval && (e.seal === "approved" || e.seal === "borderline")}
                        <button class="btn primary" onclick={() => apply(c)} disabled={busy}>{t("calibration.apply")}</button>
                      {/if}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        {/if}
        {#if !cal.approval}
          <div class="row">
            <button class="btn" onclick={() => (creating = true)}>{t("calibration.newConfig")}</button>
            <label class="field small">
              <span>{t("calibration.runs")}</span>
              <select bind:value={runs}>
                <option value={1}>1</option>
                <option value={2}>2</option>
                <option value={3}>3</option>
              </select>
            </label>
          </div>
          <p class="hint">{t("calibration.runsHint")}</p>
          <p class="hint">
            {t("calibration.thresholdsNow", {
              recall: pct(calState.settings.recall),
              kappa: num(calState.settings.kappa),
              min: calState.settings.min_included,
            })}
          </p>
        {/if}
      </section>

      {#if cal.approval}
        <section class="card">
          <h2>{t("calibration.restTitle")}</h2>
          <p class="hint">
            {t("calibration.approvedBy", { name: cal.approvedBy ?? "—", date: cal.approvedAt ? formatDate(cal.approvedAt) : "—" })}
          </p>
          <ul class="plain">
            {#each cal.restScreenings.filter((r) => r.current) as r (r.uuid)}
              {@const s = screeningOf(r.uuid)}
              <li>
                {r.name}: {t("calibration.decided", { count: r.processed, total: r.total })}
                {#if s && s.progress.unparsed > 0} · <span class="warn">{t("screening.unparsed", { count: s.progress.unparsed })}</span>{/if}
              </li>
            {/each}
          </ul>
          {#if restRunning}
            <p class="hint">{t("calibration.restRunning")}</p>
          {/if}
          {#if !cal.consolidation}
            <button class="btn primary" onclick={consolidate} disabled={busy || restRunning}>{t("calibration.consolidate")}</button>
            {#if !restDone}<p class="hint">{t("calibration.restIncomplete")}</p>{/if}
          {/if}
        </section>
      {/if}

      {#if cal.consolidation}
        <section class="card">
          <h2>{t("calibration.consolidation")}</h2>
          <p class="hint">
            {t("calibration.consolidatedBy", { name: cal.consolidatedBy ?? "—", date: cal.consolidatedAt ? formatDate(cal.consolidatedAt) : "—" })}
          </p>
          <ul class="plain">
            <li class="in">{t("duplicates.included", { count: summaryNumber("included") })}</li>
            <li class="out">{t("duplicates.excluded", { count: summaryNumber("excluded") })}</li>
            <li class="warn">{t("calibration.toReview", { count: summaryNumber("review") })}</li>
            {#each reviewReasons as [key, n] (key)}
              <li class="sub">{t(`calibration.reviewReason.${key}` as MessageKey)}: {n}</li>
            {/each}
            <li>{t("calibration.keptHuman", { count: summaryNumber("kept_human") })}</li>
          </ul>
          {#if calState.pendingReview > 0}
            <p class="warning">{t("calibration.pendingReview", { count: calState.pendingReview })}</p>
          {/if}
        </section>
      {/if}
    {/if}

    {#if settings}
      <details class="card">
        <summary>{t("calibration.settings")}</summary>
        <div class="grid">
          <label class="field">
            <span>{t("calibration.minRecall")}</span>
            <input type="number" min="0" max="1" step="0.01" bind:value={settings.recall} />
          </label>
          <label class="field">
            <span>{t("calibration.minKappa")}</span>
            <input type="number" min="-1" max="1" step="0.01" bind:value={settings.kappa} />
          </label>
          <label class="field">
            <span>{t("calibration.minIncluded")}</span>
            <input type="number" min="1" step="1" bind:value={settings.min_included} />
          </label>
          <label class="field">
            <span>{t("calibration.margin")}</span>
            <input type="number" min="0" max="0.5" step="0.01" bind:value={settings.margin} />
          </label>
          <label class="field">
            <span>{t("calibration.defaultFraction")}</span>
            <input type="number" min="0.01" max="1" step="0.01" bind:value={settings.fraction} />
          </label>
          <label class="check">
            <input type="checkbox" bind:checked={settings.require_ci} />
            <span>{t("calibration.requireCi")}</span>
          </label>
        </div>
        <p class="hint">{t("calibration.reference.paper")}</p>
        <button class="btn" onclick={saveSettings} disabled={busy}>{t("common.save")}</button>
      </details>
    {/if}
  {/if}
</div>

{#if creating}
  <ScreeningDialog
    sampleDrawn={true}
    initialScope="sample"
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
    padding-bottom: 1rem;
  }

  .steps {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    gap: 0.4rem;
    flex-wrap: wrap;
  }

  .steps li {
    display: flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.25rem 0.7rem 0.25rem 0.3rem;
    border-radius: 999px;
    background: var(--surface-2);
    color: var(--text-muted);
    font-size: 0.88rem;
  }

  .steps .n {
    display: inline-grid;
    place-items: center;
    width: 1.4rem;
    height: 1.4rem;
    border-radius: 50%;
    background: var(--surface);
    font-weight: 700;
    font-size: 0.78rem;
  }

  .steps li.done {
    color: var(--ok);
  }

  .steps li.current {
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }

  .card {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    padding: 0.8rem 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .card > .btn {
    align-self: flex-start;
  }

  .card h2 {
    font-size: 1.05rem;
  }

  .card h3 {
    font-size: 0.95rem;
  }

  details.card summary {
    cursor: pointer;
    font-weight: 600;
  }

  .row {
    display: flex;
    gap: 0.6rem;
    align-items: flex-end;
    flex-wrap: wrap;
  }

  .field.small {
    max-width: 11rem;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(12rem, 1fr));
    gap: 0.6rem;
    align-items: end;
  }

  .check {
    display: flex;
    gap: 0.4rem;
    align-items: center;
  }

  .plain {
    margin: 0;
    padding-left: 1.2rem;
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
  }

  .plain .sub {
    margin-left: 1rem;
    font-size: 0.9rem;
  }

  .table-wrap {
    overflow-x: auto;
  }

  .configs {
    border-collapse: collapse;
    width: 100%;
    font-size: 0.88rem;
  }

  .configs th {
    text-align: left;
    font-size: 0.8rem;
    color: var(--text-muted);
    padding: 0.3rem 0.4rem;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }

  .configs td {
    padding: 0.4rem;
    border-bottom: 1px solid var(--surface-2);
    vertical-align: top;
  }

  .configs tr.suggested td {
    background: color-mix(in srgb, var(--accent) 6%, transparent);
  }

  .configs tr.approved td {
    background: color-mix(in srgb, var(--ok) 8%, transparent);
  }

  .tag.star {
    margin-left: 0.3rem;
    background: var(--accent-soft);
    color: var(--accent);
  }

  .seal {
    display: inline-block;
    padding: 0.05rem 0.5rem;
    border-radius: 999px;
    font-size: 0.78rem;
    font-weight: 600;
    background: var(--surface-2);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .seal.approved {
    background: color-mix(in srgb, var(--ok) 18%, transparent);
    color: var(--ok);
  }

  .seal.borderline {
    background: color-mix(in srgb, #f2b134 22%, transparent);
    color: #9a6a00;
  }

  .seal.rejected {
    background: var(--danger-soft);
    color: var(--danger);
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
</style>
