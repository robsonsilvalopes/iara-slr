<script lang="ts">
  import { onMount } from "svelte";
  import { api, isCommandError } from "../lib/api";
  import { app, goBack, openSettings } from "../lib/app.svelte";
  import { errorText, formatDate, t } from "../i18n/index.svelte";
  import ModelTestDialog from "../lib/ModelTestDialog.svelte";
  import { formatBytes, formatContext, formatPrice } from "../lib/models";
  import type {
    AvailableModel,
    CatalogEntry,
    CatalogView,
    EffortLevels,
    OllamaView,
    Provider,
  } from "../lib/types";

  type Sort = "name" | "newest" | "priceInput" | "context";
  const PAGE = 100;

  let mine = $state<AvailableModel[]>([]);
  let mineError = $state<string | null>(null);
  let busyKey = $state<string | null>(null);
  let testing = $state<AvailableModel | null>(null);

  let ollama = $state<OllamaView | null>(null);
  let ollamaError = $state<string | null>(null);
  let ollamaLoading = $state(false);

  let catalog = $state<CatalogView | null>(null);
  let catalogError = $state<string | null>(null);
  let catalogLoading = $state(false);
  let search = $state("");
  let sort = $state<Sort>("name");
  let onlyFree = $state(false);
  let onlyEffort = $state(false);
  let shown = $state(PAGE);

  const hasKey = $derived(
    app.settings?.secrets.find((s) => s.key === "openRouterApiKey")?.saved ?? false,
  );
  const mineKeys = $derived(new Set(mine.map((m) => `${m.provider}:${m.modelId}`)));
  const isMine = (provider: Provider, id: string) => mineKeys.has(`${provider}:${id}`);

  const filtered = $derived.by(() => {
    if (!catalog) return [];
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    const list = catalog.models.filter((m) => {
      if (onlyFree && !(m.priceInput === 0 && m.priceOutput === 0)) return false;
      if (onlyEffort && m.effort.levels.length === 0) return false;
      const text = `${m.id} ${m.name}`.toLowerCase();
      return words.every((w) => text.includes(w));
    });
    const price = (m: CatalogEntry) => m.priceInput ?? Number.POSITIVE_INFINITY;
    const by: Record<Sort, (a: CatalogEntry, b: CatalogEntry) => number> = {
      name: (a, b) => a.name.localeCompare(b.name),
      newest: (a, b) => (b.created ?? 0) - (a.created ?? 0),
      priceInput: (a, b) => price(a) - price(b) || a.name.localeCompare(b.name),
      context: (a, b) => (b.contextLength ?? 0) - (a.contextLength ?? 0),
    };
    return list.sort(by[sort]);
  });

  // Filtro novo: volta para a primeira página.
  $effect(() => {
    void search;
    void sort;
    void onlyFree;
    void onlyEffort;
    shown = PAGE;
  });

  function effortText(effort: EffortLevels): string {
    return effort.levels.length ? effort.levels.join(", ") : "—";
  }

  async function loadMine() {
    try {
      mine = await api.availableModels();
    } catch (err) {
      mineError = errorText(err);
    }
  }

  async function loadOllama() {
    ollamaLoading = true;
    ollamaError = null;
    try {
      ollama = await api.ollamaModels();
    } catch (err) {
      ollama = null;
      ollamaError =
        isCommandError(err) && err.code === "llmNetwork"
          ? t("models.ollama.notRunning", { url: app.settings?.ollamaUrl ?? "" })
          : errorText(err);
    } finally {
      ollamaLoading = false;
    }
  }

  async function loadCatalog(refresh: boolean) {
    catalogLoading = true;
    catalogError = null;
    try {
      catalog = await api.openRouterCatalog(refresh);
      if (catalog.refreshError) catalogError = errorText(catalog.refreshError);
    } catch (err) {
      catalogError = errorText(err);
    } finally {
      catalogLoading = false;
    }
  }

  async function add(provider: Provider, id: string) {
    busyKey = `${provider}:${id}`;
    mineError = null;
    try {
      mine = await api.addAvailableModel(provider, id);
    } catch (err) {
      mineError = errorText(err);
    } finally {
      busyKey = null;
    }
  }

  async function remove(model: AvailableModel) {
    busyKey = `${model.provider}:${model.modelId}`;
    mineError = null;
    try {
      mine = await api.removeAvailableModel(model.provider, model.modelId);
    } catch (err) {
      mineError = errorText(err);
    } finally {
      busyKey = null;
    }
  }

  onMount(() => {
    void loadMine();
    void loadOllama();
    void loadCatalog(false);
  });
