<script lang="ts">
  import { save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api } from "../lib/api";
  import { app, refreshProject, showError } from "../lib/app.svelte";
  import { errorText, language, t } from "../i18n/index.svelte";
  import { REPORT_CSS } from "../lib/reportStyle";
  import type { NumberedItem, ProjectReport } from "../lib/types";
  import ReportDocument from "./report/ReportDocument.svelte";

  type Tab = "answers" | "document";

  let tab = $state<Tab>("answers");
  let report = $state<ProjectReport | null>(null);
  let prismaSvg = $state<string | null>(null);
  let answers = $state<Record<string, string>>({});
  let savingFor = $state<string | null>(null);
  let savedFor = $state<string | null>(null);
  let error = $state<string | null>(null);
  let message = $state<string | null>(null);
  let docHost = $state<HTMLDivElement | null>(null);

  async function load() {
    try {
      const [r, prisma] = await Promise.all([api.projectReport(), api.prismaView()]);
      report = r;
      prismaSvg = prisma.svg;
      answers = Object.fromEntries(r.researchQuestions.map((q) => [q.uuid, q.answer ?? ""]));
    } catch (err) {
      error = errorText(err);
    }
  }

  $effect(() => {
    void load();
  });

  // The document style applies on screen, in print, and in the exported HTML.
  $effect(() => {
    const style = document.createElement("style");
    style.dataset.report = "";
    style.textContent = REPORT_CSS;
    document.head.append(style);
    return () => style.remove();
  });

  async function saveAnswer(q: NumberedItem) {
    savingFor = q.uuid;
    savedFor = null;
    error = null;
    try {
      const list = await api.saveNumbered("researchQuestion", q.uuid, {
        customId: q.customId,
        text: q.text,
        answer: answers[q.uuid] ?? "",
      });
      if (report) report.researchQuestions = list;
      savedFor = q.uuid;
      await refreshProject();
    } catch (err) {
      error = errorText(err);
    } finally {
      savingFor = null;
    }
  }

  function changed(q: NumberedItem): boolean {
    return (answers[q.uuid] ?? "") !== (q.answer ?? "");
  }

  function docElement(): HTMLElement | null {
    return docHost?.querySelector(".report-doc") ?? null;
  }

  /** Prints only the document: a copy goes outside the app and the rest is hidden in print. */
  function print() {
    const doc = docElement();
    if (!doc) return;
    const root = document.createElement("div");
    root.id = "print-root";
    root.append(doc.cloneNode(true));
    document.body.append(root);
    document.documentElement.classList.add("printing");
    const done = () => {
      root.remove();
      document.documentElement.classList.remove("printing");
      window.removeEventListener("afterprint", done);
    };
    window.addEventListener("afterprint", done);
    window.print();
  }

  function escapeHtml(s: string): string {
    return s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
  }

  async function saveHtml() {
    const doc = docElement();
    if (!doc || !report) return;
    error = null;
    message = null;
    try {
      const defaultPath = await api.reportExportPath("report");
      const path = await save({
        title: t("report.saveHtml"),
        defaultPath,
        filters: [{ name: "HTML", extensions: ["html"] }],
      });
      if (!path) return;
      const html =
        `<!DOCTYPE html>\n<html lang="${language()}"><head><meta charset="utf-8">` +
        `<meta name="viewport" content="width=device-width, initial-scale=1">` +
        `<title>${escapeHtml(report.info.name)}</title><style>${REPORT_CSS}</style></head>` +
        `<body>${doc.outerHTML}</body></html>\n`;
      await api.writeExportFile(path, new TextEncoder().encode(html));
      message = t("report.htmlSaved");
      await revealItemInDir(path);
    } catch (err) {
      showError(err);
    }
  }
</script>

<div class="page fill">
  <div class="page-head">
    <div>
      <h1>{t("step.report")}</h1>
      <p class="lead">{t("report.lead")}</p>
    </div>
    <div class="actions">
      <button class="btn" onclick={() => (app.step = "prisma")}>{t("step.prisma")}</button>
      {#if tab === "document"}
        <button class="btn" onclick={saveHtml} disabled={!report}>{t("report.saveHtml")}</button>
        <button class="btn primary" onclick={print} disabled={!report}>{t("report.print")}</button>
      {/if}
    </div>
  </div>

  <div class="tabs" role="tablist">
    <button role="tab" aria-selected={tab === "answers"} class:active={tab === "answers"} onclick={() => (tab = "answers")}>
      {t("report.tab.answers")}
    </button>
    <button role="tab" aria-selected={tab === "document"} class:active={tab === "document"} onclick={() => (tab = "document")}>
      {t("report.tab.document")}
    </button>
  </div>

  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if message}
    <p class="ok" role="status">{message} <button class="btn link" onclick={() => (message = null)}>{t("common.dismiss")}</button></p>
  {/if}

  {#if !report}
    {#if !error}<p class="muted">{t("common.loading")}</p>{/if}
  {:else if tab === "answers"}
    <div class="scroll">
      <p class="hint">{t("report.answersHint")}</p>
      {#if report.researchQuestions.length === 0}
        <p class="empty">{t("report.noQuestions")}</p>
      {/if}
      <ul class="answers">
        {#each report.researchQuestions as q (q.uuid)}
          <li>
            <label for="answer-{q.uuid}"><span class="code">{q.customId}</span> {q.text}</label>
            <textarea id="answer-{q.uuid}" rows="4" bind:value={answers[q.uuid]} placeholder={t("report.answerPlaceholder")}></textarea>
            <div class="row">
              <button class="btn primary" onclick={() => saveAnswer(q)} disabled={savingFor === q.uuid || !changed(q)}>
                {savingFor === q.uuid ? t("common.saving") : t("common.save")}
              </button>
              {#if savedFor === q.uuid && !changed(q)}<span class="ok-text">{t("common.saved")}</span>{/if}
              {#if changed(q)}<span class="muted small">{t("run.unsaved")}</span>{/if}
            </div>
          </li>
        {/each}
      </ul>
    </div>
  {:else}
    <div class="scroll paper" bind:this={docHost}>
      <ReportDocument {report} {prismaSvg} />
    </div>
  {/if}
</div>

<style>
  .fill {
    max-width: none;
    height: 100%;
    min-height: 460px;
  }

  .actions {
    flex: none;
    display: flex;
    gap: 0.5rem;
  }

  .tabs {
    display: flex;
    gap: 0.2rem;
    border-bottom: 1px solid var(--border);
  }

  .tabs button {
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
  }

  .paper {
    background: #fff;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .answers {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 0.9rem;
    max-width: 60rem;
  }

  .answers li {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 0.7rem 0.8rem;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  .code {
    font-weight: 700;
    color: var(--accent);
    margin-right: 0.3rem;
  }

  .row {
    display: flex;
    gap: 0.6rem;
    align-items: center;
  }

  .ok-text {
    color: var(--ok);
    font-size: 0.85rem;
  }

  .small {
    font-size: 0.8rem;
  }
</style>
