<script lang="ts">
  import "#lib/styles/tokens.css";
  import "#lib/styles/base.css";

  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { onMount, type Snippet } from "svelte";
  import { attachDesktopHardening, getSectionHref, resolveSectionFromPath } from "#lib";
  import type { AppLocale, ThemeMode } from "#lib/api";
  import {
    AppShell,
    DragDropHost,
    Sidebar,
    SnapshotOpenHost,
    ToastHost,
  } from "#lib/components";
  import { isMacPlatform } from "#lib/shortcuts";
  import { createAppStores, setAppStores } from "#lib/stores";

  interface Props {
    children?: Snippet;
  }

  let { children }: Props = $props();

  const stores = setAppStores(createAppStores());
  const { app, i18n, settings, shortcuts, theme } = stores;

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

    const detachShortcuts = shortcuts.attachWindowListener(
      () => activeSection,
      () => isMacPlatform(app.info?.platform.os),
    );
    const detachDesktopHardening = attachDesktopHardening();
    const unbindBuiltins = [
      shortcuts.bind("nav.dashboard", () => void goto(getSectionHref("dashboard"))),
      shortcuts.bind("nav.scanner", () => void goto(getSectionHref("scanner"))),
      shortcuts.bind("nav.explorer", () => void goto(getSectionHref("explorer"))),
      shortcuts.bind("nav.diff", () => void goto(getSectionHref("diff"))),
      shortcuts.bind("nav.monitor", () => void goto(getSectionHref("monitor"))),
      shortcuts.bind("nav.settings", () => void goto(getSectionHref("settings"))),
      shortcuts.bind("ui.toggleSidebar", () => app.toggleSidebar()),
    ];

    return () => {
      detachDesktopHardening();
      detachShortcuts();
      for (const unbind of unbindBuiltins) {
        unbind();
      }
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

<DragDropHost />
<SnapshotOpenHost />
<ToastHost />
