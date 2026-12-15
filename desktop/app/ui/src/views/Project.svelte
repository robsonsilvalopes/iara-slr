<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api } from "../lib/api";
  import { app, closeProject, showError } from "../lib/app.svelte";
  import { t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type {
    NumberedKind,
    ProjectView,
    StepGroup,
    StepStatus,
    SyncStatus,
  } from "../lib/types";
  import ExchangeDialog from "../lib/ExchangeDialog.svelte";
  import Appraisal from "./Appraisal.svelte";
  import Duplicates from "./Duplicates.svelte";
  import FinalSelection from "./FinalSelection.svelte";
  import InitialSelection from "./InitialSelection.svelte";
  import NumberedList from "./NumberedList.svelte";
  import Prisma from "./Prisma.svelte";
  import ProjectInfoForm from "./ProjectInfoForm.svelte";
  import PromptTemplates from "./PromptTemplates.svelte";
  import QuestionFramework from "./QuestionFramework.svelte";
  import Report from "./Report.svelte";
  import SearchStrings from "./SearchStrings.svelte";
  import Studies from "./Studies.svelte";
  import Sync from "./Sync.svelte";

  let { project }: { project: ProjectView } = $props();

  /** Phase of the plan that already has a screen; the following steps appear disabled. */
  const CURRENT_PHASE = 8;
  const groups: StepGroup[] = ["planning", "conducting", "reporting"];
  const numbered: Partial<Record<string, NumberedKind>> = {
    researchQuestions: "researchQuestion",
    inclusionCriteria: "inclusionCriterion",
    exclusionCriteria: "exclusionCriterion",
  };

  let exchange = $state(false);
  let sync = $state<SyncStatus | null>(null);
  let syncing = $state(false);
  let unlisten: UnlistenFn[] = [];

  async function loadSync() {
    try {
      sync = await api.syncStatus();
      syncing = sync.running;
    } catch {
      sync = null;
    }
  }

  onMount(async () => {
    unlisten.push(
      await listen("sync-progress", () => (syncing = true)),
      await listen("sync-changed", () => void loadSync()),
    );
  });

  onDestroy(() => unlisten.forEach((u) => u()));

  // Reloads the state when the project changes (edits change the number of pending items).
  $effect(() => {
    void project.pendingChanges;
    void project.info.uuid;
    void loadSync();
  });

  type Indicator = "notLinked" | "syncing" | "conflict" | "error" | "paused" | "pending" | "synced";
  const indicator = $derived.by((): Indicator => {
    const link = sync?.state.link;
    if (!sync || !link) return "notLinked";
    if (syncing) return "syncing";
    if (sync.state.conflicts > 0) return "conflict";
    if (sync.last?.error || sync.state.errors.length > 0) return "error";
    if (link.mode === "paused") return "paused";
    if (sync.state.pending > 0) return "pending";
    return "synced";
  });

  const stepsByGroup = $derived(
    groups.map((group) => ({ group, steps: project.steps.filter((s) => s.group === group) })),
  );

  // If the open step is gone (e.g. the quality assessment was turned off), go back to the start.
  $effect(() => {
    if (app.step !== "sync" && !project.steps.some((s) => s.key === app.step)) {
      app.step = "projectInfo";
    }
  });

  function detailText(step: StepStatus): string {
    const d = step.detail;
    switch (d.kind) {
      case "complete":
        return t("status.complete");
      case "missingInfo":
        return t("status.missingInfo", {
          fields: d.fields.map((f) => t(`info.${f}` as MessageKey)).join(", "),
        });
      case "noFramework":
        return t("status.noFramework");
      case "framework":
        return d.pending > 0
          ? t("status.frameworkPending", { name: d.name, count: d.pending })
          : t("status.frameworkDone", { name: d.name });
      case "count":
        return t("status.count", { count: d.count });
      case "templates":
        return d.counts
          .map(([type, n]) => `${t(`templateType.${type}` as MessageKey)}: ${n}`)
          .join(" · ");
      case "duplicates":
        if (d.total === 0) return t("status.noStudies");
        return d.unclassified > 0
          ? t("status.duplicatesPending", { count: d.unclassified })
          : t("status.duplicatesDone", { count: d.removed });
      case "initialSelection":
        if (d.total === 0) return t("status.noStudies");
        return d.unclassified > 0
          ? t("status.initialPending", { count: d.unclassified })
          : t("status.initialDone", { included: d.included, excluded: d.excluded });
      case "finalSelection":
        if (d.total === 0) return t("status.noFinalStudies");
        return d.unclassified > 0
          ? t("status.initialPending", { count: d.unclassified })
          : t("status.initialDone", { included: d.included, excluded: d.excluded });
      case "extraction":
        if (d.total === 0) return t("status.noAppraisalStudies");
        return t("status.runs", { count: d.runs });
      case "quality":
        if (d.total === 0) return t("status.noAppraisalStudies");
        return t("status.qualityAssessed", { count: d.runs, assessed: d.assessed, total: d.total });
      case "report":
        if (d.total === 0) return t("status.noQuestions");
        return t("status.answered", { answered: d.answered, total: d.total });
      case "prisma":
        return t("status.checklist", { answered: d.answered, total: d.total });
      case "notYetAvailable":
        return t("project.phaseSoon", { phase: step.availableInPhase });
    }
  }

  async function showFolder() {
    try {
      await revealItemInDir(project.path);
    } catch (err) {
      showError(err);
    }
  }
</script>

<div class="layout">
  <nav aria-label={t("app.name")}>
    {#each stepsByGroup as { group, steps } (group)}
      <div class="group">
        <h3>{t(`group.${group}` as MessageKey)}</h3>
        <ul>
          {#each steps as step (step.key)}
            {@const available = step.availableInPhase <= CURRENT_PHASE}
            <li>
              <button
                class:active={app.step === step.key}
                disabled={!available}
                title={detailText(step)}
                onclick={() => (app.step = step.key)}
              >
                {#if available}
                  <span
                    class="mark"
                    class:done={step.done}
                    aria-label={step.done ? t("status.done") : t("status.todo")}
                  >{step.done ? "✓" : ""}</span>
                {/if}
                <span>{t(`step.${step.key}` as MessageKey)}</span>
              </button>
            </li>
          {/each}
        </ul>
      </div>
    {/each}

    <div class="footer">
      <button
        class="sync-indicator {indicator}"
        class:active={app.step === "sync"}
        onclick={() => (app.step = "sync")}
        title={t("sync.title")}
      >
        <span class="dot" aria-hidden="true"></span>
        <span>
          {t(`sync.indicator.${indicator}` as MessageKey, {
            count: indicator === "conflict" ? (sync?.state.conflicts ?? 0) : (sync?.state.pending ?? 0),
          })}
        </span>
      </button>
      {#if indicator === "notLinked"}
        <p class="hint">{t("project.pendingChanges", { count: project.pendingChanges })}</p>
      {/if}
      <button class="btn link" onclick={() => (exchange = true)}>{t("exchange.open")}</button>
      <button class="btn link" onclick={showFolder}>{t("nav.showFolder")}</button>
      <button class="btn link" onclick={closeProject}>{t("nav.closeProject")}</button>
    </div>
  </nav>

  <section class="content">
    {#key `${project.info.uuid}:${app.step}`}
      {#if app.step === "projectInfo"}
        <ProjectInfoForm {project} />
      {:else if app.step === "questionFramework"}
        <QuestionFramework />
      {:else if app.step === "searchStrings"}
        <SearchStrings />
      {:else if numbered[app.step]}
        <NumberedList kind={numbered[app.step]!} />
      {:else if app.step === "promptTemplates"}
        <PromptTemplates {project} />
      {:else if app.step === "studies"}
        <Studies />
      {:else if app.step === "duplicates"}
        <Duplicates />
      {:else if app.step === "initialSelection"}
        <InitialSelection />
      {:else if app.step === "finalSelection"}
        <FinalSelection />
      {:else if app.step === "extraction"}
        <Appraisal phase="extraction" />
      {:else if app.step === "qualityAssessment"}
        <Appraisal phase="quality" />
      {:else if app.step === "report"}
        <Report />
      {:else if app.step === "prisma"}
        <Prisma />
      {:else if app.step === "sync"}
        <Sync />
      {/if}
    {/key}
  </section>
</div>

{#if exchange}
  <ExchangeDialog {project} onclose={() => (exchange = false)} />
{/if}

<style>
  .layout {
    display: grid;
    grid-template-columns: 260px 1fr;
    height: 100%;
  }

  nav {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    padding: 1rem 0.75rem;
    background: var(--surface);
    border-right: 1px solid var(--border);
    overflow-y: auto;
    overflow-x: hidden;
  }

  h3 {
    font-size: 0.75rem;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-muted);
    padding: 0 0.5rem 0.25rem;
  }

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  li button {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    width: 100%;
    text-align: left;
    padding: 0.35rem 0.5rem;
    border: none;
    border-radius: 6px;
    background: none;
    cursor: pointer;
  }

  li button:hover:not(:disabled) {
    background: var(--surface-2);
  }

  li button.active {
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }

  li button:disabled {
    color: var(--text-muted);
    opacity: 0.6;
    cursor: default;
  }

  .mark {
    flex: none;
    display: inline-grid;
    place-items: center;
    width: 1rem;
    height: 1rem;
    border: 1.5px solid var(--border);
    border-radius: 50%;
    font-size: 0.65rem;
    font-weight: 700;
  }

  .mark.done {
    background: var(--ok);
    border-color: var(--ok);
    color: var(--surface);
  }

  .footer {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.25rem;
    padding: 0.5rem;
    border-top: 1px solid var(--border);
  }

  .footer .btn {
    white-space: normal;
    text-align: left;
  }

  .sync-indicator {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    width: 100%;
    padding: 0.35rem 0.25rem;
    margin-bottom: 0.25rem;
    border: none;
    border-radius: 6px;
    background: none;
    cursor: pointer;
    text-align: left;
    font-size: 0.85rem;
  }

  .sync-indicator:hover,
  .sync-indicator.active {
    background: var(--surface-2);
  }

  .dot {
    flex: none;
    width: 0.6rem;
    height: 0.6rem;
    border-radius: 50%;
    background: var(--text-muted);
  }

  .synced .dot {
    background: var(--ok);
  }

  .pending .dot,
  .syncing .dot {
    background: var(--accent);
  }

  .syncing .dot {
    animation: pulse 1s ease-in-out infinite;
  }

  .conflict .dot,
  .error .dot {
    background: var(--danger);
  }

  .conflict,
  .error {
    color: var(--danger);
  }

  @keyframes pulse {
    50% {
      opacity: 0.3;
    }
  }

  .content {
    overflow-y: auto;
    padding: 1.5rem 2rem;
  }
</style>
