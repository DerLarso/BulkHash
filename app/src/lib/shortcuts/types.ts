import type { TranslationKey } from "../i18n";
import type { AppSection } from "../types";

/** Logical grouping for shortcuts (used for future Settings keybinding UI). */
export type ShortcutCategory = "navigation" | "scanner" | "explorer" | "diff" | "general";

/** Execution scope controlling where a shortcut is active. */
export type ShortcutScope = "global" | AppSection;

/**
 * Platform-neutral canonical key combination string (e.g. `"Mod+O"`, `"Mod+Shift+F"`, `"Escape"`).
 * `"Mod"` maps automatically to `Meta` (`⌘`) on macOS and `Ctrl` on Linux/Windows.
 */
export type KeyCombo = string;

/** Structured representation of a parsed key combination. */
export interface ParsedKeyCombo {
  /** Platform-adaptive primary modifier (`Meta` on macOS, `Ctrl` on Linux/Windows). */
  mod: boolean;
  /** Explicit Control modifier (independent of `mod`). */
  ctrl: boolean;
  /** Alt / Option modifier. */
  alt: boolean;
  /** Shift modifier. */
  shift: boolean;
  /** Explicit Meta / Super / Command modifier (independent of `mod`). */
  meta: boolean;
  /** Canonical normalized key identifier (e.g. `"O"`, `"1"`, `"Escape"`, `","`, `"F5"`). */
  key: string;
}

/** Built-in BulkHash shortcut identifiers (extensible with arbitrary string IDs). */
export type BuiltinShortcutId =
  | "nav.dashboard"
  | "nav.scanner"
  | "nav.explorer"
  | "nav.diff"
  | "nav.monitor"
  | "nav.settings"
  | "ui.toggleSidebar"
  | "action.openSnapshot"
  | "action.search"
  | "action.cancel";

/** Any registered shortcut identifier. */
export type ShortcutId = BuiltinShortcutId | (string & {});

/** Declarative definition for a shortcut registered in the engine. */
export interface ShortcutDefinition {
  id: ShortcutId;
  category: ShortcutCategory;
  scope: ShortcutScope;
  labelKey: TranslationKey;
  descriptionKey?: TranslationKey;
  /** Default platform-neutral combo, or `null` if unbound by default. */
  defaultCombo: KeyCombo | null;
  /**
   * Whether the shortcut may trigger while focus is inside an editable input/textarea/select.
   * Defaults to `true` for plain `"Escape"` and `false` for all other combos.
   */
  allowInInput?: boolean;
  /** Whether `event.preventDefault()` is invoked when a handler executes (default: `true`). */
  preventDefault?: boolean;
  /** Whether the user can rebind or disable this shortcut in Settings (default: `true`). */
  customizable?: boolean;
  /** Whether repeated keydown events while holding the key should fire (default: `false`). */
  allowRepeat?: boolean;
}

/** User customization record persisted per shortcut ID. */
export interface ShortcutOverride {
  /** Custom normalized combo, or `null` when explicitly unbound by the user. */
  combo?: KeyCombo | null;
  /** Set to `false` to temporarily disable a shortcut without losing its combo. */
  enabled?: boolean;
}

/** Persisted map of user shortcut overrides keyed by `ShortcutId`. */
export type ShortcutOverridesMap = Record<string, ShortcutOverride>;

/** Effective runtime view of a registered shortcut after applying user overrides. */
export interface ResolvedShortcut extends ShortcutDefinition {
  combo: KeyCombo | null;
  enabled: boolean;
  isCustomized: boolean;
  hasHandler: boolean;
}

/** Conflict descriptor returned when checking or assigning a shortcut key combination. */
export interface ShortcutConflict {
  existingId: string;
  combo: KeyCombo;
  scope: ShortcutScope;
}

/**
 * Handler callback invoked when a shortcut triggers.
 * Return `false` to decline handling and allow event propagation / fallback matching.
 */
export type ShortcutHandler = (event: KeyboardEvent) => void | boolean | Promise<void>;
