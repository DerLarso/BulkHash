import type { AppLocale } from "../api";
import {
  DEFAULT_SHORTCUTS,
  formatShortcutDisplay,
  formatShortcutParts,
  isEditableTarget,
  matchesKeyboardEvent,
  normalizeKeyCombo,
  type KeyCombo,
  type ResolvedShortcut,
  type ShortcutCategory,
  type ShortcutConflict,
  type ShortcutDefinition,
  type ShortcutHandler,
  type ShortcutId,
  type ShortcutOverride,
  type ShortcutOverridesMap,
  type ShortcutScope,
} from "../shortcuts";
import type { AppSection } from "../types";

const SHORTCUTS_STORAGE_KEY = "bulkhash:shortcuts:v1";

function scopesOverlap(a: ShortcutScope, b: ShortcutScope): boolean {
  return a === b || a === "global" || b === "global";
}

function readPersistedOverrides(): ShortcutOverridesMap {
  if (typeof window === "undefined") {
    return {};
  }
  try {
    const raw = window.localStorage.getItem(SHORTCUTS_STORAGE_KEY);
    if (!raw) {
      return {};
    }
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return {};
    }
    const sanitized: ShortcutOverridesMap = {};
    for (const [id, entry] of Object.entries(parsed as Record<string, unknown>)) {
      if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
        continue;
      }
      const record = entry as Record<string, unknown>;
      const override: ShortcutOverride = {};
      if ("combo" in record) {
        if (record.combo === null) {
          override.combo = null;
        } else if (typeof record.combo === "string") {
          const normalized = normalizeKeyCombo(record.combo);
          if (normalized) {
            override.combo = normalized;
          }
        }
      }
      if (typeof record.enabled === "boolean") {
        override.enabled = record.enabled;
      }
      if ("combo" in override || "enabled" in override) {
        sanitized[id] = override;
      }
    }
    return sanitized;
  } catch {
    return {};
  }
}

