import { getContext, setContext } from "svelte";
import { AppStore } from "./app.svelte";
import { DragDropStore } from "./dragDrop.svelte";
import { I18nStore } from "./i18n.svelte";
import { ScanConfigStore } from "./scanConfig.svelte";
import { SettingsStore } from "./settings.svelte";
import { ShortcutStore } from "./shortcuts.svelte";
import { TelemetryStore } from "./telemetry.svelte";
import { ThemeStore } from "./theme.svelte";
import { WorkspaceStore } from "./workspace.svelte";

const APP_STORES_CONTEXT_KEY = Symbol("bulkhash:app-stores");

/** Root reactive state container shared across the Svelte component tree via context. */
export interface AppStores {
  readonly app: AppStore;
  readonly dragDrop: DragDropStore;
  readonly i18n: I18nStore;
  readonly scanConfig: ScanConfigStore;
  readonly settings: SettingsStore;
  readonly shortcuts: ShortcutStore;
  readonly telemetry: TelemetryStore;
  readonly theme: ThemeStore;
  readonly workspace: WorkspaceStore;
  bootstrap(): Promise<void>;
  destroy(): void;
}

/** Instantiates a fresh, wired set of BulkHash stores (`app`, `i18n`, `settings`, `shortcuts`, `telemetry`, `theme`, `workspace`). */
export function createAppStores(): AppStores {
  const workspace = new WorkspaceStore();
  const dragDrop = new DragDropStore();
  const scanConfig = new ScanConfigStore();
  const settings = new SettingsStore();
  const shortcuts = new ShortcutStore();
  const telemetry = new TelemetryStore();
  const i18n = new I18nStore(settings);
  const theme = new ThemeStore(settings);
  const app = new AppStore(settings, workspace, telemetry);

  return {
    app,
    dragDrop,
    i18n,
    scanConfig,
    settings,
    shortcuts,
    telemetry,
    theme,
    workspace,
    bootstrap: async () => {
      app.initSidebarState();
      theme.init();
      await app.bootstrap();
    },
    destroy: () => {
      theme.destroy();
      app.destroy();
    },
  };
}

/** Registers the root `AppStores` instance in Svelte's component context (call in `+layout.svelte`). */
export function setAppStores(stores: AppStores): AppStores {
  return setContext(APP_STORES_CONTEXT_KEY, stores);
}

/** Retrieves the root `AppStores` instance from Svelte's component context. */
export function getAppStores(): AppStores {
  const stores = getContext<AppStores | undefined>(APP_STORES_CONTEXT_KEY);
  if (!stores) {
    throw new Error(
      "AppStores context is not initialized. Ensure components render inside the root +layout.svelte.",
    );
  }
  return stores;
}
