import type { ResolvedTheme } from "../types/ui";
import { isTauriRuntime, type AppSettings, type ThemeMode } from "../api";
import {
  DEFAULT_DARK_THEME_ID,
  DEFAULT_FONT_PRESET_ID,
  DEFAULT_LIGHT_THEME_ID,
  applyThemeToDocument,
  getAllFontPresets,
  getThemesByAppearance,
  resolveFontPreset,
  resolveThemeForAppearance,
  subscribeFontRegistry,
  subscribeThemeRegistry,
  type FontPreset,
  type ThemeAppearance,
  type ThemeDefinition,
} from "../themes";
import type { SettingsStore } from "./settings.svelte";

const THEME_MODE_STORAGE_KEY = "bulkhash:theme";
const LIGHT_THEME_STORAGE_KEY = "bulkhash:light-theme";
const DARK_THEME_STORAGE_KEY = "bulkhash:dark-theme";
const FONT_FAMILY_STORAGE_KEY = "bulkhash:font-family";
const DARK_MEDIA_QUERY = "(prefers-color-scheme: dark)";

/** Type guard validating persisted or incoming theme mode strings. */
export function isThemeMode(value: unknown): value is ThemeMode {
  return value === "system" || value === "light" || value === "dark";
}

/** Resolves a `ThemeMode` against the current OS color-scheme preference. */
export function resolveThemeMode(mode: ThemeMode, systemTheme: ResolvedTheme): ResolvedTheme {
  return mode === "system" ? systemTheme : mode;
}

