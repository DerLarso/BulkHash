import type { AppLocale } from "../api";
import type { KeyCombo, ParsedKeyCombo } from "./types";

const BARE_MODIFIER_KEYS = new Set([
  "Control",
  "Shift",
  "Alt",
  "Meta",
  "AltGraph",
  "CapsLock",
  "NumLock",
  "ScrollLock",
  "OS",
]);

const SPECIAL_KEY_ALIASES: Readonly<Record<string, string>> = {
  esc: "Escape",
  escape: "Escape",
  space: "Space",
  spacebar: "Space",
  " ": "Space",
  enter: "Enter",
  return: "Enter",
  tab: "Tab",
  backspace: "Backspace",
  del: "Delete",
  delete: "Delete",
  ins: "Insert",
  insert: "Insert",
  home: "Home",
  end: "End",
  pageup: "PageUp",
  pgup: "PageUp",
  pagedown: "PageDown",
  pgdn: "PageDown",
  up: "ArrowUp",
  arrowup: "ArrowUp",
  down: "ArrowDown",
  arrowdown: "ArrowDown",
  left: "ArrowLeft",
  arrowleft: "ArrowLeft",
  right: "ArrowRight",
  arrowright: "ArrowRight",
  plus: "+",
  comma: ",",
  period: ".",
  slash: "/",
  backslash: "\\",
  minus: "-",
};

const DISPLAY_KEY_LABELS_DE: Readonly<Record<string, string>> = {
  Escape: "Esc",
  Space: "Leertaste",
  Enter: "Eingabe",
  Backspace: "Rücktaste",
  Delete: "Entf",
  Insert: "Einfg",
  Home: "Pos1",
  End: "Ende",
  PageUp: "Bild↑",
  PageDown: "Bild↓",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
};

const DISPLAY_KEY_LABELS_EN: Readonly<Record<string, string>> = {
  Escape: "Esc",
  Space: "Space",
  Enter: "Enter",
  Backspace: "Backspace",
  Delete: "Del",
  Insert: "Ins",
  Home: "Home",
  End: "End",
  PageUp: "PgUp",
  PageDown: "PgDn",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
};

const DISPLAY_KEY_LABELS_MAC: Readonly<Record<string, string>> = {
  Escape: "⎋",
  Space: "␣",
  Enter: "↩",
  Tab: "⇥",
  Backspace: "⌫",
  Delete: "⌦",
  Home: "↖",
  End: "↘",
  PageUp: "⇞",
  PageDown: "⇟",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
};

/** Detects whether the current host OS uses macOS Command (`⌘`) shortcut conventions. */
export function isMacPlatform(backendOs?: string | null): boolean {
  if (backendOs) {
    return backendOs.toLowerCase() === "macos" || backendOs.toLowerCase() === "darwin";
  }
  if (typeof navigator === "undefined") {
    return false;
  }
  const platform = navigator.platform || navigator.userAgent || "";
  return /mac|iphone|ipad|ipod/i.test(platform);
}

/** Normalizes a key token into its canonical BulkHash shortcut key identifier. */
export function normalizeKeyName(rawKey: string): string {
  if (rawKey === " ") {
    return "Space";
  }
  const trimmed = rawKey.trim();
  if (trimmed.length === 0) {
    return "";
  }
  const lower = trimmed.toLowerCase();
  if (lower in SPECIAL_KEY_ALIASES) {
    return SPECIAL_KEY_ALIASES[lower];
  }
  if (/^f([1-9]|1[0-2])$/i.test(trimmed)) {
    return trimmed.toUpperCase();
  }
  if (trimmed.length === 1) {
    return trimmed.toUpperCase();
  }
  return trimmed;
}

