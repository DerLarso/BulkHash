import type { AppLocale } from "../api/settings";
import { de } from "./locales/de";
import { en, type TranslationCatalog, type TranslationKey } from "./locales/en";

export type { TranslationCatalog, TranslationKey };

/** Interpolation parameter map accepted by `translate` and `I18nStore.t`. */
export type TranslationParams = Record<string, string | number>;

/** Display metadata describing a supported UI language. */
export interface LocaleMetadata {
  code: AppLocale;
  shortLabel: string;
  nativeName: string;
  bcp47: string;
}

/** Ordered list of all supported UI locales. */
export const SUPPORTED_LOCALES: readonly AppLocale[] = ["de", "en"];

/** Metadata lookup table for all supported UI locales. */
export const LOCALE_METADATA: Readonly<Record<AppLocale, LocaleMetadata>> = {
  de: {
    code: "de",
    shortLabel: "DE",
    nativeName: "Deutsch",
    bcp47: "de-DE",
  },
  en: {
    code: "en",
    shortLabel: "EN",
    nativeName: "English",
    bcp47: "en-US",
  },
};

const CATALOGS: Readonly<Record<AppLocale, TranslationCatalog>> = {
  de,
  en,
};

/** Type guard verifying that a value is a supported `AppLocale` (`"de" | "en"`). */
export function isAppLocale(value: unknown): value is AppLocale {
  return value === "de" || value === "en";
}

/** Detects the best matching supported locale from the browser/WebView language settings. */
export function detectBrowserLocale(): AppLocale {
  if (typeof navigator === "undefined") {
    return "en";
  }
  const candidates =
    Array.isArray(navigator.languages) && navigator.languages.length > 0
      ? navigator.languages
      : navigator.language
        ? [navigator.language]
        : [];

  for (const tag of candidates) {
    const normalized = tag.trim().toLowerCase();
    if (normalized === "de" || normalized.startsWith("de-")) {
      return "de";
    }
    if (normalized === "en" || normalized.startsWith("en-")) {
      return "en";
    }
  }

  return "en";
}

/** Replaces `{placeholder}` tokens in a localized template string. */
export function interpolate(template: string, params?: TranslationParams): string {
  if (!params) {
    return template;
  }
  return template.replace(/\{([a-zA-Z0-9_]+)\}/g, (match, token: string) => {
    if (Object.prototype.hasOwnProperty.call(params, token)) {
      return String(params[token]);
    }
    return match;
  });
}

/** Looks up and interpolates a strongly typed translation key for the given locale. */
export function translate(
  locale: AppLocale,
  key: TranslationKey,
  params?: TranslationParams,
): string {
  const catalog = CATALOGS[locale] ?? CATALOGS.en;
  const template = catalog[key] ?? CATALOGS.en[key];
  return interpolate(template, params);
}

const MAX_FORMATTER_CACHE_SIZE = 64;
const numberFormatCache = new Map<string, Intl.NumberFormat>();
const dateTimeFormatCache = new Map<string, Intl.DateTimeFormat>();
const relativeTimeFormatCache = new Map<string, Intl.RelativeTimeFormat>();

function getNumberFormatter(
  bcp47: string,
  options?: Intl.NumberFormatOptions,
): Intl.NumberFormat {
  const key = options ? `${bcp47}:${JSON.stringify(options)}` : bcp47;
  let formatter = numberFormatCache.get(key);
  if (!formatter) {
    if (numberFormatCache.size >= MAX_FORMATTER_CACHE_SIZE) {
      numberFormatCache.clear();
    }
    formatter = new Intl.NumberFormat(bcp47, options);
    numberFormatCache.set(key, formatter);
  }
  return formatter;
}

function getDateTimeFormatter(
  bcp47: string,
  options?: Intl.DateTimeFormatOptions,
): Intl.DateTimeFormat {
  const key = options ? `${bcp47}:${JSON.stringify(options)}` : bcp47;
  let formatter = dateTimeFormatCache.get(key);
  if (!formatter) {
    if (dateTimeFormatCache.size >= MAX_FORMATTER_CACHE_SIZE) {
      dateTimeFormatCache.clear();
    }
    formatter = new Intl.DateTimeFormat(bcp47, options);
    dateTimeFormatCache.set(key, formatter);
  }
  return formatter;
}

function getRelativeTimeFormatter(bcp47: string): Intl.RelativeTimeFormat {
  let formatter = relativeTimeFormatCache.get(bcp47);
  if (!formatter) {
    formatter = new Intl.RelativeTimeFormat(bcp47, { numeric: "auto" });
    relativeTimeFormatCache.set(bcp47, formatter);
  }
  return formatter;
}