function readStorageItem(key: string): string | null {
  if (typeof window === "undefined") {
    return null;
  }
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorageItem(key: string, value: string): void {
  if (typeof window === "undefined") {
    return;
  }
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

function readCachedThemeMode(): ThemeMode {
  const raw = readStorageItem(THEME_MODE_STORAGE_KEY);
  return isThemeMode(raw) ? raw : "system";
}

function readCachedPresetId(appearance: ThemeAppearance): string {
  const key = appearance === "dark" ? DARK_THEME_STORAGE_KEY : LIGHT_THEME_STORAGE_KEY;
  return resolveThemeForAppearance(readStorageItem(key), appearance).id;
}

function readCachedFontFamilyId(): string {
  return resolveFontPreset(readStorageItem(FONT_FAMILY_STORAGE_KEY)).id;
}

function detectSystemTheme(): ResolvedTheme {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return "light";
  }
  return window.matchMedia(DARK_MEDIA_QUERY).matches ? "dark" : "light";
}

export type ThemeSettingsSyncPayload = Pick<
  AppSettings,
  "theme" | "light_theme" | "dark_theme" | "font_family"
>;

/**
 * Reactive theme & typography store managing:
 * - `"system" | "light" | "dark"` color-scheme mode selection
 * - Separate light-mode and dark-mode theme presets from the extensible theme registry
 * - Selectable UI font preset from the extensible font registry (`Inter` default)
 * - Live OS preference tracking (`prefers-color-scheme`)
 * - `localStorage` caching for flicker-free startup
 * - Persistence to Rust's `settings.json` via `SettingsStore`
 */
export class ThemeStore {
  mode = $state<ThemeMode>("system");
  lightThemeId = $state<string>(DEFAULT_LIGHT_THEME_ID);
  darkThemeId = $state<string>(DEFAULT_DARK_THEME_ID);
  fontFamilyId = $state<string>(DEFAULT_FONT_PRESET_ID);
  systemTheme = $state<ResolvedTheme>("light");
  #pendingSaves = $state(0);
  #registryVersion = $state(0);

  readonly saving = $derived(this.#pendingSaves > 0);
  readonly resolved = $derived<ResolvedTheme>(
    resolveThemeMode(this.mode, this.systemTheme),
  );
  readonly isDark = $derived(this.resolved === "dark");

  readonly lightThemes = $derived.by<ThemeDefinition[]>(() => {
    void this.#registryVersion;
    return getThemesByAppearance("light");
  });

  readonly darkThemes = $derived.by<ThemeDefinition[]>(() => {
    void this.#registryVersion;
    return getThemesByAppearance("dark");
  });

  readonly fontPresets = $derived.by<FontPreset[]>(() => {
    void this.#registryVersion;
    return getAllFontPresets();
  });

  readonly lightTheme = $derived.by<ThemeDefinition>(() => {
    void this.#registryVersion;
    return resolveThemeForAppearance(this.lightThemeId, "light");
  });

  readonly darkTheme = $derived.by<ThemeDefinition>(() => {
    void this.#registryVersion;
    return resolveThemeForAppearance(this.darkThemeId, "dark");
  });

  readonly activeFont = $derived.by<FontPreset>(() => {
    void this.#registryVersion;
    return resolveFontPreset(this.fontFamilyId);
  });

  readonly activeTheme = $derived<ThemeDefinition>(
    this.resolved === "dark" ? this.darkTheme : this.lightTheme,
  );
  readonly activeThemeId = $derived<string>(this.activeTheme.id);

  #settings: SettingsStore;
  #mediaQuery: MediaQueryList | null = null;
  #mediaListener: ((event: MediaQueryListEvent) => void) | null = null;
  #unsubscribeRegistry: (() => void) | null = null;
  #unsubscribeFontRegistry: (() => void) | null = null;
  #initialized = false;
  #modeRequestSeq = 0;
  #lightRequestSeq = 0;
  #darkRequestSeq = 0;
  #fontRequestSeq = 0;

  constructor(settings: SettingsStore) {
    this.#settings = settings;
    this.mode = readCachedThemeMode();
    this.lightThemeId = readCachedPresetId("light");
    this.darkThemeId = readCachedPresetId("dark");
    this.fontFamilyId = readCachedFontFamilyId();
    this.systemTheme = detectSystemTheme();
    this.#applyToDocument();
  }

  /** Attaches the live OS `prefers-color-scheme` and registry listeners and syncs the document root. */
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

    const onRegistryMutation = () => {
      this.#registryVersion += 1;
      this.#applyToDocument();
    };
    this.#unsubscribeRegistry = subscribeThemeRegistry(onRegistryMutation);
    this.#unsubscribeFontRegistry = subscribeFontRegistry(onRegistryMutation);

    this.#applyToDocument();
  }

  /** Synchronizes local theme mode and preset IDs from an authoritative `settings.json` snapshot. */
  syncFromSettings(input: ThemeMode | Partial<ThemeSettingsSyncPayload>): void {
    if (typeof input === "string") {
      if (!isThemeMode(input)) {
        return;
      }
      this.mode = input;
      writeStorageItem(THEME_MODE_STORAGE_KEY, input);
      this.#applyToDocument();
      return;
    }

    let changed = false;
    if (input.theme !== undefined && isThemeMode(input.theme)) {
      this.mode = input.theme;
      writeStorageItem(THEME_MODE_STORAGE_KEY, input.theme);
      changed = true;
    }
    if (input.light_theme !== undefined) {
      const resolvedLight = resolveThemeForAppearance(input.light_theme, "light").id;
      this.lightThemeId = resolvedLight;
      writeStorageItem(LIGHT_THEME_STORAGE_KEY, resolvedLight);
      changed = true;
    }
    if (input.dark_theme !== undefined) {
      const resolvedDark = resolveThemeForAppearance(input.dark_theme, "dark").id;
      this.darkThemeId = resolvedDark;
      writeStorageItem(DARK_THEME_STORAGE_KEY, resolvedDark);
      changed = true;
    }
    if (input.font_family !== undefined) {
      const resolvedFont = resolveFontPreset(input.font_family).id;
      this.fontFamilyId = resolvedFont;
      writeStorageItem(FONT_FAMILY_STORAGE_KEY, resolvedFont);
      changed = true;
    }
    if (changed) {
      this.#applyToDocument();
    }
  }

  /**
   * Switches the active theme mode (`system`, `light`, `dark`) immediately and persists
   * the change to `settings.json` when running inside the Tauri desktop runtime.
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
    writeStorageItem(THEME_MODE_STORAGE_KEY, nextMode);
    this.#applyToDocument();

    if (!isTauriRuntime()) {
      return true;
    }

    const requestId = ++this.#modeRequestSeq;
    this.#pendingSaves += 1;
    try {
      const updated = await this.#settings.patch({ theme: nextMode });
      if (!updated && requestId === this.#modeRequestSeq) {
        this.mode = previousMode;
        writeStorageItem(THEME_MODE_STORAGE_KEY, previousMode);
        this.#applyToDocument();
        return false;
      }
      return Boolean(updated);
    } finally {
      this.#pendingSaves = Math.max(0, this.#pendingSaves - 1);
    }
  }

  /** Selects and persists the active preset used whenever Light mode is resolved. */
  async setLightTheme(themeId: string): Promise<boolean> {
    const resolved = resolveThemeForAppearance(themeId, "light");
    const nextId = resolved.id;
    const previousId = this.lightThemeId;
    if (nextId === previousId && this.#settings.settings?.light_theme === nextId) {
      return true;
    }

    this.lightThemeId = nextId;
    writeStorageItem(LIGHT_THEME_STORAGE_KEY, nextId);
    this.#applyToDocument();

    if (!isTauriRuntime()) {
      return true;
    }

    const requestId = ++this.#lightRequestSeq;
    this.#pendingSaves += 1;
    try {
      const updated = await this.#settings.patch({ light_theme: nextId });
      if (!updated && requestId === this.#lightRequestSeq) {
        this.lightThemeId = previousId;
        writeStorageItem(LIGHT_THEME_STORAGE_KEY, previousId);
        this.#applyToDocument();
        return false;
      }
      return Boolean(updated);
    } finally {
      this.#pendingSaves = Math.max(0, this.#pendingSaves - 1);
    }
  }

  /** Selects and persists the active preset used whenever Dark mode is resolved. */
  async setDarkTheme(themeId: string): Promise<boolean> {
    const resolved = resolveThemeForAppearance(themeId, "dark");
    const nextId = resolved.id;
    const previousId = this.darkThemeId;
    if (nextId === previousId && this.#settings.settings?.dark_theme === nextId) {
      return true;
    }

    this.darkThemeId = nextId;
    writeStorageItem(DARK_THEME_STORAGE_KEY, nextId);
    this.#applyToDocument();

    if (!isTauriRuntime()) {
      return true;
    }

    const requestId = ++this.#darkRequestSeq;
    this.#pendingSaves += 1;
    try {
      const updated = await this.#settings.patch({ dark_theme: nextId });
      if (!updated && requestId === this.#darkRequestSeq) {
        this.darkThemeId = previousId;
        writeStorageItem(DARK_THEME_STORAGE_KEY, previousId);
        this.#applyToDocument();
        return false;
      }
      return Boolean(updated);
    } finally {
      this.#pendingSaves = Math.max(0, this.#pendingSaves - 1);
    }
  }

  /** Selects a theme preset for the specified appearance (`"light"` or `"dark"`). */
  async setThemeForAppearance(appearance: ThemeAppearance, themeId: string): Promise<boolean> {
    return appearance === "dark" ? this.setDarkTheme(themeId) : this.setLightTheme(themeId);
  }

  /** Selects and persists the active UI font preset immediately. */
  async setFontFamily(fontId: string): Promise<boolean> {
    const resolved = resolveFontPreset(fontId);
    const nextId = resolved.id;
    const previousId = this.fontFamilyId;
    if (nextId === previousId && this.#settings.settings?.font_family === nextId) {
      return true;
    }

    this.fontFamilyId = nextId;
    writeStorageItem(FONT_FAMILY_STORAGE_KEY, nextId);
    this.#applyToDocument();

    if (!isTauriRuntime()) {
      return true;
    }

    const requestId = ++this.#fontRequestSeq;
    this.#pendingSaves += 1;
    try {
      const updated = await this.#settings.patch({ font_family: nextId });
      if (!updated && requestId === this.#fontRequestSeq) {
        this.fontFamilyId = previousId;
        writeStorageItem(FONT_FAMILY_STORAGE_KEY, previousId);
        this.#applyToDocument();
        return false;
      }
      return Boolean(updated);
    } finally {
      this.#pendingSaves = Math.max(0, this.#pendingSaves - 1);
    }
  }

  /** Cycles through `system -> light -> dark -> system`. */
  async cycle(): Promise<boolean> {
    const order: readonly ThemeMode[] = ["system", "light", "dark"];
    const nextIndex = (order.indexOf(this.mode) + 1) % order.length;
    return this.setMode(order[nextIndex]);
  }

  /** Cleans up the OS media-query and theme/font registry listeners. */
  destroy(): void {
    if (this.#mediaQuery && this.#mediaListener) {
      this.#mediaQuery.removeEventListener("change", this.#mediaListener);
    }
    this.#unsubscribeRegistry?.();
    this.#unsubscribeFontRegistry?.();
    this.#unsubscribeRegistry = null;
    this.#unsubscribeFontRegistry = null;
    this.#mediaQuery = null;
    this.#mediaListener = null;
    this.#initialized = false;
  }

  #applyToDocument(): void {
    applyThemeToDocument(this.activeTheme, this.mode, this.activeFont);
  }
}
