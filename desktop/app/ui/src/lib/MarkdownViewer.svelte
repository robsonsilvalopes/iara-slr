<script lang="ts">
  import { api } from "./api";
  import { errorText, t } from "../i18n/index.svelte";
  import Modal from "./Modal.svelte";

  interface Props {
    uuid: string;
    code: string;
    onclose: () => void;
  }

  let { uuid, code, onclose }: Props = $props();

  let text = $state<string | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    api
      .studyMarkdown(uuid)
      .then((md) => (text = md))
      .catch((err) => (error = errorText(err)));
  });
</script>

<!-- The text appears raw, as the AI receives it. -->
<Modal title={t("markdown.title", { code })} {onclose} width={900}>
  <p class="hint">{t("markdown.hint")}</p>
  {#if error}
    <p class="error" role="alert">{error}</p>
  {:else if text === null}
    <p class="muted">…</p>
  {:else if text.trim() === ""}
    <p class="muted">{t("markdown.empty")}</p>
  {:else}
    <pre class="mono text">{text}</pre>
  {/if}

  {#snippet footer()}
    <button type="button" class="btn" onclick={onclose}>{t("common.close")}</button>
  {/snippet}
</Modal>

<style>
  .text {
    margin: 0;
    max-height: calc(100vh - 16rem);
    overflow: auto;
    padding: 0.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--bg);
    line-height: 1.5;
  }
</style>
