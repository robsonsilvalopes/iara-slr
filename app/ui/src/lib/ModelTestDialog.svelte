<script lang="ts">
  import { api } from "./api";
  import { errorText, t } from "../i18n/index.svelte";
  import Modal from "./Modal.svelte";
  import { formatCost, formatNumber } from "./models";
  import type { AvailableModel, ModelTestResult, ReasoningEffort } from "./types";

  interface Props {
    model: AvailableModel;
    onclose: () => void;
  }

  let { model, onclose }: Props = $props();

  let prompt = $state(t("models.test.defaultPrompt"));
  let temperature = $state("");
  // svelte-ignore state_referenced_locally
  let effort = $state<ReasoningEffort | "">(model.effort.default ?? "");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let result = $state<ModelTestResult | null>(null);

  async function run(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = null;
    result = null;
    try {
      const temp = temperature.trim().replace(",", ".");
      result = await api.testModel({
        provider: model.provider,
        modelId: model.modelId,
        prompt,
        temperature: temp === "" ? null : Number(temp),
        effort: effort === "" ? null : effort,
      });
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }
</script>

<Modal title={t("models.test.title", { name: model.name })} {onclose} width={760}>
  <form id="model-test" onsubmit={run}>
    <p class="hint">
      {model.provider === "ollama"
        ? t("models.test.hintOllama")
        : model.priceInput === 0 && model.priceOutput === 0
          ? t("models.test.hintOpenRouterFree")
          : t("models.test.hintOpenRouter")}
    </p>
    <label class="field">
      <span>{t("models.test.prompt")}</span>
      <textarea class="mono" rows="5" bind:value={prompt} required></textarea>
    </label>
    <div class="row">
      <label class="field temp">
        <span>{t("models.test.temperature")}</span>
        <input
          type="text"
          inputmode="decimal"
          bind:value={temperature}
          placeholder={model.provider === "openRouter" ? "0.7" : t("models.test.modelDefault")}
        />
      </label>
      {#if model.provider === "openRouter" && model.effort.levels.length > 0}
        <label class="field">
          <span>{t("models.effort")}</span>
          <select bind:value={effort}>
            <option value="">{t("models.effortModel")}</option>
            {#each model.effort.levels as level (level)}
              <option value={level}>{level}</option>
            {/each}
          </select>
        </label>
      {/if}
    </div>
  </form>

  {#if busy}
    <p class="muted" role="status">{t("models.test.running")}</p>
  {/if}
  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}
  {#if result}
    <section class="result" aria-live="polite">
      <h3>{t("models.test.answer")}</h3>
      {#if result.content !== null}
        <pre class="mono answer">{result.content}</pre>
      {:else}
        <p class="warning">{t("models.test.noContent")}</p>
      {/if}
      <dl>
        <dt>{t("models.test.tokens")}</dt>
        <dd>
          {t("models.test.tokensDetail", {
            input: formatNumber(result.inputTokens),
            output: formatNumber(result.outputTokens),
            total: formatNumber(result.totalTokens),
          })}
          {#if result.reasoningTokens !== null}
            · {t("models.test.reasoningTokens", { n: formatNumber(result.reasoningTokens) })}
          {/if}
        </dd>
        {#if model.provider === "openRouter"}
          <dt>{t("models.test.cost")}</dt>
          <dd>{formatCost(result.cost)}</dd>
        {/if}
        <dt>{t("models.test.time")}</dt>
        <dd>{(result.durationMs / 1000).toFixed(1)} s</dd>
        {#if result.model && result.model !== model.modelId}
          <dt>{t("models.test.answeredBy")}</dt>
          <dd class="mono">{result.model}</dd>
        {/if}
      </dl>
      <details>
        <summary>{t("models.test.raw")}</summary>
        <pre class="mono raw">{result.pretty}</pre>
      </details>
    </section>
  {/if}

  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>{t("common.close")}</button>
    <button type="submit" form="model-test" class="btn primary" disabled={busy || !prompt.trim()}>
      {busy ? t("models.test.running") : t("models.test.run")}
    </button>
  {/snippet}
</Modal>

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 0.8rem;
  }

  .temp {
    width: 10rem;
  }

  .result {
    margin-top: 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }

  h3 {
    margin: 0;
    font-size: 1rem;
  }

  .answer,
  .raw {
    margin: 0;
    padding: 0.6rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
    max-height: 16rem;
    overflow: auto;
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.3rem 1rem;
    margin: 0;
  }

  dt {
    color: var(--text-muted);
  }

  dd {
    margin: 0;
  }
</style>
