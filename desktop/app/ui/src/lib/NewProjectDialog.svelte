<script lang="ts">
  import { untrack } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api } from "./api";
  import { errorText, t } from "../i18n/index.svelte";
  import type { ProjectView } from "./types";
  import Modal from "./Modal.svelte";

  interface Props {
    initialParent: string;
    onclose: () => void;
    oncreated: (project: ProjectView) => void;
  }

  let { initialParent, onclose, oncreated }: Props = $props();

  let name = $state("");
  // Only the initial suggestion; after that the user chooses.
  let parent = $state(untrack(() => initialParent));
  let error = $state<string | null>(null);
  let busy = $state(false);
  /** Export file (from the web or the desktop) to start with the planning ready. */
  let file = $state<string | null>(null);

  // Preview of the folder name; the rule that counts is the backend's (alr-store::folder_name_for).
  const folder = $derived(
    name.trim()
      ? `${name
          .trim()
          .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_")
          .slice(0, 80)
          .replace(/[ .]+$/, "")}.alrproj`
      : "",
  );
  const canCreate = $derived(!busy && name.trim().length > 0 && parent.length > 0);

  async function chooseParent() {
    const picked = await open({
      directory: true,
      title: t("newProject.chooseLocation"),
      defaultPath: parent || undefined,
    });
    if (typeof picked === "string") parent = picked;
  }

  async function chooseFile() {
    const picked = await open({
      title: t("newProject.fromFileTitle"),
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (typeof picked !== "string") return;
    error = null;
    try {
      const preview = await api.importPreview(picked);
      if (preview.sections.length === 0) {
        error = t("error.nothingToImport");
        return;
      }
      file = picked;
      if (!name.trim() && preview.projectName) name = preview.projectName;
    } catch (err) {
      error = errorText(err);
    }
  }

  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (!canCreate) return;
    busy = true;
    error = null;
    try {
      oncreated(
        file
          ? (await api.createProjectFromExport(parent, name, file)).project
          : await api.createProject(parent, name),
      );
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }
</script>

<Modal title={t("newProject.title")} {onclose}>
  <form id="new-project" onsubmit={create}>
    <label class="field">
      <span>{t("newProject.name")}</span>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        type="text"
        bind:value={name}
        placeholder={t("newProject.namePlaceholder")}
        maxlength="255"
        autofocus
      />
    </label>
    <div class="field">
      <span>{t("newProject.location")}</span>
      <div class="row">
        <input type="text" value={parent} readonly aria-label={t("newProject.location")} />
        <button type="button" class="btn" onclick={chooseParent}>{t("newProject.choose")}</button>
      </div>
      {#if folder && parent}
        <small>{t("newProject.willCreate", { folder })}</small>
      {/if}
    </div>
    <div class="field">
      <span>{t("newProject.fromFile")} <small>({t("common.optional")})</small></span>
      <div class="row">
        <input type="text" value={file ?? ""} readonly aria-label={t("newProject.fromFile")} />
        {#if file}
          <button type="button" class="btn" onclick={() => (file = null)}>{t("common.remove")}</button>
        {/if}
        <button type="button" class="btn" onclick={chooseFile}>{t("newProject.choose")}</button>
      </div>
      <small>{t("newProject.fromFileHint")}</small>
    </div>
    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}
  </form>

  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>{t("common.cancel")}</button>
    <button type="submit" form="new-project" class="btn primary" disabled={!canCreate}>
      {t("common.create")}
    </button>
  {/snippet}
</Modal>

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  .row {
    display: flex;
    gap: 0.5rem;
  }

  .error {
    color: var(--danger);
  }
</style>
