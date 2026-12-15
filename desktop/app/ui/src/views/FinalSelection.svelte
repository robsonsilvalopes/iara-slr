<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { api } from "../lib/api";
  import { refreshProject, showError } from "../lib/app.svelte";
  import { t } from "../i18n/index.svelte";
  import type { NumberedItem, ScreeningSummary, TaskGroup } from "../lib/types";
  import OpenAccessDialog from "../lib/OpenAccessDialog.svelte";
  import InitialScreenings from "./initial/InitialScreenings.svelte";
  import InitialStudies from "./initial/InitialStudies.svelte";

  type Tab = "studies" | "screenings";

  let tab = $state<Tab>("studies");
  let inclusion = $state<NumberedItem[]>([]);
  let exclusion = $state<NumberedItem[]>([]);
  let screenings = $state<ScreeningSummary[]>([]);
  let groups = $state<TaskGroup[]>([]);
  let openAccess = $state(false);
  /** Goes up when the queue saves answers or a tab changes data: the others reload. */
  let version = $state(0);

  $effect(() => {
    Promise.all([api.listNumbered("inclusionCriterion"), api.listNumbered("exclusionCriterion")])
      .then(([inc, exc]) => {
        inclusion = inc;
        exclusion = exc;
      })
      .catch(showError);
  });

  async function reload() {
    try {
      const [s, g] = await Promise.all([api.listScreenings("final"), api.taskGroups()]);
      screenings = s;
      groups = g;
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
</script>

<div class="page fill">
  <div class="page-head">
    <div>
      <h1>{t("step.finalSelection")}</h1>
      <p class="lead">{t("final.lead")}</p>
    </div>
    <button class="btn" onclick={() => (openAccess = true)}>{t("oa.open")}</button>
  </div>

  <div class="tabs" role="tablist">
    <button role="tab" aria-selected={tab === "studies"} class:active={tab === "studies"} onclick={() => (tab = "studies")}>
      {t("initial.tab.studies")}
    </button>
    <button role="tab" aria-selected={tab === "screenings"} class:active={tab === "screenings"} onclick={() => (tab = "screenings")}>
      {t("initial.tab.screenings")}
      <span class="tag">{screenings.length}</span>
    </button>
  </div>

  {#if tab === "studies"}
    <InitialStudies phase="final" {inclusion} {exclusion} {screenings} calibrationEnabled={false} {version} onchanged={changed} />
  {:else}
    <InitialScreenings phase="final" {screenings} {groups} calibrationEnabled={false} {inclusion} {exclusion} {version} onchanged={changed} />
  {/if}
</div>

{#if openAccess}
  <OpenAccessDialog onclose={() => (openAccess = false)} onchange={changed} />
{/if}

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
