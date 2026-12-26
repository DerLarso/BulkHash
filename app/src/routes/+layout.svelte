<script lang="ts">
  import "#lib/styles/fonts";
  import "#lib/styles/tokens.css";
  import "#lib/styles/base.css";

  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount, type Snippet } from "svelte";
  import { attachDesktopHardening, getSectionHref, resolveSectionFromPath } from "#lib";
  import { isTauriRuntime, type AppLocale, type ThemeMode } from "#lib/api";
  import {
    AppShell,
    DragDropHost,
    Sidebar,
    SnapshotOpenHost,
    Titlebar,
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
  let lastSyncedLightTheme: string | null = null;
  let lastSyncedDarkTheme: string | null = null;
  let lastSyncedFontFamily: string | null = null;
  let lastSyncedSettingsLocale: AppLocale | null = null;

  const activeSection = $derived(resolveSectionFromPath(page.url.pathname));
  const showCustomTitlebar = $derived(
    Boolean(
      app.info?.platform.custom_titlebar_supported && app.info?.custom_titlebar_active,
    ),
  );

  $effect(() => {
    app.navigate(activeSection);
  });

  $effect(() => {
    const remoteSettings = settings.settings;
    if (!remoteSettings) {
      return;
    }
    const themeChanged = remoteSettings.theme !== lastSyncedSettingsTheme;
    const lightChanged = remoteSettings.light_theme !== lastSyncedLightTheme;
    const darkChanged = remoteSettings.dark_theme !== lastSyncedDarkTheme;
    const fontChanged = remoteSettings.font_family !== lastSyncedFontFamily;
    if (themeChanged || lightChanged || darkChanged || fontChanged) {
      lastSyncedSettingsTheme = remoteSettings.theme;
      lastSyncedLightTheme = remoteSettings.light_theme;
      lastSyncedDarkTheme = remoteSettings.dark_theme;
      lastSyncedFontFamily = remoteSettings.font_family;
      theme.syncFromSettings({
        theme: remoteSettings.theme,
        light_theme: remoteSettings.light_theme,
        dark_theme: remoteSettings.dark_theme,
        font_family: remoteSettings.font_family,
      });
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

    if (isTauriRuntime()) {
      const win = getCurrentWindow();
      void win.show().then(() => win.setFocus()).catch(() => {});
    }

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

<AppShell titlebar={showCustomTitlebar ? customTitlebar : undefined}>
  {#snippet sidebar()}
    <Sidebar {activeSection} />
  {/snippet}

  {#if children}
    {@render children()}
  {/if}
</AppShell>

{#snippet customTitlebar()}
  <Titlebar />
{/snippet}

<DragDropHost />
<SnapshotOpenHost />
<ToastHost />
