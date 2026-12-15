<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api } from "./api";
  import { openSettings, showError } from "./app.svelte";
  import { errorText, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type { OpenAccessStatus, PdfSearchItem } from "./types";
  import BulkPdfDialog from "./BulkPdfDialog.svelte";
  import Modal from "./Modal.svelte";

  interface Props {
    onclose: () => void;
    /** A PDF was added to the project (search or bulk upload). */
    onchange: () => void;
  }

  let { onclose, onchange }: Props = $props();

  let status = $state<OpenAccessStatus | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let bulk = $state(false);
  let onlyProblems = $state(false);
  let lastFound = -1;

  const search = $derived(status?.search ?? null);
  const running = $derived(!!search && search.counts.pending + search.counts.running > 0);
  const items = $derived(
    (search?.items ?? []).filter((i) => !onlyProblems || i.state === "failed" || i.result?.status === "notFound"),
  );

  async function load() {
    try {
      const next = await api.openAccessStatus();
      status = next;
      const found = next.search?.items.filter((i) => i.result?.status === "found").length ?? 0;
      if (lastFound >= 0 && found !== lastFound) onchange();
      lastFound = found;
    } catch (err) {
      error = errorText(err);
    }
  }

  $effect(() => {
    void load();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let pending = false;
    const unlisten = listen("tasks-changed", () => {
      if (pending) return;
      pending = true;
      timer = setTimeout(() => {
        pending = false;
        void load();
      }, 500);
    });
    return () => {
      clearTimeout(timer);
      void unlisten.then((stop) => stop());
    };
  });

  async function start() {
    busy = true;
    error = null;
    try {
      await api.startOpenAccessSearch();
      await load();
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function cancel() {
    busy = true;
    try {
      await api.cancelOpenAccessSearch();
      await load();
    } catch (err) {
      showError(err);
    } finally {
      busy = false;
    }
  }

  async function open(url: string) {
    try {
      await openUrl(url);
    } catch (err) {
      showError(err);
    }
  }

  function settings() {
    onclose();
    openSettings();
  }

  function stateText(item: PdfSearchItem): string {
    const r = item.result;
    if (item.state === "failed") return t("oa.state.failed");
    if (item.state === "cancelled") return t("oa.state.cancelled");
    if (!r) return item.state === "running" ? t("oa.state.running") : t("oa.state.pending");
    if (r.status === "found") return t("oa.state.found");
    if (r.status === "skipped") return t(`oa.skipped.${r.reason}` as MessageKey);
    return t("oa.state.notFound");
  }

  function detailText(item: PdfSearchItem): string {
    const r = item.result;
    if (item.state === "failed") return item.error ?? "";
    if (!r) return "";
    if (r.status === "found") return t("oa.foundVia", { source: r.source, size: (r.size / 1024 / 1024).toFixed(1) });
    if (r.status === "notFound") {
      if (r.reason.code === "blocked") return t("oa.reason.blocked", { count: r.reason.tried });
      return t(`oa.reason.${r.reason.code}` as MessageKey);
    }
    return "";
  }

  function host(url: string): string {
    try {
      return new URL(url).hostname.replace(/^www\./, "");
    } catch {
      return url;
    }
  }
</script>

<Modal title={t("oa.title")} {onclose} width={860}>
  <p class="hint">{t("oa.hint")}</p>

  {#if status}
    {@const c = status.counts}
    <p class="summary">
      <span class="tag">{t("oa.count.final", { count: c.finalSelection })}</span>
      <span class="tag in">{t("oa.count.withPdf", { count: c.withPdf })}</span>
      <span class="tag">{t("oa.count.searchable", { count: c.searchable })}</span>
      {#if c.withoutDoi > 0}<span class="tag warn">{t("oa.count.withoutDoi", { count: c.withoutDoi })}</span>{/if}
    </p>
    <p class="muted small">{t("oa.sources", { list: status.sources.join(", ") })}</p>
    {#if !status.hasEmail || !status.hasCoreKey}
      <p class="note">
        {#if !status.hasEmail}{t("oa.noEmail")}{/if}
        {#if !status.hasCoreKey}{t("oa.noCoreKey")}{/if}
        <button class="btn link" onclick={settings}>{t("oa.openSettings")}</button>
      </p>
    {/if}

    <div class="actions">
      {#if running}
        <button class="btn" onclick={cancel} disabled={busy}>{t("oa.cancel")}</button>
        <span class="muted">{t("oa.progress", { done: search!.counts.done + search!.counts.failed + search!.counts.cancelled, total: search!.items.length })}</span>
      {:else}
        <button class="btn primary" onclick={start} disabled={busy || c.searchable === 0}>{t("oa.start", { count: c.searchable })}</button>
      {/if}
      <button class="btn" onclick={() => (bulk = true)}>{t("oa.bulkUpload")}</button>
    </div>
  {:else if !error}
    <p class="muted">{t("common.loading")}</p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}

  {#if search && search.items.length > 0}
    <div class="list-head">
      <h3>{t("oa.lastSearch")}</h3>
      <label class="check"><input type="checkbox" bind:checked={onlyProblems} /> {t("oa.onlyProblems")}</label>
    </div>
    <div class="results">
      <table>
        <thead>
          <tr>
            <th>{t("studies.col.id")}</th>
            <th>{t("studies.col.title")}</th>
            <th>{t("oa.col.status")}</th>
          </tr>
        </thead>
        <tbody>
          {#each items as item (item.study)}
            {@const r = item.result}
            <tr>
              <td class="id">{item.customId}</td>
              <td class="title" title={item.name}>
                <span class="text">{item.name}</span>
                {#if item.doi}<span class="muted doi">{item.doi}</span>{/if}
              </td>
              <td class="status">
                <span
                  class="badge"
                  class:in={r?.status === "found"}
                  class:out={item.state === "failed" || r?.status === "notFound"}
                >{stateText(item)}</span>
                {#if detailText(item)}<span class="muted small">{detailText(item)}</span>{/if}
                {#if r?.status === "notFound" && r.links.length > 0}
                  <span class="links">
                    {t("oa.openInBrowser")}
                    {#each r.links as link (link.url)}
                      <button class="btn link" onclick={() => open(link.url)} title={link.url}>{host(link.url)}</button>
                    {/each}
                  </span>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}

  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>{t("common.close")}</button>
  {/snippet}
</Modal>

{#if bulk}
  <BulkPdfDialog
    onclose={() => (bulk = false)}
    onchange={() => {
      void load();
      onchange();
    }}
  />
{/if}

<style>
  .summary {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }

  .tag.in {
    background: color-mix(in srgb, var(--ok) 18%, transparent);
    color: var(--ok);
  }

  .tag.warn {
    background: color-mix(in srgb, #f2b134 22%, transparent);
    color: #9a6a00;
  }

  .small {
    font-size: 0.85rem;
  }

  .note {
    font-size: 0.88rem;
    padding: 0.4rem 0.6rem;
    border-radius: var(--radius);
    background: var(--surface-2);
  }

  .note .btn {
    padding-inline: 0.2rem;
  }

  .actions {
    display: flex;
    gap: 0.6rem;
    align-items: center;
    margin: 0.6rem 0;
  }

  .list-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin-top: 0.4rem;
  }

  .list-head h3 {
    font-size: 1rem;
  }

  .check {
    display: flex;
    gap: 0.35rem;
    align-items: center;
    font-size: 0.9rem;
  }

  .results {
    max-height: 22rem;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }

  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.88rem;
  }

  th,
  td {
    text-align: left;
    padding: 0.35rem 0.5rem;
    border-bottom: 1px solid var(--border);
    vertical-align: top;
  }

  th {
    position: sticky;
    top: 0;
    background: var(--surface);
  }

  .id {
    white-space: nowrap;
    font-weight: 600;
  }

  .title {
    max-width: 22rem;
  }

  .title .text,
  .title .doi {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .doi {
    font-size: 0.8rem;
  }

  .status {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    align-items: flex-start;
  }

  .badge {
    font-size: 0.78rem;
    padding: 0.05rem 0.5rem;
    border-radius: 999px;
    background: var(--surface-2);
    color: var(--text-muted);
  }

  .badge.in {
    background: color-mix(in srgb, var(--ok) 18%, transparent);
    color: var(--ok);
  }

  .badge.out {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .links {
    font-size: 0.82rem;
    display: flex;
    flex-wrap: wrap;
    gap: 0.1rem 0.5rem;
    align-items: baseline;
  }

  .links .btn {
    padding-inline: 0;
  }
</style>
