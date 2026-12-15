<script lang="ts">
  import { ask, open } from "@tauri-apps/plugin-dialog";
  import { api } from "../lib/api";
  import { focusOnMount } from "../lib/focus";
  import { refreshProject, showError } from "../lib/app.svelte";
  import { errorText, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type {
    CopyableTemplate,
    ProjectView,
    Template,
    TemplateType,
    TemplateTypeInfo,
  } from "../lib/types";
  import Modal from "../lib/Modal.svelte";

  let { project }: { project: ProjectView } = $props();

  let types = $state<TemplateTypeInfo[]>([]);
  let templates = $state<Template[]>([]);
  let tab = $state<TemplateType>("initial");
  let editing = $state<string | null>(null);
  let form = $state({ name: "", template: "" });
  let busy = $state(false);
  let error = $state<string | null>(null);
  let textarea = $state<HTMLTextAreaElement | null>(null);

  let copying = $state(false);
  let copyable = $state<CopyableTemplate[]>([]);
  let copyLoading = $state(false);
  let copyError = $state<string | null>(null);
  let preview = $state<CopyableTemplate | null>(null);

  const visibleTypes = $derived(
    types.filter((ty) => ty.type !== "quality" || project.info.qualityAssessment),
  );
  const info = $derived(types.find((ty) => ty.type === tab) ?? null);
  const ofType = $derived(templates.filter((tpl) => tpl.type === tab));
  const missing = $derived(
    info?.requiredVariable && form.template.trim() &&
      !form.template.toLowerCase().includes(info.requiredVariable)
      ? info.requiredVariable
      : null,
  );

  $effect(() => {
    Promise.all([api.templateTypes(), api.listTemplates()])
      .then(([ty, list]) => {
        types = ty;
        templates = list;
      })
      .catch(showError);
  });

  function selectTab(type: TemplateType) {
    tab = type;
    editing = null;
  }

  function startNew() {
    editing = "";
    form = { name: "", template: "" };
    error = null;
  }

  function startEdit(tpl: Template) {
    editing = tpl.uuid;
    form = { name: tpl.name, template: tpl.template };
    error = null;
  }

  async function insertExample() {
    if (!info) return;
    if (form.template.trim()) {
      const replace = await ask(t("templates.replaceWithExample"), {
        title: t("templates.insertExample"),
        kind: "warning",
      });
      if (!replace) return;
    }
    form.template = info.example;
  }

  /** Inserts the variable at the cursor position. */
  function insertVariable(variable: string) {
    const el = textarea;
    if (!el) {
      form.template += variable;
      return;
    }
    const start = el.selectionStart ?? form.template.length;
    const end = el.selectionEnd ?? start;
    form.template = form.template.slice(0, start) + variable + form.template.slice(end);
    requestAnimationFrame(() => {
      el.focus();
      el.selectionStart = el.selectionEnd = start + variable.length;
    });
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = null;
    try {
      templates = await api.saveTemplate(editing || null, { name: form.name, type: tab, template: form.template });
      editing = null;
      await refreshProject();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function remove(tpl: Template) {
    const confirmed = await ask(t("templates.confirmDelete", { name: tpl.name }), {
      title: t("step.promptTemplates"),
      kind: "warning",
    });
    if (!confirmed) return;
    try {
      templates = await api.deleteTemplate(tpl.uuid);
      if (editing === tpl.uuid) editing = null;
      await refreshProject();
    } catch (err) {
      showError(err);
    }
  }

  async function loadCopyable(extra: string | null) {
    copyLoading = true;
    copyError = null;
    try {
      copyable = await api.copyableTemplates(tab, extra);
    } catch (err) {
      copyError = errorText(err);
    } finally {
      copyLoading = false;
    }
  }

  function openCopy() {
    copying = true;
    preview = null;
    void loadCopyable(null);
  }

  async function browseProject() {
    const picked = await open({ directory: true, title: t("templates.browseTitle") });
    if (typeof picked === "string") await loadCopyable(picked);
  }

  async function copyTemplate(item: CopyableTemplate) {
    try {
      templates = await api.copyTemplate(item.projectPath, item.uuid);
      copying = false;
      await refreshProject();
    } catch (err) {
      copyError = errorText(err);
    }
  }
</script>

{#snippet editor()}
  <form class="editor" onsubmit={save}>
    <label class="field">
      <span>{t("templates.name")}</span>
      <input type="text" bind:value={form.name} maxlength="255" required use:focusOnMount />
    </label>
    <div class="field">
      <div class="label-row">
        <label for="template-text">{t("templates.text")}</label>
        <button type="button" class="btn link" onclick={insertExample}>{t("templates.insertExample")}</button>
      </div>
      <textarea id="template-text" class="mono" bind:this={textarea} bind:value={form.template} rows="16" required></textarea>
    </div>
    {#if info}
      <div class="variables">
        <span class="hint">{t("templates.variables")}</span>
        {#each info.variables as variable (variable)}
          <button
            type="button"
            class="chip"
            class:required={variable === info.requiredVariable}
            title={t(`variable.${variable.slice(2, -2)}` as MessageKey)}
            onclick={() => insertVariable(variable)}
          >{variable}</button>
        {/each}
      </div>
    {/if}
    {#if missing}
      <p class="warning">{t("templates.missingVariable", { variable: missing })}</p>
    {/if}
    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}
    <div class="actions">
      <button type="submit" class="btn primary" disabled={busy || !form.name.trim() || !form.template.trim()}>
        {busy ? t("common.saving") : t("common.save")}
      </button>
      <button type="button" class="btn" onclick={() => (editing = null)}>{t("common.cancel")}</button>
    </div>
  </form>
{/snippet}

<div class="page">
  <div class="page-head">
    <div>
      <h1>{t("step.promptTemplates")}</h1>
      <p class="lead">{t("templates.lead")}</p>
    </div>
  </div>

  <div class="tabs" role="tablist">
    {#each visibleTypes as ty (ty.type)}
      {@const count = templates.filter((tpl) => tpl.type === ty.type).length}
      <button role="tab" aria-selected={tab === ty.type} class:active={tab === ty.type} onclick={() => selectTab(ty.type)}>
        {t(`templateType.${ty.type}` as MessageKey)}
        <span class="tag">{count}</span>
      </button>
    {/each}
  </div>

  <p class="hint">{t(`templates.about.${tab}` as MessageKey)}</p>

  <div class="actions">
    <button class="btn primary" onclick={startNew} disabled={editing === ""}>{t("templates.add")}</button>
    <button class="btn" onclick={openCopy}>{t("templates.copyFrom")}</button>
  </div>

  {#if editing === ""}
    {@render editor()}
  {/if}

  {#if ofType.length === 0 && editing !== ""}
    <p class="empty">{t("templates.empty")}</p>
  {/if}

  <ul class="items">
    {#each ofType as tpl (tpl.uuid)}
      {#if editing === tpl.uuid}
        <li>{@render editor()}</li>
      {:else}
        <li class="item">
          <div class="body">
            <strong>{tpl.name}</strong>
            {#if tpl.missingVariable}
              <p class="warning">{t("templates.missingVariable", { variable: tpl.missingVariable })}</p>
            {/if}
            <p class="excerpt hint">{tpl.template.slice(0, 220)}{tpl.template.length > 220 ? "…" : ""}</p>
          </div>
          <div class="tools">
            <button class="btn link" onclick={() => startEdit(tpl)}>{t("common.edit")}</button>
            <button class="btn link danger" onclick={() => remove(tpl)}>{t("common.delete")}</button>
          </div>
        </li>
      {/if}
    {/each}
  </ul>
</div>

{#if copying}
  <Modal title={t("templates.copyTitle", { type: t(`templateType.${tab}` as MessageKey) })} onclose={() => (copying = false)}>
    <p class="hint">{t("templates.copyHint")}</p>
    {#if copyLoading}
      <p class="hint">{t("common.loading")}</p>
    {:else if copyable.length === 0}
      <p class="empty">{t("templates.copyNone")}</p>
    {:else}
      <ul class="items copy-list">
        {#each copyable as item (item.projectPath + item.uuid)}
          <li class="item">
            <div class="body">
              <strong>{item.name}</strong>
              <p class="hint">{item.projectName}</p>
              {#if preview === item}
                <pre class="mono excerpt">{item.template}</pre>
              {/if}
            </div>
            <div class="tools">
              <button class="btn link" onclick={() => (preview = preview === item ? null : item)}>
                {preview === item ? t("common.hide") : t("common.view")}
              </button>
              <button class="btn" onclick={() => copyTemplate(item)}>{t("templates.copy")}</button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
    {#if copyError}
      <p class="error" role="alert">{copyError}</p>
    {/if}
    {#snippet footer()}
      <button class="btn" onclick={browseProject}>{t("templates.browse")}</button>
      <button class="btn" onclick={() => (copying = false)}>{t("common.close")}</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .tabs {
    display: flex;
    gap: 0.25rem;
    border-bottom: 1px solid var(--border);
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
  }

  .tabs button.active {
    border-bottom-color: var(--accent);
    color: var(--accent);
    font-weight: 600;
  }

  .label-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-weight: 600;
    font-size: 0.9rem;
  }

  .variables {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    align-items: center;
  }

  .chip {
    font-family: ui-monospace, "Cascadia Mono", "DejaVu Sans Mono", monospace;
    font-size: 0.8rem;
    padding: 0.1rem 0.5rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--surface-2);
    cursor: pointer;
  }

  .chip.required {
    border-color: var(--accent);
    color: var(--accent);
  }

  .excerpt {
    margin-top: 0.3rem;
    white-space: pre-wrap;
    max-height: 16rem;
    overflow: auto;
  }

  .copy-list {
    max-height: 50vh;
    overflow-y: auto;
  }
</style>
