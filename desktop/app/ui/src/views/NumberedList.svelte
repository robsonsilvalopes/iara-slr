<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { api } from "../lib/api";
  import { focusOnMount } from "../lib/focus";
  import { refreshProject, showError } from "../lib/app.svelte";
  import { errorText, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type { NumberedItem, NumberedKind } from "../lib/types";

  let { kind }: { kind: NumberedKind } = $props();

  const step = $derived(
    ({
      researchQuestion: "researchQuestions",
      inclusionCriterion: "inclusionCriteria",
      exclusionCriterion: "exclusionCriteria",
    } as const)[kind],
  );
  const hasAnswer = $derived(kind === "researchQuestion");

  let items = $state<NumberedItem[]>([]);
  let loaded = $state(false);
  /** `null`: no editor; `""`: new item; otherwise the uuid being edited. */
  let editing = $state<string | null>(null);
  let form = $state({ customId: "", text: "", answer: "" });
  let busy = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    api
      .listNumbered(kind)
      .then((list) => (items = list))
      .catch(showError)
      .finally(() => (loaded = true));
  });

  function startNew() {
    editing = "";
    form = { customId: "", text: "", answer: "" };
    error = null;
  }

  function startEdit(item: NumberedItem) {
    editing = item.uuid;
    form = { customId: item.customId, text: item.text, answer: item.answer ?? "" };
    error = null;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = null;
    try {
      items = await api.saveNumbered(kind, editing || null, {
        customId: form.customId.trim() || null,
        text: form.text,
        answer: hasAnswer ? form.answer : null,
      });
      editing = null;
      await refreshProject();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function remove(item: NumberedItem) {
    const confirmed = await ask(t("list.confirmDelete", { code: item.customId }), {
      title: t(`step.${step}` as MessageKey),
      kind: "warning",
    });
    if (!confirmed) return;
    try {
      items = await api.deleteNumbered(kind, item.uuid);
      if (editing === item.uuid) editing = null;
      await refreshProject();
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
        <input type="text" bind:value={form.customId} maxlength="30" placeholder={t("list.codeAuto")} />
      </label>
    </div>
    <label class="field">
      <span>{t(`list.text.${kind}` as MessageKey)}</span>
      <textarea bind:value={form.text} rows="3" required use:focusOnMount></textarea>
    </label>
    {#if hasAnswer && editing}
      <label class="field">
        <span>{t("list.answer")} <small>({t("common.optional")})</small></span>
        <textarea bind:value={form.answer} rows="3"></textarea>
        <small>{t("list.answerHint")}</small>
      </label>
    {/if}
    {#if error}
      <p class="error" role="alert">{error}</p>
    {/if}
    <div class="actions">
      <button type="submit" class="btn primary" disabled={busy || !form.text.trim()}>
        {busy ? t("common.saving") : t("common.save")}
      </button>
      <button type="button" class="btn" onclick={() => (editing = null)}>{t("common.cancel")}</button>
    </div>
  </form>
{/snippet}

<div class="page">
  <div class="page-head">
    <div>
      <h1>{t(`step.${step}` as MessageKey)}</h1>
      <p class="lead">{t(`list.lead.${kind}` as MessageKey)}</p>
    </div>
    <button class="btn primary" onclick={startNew} disabled={editing === ""}>
      {t("list.add")}
    </button>
  </div>

  {#if editing === ""}
    {@render editor()}
  {/if}

  {#if loaded && items.length === 0 && editing !== ""}
    <p class="empty">{t("list.empty")}</p>
  {/if}

  <ul class="items">
    {#each items as item (item.uuid)}
      {#if editing === item.uuid}
        <li>{@render editor()}</li>
      {:else}
        <li class="item">
          <span class="code">{item.customId}</span>
          <div class="body">
            {item.text}
            {#if item.answer}
              <p class="answer"><strong>{t("list.answer")}:</strong> {item.answer}</p>
            {/if}
          </div>
          <div class="tools">
            <button class="btn link" onclick={() => startEdit(item)}>{t("common.edit")}</button>
            <button class="btn link danger" onclick={() => remove(item)}>{t("common.delete")}</button>
          </div>
        </li>
      {/if}
    {/each}
  </ul>
</div>

<style>
  .code-field {
    width: 10rem;
  }

  .answer {
    margin-top: 0.4rem;
    color: var(--text-muted);
    font-size: 0.9rem;
  }
</style>
