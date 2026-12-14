import type { ShortcutDefinition } from "./types";

/**
 * Built-in default BulkHash keyboard shortcuts.
 *
 * Adding a new default shortcut in future features only requires appending an entry here
 * (or calling `shortcuts.register(...)`) and binding its handler via `shortcuts.bind(id, fn)`.
 */
export const DEFAULT_SHORTCUTS: readonly ShortcutDefinition[] = [
  // Navigation
  {
    id: "nav.dashboard",
    category: "navigation",
    scope: "global",
    labelKey: "shortcuts.nav.dashboard",
    defaultCombo: "Mod+1",
  },
  {
    id: "nav.scanner",
    category: "navigation",
    scope: "global",
    labelKey: "shortcuts.nav.scanner",
    defaultCombo: "Mod+2",
  },
  {
    id: "nav.explorer",
    category: "navigation",
    scope: "global",
    labelKey: "shortcuts.nav.explorer",
    defaultCombo: "Mod+3",
  },
  {
    id: "nav.diff",
    category: "navigation",
    scope: "global",
    labelKey: "shortcuts.nav.diff",
    defaultCombo: "Mod+4",
  },
  {
    id: "nav.monitor",
    category: "navigation",
    scope: "global",
    labelKey: "shortcuts.nav.monitor",
    defaultCombo: "Mod+5",
  },
  {
    id: "nav.settings",
    category: "navigation",
    scope: "global",
    labelKey: "shortcuts.nav.settings",
    defaultCombo: "Mod+,",
  },

  // General & global workspace actions (handlers bound by layout / feature views)
  {
    id: "ui.toggleSidebar",
    category: "general",
    scope: "global",
    labelKey: "shortcuts.ui.toggleSidebar",
    defaultCombo: "Mod+B",
  },
  {
    id: "action.openSnapshot",
    category: "general",
    scope: "global",
    labelKey: "shortcuts.action.openSnapshot",
    defaultCombo: "Mod+O",
  },
  {
    id: "action.search",
    category: "general",
    scope: "global",
    labelKey: "shortcuts.action.search",
    defaultCombo: "Mod+F",
    allowInInput: true,
  },
  {
    id: "action.cancel",
    category: "general",
    scope: "global",
    labelKey: "shortcuts.action.cancel",
    defaultCombo: "Escape",
    allowInInput: true,
  },
];