function writePersistedOverrides(overrides: ShortcutOverridesMap): void {
  if (typeof window === "undefined") {
    return;
  }
  try {
    if (Object.keys(overrides).length === 0) {
      window.localStorage.removeItem(SHORTCUTS_STORAGE_KEY);
    } else {
      window.localStorage.setItem(SHORTCUTS_STORAGE_KEY, JSON.stringify(overrides));
    }
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

export interface SetComboResult {
  ok: boolean;
  combo: KeyCombo | null;
  conflicts: ShortcutConflict[];
}

/**
 * Reactive keyboard shortcut engine managing shortcut definitions, user overrides,
 * conflict detection, LIFO action handler stacks, and global `keydown` dispatching.
 */
export class ShortcutStore {
  /** Global master switch for shortcut execution. */
  enabled = $state(true);
  /**
   * Set to `true` while a Settings keybinding input is actively recording a new combo,
   * temporarily suspending normal shortcut execution.
   */
  recording = $state(false);
  /** Ordered list of registered shortcut definitions. */
  definitions = $state<ShortcutDefinition[]>([]);
  /** Persisted per-ID user customizations (`combo` / `enabled`). */
  overrides = $state<ShortcutOverridesMap>({});

  /** Reactive revision counter bumped whenever handlers bind/unbind so `hasHandler` updates. */
  #handlerVersion = $state(0);
  #handlers = new Map<string, ShortcutHandler[]>();

  readonly list = $derived.by<ResolvedShortcut[]>(() => {
    void this.#handlerVersion;
    return this.definitions.map((def) => this.#resolveDefinition(def));
  });

  readonly byCategory = $derived.by<Record<ShortcutCategory, ResolvedShortcut[]>>(() => {
    const groups: Record<ShortcutCategory, ResolvedShortcut[]> = {
      navigation: [],
      scanner: [],
      explorer: [],
      diff: [],
      general: [],
    };
    for (const item of this.list) {
      groups[item.category].push(item);
    }
    return groups;
  });

  readonly customizedCount = $derived(
    this.list.reduce((count, item) => count + (item.isCustomized ? 1 : 0), 0),
  );

  constructor(initialDefinitions: readonly ShortcutDefinition[] = DEFAULT_SHORTCUTS) {
    this.definitions = initialDefinitions.map((def) => ({
      ...def,
      defaultCombo: def.defaultCombo ? normalizeKeyCombo(def.defaultCombo) : null,
    }));
    this.overrides = readPersistedOverrides();
  }

  /** Registers or updates a shortcut definition and returns an unregister cleanup callback. */
  register(definition: ShortcutDefinition): () => void {
    const normalizedDef: ShortcutDefinition = {
      ...definition,
      defaultCombo: definition.defaultCombo ? normalizeKeyCombo(definition.defaultCombo) : null,
    };

    const existingIndex = this.definitions.findIndex((item) => item.id === normalizedDef.id);
    if (existingIndex >= 0) {
      const next = [...this.definitions];
      next[existingIndex] = normalizedDef;
      this.definitions = next;
    } else {
      this.definitions = [...this.definitions, normalizedDef];
    }

    return () => {
      this.definitions = this.definitions.filter((item) => item.id !== normalizedDef.id);
    };
  }

  /** Registers multiple shortcut definitions at once and returns a combined unregister callback. */
  registerMany(definitions: readonly ShortcutDefinition[]): () => void {
    const cleanups = definitions.map((def) => this.register(def));
    return () => {
      for (const cleanup of cleanups) {
        cleanup();
      }
    };
  }

  /**
   * Binds an execution handler onto the LIFO stack for `id` and returns an unbind cleanup function.
   *
   * Most recently bound handlers run first (ideal for modals/popovers temporarily overriding `Escape`).
   */
  bind(id: ShortcutId, handler: ShortcutHandler): () => void {
    const stack = this.#handlers.get(id) ?? [];
    stack.push(handler);
    this.#handlers.set(id, stack);
    this.#handlerVersion += 1;

    return () => {
      const current = this.#handlers.get(id);
      if (!current) {
        return;
      }
      const idx = current.lastIndexOf(handler);
      if (idx >= 0) {
        current.splice(idx, 1);
      }
      if (current.length === 0) {
        this.#handlers.delete(id);
      }
      this.#handlerVersion += 1;
    };
  }

  /** Resolves a single shortcut by ID including active combo, enabled flag, and customization status. */
  getResolved(id: ShortcutId): ResolvedShortcut | null {
    void this.#handlerVersion;
    const def = this.definitions.find((item) => item.id === id);
    return def ? this.#resolveDefinition(def) : null;
  }

  /** Checks whether `combo` collides with another enabled shortcut in an overlapping scope. */
  findConflicts(
    combo: KeyCombo,
    scope: ShortcutScope,
    excludeId?: ShortcutId,
  ): ShortcutConflict[] {
    const normalized = normalizeKeyCombo(combo);
    if (!normalized) {
      return [];
    }
    const conflicts: ShortcutConflict[] = [];
    for (const item of this.list) {
      if (item.id === excludeId || !item.enabled || !item.combo) {
        continue;
      }
      if (item.combo === normalized && scopesOverlap(item.scope, scope)) {
        conflicts.push({
          existingId: item.id,
          combo: normalized,
          scope: item.scope,
        });
      }
    }
    return conflicts;
  }

  /**
   * Assigns a custom key combination (or `null` to unbind) to a customizable shortcut.
   * Rejects conflicting combos unless `options.allowConflicts` is `true`.
   */
  setCombo(
    id: ShortcutId,
    combo: KeyCombo | null,
    options?: { allowConflicts?: boolean },
  ): SetComboResult {
    const def = this.definitions.find((item) => item.id === id);
    if (!def || def.customizable === false) {
      return { ok: false, combo: null, conflicts: [] };
    }

    const normalized = combo === null ? null : normalizeKeyCombo(combo);
    if (combo !== null && normalized === null) {
      return { ok: false, combo: null, conflicts: [] };
    }

    const conflicts =
      normalized !== null ? this.findConflicts(normalized, def.scope, id) : [];
    if (conflicts.length > 0 && !options?.allowConflicts) {
      return { ok: false, combo: normalized, conflicts };
    }

    this.#updateOverride(id, def, { combo: normalized });
    return { ok: true, combo: normalized, conflicts };
  }

  /** Enables or disables a single customizable shortcut without altering its combo. */
  setShortcutEnabled(id: ShortcutId, enabled: boolean): boolean {
    const def = this.definitions.find((item) => item.id === id);
    if (!def || def.customizable === false) {
      return false;
    }
    this.#updateOverride(id, def, { enabled });
    return true;
  }

  /** Resets a single shortcut back to its built-in default combo and enabled state. */
  resetShortcut(id: ShortcutId): void {
    if (!(id in this.overrides)) {
      return;
    }
    const next = { ...this.overrides };
    delete next[id];
    this.overrides = next;
    writePersistedOverrides(next);
  }

  /** Resets all customized shortcuts back to factory defaults. */
  resetAll(): void {
    this.overrides = {};
    writePersistedOverrides({});
  }

  /** Returns a shallow clone of user overrides (useful for future settings export/sync). */
  exportOverrides(): ShortcutOverridesMap {
    return { ...this.overrides };
  }

  /** Replaces active user overrides from an external source (e.g. imported settings). */
  importOverrides(overrides: ShortcutOverridesMap): void {
    const sanitized: ShortcutOverridesMap = {};
    for (const [id, entry] of Object.entries(overrides)) {
      const clean: ShortcutOverride = {};
      if ("combo" in entry) {
        clean.combo = entry.combo === null ? null : normalizeKeyCombo(entry.combo);
      }
      if (typeof entry.enabled === "boolean") {
        clean.enabled = entry.enabled;
      }
      if ("combo" in clean || "enabled" in clean) {
        sanitized[id] = clean;
      }
    }
    this.overrides = sanitized;
    writePersistedOverrides(sanitized);
  }

  /** Formats a shortcut's active combo into a localized, OS-native display string. */
  formatForDisplay(id: ShortcutId, locale: AppLocale, isMac = false): string {
    const resolved = this.getResolved(id);
    if (!resolved || !resolved.enabled || !resolved.combo) {
      return "";
    }
    return formatShortcutDisplay(resolved.combo, { isMac, locale });
  }

  /** Returns localized, OS-native keycap tokens for rendering `<kbd>` chips. */
  formatParts(id: ShortcutId, locale: AppLocale, isMac = false): string[] {
    const resolved = this.getResolved(id);
    if (!resolved || !resolved.enabled || !resolved.combo) {
      return [];
    }
    return formatShortcutParts(resolved.combo, { isMac, locale });
  }

  /**
   * Evaluates a DOM `KeyboardEvent` against active shortcuts (scoped shortcuts take precedence
   * over global shortcuts). Returns `true` if a bound handler handled the event.
   */
  handleKeydown(event: KeyboardEvent, activeSection: AppSection, isMac: boolean): boolean {
    if (!this.enabled || this.recording || event.defaultPrevented || event.isComposing) {
      return false;
    }

    const inEditable = isEditableTarget(event.target);

    // Evaluate section-scoped shortcuts before global shortcuts.
    const candidates = [
      ...this.list.filter((item) => item.scope === activeSection),
      ...this.list.filter((item) => item.scope === "global"),
    ];

    for (const shortcut of candidates) {
      if (!shortcut.enabled || !shortcut.combo) {
        continue;
      }
      if (event.repeat && !shortcut.allowRepeat) {
        continue;
      }
      if (!matchesKeyboardEvent(event, shortcut.combo, isMac)) {
        continue;
      }

      const allowInInput = shortcut.allowInInput ?? shortcut.combo === "Escape";
      if (inEditable && !allowInInput) {
        continue;
      }

      const stack = this.#handlers.get(shortcut.id);
      if (!stack || stack.length === 0) {
        continue;
      }

      // Walk handlers LIFO; a handler returning `false` explicitly declines handling.
      for (let i = stack.length - 1; i >= 0; i -= 1) {
        const result = stack[i](event);
        if (result !== false) {
          if (shortcut.preventDefault !== false) {
            event.preventDefault();
          }
          return true;
        }
      }
    }

    return false;
  }

  /** Attaches the global `window` `keydown` listener and returns its cleanup function. */
  attachWindowListener(
    getActiveSection: () => AppSection,
    getIsMac: () => boolean,
  ): () => void {
    if (typeof window === "undefined") {
      return () => {};
    }
    const listener = (event: KeyboardEvent) => {
      this.handleKeydown(event, getActiveSection(), getIsMac());
    };
    window.addEventListener("keydown", listener);
    return () => {
      window.removeEventListener("keydown", listener);
    };
  }

  #resolveDefinition(def: ShortcutDefinition): ResolvedShortcut {
    const override = this.overrides[def.id];
    const combo =
      override && "combo" in override ? (override.combo ?? null) : def.defaultCombo;
    const enabled = override?.enabled ?? true;
    const isCustomized = combo !== def.defaultCombo || !enabled;
    const stack = this.#handlers.get(def.id);

    return {
      ...def,
      combo,
      enabled,
      isCustomized,
      hasHandler: Boolean(stack && stack.length > 0),
    };
  }

  #updateOverride(
    id: string,
    def: ShortcutDefinition,
    patch: ShortcutOverride,
  ): void {
    const current = this.overrides[id] ?? {};
    const merged: ShortcutOverride = { ...current, ...patch };

    const effectiveCombo = "combo" in merged ? (merged.combo ?? null) : def.defaultCombo;
    const effectiveEnabled = merged.enabled ?? true;

    const next = { ...this.overrides };
    if (effectiveCombo === def.defaultCombo && effectiveEnabled) {
      delete next[id];
    } else {
      const compact: ShortcutOverride = {};
      if (effectiveCombo !== def.defaultCombo) {
        compact.combo = effectiveCombo;
      }
      if (!effectiveEnabled) {
        compact.enabled = false;
      }
      next[id] = compact;
    }

    this.overrides = next;
    writePersistedOverrides(next);
  }
}
