<script lang="ts">
  import { getAppStores } from "../../stores";
  import {
    Badge,
    Card,
    LanguageSwitcher,
    RevealInExplorerButton,
    SectionHeader,
    ThemeSwitcher,
  } from "../ui";

  const { app, i18n, settings, workspace } = getAppStores();

  const customTitlebarSupported = $derived(
    Boolean(app.info?.platform.custom_titlebar_supported),
  );
  const customTitlebarActive = $derived(
    Boolean(app.info?.custom_titlebar_active),
  );
  const customTitlebarEnabled = $derived(
    settings.settings?.custom_titlebar_enabled ?? true,
  );
  const customTitlebarRestartRequired = $derived(
    customTitlebarSupported &&
      settings.settings !== null &&
      customTitlebarEnabled !== customTitlebarActive,
  );
  const defaultCompression = $derived(
    settings.settings?.default_compression_level ??
      app.info?.capabilities.default_compression_level ??
      6,
  );

  async function toggleCustomTitlebar() {
    const nextValue = !customTitlebarEnabled;
    const updated = await settings.patch({ custom_titlebar_enabled: nextValue });
    if (!updated && settings.error) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("settings.appearanceCard.customTitlebarSaveErrorTitle"),
        message: settings.error,
      });
    }
  }
</script>

<SectionHeader title={i18n.t("settings.title")} description={i18n.t("settings.description")} />

<div class="stack">
  <Card
    title={i18n.t("settings.appearanceCard.title")}
    subtitle={i18n.t("settings.appearanceCard.subtitle")}
  >
    <div class="setting-rows">
      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-label">{i18n.t("settings.appearanceCard.themeLabel")}</span>
          <p class="setting-hint">{i18n.t("settings.appearanceCard.themeHint")}</p>
        </div>
        <div class="setting-control">
          <ThemeSwitcher />
        </div>
      </div>

      <div class="setting-row">
        <div class="setting-copy">
          <span class="setting-label">{i18n.t("settings.appearanceCard.languageLabel")}</span>
          <p class="setting-hint">{i18n.t("settings.appearanceCard.languageHint")}</p>
        </div>
        <div class="setting-control">
          <LanguageSwitcher fullNames />
        </div>
      </div>

      {#if customTitlebarSupported}
        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-label-row">
              <span class="setting-label" id="custom-titlebar-label">
                {i18n.t("settings.appearanceCard.customTitlebarLabel")}
              </span>
              {#if customTitlebarRestartRequired}
                <Badge tone="warning">
                  {i18n.t("settings.appearanceCard.restartRequired")}
                </Badge>
              {/if}
            </span>
            <p class="setting-hint">{i18n.t("settings.appearanceCard.customTitlebarHint")}</p>
          </div>
          <div class="setting-control">
            <button
              type="button"
              role="switch"
              aria-checked={customTitlebarEnabled}
              aria-labelledby="custom-titlebar-label"
              class="toggle-switch"
              class:is-on={customTitlebarEnabled}
              disabled={settings.saving}
              onclick={() => void toggleCustomTitlebar()}
            >
              <span class="toggle-thumb" aria-hidden="true"></span>
            </button>
          </div>
        </div>
      {/if}
    </div>
  </Card>

  <Card
    title={i18n.t("settings.storageCard.title")}
    subtitle={i18n.t("settings.storageCard.subtitle")}
  >
    <dl class="kv-list">
      <div class="kv-row">
        <dt>{i18n.t("settings.storageCard.status")}</dt>
        <dd>
          <Badge tone={settings.persisted ? "success" : "neutral"}>
            {settings.persisted
              ? i18n.t("settings.storageCard.persisted")
              : i18n.t("settings.storageCard.inMemory")}
          </Badge>
        </dd>
      </div>
      <div class="kv-row">
        <dt>{i18n.t("settings.storageCard.path")}</dt>
        <dd class="path-cell">
          {#if settings.settingsPath}
            <span class="path-inline">
              <code class="path-code" title={settings.settingsPath}>{settings.settingsPath}</code>
              {#if settings.persisted}
                <RevealInExplorerButton path={settings.settingsPath} variant="icon" size="xs" />
              {/if}
            </span>
          {:else}
            <span class="muted">{i18n.t("settings.storageCard.pathUnavailable")}</span>
          {/if}
        </dd>
      </div>
      <div class="kv-row">
        <dt>{i18n.t("settings.storageCard.defaultCompression")}</dt>
        <dd class="mono">{defaultCompression}</dd>
      </div>
      <div class="kv-row">
        <dt>{i18n.t("settings.storageCard.recentCount")}</dt>
        <dd>
          {i18n.t("common.entriesCount", {
            count: i18n.formatNumber(settings.recentFiles.length),
          })}
        </dd>
      </div>
    </dl>
  </Card>
</div>

<style>
  .stack {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-5);
    align-items: start;
  }

  @media (min-width: 1120px) {
    .stack {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  .setting-rows {
    display: flex;
    flex-direction: column;
  }

  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-4);
    padding: var(--space-3) 0;
    border-bottom: 1px solid var(--border-subtle);
  }

  .setting-row:first-child {
    padding-top: 0;
  }

  .setting-row:last-child {
    padding-bottom: 0;
    border-bottom: none;
  }

  .setting-copy {
    min-width: 200px;
    flex: 1 1 260px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .setting-label-row {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .setting-label {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .setting-hint {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .setting-control {
    flex-shrink: 0;
  }

  .toggle-switch {
    position: relative;
    width: 42px;
    height: 24px;
    padding: 2px;
    border-radius: var(--radius-full);
    border: 1px solid var(--border-default);
    background-color: var(--bg-subtle);
    display: inline-flex;
    align-items: center;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast);
  }

  .toggle-switch:hover:not(:disabled) {
    border-color: var(--border-strong);
  }

  .toggle-switch.is-on {
    background-color: var(--accent);
    border-color: var(--accent);
  }

  .toggle-switch:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .toggle-thumb {
    width: 18px;
    height: 18px;
    border-radius: var(--radius-full);
    background-color: var(--bg-surface);
    box-shadow: var(--shadow-xs);
    transform: translateX(0);
    transition: transform var(--transition-fast);
  }

  .toggle-switch.is-on .toggle-thumb {
    background-color: #ffffff;
    transform: translateX(18px);
  }

  .kv-list {
    margin: 0;
    display: flex;
    flex-direction: column;
  }

  .kv-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-2) 0;
    border-bottom: 1px solid var(--border-subtle);
    font-size: var(--text-sm);
  }

  .kv-row:last-child {
    border-bottom: none;
  }

  .kv-row dt {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .kv-row dd {
    margin: 0;
    min-width: 0;
    font-weight: 500;
    color: var(--text-primary);
    text-align: right;
  }

  .path-cell {
    overflow: hidden;
  }

  .path-inline {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    max-width: 100%;
  }

  .path-code {
    display: inline-block;
    max-width: 100%;
    font-size: var(--text-xs);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    vertical-align: bottom;
  }

  .muted {
    color: var(--text-muted);
  }
</style>
