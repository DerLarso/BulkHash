<script lang="ts">
  import "#lib/styles/tokens.css";
  import "#lib/styles/base.css";

  import { onMount, type Snippet } from "svelte";
  import type { AppLocale, ThemeMode } from "#lib/api";
  import { AppShell, Badge, LanguageSwitcher, ThemeSwitcher, ToastHost } from "#lib/components";
  import { createAppStores, setAppStores } from "#lib/stores";
  import type { SemanticTone } from "#lib/types";

  interface Props {
    children?: Snippet;
  }

  let { children }: Props = $props();

  const stores = setAppStores(createAppStores());
  const { app, i18n, settings, theme } = stores;

  let lastSyncedSettingsTheme: ThemeMode | null = null;
  let lastSyncedSettingsLocale: AppLocale | null = null;

  $effect(() => {
    const remoteTheme = settings.settings?.theme;
    if (remoteTheme && remoteTheme !== lastSyncedSettingsTheme) {
      lastSyncedSettingsTheme = remoteTheme;
      theme.syncFromSettings(remoteTheme);
    }
  });

  $effect(() => {
    const remoteLocale = settings.settings?.locale;
    if (remoteLocale && remoteLocale !== lastSyncedSettingsLocale) {
      lastSyncedSettingsLocale = remoteLocale;
      i18n.syncFromSettings(remoteLocale);
    }
  });

  const statusBadge = $derived.by<{ label: string; tone: SemanticTone }>(() => {
    switch (app.connection) {
      case "ready":
        return { label: i18n.t("app.status.ready"), tone: "success" };
      case "connecting":
      case "idle":
        return { label: i18n.t("app.status.connecting"), tone: "info" };
      case "browser_preview":
        return { label: i18n.t("app.status.preview"), tone: "warning" };
      case "error":
        return { label: i18n.t("app.status.error"), tone: "danger" };
    }
  });

  onMount(() => {
    void stores.bootstrap();
    return () => {
      stores.destroy();
    };
  });
</script>

<AppShell>
  {#snippet topbar()}
    <div class="topbar-inner">
      <div class="brand">
        <span class="brand-mark" aria-hidden="true">#</span>
        <span class="brand-name">{app.appName}</span>
        <span class="brand-version mono">v{app.appVersion}</span>
      </div>

      <div class="topbar-meta">
        <LanguageSwitcher />
        <ThemeSwitcher />
        <span class="topbar-divider" aria-hidden="true"></span>
        <Badge tone={statusBadge.tone} dot>{statusBadge.label}</Badge>
      </div>
    </div>
  {/snippet}

  {#if children}
    {@render children()}
  {/if}
</AppShell>

<ToastHost />

<style>
  .topbar-inner {
    height: 48px;
    padding: 0 var(--space-5);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .brand-mark {
    width: 24px;
    height: 24px;
    border-radius: var(--radius-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    font-weight: 700;
    background-color: var(--accent);
    color: var(--text-inverse);
    flex-shrink: 0;
  }

  .brand-name {
    font-size: var(--text-sm);
    font-weight: 650;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .brand-version {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .topbar-meta {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .topbar-divider {
    width: 1px;
    height: 18px;
    background-color: var(--border-subtle);
  }
</style>