/** Parses a shortcut string (e.g. `"Mod+Shift+F"`, `"ctrl+o"`, `"Escape"`) into structured flags. */
export function parseKeyCombo(combo: string): ParsedKeyCombo | null {
  const raw = combo.trim();
  if (raw.length === 0) {
    return null;
  }

  // Handle literal "+" key cleanly (e.g. `"Mod++"` -> `["Mod", "+"]`).
  const tokens: string[] = [];
  let buffer = "";
  for (let i = 0; i < raw.length; i += 1) {
    const ch = raw[i];
    if (ch === "+" && buffer.length > 0) {
      tokens.push(buffer);
      buffer = "";
    } else {
      buffer += ch;
    }
  }
  if (buffer.length > 0) {
    tokens.push(buffer);
  }

  const parsed: ParsedKeyCombo = {
    mod: false,
    ctrl: false,
    alt: false,
    shift: false,
    meta: false,
    key: "",
  };

  for (let i = 0; i < tokens.length; i += 1) {
    const token = tokens[i].trim();
    if (!token) {
      continue;
    }
    const lower = token.toLowerCase();
    const isLast = i === tokens.length - 1;

    if (!isLast) {
      switch (lower) {
        case "mod":
        case "cmdorctrl":
        case "commandorcontrol":
        case "primary":
          parsed.mod = true;
          continue;
        case "ctrl":
        case "control":
        case "strg":
          parsed.ctrl = true;
          continue;
        case "alt":
        case "option":
        case "opt":
          parsed.alt = true;
          continue;
        case "shift":
        case "umschalt":
          parsed.shift = true;
          continue;
        case "meta":
        case "cmd":
        case "command":
        case "super":
        case "win":
          parsed.meta = true;
          continue;
        default:
          return null;
      }
    }

    const normalizedKey = normalizeKeyName(token);
    if (!normalizedKey || BARE_MODIFIER_KEYS.has(normalizedKey)) {
      return null;
    }
    parsed.key = normalizedKey;
  }

  return parsed.key ? parsed : null;
}

/** Formats a parsed combo into its deterministic canonical string (`Mod+Ctrl+Alt+Shift+Meta+Key`). */
export function formatCanonicalCombo(parsed: ParsedKeyCombo): KeyCombo {
  const parts: string[] = [];
  if (parsed.mod) parts.push("Mod");
  if (parsed.ctrl) parts.push("Ctrl");
  if (parsed.alt) parts.push("Alt");
  if (parsed.shift) parts.push("Shift");
  if (parsed.meta) parts.push("Meta");
  parts.push(parsed.key);
  return parts.join("+");
}

/** Validates and canonicalizes a shortcut combo string, returning `null` if invalid. */
export function normalizeKeyCombo(combo: string | null | undefined): KeyCombo | null {
  if (!combo) {
    return null;
  }
  const parsed = parseKeyCombo(combo);
  return parsed ? formatCanonicalCombo(parsed) : null;
}

/**
 * Extracts a canonical `KeyCombo` from a live `KeyboardEvent` (ideal for keybinding capture
 * in Settings). Returns `null` for bare modifier presses (`Control`, `Shift`, `Alt`, `Meta`).
 */
export function comboFromKeyboardEvent(
  event: Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">,
  isMac: boolean,
): KeyCombo | null {
  if (BARE_MODIFIER_KEYS.has(event.key)) {
    return null;
  }

  // Prefer digit code for top-row number keys when Shift alters `event.key` (e.g. Shift+1 -> "!").
  // For letters, keep layout-aware `event.key` (so QWERTZ/AZERTY Y/Z/A/Q work as printed) and
  // fall back to `event.code` only when modifiers or non-Latin layouts produce a non-ASCII letter.
  let keySource = event.key;
  if (event.code?.startsWith("Digit") && event.code.length === 6) {
    keySource = event.code.slice(5);
  } else if (
    event.code?.startsWith("Key") &&
    event.code.length === 4 &&
    !/^[a-zA-Z]$/.test(event.key)
  ) {
    keySource = event.code.slice(3);
  }

  const normalizedKey = normalizeKeyName(keySource);
  if (!normalizedKey || BARE_MODIFIER_KEYS.has(normalizedKey)) {
    return null;
  }

  const primaryPressed = isMac ? event.metaKey : event.ctrlKey;
  const secondaryControl = isMac ? event.ctrlKey : false;
  const secondaryMeta = isMac ? false : event.metaKey;

  return formatCanonicalCombo({
    mod: primaryPressed,
    ctrl: secondaryControl,
    alt: event.altKey,
    shift: event.shiftKey,
    meta: secondaryMeta,
    key: normalizedKey,
  });
}

