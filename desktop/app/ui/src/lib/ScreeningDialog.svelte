<script lang="ts">
  import { api } from "./api";
  import { app } from "./app.svelte";
  import { errorText, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import Modal from "./Modal.svelte";
  import type {
    AvailableModel,
    ReasoningEffort,
    Run,
    RunPhase,
    Scope,
    Screening,
    ScreeningKind,
    ScreeningPhase,
    Template,
  } from "./types";

  interface Props {
    /** Initial or final selection, extraction, or quality: defines the templates and whether there is a scope. */
    phase?: ScreeningPhase | RunPhase;
    /** The sample was already drawn: the screening can cover only the sample. */
    sampleDrawn: boolean;
    /** Initial scope (the calibration card opens it already on the sample). */
    initialScope?: Scope;
    onclose: () => void;
    oncreated: (created: Screening | Run) => void;
  }

  let { phase = "initial", sampleDrawn, initialScope = "all", onclose, oncreated }: Props = $props();

  /** Extraction and quality: no scope and no reasoning effort, as on the web. */
  const isRun = $derived(phase === "extraction" || phase === "quality");

  function today(): string {
    const d = new Date();
    const pad = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  }

  let name = $state(app.settings?.reviewer.name ?? "");
  let kind = $state<ScreeningKind>("human");
  // svelte-ignore state_referenced_locally
  let scope = $state<Scope>(initialScope);
  let modelId = $state("");
  let templateUuid = $state("");
  let temperature = $state("0.1");
  let effort = $state<ReasoningEffort | "">("");
  let date = $state(today());
  let models = $state<AvailableModel[]>([]);
  let templates = $state<Template[]>([]);
  let busy = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    Promise.all([api.availableModels(), api.listTemplates()])
      .then(([m, tpl]) => {
        models = m;
        templates = tpl.filter((x) => x.type === phase);
        templateUuid = templates[0]?.uuid ?? "";
      })
      .catch((err) => (error = errorText(err)));
  });

  const options = $derived(models.filter((m) => m.provider === kind));
  const model = $derived(options.find((m) => m.modelId === modelId) ?? null);

  // Changing the type picks the provider's first model and its default effort.
  $effect(() => {
    if (kind === "human") return;
    if (!options.some((m) => m.modelId === modelId)) modelId = options[0]?.modelId ?? "";
  });
  $effect(() => {
    const levels = kind === "openRouter" && !isRun ? (model?.effort.levels ?? []) : [];
    if (effort !== "" && !levels.includes(effort)) effort = "";
    if (effort === "" && kind === "openRouter" && !isRun && model?.effort.default) effort = model.effort.default;
  });

  // Suggested name for an AI screening: the model and the temperature.
  let touchedName = $state(false);
  $effect(() => {
    if (touchedName) return;
    if (kind === "human") name = app.settings?.reviewer.name ?? "";
    else if (model) name = `${model.name} · T${temperature}${effort ? ` · ${effort}` : ""}`;
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = null;
    try {
      const temp = temperature.trim().replace(",", ".");
      const input = {
        name,
        kind,
        scope: phase === "initial" ? scope : ("all" as Scope),
        modelId: kind === "human" ? null : modelId || null,
        templateUuid: kind === "human" ? null : templateUuid || null,
        temperature: kind === "human" || temp === "" ? null : Number(temp),
        reasoningEffort: kind === "openRouter" && !isRun && effort !== "" ? effort : null,
        date,
      };
      const created =
        phase === "extraction" || phase === "quality"
          ? await api.addRun(phase, input)
          : await api.addScreening(phase, input);
      oncreated(created);
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }
</script>

<Modal title={phase === "extraction" ? t("run.newExtraction") : phase === "quality" ? t("run.newQuality") : t("screening.new")} {onclose} width={620}>
  <form id="screening-form" onsubmit={submit}>
    <div class="kinds" role="radiogroup" aria-label={t("screening.kind")}>
      {#each ["human", "openRouter", "ollama"] as const as k (k)}
        <label class="choice" class:on={kind === k}>
          <input type="radio" name="kind" value={k} checked={kind === k} onchange={() => (kind = k)} />
          {t(`screening.kind.${k}` as MessageKey)}
        </label>
      {/each}
    </div>

    <label class="field">
      <span>{t("screening.name")}</span>
      <input bind:value={name} oninput={() => (touchedName = true)} required maxlength="255" />
    </label>

    {#if sampleDrawn && phase === "initial"}
      <label class="field">
        <span>{t("screening.scope")}</span>
        <select bind:value={scope}>
          <option value="all">{t("screening.scope.all")}</option>
          <option value="sample">{t("screening.scope.sample")}</option>
        </select>
      </label>
    {/if}

    {#if kind !== "human"}
      {#if options.length === 0}
        <p class="warning">{t("screening.noModels")}</p>
      {:else}
        <label class="field">
          <span>{t("screening.model")}</span>
          <select bind:value={modelId} required>
            {#each options as m (m.modelId)}
              <option value={m.modelId}>{m.name}</option>
            {/each}
          </select>
        </label>
      {/if}
      {#if templates.length === 0}
        <p class="warning">
          {phase === "final"
            ? t("screening.noFinalTemplates")
            : phase === "extraction"
              ? t("run.noExtractionTemplates")
              : phase === "quality"
                ? t("run.noQualityTemplates")
                : t("screening.noTemplates")}
        </p>
      {:else}
        <label class="field">
          <span>{t("screening.template")}</span>
          <select bind:value={templateUuid} required>
            {#each templates as tpl (tpl.uuid)}
              <option value={tpl.uuid}>{tpl.name}</option>
            {/each}
          </select>
        </label>
      {/if}
      <div class="row">
        <label class="field">
          <span>{t("screening.temperature")}</span>
          <input bind:value={temperature} inputmode="decimal" />
        </label>
        {#if kind === "openRouter" && !isRun && (model?.effort.levels.length ?? 0) > 0}
          <label class="field">
            <span>{t("screening.effort")}</span>
            <select bind:value={effort}>
              <option value="">{t("screening.effortDefault")}</option>
              {#each model?.effort.levels ?? [] as level (level)}
                <option value={level}>{level}</option>
              {/each}
            </select>
          </label>
        {/if}
      </div>
      <p class="hint">{t("screening.fixedHint")}</p>
      {#if phase !== "initial"}
        <p class="hint">{t("screening.fullTextHint")}</p>
      {/if}
      {#if kind === "openRouter"}
        <p class="hint">
          {model && model.priceInput === 0 && model.priceOutput === 0
            ? t("screening.freeHint")
            : t("screening.costHint")}
        </p>
      {/if}
    {/if}

    <label class="field date">
      <span>{t("screening.date")}</span>
      <input type="date" bind:value={date} required />
    </label>

    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </form>

  {#snippet footer()}
    <button class="btn" onclick={onclose}>{t("common.cancel")}</button>
    <button
      class="btn primary"
      type="submit"
      form="screening-form"
      disabled={busy || (kind !== "human" && (options.length === 0 || templates.length === 0))}
    >
      {kind === "human" ? t("screening.create") : t("screening.createAndRun")}
    </button>
  {/snippet}
</Modal>

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
  }

  .kinds {
    display: flex;
    gap: 0.4rem;
  }

  .choice {
    flex: 1;
    text-align: center;
    padding: 0.45rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    cursor: pointer;
    font-weight: 600;
  }

  .choice input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }

  .choice:focus-within {
    outline: 2px solid var(--focus);
  }

  .choice.on {
    background: var(--accent-soft);
    border-color: var(--accent);
    color: var(--accent);
  }

  .row {
    display: flex;
    gap: 0.8rem;
  }

  .row .field {
    flex: 1;
  }

  .date {
    max-width: 12rem;
  }
</style>
