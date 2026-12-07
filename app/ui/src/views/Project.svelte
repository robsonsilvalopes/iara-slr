<script lang="ts">
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { closeProject, showError } from "../lib/app.svelte";
  import { t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type { ProjectView, StepGroup } from "../lib/types";
  import ProjectInfoForm from "./ProjectInfoForm.svelte";

  let { project }: { project: ProjectView } = $props();

  /** Fase do plano que já tem tela; as etapas seguintes aparecem desabilitadas. */
  const CURRENT_PHASE = 0;
  const groups: StepGroup[] = ["planning", "conducting", "reporting"];

  let selected = $state("projectInfo");

  const stepsByGroup = $derived(
    groups.map((group) => ({ group, steps: project.steps.filter((s) => s.group === group) })),
  );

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
                class:active={selected === step.key}
                disabled={!available}
                title={available ? undefined : t("project.phaseSoon", { phase: step.availableInPhase })}
                onclick={() => (selected = step.key)}
              >
                {t(`step.${step.key}` as MessageKey)}
              </button>
            </li>
          {/each}
        </ul>
      </div>
    {/each}

    <div class="footer">
      <p class="hint">{t("project.pendingChanges", { count: project.pendingChanges })}</p>
      <button class="btn link" onclick={showFolder}>{t("nav.showFolder")}</button>
      <button class="btn link" onclick={closeProject}>{t("nav.closeProject")}</button>
    </div>
  </nav>

  <section class="content">
    {#if selected === "projectInfo"}
      {#key project.info.uuid}
        <ProjectInfoForm {project} />
      {/key}
    {/if}
  </section>
</div>

<style>
  .layout {
    display: grid;
    grid-template-columns: 250px 1fr;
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

  .footer {
    margin-top: auto;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.25rem;
    padding: 0.5rem;
    border-top: 1px solid var(--border);
  }

  .content {
    overflow-y: auto;
    padding: 1.5rem 2rem;
  }
</style>
