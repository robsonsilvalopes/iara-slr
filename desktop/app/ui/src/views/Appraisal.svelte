<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { api } from "../lib/api";
  import { refreshProject, showError } from "../lib/app.svelte";
  import { t } from "../i18n/index.svelte";
  import type { FieldView, QuestionView, RunPhase, RunSummary, TaskGroup } from "../lib/types";
  import FieldList from "./appraisal/FieldList.svelte";
  import QuestionList from "./appraisal/QuestionList.svelte";
  import RunList from "./appraisal/RunList.svelte";
  import RunView from "./appraisal/RunView.svelte";

  /** Data extraction or quality assessment: both have items, runs, and studies. */
  let { phase }: { phase: RunPhase } = $props();

  type Tab = "items" | "runs";

  let tab = $state<Tab>("runs");
  let fields = $state<FieldView[]>([]);
  let questions = $state<QuestionView[]>([]);
  let runs = $state<RunSummary[]>([]);
  let groups = $state<TaskGroup[]>([]);
  let loaded = $state(false);
  let opened = $state<string | null>(null);
  /** Goes up when the queue saves answers or a tab changes data: the others reload. */
  let version = $state(0);

  const isExtraction = $derived(phase === "extraction");
  const items = $derived(isExtraction ? fields.length : questions.length);
  const openRun = $derived(runs.find((r) => r.uuid === opened) ?? null);

  async function reload() {
    try {
      const [f, q, r, g] = await Promise.all([
        phase === "extraction" ? api.listExtractionFields() : Promise.resolve([] as FieldView[]),
        phase === "quality" ? api.listQualityQuestions() : Promise.resolve([] as QuestionView[]),
        api.listRuns(phase),
        api.taskGroups(),
      ]);
      fields = f;
      questions = q;
      runs = r;
      groups = g;
      if (!loaded && items === 0) tab = "items";
      loaded = true;
    } catch (err) {
      showError(err);
    }
  }

  $effect(() => {
    void version;
    void reload();
  });

  function changed() {
    version += 1;
    void refreshProject();
  }

  // The queue notifies on every task: groups the notifications into one reload every 700 ms.
  $effect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let pending = false;
    const unlisten = listen("tasks-changed", () => {
      if (pending) return;
      pending = true;
      timer = setTimeout(() => {
        pending = false;
        version += 1;
        void refreshProject();
      }, 700);
    });
    return () => {
      clearTimeout(timer);
      void unlisten.then((stop) => stop());
    };
  });

  const blocked = $derived(
    items > 0 ? null : isExtraction ? t("run.needFields") : t("run.needQuestions"),
  );
</script>

<div class="page fill">
  {#if openRun}
    <RunView
      run={openRun}
      {fields}
      {questions}
      {version}
      onback={() => (opened = null)}
      onchanged={() => (version += 1)}
    />
  {:else}
    <div class="page-head">
      <div>
        <h1>{isExtraction ? t("step.extraction") : t("step.qualityAssessment")}</h1>
        <p class="lead">{isExtraction ? t("extraction.lead") : t("quality.lead")}</p>
      </div>
    </div>

    <div class="tabs" role="tablist">
      <button role="tab" aria-selected={tab === "items"} class:active={tab === "items"} onclick={() => (tab = "items")}>
        {isExtraction ? t("extraction.tab.fields") : t("quality.tab.questions")}
        <span class="tag">{items}</span>
      </button>
      <button role="tab" aria-selected={tab === "runs"} class:active={tab === "runs"} onclick={() => (tab = "runs")}>
        {isExtraction ? t("extraction.tab.runs") : t("quality.tab.runs")}
        <span class="tag">{runs.length}</span>
      </button>
    </div>

    {#if tab === "items"}
      {#if isExtraction}
        <FieldList {fields} onchanged={changed} />
      {:else}
        <QuestionList {questions} onchanged={changed} />
      {/if}
    {:else}
      <RunList {phase} {runs} {groups} {blocked} onopen={(r) => (opened = r.uuid)} onchanged={changed} />
    {/if}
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
    gap: 0.25rem;
    border-bottom: 1px solid var(--border);
    flex: none;
  }

  .tabs button {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    padding: 0.5rem 0.9rem;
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
</style>
