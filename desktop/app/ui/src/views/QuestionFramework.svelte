<script lang="ts">
  import { api } from "../lib/api";
  import { app, refreshProject, showError } from "../lib/app.svelte";
  import { errorText, t } from "../i18n/index.svelte";
  import type {
    ApiSource,
    DateNote,
    FrameworkDefinition,
    FrameworkView,
    ProjectFramework,
    Syntax,
  } from "../lib/types";

  const MAX_ELEMENTS = 12;
  const SYNTAX_LABEL: Record<Syntax, string> = {
    generic: "Generic boolean",
    scopus: "Scopus",
    ieee: "IEEE Xplore",
    pubmed: "PubMed",
    openalex: "OpenAlex",
  };
  const SYNTAX_API: Record<Syntax, ApiSource | null> = {
    generic: null,
    scopus: "scopus",
    ieee: "ieee",
    pubmed: "pubmed",
    openalex: "openalex",
  };

  interface EditableElement {
    key: string;
    label: string;
    description: string;
    keywords: string;
    not_applicable: boolean;
    search: boolean;
  }

  interface Form {
    framework: string;
    elements: EditableElement[];
    dateLimit: boolean;
    dateFrom: string;
    dateTo: string;
  }

  let definitions = $state<FrameworkDefinition[]>([]);
  let view = $state<FrameworkView | null>(null);
  let form = $state<Form>({ framework: "", elements: [], dateLimit: false, dateFrom: "", dateTo: "" });
  let busy = $state(false);
  let error = $state<string | null>(null);
  let saved = $state(false);
  let copied = $state<Syntax | null>(null);

  const definition = $derived(definitions.find((d) => d.key === form.framework) ?? null);
  const isCustom = $derived(form.framework === "custom");
  const dirty = $derived(view !== null && JSON.stringify(form) !== JSON.stringify(formFrom(view.framework)));

  $effect(() => {
    Promise.all([api.frameworkDefinitions(), api.getFramework()])
      .then(([defs, current]) => {
        definitions = defs;
        view = current;
        form = formFrom(current.framework);
      })
      .catch(showError);
  });

  function formFrom(fw: ProjectFramework): Form {
    return {
      framework: fw.framework ?? "",
      elements: fw.elements.map((e) => ({ ...e, keywords: e.keywords.join("; ") })),
      dateLimit: fw.dateLimit,
      dateFrom: fw.dateFrom ?? "",
      dateTo: fw.dateTo ?? "",
    };
  }

  function blank(key: string, label: string, search: boolean): EditableElement {
    return { key, label, description: "", keywords: "", not_applicable: false, search };
  }

  /** Troca de framework: os elementos de mesma chave são mantidos. */
  function frameworkChanged() {
    const previous = form.elements;
    if (form.framework === "custom") {
      form.elements = previous.length ? previous : [blank("", "", true)];
      return;
    }
    const def = definitions.find((d) => d.key === form.framework);
    form.elements = (def?.elements ?? []).map((d) => {
      const kept = previous.find((p) => p.key === d.key);
      return kept ? { ...kept, label: d.label } : blank(d.key, d.label, d.search);
    });
  }

  function addElement() {
    if (form.elements.length < MAX_ELEMENTS) form.elements.push(blank("", "", true));
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    error = null;
    saved = false;
    try {
      view = await api.saveFramework({
        framework: form.framework || null,
        elements: form.elements.map((e) => ({ ...e })),
        dateLimit: form.dateLimit,
        dateFrom: form.dateFrom || null,
        dateTo: form.dateTo || null,
      });
      form = formFrom(view.framework);
      saved = true;
      await refreshProject();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  function noteText(note: DateNote): string {
    switch (note.kind) {
      case "scopusYears":
        return t("drafts.note.scopus", { years: note.years }) +
          (note.wholeYears ? "" : " " + t("drafts.note.yearsOnlyScopus"));
      case "pubmedRange":
        return t("drafts.note.pubmed");
      case "ieeeFilter":
        return t("drafts.note.ieee", { years: note.years }) +
          (note.wholeYears ? "" : " " + t("drafts.note.yearsOnlyIeee"));
      case "openalexFilter":
        return t("drafts.note.openalex", { from: note.from, to: note.to });
      case "generic":
        return t("drafts.note.generic", { from: note.from, to: note.to });
    }
  }

  async function copy(syntax: Syntax, text: string) {
    try {
      await navigator.clipboard.writeText(text);
      copied = syntax;
      setTimeout(() => (copied = copied === syntax ? null : copied), 1500);
    } catch (err) {
      showError(err);
    }
  }

  function useDraft(syntax: Syntax, text: string) {
    app.draftSearchString = {
      database: syntax === "generic" ? "" : SYNTAX_LABEL[syntax],
      apiSource: SYNTAX_API[syntax],
      string: text,
    };
    app.step = "searchStrings";
  }
</script>

<div class="page">
  <div>
    <h1>{t("step.questionFramework")}</h1>
    <p class="lead">{t("framework.lead")}</p>
  </div>

  {#if view}
    <form class="page" onsubmit={save}>
      <label class="field">
        <span>{t("framework.choose")}</span>
        <select bind:value={form.framework} onchange={frameworkChanged}>
          <option value="">{t("framework.none")}</option>
          {#each definitions as d (d.key)}
            <option value={d.key}>{d.name} — {d.typicalUse}</option>
          {/each}
        </select>
      </label>

      {#if form.framework}
        <ul class="items">
          {#each form.elements as element, i (i)}
            <li class="element card">
              <div class="element-head">
                {#if isCustom}
                  <input
                    type="text"
                    class="key"
                    bind:value={element.key}
                    maxlength="10"
                    placeholder={t("framework.key")}
                    aria-label={t("framework.key")}
                  />
                  <input
                    type="text"
                    bind:value={element.label}
                    maxlength="100"
                    placeholder={t("framework.label")}
                    aria-label={t("framework.label")}
                  />
                  <button type="button" class="btn link danger" onclick={() => form.elements.splice(i, 1)}>
                    {t("common.remove")}
                  </button>
                {:else}
                  <span class="code">{element.key}</span>
                  <strong>{element.label}</strong>
                {/if}
              </div>
              <label class="check">
                <input type="checkbox" bind:checked={element.not_applicable} />
                <span>{t("framework.notApplicable")}</span>
              </label>
              {#if !element.not_applicable}
                <label class="field">
                  <span>{t("framework.description")}</span>
                  <textarea bind:value={element.description} rows="2"></textarea>
                </label>
                <label class="field">
                  <span>{t("framework.keywords")}</span>
                  <textarea bind:value={element.keywords} rows="2" class="mono"></textarea>
                  <small>{t("framework.keywordsHint")}</small>
                </label>
                <label class="check">
                  <input type="checkbox" bind:checked={element.search} />
                  <span>{t("framework.search")}</span>
                </label>
              {/if}
            </li>
          {/each}
        </ul>
        {#if isCustom && form.elements.length < MAX_ELEMENTS}
          <div><button type="button" class="btn" onclick={addElement}>{t("framework.addElement")}</button></div>
        {/if}
        {#if definition && !isCustom}
          <small class="hint">{t("framework.standardHint")}</small>
        {/if}
      {/if}

      <fieldset>
        <legend>{t("framework.dateRange")}</legend>
        <label class="check">
          <input type="checkbox" bind:checked={form.dateLimit} />
          <span>{t("framework.dateLimit")}</span>
        </label>
        <div class="row">
          <label class="field">
            <span>{t("framework.dateFrom")}</span>
            <input type="date" bind:value={form.dateFrom} required={form.dateLimit} />
          </label>
          <label class="field">
            <span>{t("framework.dateTo")}</span>
            <input type="date" bind:value={form.dateTo} min={form.dateFrom || undefined} required={form.dateLimit} />
          </label>
        </div>
        <small class="hint">{t("framework.dateHint")}</small>
      </fieldset>

      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}
      <div class="actions">
        <button type="submit" class="btn primary" disabled={busy || !dirty}>
          {busy ? t("common.saving") : t("common.save")}
        </button>
        {#if saved && !dirty}
          <span class="ok">{t("common.saved")}</span>
        {/if}
      </div>
    </form>

    {#if view.text}
      <details class="card">
        <summary>{t("framework.promptText")}</summary>
        <p class="hint">{t("framework.promptTextHint")}</p>
        <pre class="mono">{view.text}</pre>
      </details>
    {/if}

    <section class="drafts">
      <h2>{t("drafts.title")}</h2>
      <p class="lead">{t("drafts.lead")}</p>
      {#if dirty}
        <p class="warning">{t("drafts.unsaved")}</p>
      {/if}
      {#if view.drafts.drafts.length === 0}
        <p class="empty">{t("drafts.none")}</p>
      {:else}
        <p class="hint">
          {t("drafts.used", { elements: view.drafts.used.join(", ") })}
          {#if view.drafts.skipped.length}
            · {t("drafts.skipped", { elements: view.drafts.skipped.join(", ") })}
          {/if}
        </p>
        {#each view.drafts.drafts as draft (draft.syntax)}
          <div class="card draft">
            <div class="draft-head">
              <h3>{SYNTAX_LABEL[draft.syntax]}</h3>
              <div class="actions">
                <button class="btn link" onclick={() => copy(draft.syntax, draft.text)}>
                  {copied === draft.syntax ? t("common.copied") : t("common.copy")}
                </button>
                <button class="btn" onclick={() => useDraft(draft.syntax, draft.text)}>
                  {t("drafts.use")}
                </button>
              </div>
            </div>
            <pre class="mono">{draft.text}</pre>
            {#if draft.dateNote}
              <small class="hint">{noteText(draft.dateNote)}</small>
            {/if}
          </div>
        {/each}
      {/if}
    </section>
  {/if}
</div>

<style>
  .element {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    padding: 0.9rem 1rem;
  }

  .element-head {
    display: flex;
    gap: 0.6rem;
    align-items: center;
  }

  .element-head .key {
    width: 6rem;
  }

  .check {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    cursor: pointer;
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

  input[type="date"] {
    padding: 0.4rem 0.6rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  details summary {
    cursor: pointer;
    font-weight: 600;
  }

  details pre,
  .draft pre {
    margin: 0.5rem 0 0;
  }

  .drafts {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    margin-top: 0.5rem;
  }

  .draft-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
</style>
