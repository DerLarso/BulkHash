import type { ResolvedTheme } from "../types/ui";
import { isTauriRuntime, type ThemeMode } from "../api";
import type { SettingsStore } from "./settings.svelte";

const THEME_STORAGE_KEY = "bulkhash:theme";
const DARK_MEDIA_QUERY = "(prefers-color-scheme: dark)";

/** Type guard validating persisted or incoming theme mode strings. */
export function isThemeMode(value: unknown): value is ThemeMode {
  return value === "system" || value === "light" || value === "dark";
}

/** Resolves a `ThemeMode` against the current OS color-scheme preference. */
export function resolveThemeMode(mode: ThemeMode, systemTheme: ResolvedTheme): ResolvedTheme {
  return mode === "system" ? systemTheme : mode;
}

function readCachedThemeMode(): ThemeMode {
  if (typeof window === "undefined") {
    return "system";
  }
  try {
    const raw = window.localStorage.getItem(THEME_STORAGE_KEY);
    return isThemeMode(raw) ? raw : "system";
  } catch {
    return "system";
  }
}

function writeCachedThemeMode(mode: ThemeMode): void {
  if (typeof window === "undefined") {
    return;
  }
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, mode);
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

function detectSystemTheme(): ResolvedTheme {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return "light";
  }
  return window.matchMedia(DARK_MEDIA_QUERY).matches ? "dark" : "light";
}

/**
 * Reactive theme store managing `"system" | "light" | "dark"` color-scheme selection,
 * live OS preference tracking (`prefers-color-scheme`), `localStorage` caching for
 * flicker-free startup, and persistence to Rust's `settings.json` via `SettingsStore`.
 */
export class ThemeStore {
  mode = $state<ThemeMode>("system");
  systemTheme = $state<ResolvedTheme>("light");
  saving = $state(false);

  readonly resolved = $derived<ResolvedTheme>(
    resolveThemeMode(this.mode, this.systemTheme),
  );
  readonly isDark = $derived(this.resolved === "dark");

  #settings: SettingsStore;
  #mediaQuery: MediaQueryList | null = null;
  #mediaListener: ((event: MediaQueryListEvent) => void) | null = null;
  #initialized = false;
  #requestSeq = 0;

  constructor(settings: SettingsStore) {
    this.#settings = settings;
    this.mode = readCachedThemeMode();
    this.systemTheme = detectSystemTheme();
    this.#applyToDocument();
  }

  /** Attaches the live OS `prefers-color-scheme` listener and syncs the document root. */
  init(): void {
    if (this.#initialized) {
      return;
    }
    this.#initialized = true;

    if (typeof window !== "undefined" && typeof window.matchMedia === "function") {
      const mq = window.matchMedia(DARK_MEDIA_QUERY);
      this.systemTheme = mq.matches ? "dark" : "light";
      this.#mediaQuery = mq;
      this.#mediaListener = (event: MediaQueryListEvent) => {
        this.systemTheme = event.matches ? "dark" : "light";
        this.#applyToDocument();
      };
      mq.addEventListener("change", this.#mediaListener);
    }

    this.#applyToDocument();
  }

  /** Synchronizes local theme state from an authoritative `settings.json` value. */
  syncFromSettings(mode: ThemeMode): void {
    if (!isThemeMode(mode)) {
      return;
    }
    this.mode = mode;
    writeCachedThemeMode(mode);
    this.#applyToDocument();
  }

  /**
   * Switches the active theme mode immediately and persists the change to `settings.json`
   * when running inside the Tauri desktop runtime.
   */
  async setMode(nextMode: ThemeMode): Promise<boolean> {
    if (!isThemeMode(nextMode)) {
      return false;
    }
    const previousMode = this.mode;
    if (nextMode === previousMode && this.#settings.settings?.theme === nextMode) {
      return true;
    }

    this.mode = nextMode;
    writeCachedThemeMode(nextMode);
    this.#applyToDocument();

    if (!isTauriRuntime()) {
      return true;
    }

    const requestId = ++this.#requestSeq;
    this.saving = true;
    try {
      const updated = await this.#settings.patch({ theme: nextMode });
      if (!updated && requestId === this.#requestSeq) {
        this.mode = previousMode;
        writeCachedThemeMode(previousMode);
        this.#applyToDocument();
        return false;
      }
      return Boolean(updated);
    } finally {
      if (requestId === this.#requestSeq) {
        this.saving = false;
      }
    }
  }

  /** Cycles through `system -> light -> dark -> system`. */
  async cycle(): Promise<boolean> {
    const order: readonly ThemeMode[] = ["system", "light", "dark"];
    const nextIndex = (order.indexOf(this.mode) + 1) % order.length;
    return this.setMode(order[nextIndex]);
  }

  /** Cleans up the OS media-query listener. */
  destroy(): void {
    if (this.#mediaQuery && this.#mediaListener) {
      this.#mediaQuery.removeEventListener("change", this.#mediaListener);
    }
    this.#mediaQuery = null;
    this.#mediaListener = null;
    this.#initialized = false;
  }

  #applyToDocument(): void {
    if (typeof document === "undefined") {
      return;
    }
    const root = document.documentElement;
    root.dataset.theme = this.resolved;
    root.dataset.themeMode = this.mode;
  }
}