/** Formats a number using the locale's BCP-47 formatting rules. */
export function formatNumber(
  locale: AppLocale,
  value: number,
  options?: Intl.NumberFormatOptions,
): string {
  return getNumberFormatter(LOCALE_METADATA[locale].bcp47, options).format(value);
}

/** Formats a `Date`, timestamp, or ISO string using the locale's BCP-47 formatting rules. */
export function formatDateTime(
  locale: AppLocale,
  value: Date | string | number,
  options?: Intl.DateTimeFormatOptions,
): string {
  const date = value instanceof Date ? value : new Date(value);
  if (Number.isNaN(date.getTime())) {
    return String(value);
  }
  return getDateTimeFormatter(LOCALE_METADATA[locale].bcp47, options).format(date);
}

const BYTE_UNITS = ["B", "KB", "MB", "GB", "TB"] as const;

/** Formats a byte count into a concise human-readable string using the locale's decimal separator. */
export function formatBytes(locale: AppLocale, bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) {
    return "0 B";
  }
  let value = bytes;
  let unitIndex = 0;
  while (value >= 1024 && unitIndex < BYTE_UNITS.length - 1) {
    value /= 1024;
    unitIndex += 1;
  }
  const fractionDigits = unitIndex === 0 ? 0 : value >= 100 ? 0 : value >= 10 ? 1 : 2;
  const formatted = formatNumber(locale, value, {
    minimumFractionDigits: unitIndex === 0 ? 0 : fractionDigits,
    maximumFractionDigits: fractionDigits,
  });
  return `${formatted} ${BYTE_UNITS[unitIndex]}`;
}

/** Formats a throughput value in bytes per second (e.g. `485 MB/s`, `1,42 GB/s`). */
export function formatBytesPerSecond(locale: AppLocale, bytesPerSecond: number): string {
  return `${formatBytes(locale, bytesPerSecond)}/s`;
}

/** Formats a duration in seconds into a concise human-readable string (e.g. `< 1s`, `18s`, `2m 14s`, `1h 05m`). */
export function formatDurationSeconds(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) {
    return "";
  }
  if (seconds === 0) {
    return "0s";
  }
  if (seconds < 1) {
    return "< 1s";
  }
  const totalSeconds = Math.ceil(seconds);
  if (totalSeconds < 60) {
    return `${totalSeconds}s`;
  }
  const totalMinutes = Math.floor(totalSeconds / 60);
  const remSeconds = totalSeconds % 60;
  if (totalMinutes < 60) {
    return remSeconds > 0 ? `${totalMinutes}m ${remSeconds}s` : `${totalMinutes}m`;
  }
  const hours = Math.floor(totalMinutes / 60);
  const remMinutes = totalMinutes % 60;
  return remMinutes > 0 ? `${hours}h ${remMinutes}m` : `${hours}h`;
}

/** Formats a duration in milliseconds into a concise string (e.g. `42 ms`, `1.4 s`, `2m 15s`). */
export function formatDurationMs(locale: AppLocale, ms: number): string {
  if (!Number.isFinite(ms) || ms < 0) {
    return "";
  }
  if (ms < 1_000) {
    return `${Math.round(ms)} ms`;
  }
  const seconds = ms / 1_000;
  if (seconds < 60) {
    const decimals = seconds < 10 ? 2 : 1;
    const formatted = formatNumber(locale, seconds, {
      minimumFractionDigits: decimals,
      maximumFractionDigits: decimals,
    });
    return `${formatted} s`;
  }
  return formatDurationSeconds(seconds);
}

/**
 * Formats a timestamp relative to `nowMs` (e.g. `"vor 5 Minuten"` / `"5 minutes ago"`,
 * `"gestern"` / `"yesterday"`) when within the last 7 days, falling back to a concise date.
 */
export function formatRelativeTime(
  locale: AppLocale,
  value: Date | string | number,
  nowMs = Date.now(),
): string {
  const date = value instanceof Date ? value : new Date(value);
  const timestamp = date.getTime();
  if (Number.isNaN(timestamp)) {
    return String(value);
  }

  const diffSeconds = Math.round((timestamp - nowMs) / 1_000);
  const absSeconds = Math.abs(diffSeconds);
  const bcp47 = LOCALE_METADATA[locale].bcp47;

  const rtf = getRelativeTimeFormatter(bcp47);

  if (absSeconds < 45) {
    return rtf.format(0, "second");
  }
  if (absSeconds < 3_600) {
    return rtf.format(Math.round(diffSeconds / 60), "minute");
  }
  if (absSeconds < 86_400) {
    return rtf.format(Math.round(diffSeconds / 3_600), "hour");
  }
  if (absSeconds < 86_400 * 7) {
    return rtf.format(Math.round(diffSeconds / 86_400), "day");
  }

  return formatDateTime(locale, date, {
    day: "2-digit",
    month: "2-digit",
    year: "numeric",
  });
}