/** Tests whether a DOM `KeyboardEvent` matches a canonical `KeyCombo` on the current platform. */
export function matchesKeyboardEvent(
  event: Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">,
  combo: KeyCombo,
  isMac: boolean,
): boolean {
  const parsed = parseKeyCombo(combo);
  if (!parsed) {
    return false;
  }

  const expectedCtrl = parsed.ctrl || (!isMac && parsed.mod);
  const expectedMeta = parsed.meta || (isMac && parsed.mod);

  if (
    event.ctrlKey !== expectedCtrl ||
    event.metaKey !== expectedMeta ||
    event.altKey !== parsed.alt ||
    event.shiftKey !== parsed.shift
  ) {
    return false;
  }

  const eventKey = normalizeKeyName(event.key);
  if (eventKey === parsed.key) {
    return true;
  }

  // Fallback to physical key code for Shift-altered digits, or for letters only when the
  // event did not already yield a plain ASCII letter (avoids QWERTZ/AZERTY Y/Z mismatches).
  if (parsed.key.length === 1) {
    if (event.code === `Digit${parsed.key}`) {
      return true;
    }
    if (!/^[a-zA-Z]$/.test(event.key) && event.code === `Key${parsed.key}`) {
      return true;
    }
  }

  return false;
}

/** Returns `true` when `target` is an editable form field or contenteditable region. */
export function isEditableTarget(target: EventTarget | null): boolean {
  if (!target || typeof target !== "object") {
    return false;
  }
  const el = target as HTMLElement;
  const tag = typeof el.tagName === "string" ? el.tagName.toUpperCase() : "";
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
    return !(el as HTMLInputElement).readOnly;
  }
  if (el.isContentEditable) {
    return true;
  }
  if (typeof el.closest === "function") {
    return Boolean(el.closest('[contenteditable="true"], [contenteditable=""], [role="textbox"]'));
  }
  return false;
}

export interface ShortcutFormatOptions {
  isMac: boolean;
  locale: AppLocale;
}

/** Returns individual localized, OS-native keycap labels (e.g. `["Strg", "O"]` or `["⌘", "O"]`). */
export function formatShortcutParts(
  combo: KeyCombo | null,
  options: ShortcutFormatOptions,
): string[] {
  if (!combo) {
    return [];
  }
  const parsed = parseKeyCombo(combo);
  if (!parsed) {
    return [];
  }

  const { isMac, locale } = options;
  const parts: string[] = [];

  if (isMac) {
    if (parsed.ctrl) parts.push("⌃");
    if (parsed.alt) parts.push("⌥");
    if (parsed.shift) parts.push("⇧");
    if (parsed.mod || parsed.meta) parts.push("⌘");
    parts.push(DISPLAY_KEY_LABELS_MAC[parsed.key] ?? parsed.key);
    return parts;
  }

  const ctrlLabel = locale === "de" ? "Strg" : "Ctrl";
  const shiftLabel = locale === "de" ? "Umschalt" : "Shift";
  const keyMap = locale === "de" ? DISPLAY_KEY_LABELS_DE : DISPLAY_KEY_LABELS_EN;

  if (parsed.mod || parsed.ctrl) parts.push(ctrlLabel);
  if (parsed.alt) parts.push("Alt");
  if (parsed.shift) parts.push(shiftLabel);
  if (parsed.meta) parts.push("Super");
  parts.push(keyMap[parsed.key] ?? parsed.key);
  return parts;
}

/** Formats a `KeyCombo` into a clean localized human-readable label (`"Strg+O"`, `"Ctrl+O"`, `"⌘O"`). */
export function formatShortcutDisplay(
  combo: KeyCombo | null,
  options: ShortcutFormatOptions,
): string {
  const parts = formatShortcutParts(combo, options);
  if (parts.length === 0) {
    return "";
  }
  return options.isMac ? parts.join("") : parts.join("+");
}
