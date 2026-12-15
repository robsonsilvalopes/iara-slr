<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api } from "./api";
  import { app } from "./app.svelte";
  import { errorText, language, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type { ApiSource, FoundStudy, SearchItem, SearchString, SecretKey } from "./types";
  import Modal from "./Modal.svelte";

  let { onclose, onimported }: { onclose: () => void; onimported: () => void } = $props();

  /** Limit of "Load all", as on the web. */
  const LOAD_ALL_CAP = 2000;
  const SOURCES: { id: ApiSource; label: string }[] = [
    { id: "ieee", label: "IEEE Xplore" },
    { id: "scopus", label: "Scopus" },
    { id: "openalex", label: "OpenAlex" },
    { id: "pubmed", label: "PubMed" },
  ];
  const KEY_FIELDS: Record<ApiSource, { key: SecretKey; required: boolean; help: MessageKey; url: string }[]> = {
    ieee: [{ key: "ieeeApiKey", required: true, help: "search.keyHelp.ieee", url: "https://developer.ieee.org/" }],
    scopus: [
      { key: "scopusApiKey", required: true, help: "search.keyHelp.scopus", url: "https://dev.elsevier.com/" },
      { key: "scopusInstToken", required: false, help: "search.keyHelp.scopusInstToken", url: "" },
    ],
    openalex: [],
    pubmed: [
      {
        key: "pubmedApiKey",
        required: false,
        help: "search.keyHelp.pubmed",
        url: "https://account.ncbi.nlm.nih.gov/settings/",
      },
    ],
  };

  type Row = FoundStudy & { n: number; selected: boolean };
  interface Results {
    stringUuid: string;
    query: string;
    total: number;
    maxResults: number;
    nextPage: number;
    hasMore: boolean;
    items: Row[];
  }

  let strings = $state<SearchString[]>([]);
  let saved = $state<Partial<Record<SecretKey, boolean>>>({});
  let source = $state<ApiSource>("openalex");
  let stringUuid = $state("");
  let query = $state("");
  let keyInputs = $state<Partial<Record<SecretKey, string>>>({});
  let results = $state<Results | null>(null);
  let busy = $state(false);
  let loadingAll = $state(false);
  let stopRequested = false;
  let status = $state("");
  let error = $state<string | null>(null);
  let importMessage = $state<string | null>(null);
  let importError = $state<string | null>(null);
  let hideExisting = $state(false);

  const forSource = $derived(strings.filter((s) => s.apiSource === source));
  const current = $derived(strings.find((s) => s.uuid === stringUuid) ?? null);
  const edited = $derived(current !== null && query.trim() !== current.string.trim());
  const shown = $derived(results ? results.items.filter((i) => !(hideExisting && i.inProject)) : []);
  const selectedCount = $derived(results ? results.items.filter((i) => i.selected).length : 0);
  const inProjectCount = $derived(results ? results.items.filter((i) => i.inProject).length : 0);
  const target = $derived(results ? Math.min(results.total, LOAD_ALL_CAP, results.maxResults) : 0);
  const allShownSelected = $derived(shown.length > 0 && shown.every((i) => i.selected));
  const someShownSelected = $derived(!allShownSelected && shown.some((i) => i.selected));

  async function loadSecrets() {
    const settings = await api.getSettings();
    saved = Object.fromEntries(settings.secrets.map((s) => [s.key, s.saved]));
  }

  $effect(() => {
    Promise.all([api.listSearchStrings(), loadSecrets()])
      .then(([list]) => {
        strings = list;
        // Starts at the first database that has a search string.
        const first = SOURCES.find((s) => list.some((x) => x.apiSource === s.id));
        if (first) pickSource(first.id);
      })
      .catch((err) => (error = errorText(err)));
  });

  function pickSource(id: ApiSource) {
    source = id;
    error = null;
    status = "";
    const first = strings.find((s) => s.apiSource === id);
    pickString(first?.uuid ?? "");
  }

  function pickString(uuid: string) {
    stringUuid = uuid;
    query = strings.find((s) => s.uuid === uuid)?.string ?? "";
  }

  function goToStrings() {
    app.step = "searchStrings";
    onclose();
  }

  /** Saves the keys typed for this database in the vault. */
  async function saveTypedKeys() {
    for (const field of KEY_FIELDS[source]) {
      const value = keyInputs[field.key]?.trim();
      if (value) {
        await api.setSecret(field.key, value);
        keyInputs[field.key] = "";
      }
    }
    await loadSecrets();
  }

  async function removeKey(key: SecretKey) {
    try {
      await api.deleteSecret(key);
      await loadSecrets();
    } catch (err) {
      error = errorText(err);
    }
  }

  function addPage(page: { total: number; page: number; hasMore: boolean; maxResults: number; items: FoundStudy[] }) {
    if (!results) return;
    const offset = results.items.length;
    results.items.push(...page.items.map((item, i) => ({ ...item, n: offset + i + 1, selected: false })));
    results.total = page.total;
    results.maxResults = page.maxResults;
    results.hasMore = page.hasMore;
    results.nextPage = page.page + 1;
  }

  async function run() {
    if (!current || busy) return;
    busy = true;
    error = null;
    importMessage = null;
    importError = null;
    status = t("search.searching");
    try {
      await saveTypedKeys();
      const q = query.trim();
      const page = await api.searchDatabase(current.uuid, q, 1);
      results = { stringUuid: current.uuid, query: q, total: 0, maxResults: 0, nextPage: 1, hasMore: false, items: [] };
      addPage(page);
      status = "";
    } catch (err) {
      results = null;
      status = "";
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function loadMore(): Promise<boolean> {
    if (!results || !results.hasMore) return false;
    busy = true;
    error = null;
    if (!loadingAll) status = t("search.loadingPage", { page: results.nextPage });
    try {
      addPage(await api.searchDatabase(results.stringUuid, results.query, results.nextPage));
      if (!loadingAll) status = "";
      return true;
    } catch (err) {
      status = "";
      error = errorText(err);
      return false;
    } finally {
      busy = false;
    }
  }

  async function loadAll() {
    if (!results || busy) return;
    stopRequested = false;
    loadingAll = true;
    const goal = target;
    while (results.hasMore && results.items.length < goal && !stopRequested) {
      status = t("search.loadedOf", { loaded: results.items.length, target: goal });
      if (!(await loadMore())) break;
    }
    loadingAll = false;
    if (error) status = "";
    else if (stopRequested && results.items.length < goal && results.hasMore) status = t("search.stopped");
    else if (results.items.length < results.total)
      status = t("search.capped", { count: results.items.length, target: goal });
    else status = "";
  }

  function setSelected(predicate: (r: Row) => boolean, value: boolean) {
    results?.items.forEach((r) => {
      if (predicate(r)) r.selected = value;
    });
  }

  function togglePage() {
    const ids = new Set(shown.map((r) => r.n));
    setSelected((r) => ids.has(r.n), !allShownSelected);
  }

  async function importSelected() {
    if (!results || busy) return;
    const chosen = results.items.filter((i) => i.selected);
    if (chosen.length === 0) return;
    busy = true;
    importMessage = null;
    importError = null;
    try {
      const items: SearchItem[] = chosen.map(({ n: _n, selected: _s, inProject: _p, ...item }) => item);
      const result = await api.importSearchResults(results.stringUuid, items);
      chosen.forEach((r) => {
        r.selected = false;
        r.inProject = true;
      });
      importMessage =
        result.skipped > 0
          ? t("search.addedSkipped", { count: result.imported, skipped: result.skipped })
          : t("search.added", { count: result.imported });
      onimported();
    } catch (err) {
      importError = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function open(url: string) {
    try {
      await openUrl(url);
    } catch (err) {
      error = errorText(err);
    }
  }

  const doiUrl = (doi: string) => `https://doi.org/${encodeURIComponent(doi.trim()).replace(/%2F/g, "/")}`;
  const short = (text: string, max: number) => (text.length > max ? `${text.slice(0, max)}…` : text);
  const number = (n: number) => n.toLocaleString(language());
</script>

<Modal title={t("search.title")} {onclose} width={1400}>
  <div class="setup">
    <label class="field">
      <span>{t("search.source")}</span>
      <select value={source} onchange={(e) => pickSource(e.currentTarget.value as ApiSource)} disabled={busy}>
        {#each SOURCES as s (s.id)}
          <option value={s.id}>{s.label}</option>
        {/each}
      </select>
    </label>
    <label class="field grow">
      <span>{t("search.string")}</span>
      <select
        value={stringUuid}
        onchange={(e) => pickString(e.currentTarget.value)}
        disabled={busy || forSource.length === 0}
      >
        {#each forSource as s (s.uuid)}
          <option value={s.uuid}>{s.database} — {short(s.string, 90)}</option>
        {/each}
      </select>
    </label>
  </div>

  {#if forSource.length === 0}
    <p class="warning">
      {t("search.noString")}
      <button class="btn link" onclick={goToStrings}>{t("import.goToStrings")}</button>
    </p>
  {:else}
    <label class="field">
      <span>{t("search.query")}</span>
      <textarea class="mono" rows="3" bind:value={query} disabled={busy}></textarea>
      <small>{t(`search.syntax.${source}` as MessageKey)}</small>
      {#if edited}<small class="warning">{t("search.edited")}</small>{/if}
    </label>

    {#if KEY_FIELDS[source].length === 0}
      <p class="hint">{t("search.noKey")}</p>
    {:else}
      <div class="keys">
        {#each KEY_FIELDS[source] as f (f.key)}
          <label class="field">
            <span>
              {t(`settings.${f.key}` as MessageKey)}
              {#if f.required}<span class="required">*</span>{:else}<span class="muted">{t("search.keyOptional")}</span>{/if}
            </span>
            <input
              type="password"
              autocomplete="off"
              maxlength="255"
              bind:value={keyInputs[f.key]}
              placeholder={saved[f.key] ? t("secret.placeholderReplace") : t("secret.placeholderNew")}
              disabled={busy}
            />
            <small>
              {t(f.help)}
              {#if f.url}<button class="btn link small" onclick={() => open(f.url)}>{f.url.replace(/^https:\/\//, "")}</button>{/if}
              {#if saved[f.key]}
                <span class="ok">{t("search.keySaved")}</span>
                <button class="btn link small danger" onclick={() => removeKey(f.key)} disabled={busy}>{t("secret.remove")}</button>
              {/if}
            </small>
          </label>
        {/each}
      </div>
    {/if}

    <div class="actions">
      <button class="btn primary" onclick={run} disabled={busy || !current || !query.trim()}>{t("search.run")}</button>
      {#if status}<span class="muted">{status}</span>{/if}
    </div>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if results}
    <p class="summary">
      <strong>
        {t("search.summary", { total: number(results.total), loaded: number(results.items.length) })}{#if inProjectCount > 0}{t("search.summaryInProject", { count: inProjectCount })}{/if}{t("search.summarySelected", { count: selectedCount })}
      </strong>
    </p>
    <div class="toolbar">
      <button class="btn small" onclick={() => loadMore()} disabled={busy || !results.hasMore}>{t("search.loadMore")}</button>
      {#if loadingAll}
        <button class="btn small danger" onclick={() => (stopRequested = true)}>{t("search.stop")}</button>
      {:else}
        <button class="btn small" onclick={loadAll} disabled={busy || !results.hasMore || results.items.length >= target}>
          {results.total > target
            ? t("search.loadAllMax", { count: number(target) })
            : t("search.loadAll", { count: number(target) })}
        </button>
      {/if}
      <span class="spacer"></span>
      <button class="btn small" onclick={() => setSelected(() => true, true)} disabled={busy}>{t("search.selectAll")}</button>
      <button class="btn small" onclick={() => setSelected((r) => !r.inProject, true)} disabled={busy}>{t("search.selectNew")}</button>
      <button class="btn small" onclick={() => setSelected(() => true, false)} disabled={busy}>{t("search.clear")}</button>
      <label class="check"><input type="checkbox" bind:checked={hideExisting} /> {t("search.hideExisting")}</label>
    </div>

    <div class="results">
      <table>
        <thead>
          <tr>
            <th class="c-check">
              <input
                type="checkbox"
                checked={allShownSelected}
                indeterminate={someShownSelected}
                onchange={togglePage}
                aria-label={t("search.selectPage")}
                title={t("search.selectPage")}
              />
            </th>
            <th class="c-n">#</th>
            <th>{t("studies.col.title")}</th>
            <th class="c-authors">{t("search.col.authors")}</th>
            <th class="c-year">{t("studies.col.year")}</th>
            <th class="c-venue">{t("search.col.venue")}</th>
            <th class="c-type">{t("search.col.type")}</th>
            <th class="c-doi">{t("studies.col.doi")}</th>
          </tr>
        </thead>
        <tbody>
          {#each shown as r (r.n)}
            <tr class:selected={r.selected}>
              <td><input type="checkbox" bind:checked={r.selected} aria-label={r.name ?? t("search.untitled")} /></td>
              <td class="muted">{r.n}</td>
              <td>
                {#if r.link}
                  <button class="btn link title" onclick={() => r.link && open(r.link)}>{r.name ?? t("search.untitled")}</button>
                {:else}
                  {r.name ?? t("search.untitled")}
                {/if}
                {#if r.inProject}<span class="tag in-project">{t("search.inProject")}</span>{/if}
                {#if r.abstract}
                  <details>
                    <summary>{t("search.abstract")}</summary>
                    <p>{r.abstract}</p>
                  </details>
                {/if}
                {#if r.keywords}<div class="kw muted">{short(r.keywords, 160)}</div>{/if}
              </td>
              <td class="small"><div class="clamp" title={r.authors ?? ""}>{r.authors ?? ""}</div></td>
              <td class="small">{r.year ?? ""}</td>
              <td class="small">{r.journalConference ?? ""}</td>
              <td class="small">{r.documentType ?? ""}</td>
              <td class="small">
                {#if r.doi}<button class="btn link doi" onclick={() => r.doi && open(doiUrl(r.doi))}>{r.doi}</button>{/if}
              </td>
            </tr>
          {:else}
            <tr><td colspan="8" class="none muted">{t("search.none")}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}

  {#snippet footer()}
    {#if importMessage}<span class="ok status">{importMessage}</span>{/if}
    {#if importError}<span class="error status" role="alert">{importError}</span>{/if}
    <button class="btn" onclick={onclose}>{t("common.close")}</button>
    <button class="btn primary" onclick={importSelected} disabled={busy || selectedCount === 0}>
      {t("search.add", { count: selectedCount })}
    </button>
  {/snippet}
</Modal>

<style>
  .setup {
    display: flex;
    gap: 1rem;
    flex-wrap: wrap;
  }

  .setup .field {
    min-width: 12rem;
  }

  .grow {
    flex: 1;
  }

  textarea {
    font-size: 0.85rem;
  }

  .keys {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(20rem, 1fr));
    gap: 1rem;
  }

  .required {
    color: var(--danger);
  }

  .btn.small {
    font-size: 0.85rem;
    padding: 0.25rem 0.6rem;
  }

  .btn.link.small {
    padding: 0;
    font-size: inherit;
  }

  .summary {
    margin: 1rem 0 0.5rem;
  }

  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }

  .toolbar .spacer {
    flex: 1;
  }

  .check {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    font-size: 0.85rem;
  }

  .results {
    margin-top: 0.6rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    max-height: max(300px, calc(100vh - 400px));
    overflow: auto;
  }

  table {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
    font-size: 0.88rem;
  }

  th,
  td {
    text-align: left;
    padding: 0.4rem 0.5rem;
    border-bottom: 1px solid var(--border);
    vertical-align: top;
  }

  thead th {
    position: sticky;
    top: 0;
    z-index: 1;
    background: var(--surface-2);
  }

  tr.selected td {
    background: var(--accent-soft);
  }

  .c-check {
    width: 2rem;
  }

  .c-n {
    width: 2.8rem;
  }

  .c-authors {
    width: 17%;
  }

  .c-year {
    width: 3.5rem;
  }

  .c-venue {
    width: 15%;
  }

  .c-type {
    width: 7rem;
  }

  .c-doi {
    width: 11rem;
  }

  .small {
    font-size: 0.8rem;
  }

  .clamp {
    max-height: 4.5em;
    overflow: hidden;
  }

  .title,
  .doi {
    display: inline;
    padding: 0;
    text-align: left;
    white-space: normal;
  }

  .title {
    font-weight: 500;
  }

  .doi {
    word-break: break-all;
  }

  .in-project {
    margin-left: 0.4rem;
    background: color-mix(in srgb, #f2b134 20%, transparent);
    color: #8a5d00;
  }

  details {
    margin-top: 0.25rem;
    font-size: 0.82rem;
    color: var(--text-muted);
  }

  details p {
    margin: 0.25rem 0 0;
  }

  .kw {
    font-size: 0.78rem;
    margin-top: 0.2rem;
  }

  .none {
    text-align: center;
    padding: 1.5rem;
  }

  .status {
    margin-right: auto;
  }
</style>
