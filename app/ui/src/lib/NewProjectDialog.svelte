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
  // Só a sugestão inicial; depois o usuário escolhe.
  let parent = $state(untrack(() => initialParent));
  let error = $state<string | null>(null);
  let busy = $state(false);

  // Prévia do nome da pasta; a regra que vale é a do backend (alr-store::folder_name_for).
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

  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (!canCreate) return;
    busy = true;
    error = null;
    try {
      oncreated(await api.createProject(parent, name));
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
