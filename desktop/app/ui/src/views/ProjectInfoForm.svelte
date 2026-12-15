<script lang="ts">
  import { untrack } from "svelte";
  import { api } from "../lib/api";
  import { showProject } from "../lib/app.svelte";
  import { errorText, formatDate, t } from "../i18n/index.svelte";
  import type { ProjectInfoUpdate, ProjectView } from "../lib/types";

  let { project }: { project: ProjectView } = $props();

  function formFrom(view: ProjectView) {
    const i = view.info;
    return {
      name: i.name,
      description: i.description ?? "",
      objective: i.objective ?? "",
      researchTimeInterval: i.researchTimeInterval ?? "",
      area: i.area ?? "",
      typeOfPublication: i.typeOfPublication ?? "",
      qualityAssessment: i.qualityAssessment,
      sampleCalibration: i.sampleCalibration,
    };
  }

  // Editable copy. Project.svelte recreates this component when another project is opened.
  let form = $state(untrack(() => formFrom(project)));
  let busy = $state(false);
  let error = $state<string | null>(null);
  let savedAt = $state<string | null>(null);

  const dirty = $derived(JSON.stringify(form) !== JSON.stringify(formFrom(project)));

  const orNull = (v: string) => (v.trim() ? v : null);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = null;
    try {
      const update: ProjectInfoUpdate = {
        ...form,
        description: orNull(form.description),
        objective: orNull(form.objective),
        researchTimeInterval: orNull(form.researchTimeInterval),
        area: orNull(form.area),
        typeOfPublication: orNull(form.typeOfPublication),
      };
      const view = await api.updateProjectInfo(update);
      showProject(view);
      form = formFrom(view);
      savedAt = view.info.updatedAt;
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }
</script>

<form onsubmit={save}>
  <h1>{t("step.projectInfo")}</h1>

  <label class="field">
    <span>{t("info.name")}</span>
    <input type="text" bind:value={form.name} maxlength="255" required />
  </label>

  <label class="field">
    <span>{t("info.description")}</span>
    <textarea bind:value={form.description} rows="3"></textarea>
  </label>

  <label class="field">
    <span>{t("info.objective")}</span>
    <textarea bind:value={form.objective} rows="3"></textarea>
  </label>

  <div class="grid">
    <label class="field">
      <span>{t("info.researchTimeInterval")}</span>
      <input
        type="text"
        bind:value={form.researchTimeInterval}
        placeholder={t("info.researchTimeIntervalHint")}
      />
    </label>
    <label class="field">
      <span>{t("info.area")}</span>
      <input type="text" bind:value={form.area} />
    </label>
    <label class="field">
      <span>{t("info.typeOfPublication")}</span>
      <input type="text" bind:value={form.typeOfPublication} />
    </label>
  </div>

  <fieldset>
    <legend>{t("info.options")}</legend>
    <label class="check">
      <input type="checkbox" bind:checked={form.qualityAssessment} />
      <span>
        {t("info.qualityAssessment")}
        <small class="hint">{t("info.qualityAssessmentHint")}</small>
      </span>
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={form.sampleCalibration} />
      <span>
        {t("info.sampleCalibration")}
        <small class="hint">{t("info.sampleCalibrationHint")}</small>
      </span>
    </label>
  </fieldset>

  <div class="field">
    <span>{t("info.folder")}</span>
    <p class="mono muted">{project.path}</p>
  </div>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}

  <div class="actions">
    <button type="submit" class="btn primary" disabled={busy || !dirty || !form.name.trim()}>
      {busy ? t("common.saving") : t("common.save")}
    </button>
    {#if savedAt && !dirty}
      <span class="ok">{t("common.saved")} · {formatDate(savedAt)}</span>
    {/if}
  </div>
</form>

<style>
  form {
    max-width: 760px;
    display: flex;
    flex-direction: column;
    gap: 1.1rem;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: 1rem;
  }

  fieldset {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.75rem 1rem 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  legend {
    font-weight: 600;
    font-size: 0.9rem;
    padding: 0 0.3rem;
  }

  .check {
    display: flex;
    gap: 0.6rem;
    align-items: flex-start;
    cursor: pointer;
  }

  .check input {
    margin-top: 0.3rem;
  }

  .check span {
    display: flex;
    flex-direction: column;
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 1rem;
  }

  .ok {
    color: var(--ok);
    font-size: 0.9rem;
  }

  .error {
    color: var(--danger);
  }
</style>
