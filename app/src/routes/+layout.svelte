<script lang="ts">
  import "#lib/styles/tokens.css";
  import "#lib/styles/base.css";

  import { page } from "$app/state";
  import { onMount, type Snippet } from "svelte";
  import { resolveSectionFromPath } from "#lib";
  import type { AppLocale, ThemeMode } from "#lib/api";
  import { AppShell, Sidebar, ToastHost } from "#lib/components";
  import { createAppStores, setAppStores } from "#lib/stores";

  interface Props {
    children?: Snippet;
  }

  let { children }: Props = $props();

  const stores = setAppStores(createAppStores());
  const { app, i18n, settings, theme } = stores;

  let lastSyncedSettingsTheme: ThemeMode | null = null;
  let lastSyncedSettingsLocale: AppLocale | null = null;

  const activeSection = $derived(resolveSectionFromPath(page.url.pathname));

  $effect(() => {
    app.navigate(activeSection);
  });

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

  onMount(() => {
    void stores.bootstrap();
    return () => {
      stores.destroy();
    };
  });
</script>

<AppShell>
  {#snippet sidebar()}
    <Sidebar {activeSection} />
  {/snippet}

  {#if children}
    {@render children()}
  {/if}
</AppShell>

<ToastHost />
