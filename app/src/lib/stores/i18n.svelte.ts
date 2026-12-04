import { isTauriRuntime, type AppLocale } from "../api";
import {
  LOCALE_METADATA,
  detectBrowserLocale,
  formatBytes,
  formatBytesPerSecond,
  formatDateTime,
  formatDurationMs,
  formatDurationSeconds,
  formatNumber,
  formatRelativeTime,
  isAppLocale,
  translate,
  type LocaleMetadata,
  type TranslationKey,
  type TranslationParams,
} from "../i18n";
import type { SettingsStore } from "./settings.svelte";

const LOCALE_STORAGE_KEY = "bulkhash:locale";

function readCachedLocale(): AppLocale | null {
  if (typeof window === "undefined") {
    return null;
  }
  try {
    const raw = window.localStorage.getItem(LOCALE_STORAGE_KEY);
    return isAppLocale(raw) ? raw : null;
  } catch {
    return null;
  }
}

function writeCachedLocale(locale: AppLocale): void {
  if (typeof window === "undefined") {
    return;
  }
  try {
    window.localStorage.setItem(LOCALE_STORAGE_KEY, locale);
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

/**
 * Reactive localization store managing the active UI language (`"de" | "en"`),
 * `<html lang>` synchronization, `localStorage` caching for instant startup,
 * and persistence to Rust's `settings.json` (keeping OS notification language in sync).
 */
export class I18nStore {
  locale = $state<AppLocale>("en");
  saving = $state(false);

  readonly meta = $derived<LocaleMetadata>(LOCALE_METADATA[this.locale]);
  readonly bcp47 = $derived<string>(this.meta.bcp47);

  #settings: SettingsStore;
  #requestSeq = 0;

  constructor(settings: SettingsStore) {
    this.#settings = settings;
    this.locale = readCachedLocale() ?? detectBrowserLocale();
    this.#applyToDocument();
  }

  /** Resolves a strongly typed translation key in the active locale. */
  t(key: TranslationKey, params?: TranslationParams): string {
    return translate(this.locale, key, params);
  }

  /** Formats a numeric value using the active locale's conventions. */
  formatNumber(value: number, options?: Intl.NumberFormatOptions): string {
    return formatNumber(this.locale, value, options);
  }

  /** Formats a date/timestamp using the active locale's conventions. */
  formatDateTime(
    value: Date | string | number,
    options?: Intl.DateTimeFormatOptions,
  ): string {
    return formatDateTime(this.locale, value, options);
  }

  /** Formats a byte count using the active locale's conventions (e.g. `48,2 MB` / `48.2 MB`). */
  formatBytes(bytes: number): string {
    return formatBytes(this.locale, bytes);
  }

  /** Formats a byte-per-second rate using the active locale's conventions (e.g. `485 MB/s`). */
  formatBytesPerSecond(bytesPerSecond: number): string {
    return formatBytesPerSecond(this.locale, bytesPerSecond);
  }

  /** Formats a duration in seconds into a concise string (e.g. `14s`, `2m 05s`, `1h 12m`). */
  formatDurationSeconds(seconds: number): string {
    return formatDurationSeconds(seconds);
  }

  /** Formats a duration in milliseconds into a concise string (e.g. `42 ms`, `1.4 s`, `2m 15s`). */
  formatDurationMs(ms: number): string {
    return formatDurationMs(this.locale, ms);
  }

  /** Formats a timestamp as localized relative time (or short date beyond 7 days). */
  formatRelativeTime(value: Date | string | number, nowMs?: number): string {
    return formatRelativeTime(this.locale, value, nowMs);
  }

  /** Synchronizes local UI locale from an authoritative `settings.json` value. */
  syncFromSettings(locale: AppLocale): void {
    if (!isAppLocale(locale)) {
      return;
    }
    this.locale = locale;
    writeCachedLocale(locale);
    this.#applyToDocument();
  }

  /**
   * Switches the active UI language immediately and persists both `locale` and
   * `notifications.locale` to `settings.json` when running inside Tauri.
   */
  async setLocale(nextLocale: AppLocale): Promise<boolean> {
    if (!isAppLocale(nextLocale)) {
      return false;
    }
    const previousLocale = this.locale;
    if (
      nextLocale === previousLocale &&
      this.#settings.settings?.locale === nextLocale &&
      this.#settings.settings?.notifications.locale === nextLocale
    ) {
      return true;
    }

    this.locale = nextLocale;
    writeCachedLocale(nextLocale);
    this.#applyToDocument();

    if (!isTauriRuntime()) {
      return true;
    }

    const requestId = ++this.#requestSeq;
    this.saving = true;
    try {
      const updated = await this.#settings.patch({
        locale: nextLocale,
        notifications: { locale: nextLocale },
      });
      if (!updated && requestId === this.#requestSeq) {
        this.locale = previousLocale;
        writeCachedLocale(previousLocale);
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

  /** Toggles between German (`"de"`) and English (`"en"`). */
  async toggle(): Promise<boolean> {
    return this.setLocale(this.locale === "de" ? "en" : "de");
  }

  #applyToDocument(): void {
    if (typeof document === "undefined") {
      return;
    }
    document.documentElement.lang = this.locale;
  }
}
