<script lang="ts">
  import { ask, save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api } from "../lib/api";
  import { app, refreshProject, showError } from "../lib/app.svelte";
  import { errorText, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type { ChecklistRow, ChecklistStatus, FlowKey, FlowWarning, PrismaView } from "../lib/types";

  type Tab = "flow" | "checklist";

  const KEYS: FlowKey[] = [
    "registers",
    "duplicates",
    "automation",
    "other_removed",
    "screened",
    "screening_excluded",
    "sought",
    "not_retrieved",
    "assessed",
    "assessed_excluded",
    "included",
    "reports_included",
  ];
  const STATUSES: Exclude<ChecklistStatus, "">[] = ["reported", "not_applicable", "not_reported"];

  let tab = $state<Tab>("flow");
  let view = $state<PrismaView | null>(null);
  let adjusting = $state(false);
  /** With `bind:value`, the number field gives a number, or `null` when empty. */
  let form = $state<Record<FlowKey, number | null>>(
    Object.fromEntries(KEYS.map((k) => [k, null])) as Record<FlowKey, number | null>,
  );
  let reasonsText = $state("");
  let rows = $state<ChecklistRow[]>([]);
  let dirty = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let message = $state<string | null>(null);

  function fill(v: PrismaView) {
    view = v;
    form = Object.fromEntries(KEYS.map((k) => [k, v.adjustments.numbers[k] ?? null])) as Record<
      FlowKey,
      number | null
    >;
    reasonsText = v.adjustments.reasons_text;
  }

  $effect(() => {
    api
      .prismaView()
      .then((v) => {
        fill(v);
        rows = v.checklist;
      })
      .catch((err) => (error = errorText(err)));
  });

  const svgUrl = $derived(view ? `data:image/svg+xml;charset=utf-8,${encodeURIComponent(view.svg)}` : "");
  const hasAdjustments = $derived(
    !!view && (Object.keys(view.adjustments.numbers).length > 0 || view.adjustments.reasons_text !== ""),
  );
  const summary = $derived({
    reported: rows.filter((r) => r.status === "reported").length,
    notApplicable: rows.filter((r) => r.status === "not_applicable").length,
    notReported: rows.filter((r) => r.status === "not_reported").length,
    empty: rows.filter((r) => r.status === "").length,
  });

  function warningText(w: FlowWarning): string {
    return w.kind === "multipleReasons"
      ? t("prisma.warning.multipleReasons")
      : t(`prisma.warning.${w.kind}` as MessageKey, { count: w.count });
  }

  async function act(fn: () => Promise<void>) {
    busy = true;
    error = null;
    message = null;
    try {
      await fn();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  function saveFlow(event: SubmitEvent) {
    event.preventDefault();
    return act(async () => {
      const numbers: Partial<Record<FlowKey, number>> = {};
      for (const k of KEYS) {
        const v = form[k];
        if (typeof v === "number" && Number.isFinite(v)) numbers[k] = v;
      }
      fill(await api.savePrismaFlow({ numbers, reasons_text: reasonsText }));
      message = t("prisma.flowSaved");
    });
  }

  async function resetFlow() {
    if (!(await ask(t("prisma.resetConfirm"), { title: t("prisma.adjust"), kind: "warning" }))) return;
    return act(async () => {
      fill(await api.savePrismaFlow({ numbers: {}, reasons_text: "" }));
      message = t("prisma.flowReset");
    });
  }

  function exportSvg() {
    return act(async () => {
      const path = await save({
        title: t("prisma.downloadSvg"),
        defaultPath: await api.reportExportPath("flowSvg"),
        filters: [{ name: "SVG", extensions: ["svg"] }],
      });
      if (!path) return;
      await api.exportPrismaSvg(path);
      await revealItemInDir(path);
    });
  }

  /** The PNG is drawn from the on-screen SVG, at scale 2, as on the web. */
  function exportPng() {
    return act(async () => {
      if (!view) return;
      const path = await save({
        title: t("prisma.downloadPng"),
        defaultPath: await api.reportExportPath("flowPng"),
        filters: [{ name: "PNG", extensions: ["png"] }],
      });
      if (!path) return;
      const size = /width="(\d+)" height="(\d+)"/.exec(view.svg);
      const width = Number(size?.[1] ?? 1060);
      const height = Number(size?.[2] ?? 800);
      const img = new Image();
      await new Promise<void>((resolve, reject) => {
        img.onload = () => resolve();
        img.onerror = () => reject(new Error(t("prisma.pngFailed")));
        img.src = svgUrl;
      });
      const canvas = document.createElement("canvas");
      canvas.width = width * 2;
      canvas.height = height * 2;
      const ctx = canvas.getContext("2d");
      if (!ctx) throw new Error(t("prisma.pngFailed"));
      ctx.fillStyle = "#ffffff";
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
      const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
      if (!blob) throw new Error(t("prisma.pngFailed"));
      await api.writeExportFile(path, new Uint8Array(await blob.arrayBuffer()));
      await revealItemInDir(path);
    });
  }

  function saveChecklist() {
    return act(async () => {
      const items = Object.fromEntries(
        rows.map((r) => [r.id, { status: r.status, location: r.location, notes: r.notes }]),
      );
      const answered = await api.savePrismaChecklist(items);
      dirty = false;
      message = t("prisma.checklistSaved", { answered, total: rows.length });
      await refreshProject();
    });
  }

  function exportChecklist() {
    return act(async () => {
      if (dirty) await api.savePrismaChecklist(
        Object.fromEntries(rows.map((r) => [r.id, { status: r.status, location: r.location, notes: r.notes }])),
      );
      dirty = false;
      const path = await save({
        title: t("prisma.exportXlsx"),
        defaultPath: await api.reportExportPath("checklist"),
        filters: [{ name: "Excel", extensions: ["xlsx"] }],
      });
      if (!path) return;
      await api.exportPrismaChecklist(path);
      await revealItemInDir(path);
    });
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      message = t("prisma.copied");
    } catch (err) {
      showError(err);
    }
  }

  function sectionStart(i: number): boolean {
    return i === 0 || rows[i - 1]?.section !== rows[i]?.section;
  }
</script>

<div class="page fill">
  <div class="page-head">
    <div>
      <h1>{t("step.prisma")}</h1>
      <p class="lead">{t("prisma.lead")}</p>
    </div>
    <button class="btn" onclick={() => (app.step = "report")}>{t("step.report")}</button>
  </div>

  <div class="tabs" role="tablist">
    <button role="tab" aria-selected={tab === "flow"} class:active={tab === "flow"} onclick={() => (tab = "flow")}>
      {t("prisma.tab.flow")}
    </button>
    <button role="tab" aria-selected={tab === "checklist"} class:active={tab === "checklist"} onclick={() => (tab = "checklist")}>
      {t("prisma.tab.checklist")}
      <span class="tag">{summary.reported + summary.notApplicable}/{rows.length}</span>
    </button>
  </div>

  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if message}
    <p class="ok" role="status">{message} <button class="btn link" onclick={() => (message = null)}>{t("common.dismiss")}</button></p>
  {/if}

  {#if !view}
    {#if !error}<p class="muted">{t("common.loading")}</p>{/if}
  {:else if tab === "flow"}
    <div class="scroll">
      <div class="toolbar">
        <span class="muted small">{hasAdjustments ? t("prisma.computedAdjusted") : t("prisma.computed")}</span>
        <button class="btn" onclick={exportSvg} disabled={busy}>{t("prisma.downloadSvg")}</button>
        <button class="btn" onclick={exportPng} disabled={busy}>{t("prisma.downloadPng")}</button>
        <button class="btn" class:active={adjusting} onclick={() => (adjusting = !adjusting)} aria-expanded={adjusting}>
          {t("prisma.adjust")}
        </button>
      </div>

      {#each view.flow.warnings as w, i (i)}
        <p class="warning">{warningText(w)}</p>
      {/each}

      {#if adjusting}
        <form class="adjust" onsubmit={saveFlow}>
          <p class="hint">{t("prisma.adjustHint")}</p>
          <div class="grid">
            {#each KEYS as k (k)}
              <label class="field">
                <span>{t(`prisma.key.${k}` as MessageKey)}</span>
                <input
                  type="number"
                  min="0"
                  max="100000000"
                  step="1"
                  bind:value={form[k]}
                  placeholder={t("prisma.computedValue", { value: view.flow.computed[k] })}
                  class:adjusted={view.flow.adjusted.includes(k)}
                />
              </label>
            {/each}
          </div>
          <label class="field">
            <span>{t("prisma.reasonsText")}</span>
            <textarea rows="3" maxlength="5000" bind:value={reasonsText} placeholder={t("prisma.reasonsPlaceholder")}></textarea>
          </label>
          <div class="actions">
            <button type="submit" class="btn primary" disabled={busy}>{t("prisma.saveRedraw")}</button>
            <button type="button" class="btn" onclick={resetFlow} disabled={busy || !hasAdjustments}>{t("prisma.useComputed")}</button>
          </div>
        </form>
      {/if}

      <div class="diagram">
        <img src={svgUrl} alt={t("prisma.flowTitle")} />
      </div>
      <p class="hint">{t("prisma.flowNote")}</p>
    </div>
  {:else}
    <div class="toolbar">
      <span class="muted small">
        {t("prisma.summary", {
          reported: summary.reported,
          na: summary.notApplicable,
          notReported: summary.notReported,
          empty: summary.empty,
        })}
      </span>
      <button class="btn" onclick={exportChecklist} disabled={busy}>{t("prisma.exportXlsx")}</button>
      <button class="btn primary" onclick={saveChecklist} disabled={busy || !dirty}>{t("prisma.saveChecklist")}</button>
    </div>
    <p class="hint">{t("prisma.checklistHint")}</p>
    <div class="scroll table-wrap">
      <table class="checklist">
        <thead>
          <tr>
            <th class="topic">{t("prisma.col.topic")}</th>
            <th class="num">#</th>
            <th>{t("prisma.col.item")}</th>
            <th class="status">{t("prisma.col.status")}</th>
            <th class="loc">{t("prisma.col.location")}</th>
            <th class="loc">{t("prisma.col.notes")}</th>
          </tr>
        </thead>
        <tbody>
          {#each rows as row, i (row.id)}
            {#if sectionStart(i)}
              <tr class="section"><td colspan="6">{row.section}</td></tr>
            {/if}
            <tr>
              <td class="topic">{row.showTopic ? row.topic : ""}</td>
              <td class="num">{row.id}</td>
              <td class="text">
                {row.text}
                {#if row.suggestion}
                  {@const suggestion = row.suggestion}
                  <details>
                    <summary>{t("prisma.recorded")}</summary>
                    <pre>{suggestion}</pre>
                    <button class="btn link" onclick={() => copy(suggestion)}>{t("prisma.copy")}</button>
                  </details>
                {/if}
              </td>
              <td>
                <select bind:value={row.status} onchange={() => (dirty = true)} aria-label={t("prisma.col.status")}>
                  <option value="">—</option>
                  {#each STATUSES as s (s)}
                    <option value={s}>{t(`prisma.status.${s}` as MessageKey)}</option>
                  {/each}
                </select>
              </td>
              <td>
                <input
                  type="text"
                  maxlength="500"
                  bind:value={row.location}
                  oninput={() => (dirty = true)}
                  placeholder={t("prisma.locationPlaceholder")}
                  aria-label={t("prisma.col.location")}
                />
              </td>
              <td>
                <textarea rows="1" maxlength="5000" bind:value={row.notes} oninput={() => (dirty = true)} aria-label={t("prisma.col.notes")}></textarea>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
      <p class="hint">{t("prisma.checklistSource")}</p>
    </div>
  {/if}
</div>

<style>
  .fill {
    max-width: none;
    height: 100%;
    min-height: 460px;
  }

  .tabs {
    display: flex;
    gap: 0.2rem;
    border-bottom: 1px solid var(--border);
  }

  .tabs button {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    padding: 0.4rem 0.9rem;
    border: none;
    border-bottom: 2px solid transparent;
    background: none;
    cursor: pointer;
    margin-bottom: -1px;
    color: inherit;
  }

  .tabs button.active {
    border-bottom-color: var(--accent);
    color: var(--accent);
    font-weight: 600;
  }

  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
  }

  .toolbar {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
  }

  .toolbar > span {
    margin-right: auto;
  }

  .toolbar .btn.active {
    background: var(--accent-soft);
  }

  .small {
    font-size: 0.85rem;
  }

  .adjust {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    padding: 0.8rem 1rem;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 0.5rem 0.8rem;
  }

  .grid .field span {
    font-size: 0.85rem;
  }

  input.adjusted {
    border-color: var(--accent);
  }

  .diagram {
    background: #fff;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.5rem;
  }

  .diagram img {
    display: block;
    margin: 0 auto;
    max-width: 100%;
    height: auto;
  }

  .table-wrap {
    display: block;
  }

  .checklist {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.88rem;
    background: var(--surface);
  }

  .checklist th,
  .checklist td {
    border: 1px solid var(--border);
    padding: 0.35rem 0.45rem;
    vertical-align: top;
    text-align: left;
  }

  .checklist thead th {
    position: sticky;
    top: 0;
    background: var(--surface-2);
    z-index: 1;
  }

  .checklist .section td {
    background: var(--surface-2);
    font-weight: 600;
    letter-spacing: 0.03em;
  }

  .checklist .topic {
    width: 12%;
    font-weight: 500;
  }

  .checklist .num {
    width: 3rem;
    font-weight: 600;
  }

  .checklist .status {
    width: 10rem;
  }

  .checklist .loc {
    width: 16%;
  }

  .checklist .text {
    min-width: 260px;
  }

  details summary {
    cursor: pointer;
    color: var(--accent);
    margin-top: 0.3rem;
  }

  details pre {
    white-space: pre-wrap;
    font-size: 0.78rem;
    background: var(--bg);
    padding: 0.5rem;
    border-radius: 6px;
    margin: 0.35rem 0 0;
    max-height: 260px;
    overflow: auto;
  }

  .checklist textarea {
    resize: vertical;
  }
</style>
