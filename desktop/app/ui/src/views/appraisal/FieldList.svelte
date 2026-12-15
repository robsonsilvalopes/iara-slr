<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { api } from "../../lib/api";
  import { focusOnMount } from "../../lib/focus";
  import { showError } from "../../lib/app.svelte";
  import { errorText, t } from "../../i18n/index.svelte";
  import type { FieldView } from "../../lib/types";

  interface Props {
    fields: FieldView[];
    onchanged: () => void;
  }

  let { fields, onchanged }: Props = $props();

  /** `null`: no editor; `""`: new field; otherwise the uuid being edited. */
  let editing = $state<string | null>(null);
  let form = $state({ customId: "", name: "", value: "", note: "" });
  let busy = $state(false);
  let error = $state<string | null>(null);

  function startNew() {
    editing = "";
    form = { customId: "", name: "", value: "", note: "" };
    error = null;
  }

  function startEdit(f: FieldView) {
    editing = f.uuid;
    form = { customId: f.customId, name: f.name, value: f.value ?? "", note: f.note ?? "" };
    error = null;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = null;
    try {
      const input = {
        customId: form.customId.trim() || null,
        name: form.name,
        value: form.value.trim() || null,
        note: form.note.trim() || null,
      };
      if (editing) await api.updateExtractionField(editing, input);
      else await api.addExtractionField(input);
      editing = null;
      onchanged();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function remove(f: FieldView) {
    const sure = await ask(t("fields.confirmDelete", { code: f.customId }), {
      title: t("common.delete"),
      kind: "warning",
    });
    if (!sure) return;
    try {
      await api.deleteExtractionField(f.uuid);
      if (editing === f.uuid) editing = null;
      onchanged();
    } catch (err) {
      showError(err);
    }
  }
</script>

{#snippet editor()}
  <form class="editor" onsubmit={save}>
    <div class="row">
      <label class="field code-field">
        <span>{t("list.code")}</span>
        <input type="text" bind:value={form.customId} maxlength="30" placeholder={t("fields.codeAuto")} />
      </label>
      <label class="field grow">
        <span>{t("fields.name")}</span>
        <input type="text" bind:value={form.name} maxlength="255" required use:focusOnMount />
      </label>
    </div>
    <label class="field">
      <span>{t("fields.value")} <small>({t("common.optional")})</small></span>
      <textarea bind:value={form.value} rows="2"></textarea>
      <small>{t("fields.valueHint")}</small>
    </label>
    <label class="field">
      <span>{t("fields.note")} <small>({t("common.optional")})</small></span>
      <textarea bind:value={form.note} rows="2"></textarea>
    </label>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="actions">
      <button type="submit" class="btn primary" disabled={busy || !form.name.trim()}>
        {busy ? t("common.saving") : t("common.save")}
      </button>
      <button type="button" class="btn" onclick={() => (editing = null)}>{t("common.cancel")}</button>
    </div>
  </form>
{/snippet}

<div class="wrap">
  <div class="bar">
    <p class="hint">{t("fields.lead")}</p>
    <button class="btn primary" onclick={startNew} disabled={editing === ""}>{t("fields.add")}</button>
  </div>

  {#if editing === ""}
    {@render editor()}
  {/if}

  {#if fields.length === 0 && editing !== ""}
    <p class="empty">{t("fields.empty")}</p>
  {/if}

  <ul class="items">
    {#each fields as f (f.uuid)}
      {#if editing === f.uuid}
        <li>{@render editor()}</li>
      {:else}
        <li class="item">
          <span class="code">{f.customId}</span>
          <div class="body">
            <strong>{f.name}</strong>
            {#if f.value}<p class="sub"><span class="muted">{t("fields.value")}:</span> {f.value}</p>{/if}
            {#if f.note}<p class="sub"><span class="muted">{t("fields.note")}:</span> {f.note}</p>{/if}
          </div>
          <div class="tools">
            <button class="btn link" onclick={() => startEdit(f)}>{t("common.edit")}</button>
            <button class="btn link danger" onclick={() => remove(f)}>{t("common.delete")}</button>
          </div>
        </li>
      {/if}
    {/each}
  </ul>
</div>

<style>
  .wrap {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 0.8rem;
  }

  .bar {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 1rem;
  }

  .code-field {
    width: 10rem;
  }

  .grow {
    flex: 1;
  }

  .sub {
    margin-top: 0.25rem;
    font-size: 0.9rem;
    white-space: pre-wrap;
  }
</style>
