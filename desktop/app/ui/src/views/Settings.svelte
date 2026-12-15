<script lang="ts">
  import { api } from "../lib/api";
  import { app, applySettings, goBack } from "../lib/app.svelte";
  import { DEFAULT_LANGUAGE, errorText, t } from "../i18n/index.svelte";
  import type { MessageKey } from "../i18n/pt-BR";
  import type { SecretKey, SettingsView } from "../lib/types";
  import SecretField from "../lib/SecretField.svelte";
  import ServerSettings from "./ServerSettings.svelte";
  import { checkForUpdates, installUpdate, updates } from "../lib/updates.svelte";

  function formFrom(s: SettingsView) {
    return {
      reviewerName: s.reviewer.name,
      reviewerInitials: s.reviewer.initials ?? "",
      ollamaUrl: s.ollamaUrl,
      contactEmail: s.contactEmail ?? "",
      language: s.language ?? DEFAULT_LANGUAGE,
    };
  }

  // The screen only opens after the boot, when the settings have already been read.
  const initial = app.settings;
  let form = $state(initial ? formFrom(initial) : null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let saved = $state(false);

  const dirty = $derived(
    !!form && !!app.settings && JSON.stringify(form) !== JSON.stringify(formFrom(app.settings)),
  );

  const saved_ = (key: SecretKey) => app.settings?.secrets.find((s) => s.key === key)?.saved ?? false;
  const secretLabel = (key: SecretKey) => t(`settings.${key}` as MessageKey);

  const aiKeys: SecretKey[] = ["openRouterApiKey"];
  const databaseKeys: SecretKey[] = [
    "ieeeApiKey",
    "scopusApiKey",
    "scopusInstToken",
    "pubmedApiKey",
    "coreApiKey",
  ];

  const orNull = (v: string) => (v.trim() ? v : null);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!form) return;
    busy = true;
    error = null;
    saved = false;
    try {
      const view = await api.saveSettings({
        reviewerName: form.reviewerName,
        reviewerInitials: orNull(form.reviewerInitials),
        ollamaUrl: form.ollamaUrl,
        contactEmail: orNull(form.contactEmail),
        language: orNull(form.language),
      });
      applySettings(view);
      form = formFrom(view);
      saved = true;
    } catch (err) {
      error = errorText(err);
    } finally {
      busy = false;
    }
  }
</script>

<div class="settings">
  <div class="head">
    <h1>{t("settings.title")}</h1>
    <button class="btn" onclick={goBack}>{t("common.back")}</button>
  </div>

  {#if form && app.settings}
    <form id="settings-form" onsubmit={save}>
      <section class="card">
        <h2>{t("settings.reviewer")}</h2>
        <p class="hint">{t("settings.reviewerHint")}</p>
        <div class="grid">
          <label class="field">
            <span>{t("settings.reviewerName")}</span>
            <input type="text" bind:value={form.reviewerName} required />
          </label>
          <label class="field narrow">
            <span>{t("settings.reviewerInitials")} <small>({t("common.optional")})</small></span>
            <input type="text" bind:value={form.reviewerInitials} maxlength="5" />
          </label>
        </div>
        <div class="field">
          <span>{t("settings.reviewerId")}</span>
          <p class="mono muted">{app.settings.reviewer.uuid}</p>
        </div>
      </section>

      <section class="card">
        <h2>{t("settings.ai")}</h2>
        <label class="field">
          <span>{t("settings.ollamaUrl")}</span>
          <input type="url" bind:value={form.ollamaUrl} placeholder="http://localhost:11434" />
          <small>{t("settings.ollamaUrlHint")}</small>
        </label>
      </section>

      <section class="card">
        <h2>{t("settings.databases")}</h2>
        <label class="field">
          <span>{t("settings.contactEmail")} <small>({t("common.optional")})</small></span>
          <input type="email" bind:value={form.contactEmail} />
          <small>{t("settings.contactEmailHint")}</small>
        </label>
      </section>

      <section class="card">
        <h2>{t("settings.language")}</h2>
        <select bind:value={form.language} aria-label={t("settings.language")}>
          <option value="en">English</option>
          <option value="pt-BR">Português (Brasil)</option>
        </select>
      </section>

      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <div class="actions">
        <button type="submit" class="btn primary" disabled={busy || !dirty}>
          {busy ? t("common.saving") : t("common.save")}
        </button>
        {#if saved && !dirty}<span class="ok">{t("common.saved")}</span>{/if}
      </div>
    </form>

    <!-- Keys: each one is saved right away, outside the form above. -->
    <section class="card keys">
      <h2>{t("settings.ai")} · API</h2>
      <p class="hint">{t("settings.secretsNote")}</p>
      {#if app.settings.secretStoreError}
        <p class="error" role="alert">{t("error.secretStoreUnavailable")}</p>
      {/if}
      {#each aiKeys as key (key)}
        <SecretField {key} label={secretLabel(key)} saved={saved_(key)} />
      {/each}
    </section>

    <section class="card keys">
      <h2>{t("settings.databases")} · API</h2>
      {#each databaseKeys as key (key)}
        <SecretField {key} label={secretLabel(key)} saved={saved_(key)} />
      {/each}
    </section>

    <ServerSettings />

    {#if app.info}
      <section class="card">
        <h2>{t("settings.about")}</h2>
        <p>{t("app.name")}: <span lang="en">{t("app.fullName")}</span></p>
        <dl>
          <dt>{t("settings.version")}</dt>
          <dd>{app.info.version} · {app.info.projectFormat}</dd>
          <dt>{t("settings.configDir")}</dt>
          <dd class="mono">{app.info.configDir}</dd>
          <dt>{t("settings.logDir")}</dt>
          <dd class="mono">{app.info.logDir}</dd>
        </dl>
        <div class="update-row">
          {#if updates.available}
            <span>{t("update.available", { version: updates.available.version })}</span>
            <button class="btn primary" disabled={updates.installing} onclick={installUpdate}>
              {updates.installing ? t("update.downloading") : t("update.install")}
            </button>
          {:else}
            <button class="btn" disabled={updates.checking} onclick={() => checkForUpdates(false)}>
              {updates.checking ? t("update.checking") : t("update.check")}
            </button>
            {#if updates.upToDate}<span class="ok">{t("update.upToDate")}</span>{/if}
          {/if}
        </div>
        {#if updates.error}<p class="error" role="alert">{updates.error}</p>{/if}
        <p class="hint">{t("update.linuxNote")}</p>
      </section>
    {/if}
  {/if}
</div>

<style>
  .settings {
    max-width: 820px;
    margin: 0 auto;
    padding: 1.5rem;
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }

  form {
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: 0.9rem;
  }

  .update-row {
    display: flex;
    gap: 0.75rem;
    align-items: center;
  }

  .grid {
    display: grid;
    grid-template-columns: 1fr 140px;
    gap: 1rem;
  }

  select {
    max-width: 280px;
  }

  .actions {
    display: flex;
    gap: 1rem;
    align-items: center;
  }

  .ok {
    color: var(--ok);
  }

  .error {
    color: var(--danger);
  }

  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 0.4rem 1rem;
    margin: 0;
  }

  dt {
    color: var(--text-muted);
  }

  dd {
    margin: 0;
  }
</style>