</script>

<div class="models">
  <div class="head">
    <div>
      <h1>{t("models.title")}</h1>
      <p class="lead">{t("models.lead")}</p>
    </div>
    <button class="btn" onclick={goBack}>{t("common.back")}</button>
  </div>

  <!-- Meus modelos -->
  <section class="card">
    <h2>{t("models.mine")}</h2>
    {#if mineError}<p class="error" role="alert">{mineError}</p>{/if}
    {#if mine.length === 0}
      <p class="empty">{t("models.mineEmpty")}</p>
    {:else}
      <table>
        <thead>
          <tr>
            <th>{t("models.col.model")}</th>
            <th>{t("models.col.price")}</th>
            <th>{t("models.col.context")}</th>
            <th>{t("models.effort")}</th>
            <th><span class="sr-only">{t("models.col.actions")}</span></th>
          </tr>
        </thead>
        <tbody>
          {#each mine as model (`${model.provider}:${model.modelId}`)}
            <tr>
              <td>
                <div class="name">{model.name}</div>
                <div class="sub">
                  <span class="tag">{model.provider === "openRouter" ? "OpenRouter" : "Ollama"}</span>
                  <span class="mono">{model.modelId}</span>
                </div>
              </td>
              <td class="nowrap">
                {#if model.provider === "ollama"}
                  {t("models.local")}
                {:else if model.priceInput === 0 && model.priceOutput === 0}
                  <span class="ok">{t("models.free")}</span>
                {:else}
                  <div>{t("models.in")} {formatPrice(model.priceInput)}</div>
                  <div>{t("models.out")} {formatPrice(model.priceOutput)}</div>
                {/if}
              </td>
              <td>{formatContext(model.contextLength)}</td>
              <td class="effort">{effortText(model.effort)}</td>
              <td class="tools">
                <button class="btn" onclick={() => (testing = model)}>{t("models.test.open")}</button>
                <button
                  class="btn link danger"
                  disabled={busyKey === `${model.provider}:${model.modelId}`}
                  onclick={() => remove(model)}
                >
                  {t("common.remove")}
                </button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </section>

  <!-- Ollama -->
  <section class="card">
    <div class="section-head">
      <div>
        <h2>{t("models.ollama.title")}</h2>
        <p class="hint">{t("models.ollama.hint", { url: ollama?.url ?? app.settings?.ollamaUrl ?? "" })}</p>
      </div>
      <button class="btn" disabled={ollamaLoading} onclick={loadOllama}>
        {ollamaLoading ? t("models.loading") : t("models.refresh")}
      </button>
    </div>
    {#if ollamaError}
      <p class="warning" role="status">
        {ollamaError}
        <button class="btn link" onclick={openSettings}>{t("nav.settings")}</button>
      </p>
    {:else if ollama && ollama.models.length === 0}
      <p class="empty">{t("models.ollama.empty")}</p>
    {:else if ollama}
      <table>
        <thead>
          <tr>
            <th>{t("models.col.model")}</th>
            <th>{t("models.col.size")}</th>
            <th>{t("models.col.params")}</th>
            <th><span class="sr-only">{t("models.col.actions")}</span></th>
          </tr>
        </thead>
        <tbody>
          {#each ollama.models as model (model.name)}
            <tr>
              <td>
                <div class="name mono">{model.name}</div>
                {#if model.modifiedAt}
                  <div class="sub">{formatDate(model.modifiedAt)}</div>
                {/if}
              </td>
              <td class="nowrap">{formatBytes(model.size)}</td>
              <td>{[model.parameterSize, model.quantization].filter(Boolean).join(" · ") || "—"}</td>
              <td class="tools">
                {#if isMine("ollama", model.name)}
                  <span class="ok">{t("models.added")}</span>
                {:else}
                  <button
                    class="btn"
                    disabled={busyKey === `ollama:${model.name}`}
                    onclick={() => add("ollama", model.name)}
                  >
                    {t("models.use")}
                  </button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </section>

  <!-- OpenRouter -->
  <section class="card">
    <div class="section-head">
      <div>
        <h2>{t("models.openRouter.title")}</h2>
        <p class="hint">
          {#if catalog}
            {t("models.openRouter.fetched", { count: catalog.models.length, date: formatDate(catalog.fetchedAt) })}
          {:else}
            {t("models.openRouter.hint")}
          {/if}
        </p>
      </div>
      <button class="btn" disabled={catalogLoading} onclick={() => loadCatalog(true)}>
        {catalogLoading ? t("models.loading") : t("models.refresh")}
      </button>
    </div>
    {#if !hasKey}
      <p class="warning">
        {t("models.openRouter.noKey")}
        <button class="btn link" onclick={openSettings}>{t("nav.settings")}</button>
      </p>
    {/if}
    {#if catalogError}<p class="error" role="alert">{catalogError}</p>{/if}

    {#if catalog}
      <div class="filters">
        <input
          type="search"
          bind:value={search}
          placeholder={t("models.openRouter.search")}
          aria-label={t("models.openRouter.search")}
        />
        <select bind:value={sort} aria-label={t("models.sort")}>
          <option value="name">{t("models.sort.name")}</option>
          <option value="newest">{t("models.sort.newest")}</option>
          <option value="priceInput">{t("models.sort.priceInput")}</option>
          <option value="context">{t("models.sort.context")}</option>
        </select>
        <label class="check"><input type="checkbox" bind:checked={onlyFree} /> {t("models.onlyFree")}</label>
        <label class="check"><input type="checkbox" bind:checked={onlyEffort} /> {t("models.onlyEffort")}</label>
      </div>
      <p class="hint">{t("models.openRouter.showing", { shown: Math.min(shown, filtered.length), total: filtered.length })}</p>
      <table>
        <thead>
          <tr>
            <th>{t("models.col.model")}</th>
            <th>{t("models.col.price")}</th>
            <th>{t("models.col.context")}</th>
            <th>{t("models.effort")}</th>
            <th><span class="sr-only">{t("models.col.actions")}</span></th>
          </tr>
        </thead>
        <tbody>
          {#each filtered.slice(0, shown) as model (model.id)}
            <tr>
              <td>
                <div class="name">{model.name}</div>
                <div class="sub mono">{model.id}</div>
                {#if model.description}
                  <div class="desc">{model.description}</div>
                {/if}
              </td>
              <td class="nowrap">
                {#if model.priceInput === 0 && model.priceOutput === 0}
                  <span class="ok">{t("models.free")}</span>
                {:else}
                  <div>{t("models.in")} {formatPrice(model.priceInput)}</div>
                  <div>{t("models.out")} {formatPrice(model.priceOutput)}</div>
                {/if}
              </td>
              <td>{formatContext(model.contextLength)}</td>
              <td class="effort">{effortText(model.effort)}</td>
              <td class="tools">
                {#if isMine("openRouter", model.id)}
                  <span class="ok">{t("models.added")}</span>
                {:else}
                  <button
                    class="btn"
                    disabled={busyKey === `openRouter:${model.id}`}
                    onclick={() => add("openRouter", model.id)}
                  >
                    {t("models.use")}
                  </button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if shown < filtered.length}
        <button class="btn more" onclick={() => (shown += PAGE)}>{t("models.showMore")}</button>
      {/if}
    {:else if catalogLoading}
      <p class="muted">{t("models.loading")}</p>
    {/if}
  </section>
</div>

{#if testing}
  <ModelTestDialog model={testing} onclose={() => (testing = null)} />
{/if}

<style>
  .models {
    max-width: 1100px;
    margin: 0 auto;
    padding: 1.5rem;
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  .head,
  .section-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 1rem;
  }

  h2 {
    margin: 0;
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  table {
    width: 100%;
    border-collapse: collapse;
  }

  th {
    text-align: left;
    font-weight: 600;
    color: var(--text-muted);
    font-size: 0.85rem;
    border-bottom: 1px solid var(--border);
    padding: 0.4rem 0.5rem;
  }

  td {
    vertical-align: top;
    border-bottom: 1px solid var(--border);
    padding: 0.55rem 0.5rem;
  }

  .name {
    font-weight: 600;
  }

  .sub {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    color: var(--text-muted);
    font-size: 0.85rem;
    overflow-wrap: anywhere;
  }

  .desc {
    color: var(--text-muted);
    font-size: 0.85rem;
    margin-top: 0.25rem;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .nowrap {
    white-space: nowrap;
  }

  .effort {
    font-size: 0.85rem;
  }

  .tools {
    text-align: right;
    white-space: nowrap;
  }

  .filters {
    display: flex;
    gap: 0.75rem;
    align-items: center;
    flex-wrap: wrap;
  }

  .filters input[type="search"] {
    flex: 1;
    min-width: 14rem;
  }

  .filters select {
    width: auto;
  }

  .check {
    display: flex;
    gap: 0.35rem;
    align-items: center;
    white-space: nowrap;
  }

  .more {
    align-self: center;
  }

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
