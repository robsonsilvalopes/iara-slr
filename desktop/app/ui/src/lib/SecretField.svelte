<script lang="ts">
  import { api } from "./api";
  import { applySettings } from "./app.svelte";
  import { errorText, t } from "../i18n/index.svelte";
  import type { SecretKey } from "./types";

  interface Props {
    key: SecretKey;
    label: string;
    saved: boolean;
    hint?: string;
  }

  let { key, label, saved, hint }: Props = $props();

  let value = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function save() {
    busy = true;
    error = null;
    try {
      applySettings(await api.setSecret(key, value));
      value = "";
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    busy = true;
    error = null;
    try {
      applySettings(await api.deleteSecret(key));
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }
</script>

<div class="field">
  <span>
    {label}
    <em class="status" class:saved>{saved ? t("secret.saved") : t("secret.notSaved")}</em>
  </span>
  <div class="row">
    <input
      type="password"
      bind:value
      autocomplete="off"
      spellcheck="false"
      aria-label={label}
      placeholder={saved ? t("secret.placeholderReplace") : t("secret.placeholderNew")}
      onkeydown={(e) => {
        if (e.key === "Enter" && value.trim()) {
          e.preventDefault();
          save();
        }
      }}
    />
    <button type="button" class="btn" disabled={busy || !value.trim()} onclick={save}>
      {t("common.save")}
    </button>
    {#if saved}
      <button type="button" class="btn link danger" disabled={busy} onclick={remove}>
        {t("secret.remove")}
      </button>
    {/if}
  </div>
  {#if hint}<small>{hint}</small>{/if}
  {#if error}<small class="error" role="alert">{error}</small>{/if}
</div>

<style>
  .row {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }

  .status {
    font-style: normal;
    font-weight: 500;
    font-size: 0.8rem;
    margin-left: 0.4rem;
    padding: 0.05rem 0.45rem;
    border-radius: 999px;
    background: var(--surface-2);
    color: var(--text-muted);
  }

  .status.saved {
    background: var(--accent-soft);
    color: var(--ok);
  }

  .error {
    color: var(--danger);
  }
</style>
