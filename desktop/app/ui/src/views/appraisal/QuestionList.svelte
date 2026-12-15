<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { api } from "../../lib/api";
  import { focusOnMount } from "../../lib/focus";
  import { showError } from "../../lib/app.svelte";
  import { errorText, t } from "../../i18n/index.svelte";
  import type { QuestionView } from "../../lib/types";

  interface Props {
    questions: QuestionView[];
    onchanged: () => void;
  }

  let { questions, onchanged }: Props = $props();

  interface OptionRow {
    score: string;
    description: string;
  }

  function defaultOptions(): OptionRow[] {
    return [
      { score: "1", description: t("questions.optYes") },
      { score: "0.5", description: t("questions.optPartly") },
      { score: "0", description: t("questions.optNo") },
    ];
  }

  /** `null`: no editor; `""`: new question; otherwise the uuid being edited. */
  let editing = $state<string | null>(null);
  let form = $state({ customId: "", dimension: "", question: "", options: [] as OptionRow[] });
  let busy = $state(false);
  let error = $state<string | null>(null);

  const dimensions = $derived(
    [...new Set(questions.map((q) => q.dimension).filter((d): d is string => !!d))].sort(),
  );

  function startNew() {
    editing = "";
    form = { customId: "", dimension: "", question: "", options: defaultOptions() };
    error = null;
  }

  function startEdit(q: QuestionView) {
    editing = q.uuid;
    form = {
      customId: q.customId,
      dimension: q.dimension ?? "",
      question: q.question,
      options: q.options.map((o) => ({ score: String(o.score), description: o.description ?? "" })),
    };
    error = null;
  }

  function addOption() {
    form.options.push({ score: "", description: "" });
  }

  function removeOption(i: number) {
    form.options.splice(i, 1);
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    error = null;
    const options = form.options
      .filter((o) => o.score.trim() !== "" || o.description.trim() !== "")
      .map((o) => ({ score: Number(o.score.trim().replace(",", ".")), description: o.description.trim() || null }));
    if (options.some((o) => !Number.isFinite(o.score))) {
      error = t("questions.badScore");
      return;
    }
    busy = true;
    try {
      const input = {
        customId: form.customId.trim() || null,
        dimension: form.dimension.trim() || null,
        question: form.question,
        options,
      };
      if (editing) await api.updateQualityQuestion(editing, input);
      else await api.addQualityQuestion(input);
      editing = null;
      onchanged();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function remove(q: QuestionView) {
    const sure = await ask(t("questions.confirmDelete", { code: q.customId }), {
      title: t("common.delete"),
      kind: "warning",
    });
    if (!sure) return;
    try {
      await api.deleteQualityQuestion(q.uuid);
      if (editing === q.uuid) editing = null;
      onchanged();
    } catch (err) {
      showError(err);
    }
  }

  const maxTotal = $derived(questions.reduce((sum, q) => sum + q.maxScore, 0));
</script>

{#snippet editor()}
  <form class="editor" onsubmit={save}>
    <div class="row">
      <label class="field code-field">
        <span>{t("list.code")}</span>
        <input type="text" bind:value={form.customId} maxlength="30" placeholder={t("questions.codeAuto")} />
      </label>
      <label class="field grow">
        <span>{t("questions.dimension")} <small>({t("common.optional")})</small></span>
        <input type="text" bind:value={form.dimension} maxlength="255" list="quality-dimensions" />
        <datalist id="quality-dimensions">
          {#each dimensions as d (d)}<option value={d}></option>{/each}
        </datalist>
      </label>
    </div>
    <label class="field">
      <span>{t("questions.question")}</span>
      <textarea bind:value={form.question} rows="2" required use:focusOnMount></textarea>
    </label>
    <fieldset class="options">
      <legend>{t("questions.options")}</legend>
      {#each form.options as o, i (i)}
        <div class="option">
          <input class="score" bind:value={o.score} inputmode="decimal" aria-label={t("questions.score")} placeholder={t("questions.score")} />
          <input class="desc" bind:value={o.description} maxlength="255" aria-label={t("questions.description")} placeholder={t("questions.description")} />
          <button type="button" class="btn link danger" onclick={() => removeOption(i)} aria-label={t("common.delete")}>✕</button>
        </div>
      {/each}
      <button type="button" class="btn link" onclick={addOption} disabled={form.options.length >= 20}>{t("questions.addOption")}</button>
      <small class="hint">{t("questions.optionsHint")}</small>
    </fieldset>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="actions">
      <button type="submit" class="btn primary" disabled={busy || !form.question.trim()}>
        {busy ? t("common.saving") : t("common.save")}
      </button>
      <button type="button" class="btn" onclick={() => (editing = null)}>{t("common.cancel")}</button>
    </div>
  </form>
{/snippet}

<div class="wrap">
  <div class="bar">
    <p class="hint">{t("questions.lead")}</p>
    <button class="btn primary" onclick={startNew} disabled={editing === ""}>{t("questions.add")}</button>
  </div>

  {#if editing === ""}
    {@render editor()}
  {/if}

  {#if questions.length === 0 && editing !== ""}
    <p class="empty">{t("questions.empty")}</p>
  {:else if questions.length > 0}
    <p class="hint">{t("questions.maxTotal", { total: maxTotal })}</p>
  {/if}

  <ul class="items">
    {#each questions as q (q.uuid)}
      {#if editing === q.uuid}
        <li>{@render editor()}</li>
      {:else}
        <li class="item">
          <span class="code">{q.customId}</span>
          <div class="body">
            {#if q.dimension}<span class="tag">{q.dimension}</span>{/if}
            <strong>{q.question}</strong>
            <ul class="opts">
              {#each q.options as o, i (i)}
                <li><span class="mono">{q.labels[i] ?? o.score}</span> {o.description ?? ""}</li>
              {/each}
            </ul>
          </div>
          <div class="tools">
            <button class="btn link" onclick={() => startEdit(q)}>{t("common.edit")}</button>
            <button class="btn link danger" onclick={() => remove(q)}>{t("common.delete")}</button>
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

  .options {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.5rem 0.7rem;
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    align-items: flex-start;
  }

  .option {
    display: flex;
    gap: 0.4rem;
    width: 100%;
  }

  .score {
    width: 6rem;
    flex: none;
  }

  .desc {
    flex: 1;
  }

  .opts {
    margin: 0.3rem 0 0;
    padding-left: 1rem;
    font-size: 0.9rem;
  }

  .opts .mono {
    font-weight: 600;
    margin-right: 0.3rem;
  }
</style>
