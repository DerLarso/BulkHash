<script lang="ts">
  import { getAppStores } from "../../stores";
  import { Badge, Card, LanguageSwitcher, SectionHeader, ThemeSwitcher } from "../ui";

  const { app, i18n, settings } = getAppStores();

  const defaultAlgorithm = $derived(
    settings.settings?.default_algorithm ?? app.info?.capabilities.default_algorithm ?? "Blake3",
  );

  const defaultCompression = $derived(
    settings.settings?.default_compression_level ??
      app.info?.capabilities.default_compression_level ??
      6,
  );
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
            <code class="path-code">{settings.settingsPath}</code>
          {:else}
            <span class="muted">{i18n.t("settings.storageCard.pathUnavailable")}</span>
          {/if}
        </dd>
      </div>
      <div class="kv-row">
        <dt>{i18n.t("settings.storageCard.defaultAlgorithm")}</dt>
        <dd class="mono">{defaultAlgorithm}</dd>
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
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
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
