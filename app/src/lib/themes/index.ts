/**
 * BulkHash Theme System & Registry
 *
 * Adding or modifying a theme requires editing only a single declarative preset object in
 * `presets/light.ts` or `presets/dark.ts` (or registering one dynamically via `registerTheme()`):
 *   - Colors, frosted glass, borders, elevation shadows, and focus rings live in `tokens`.
 *   - Optional typography overrides (`--font-sans`, `--font-mono`) live in `fonts`.
 *   - Layout metrics (spacing, radii, typography scale, bar heights) are intentionally excluded
 *     so all themes preserve identical layout geometry.
 *   - Persisted theme IDs are validated strings in Rust (`settings.json`), so adding new frontend
 *     themes requires zero backend changes.
 */

import {
  DEFAULT_DARK_THEME_ID,
  DARK_THEME_PRESETS,
  catppuccinMacchiatoTheme,
  catppuccinMochaTheme,
  midnightSlateTheme,
  nordDarkTheme,
} from "./presets/dark";
import {
  DEFAULT_LIGHT_THEME_ID,
  LIGHT_THEME_PRESETS,
  catppuccinLatteTheme,
  defaultLightTheme,
  nordLightTheme,
  rosePineDawnTheme,
} from "./presets/light";
import type { ThemeAppearance, ThemeDefinition } from "./types";

export {
  DEFAULT_THEME_FONTS,
  THEME_FONT_CSS_VARS,
  THEME_TOKEN_CSS_VARS,
  type FontPreset,
  type FontPresetCategory,
  type FontPresetInput,
  type ThemeAppearance,
  type ThemeDefinition,
  type ThemeFonts,
  type ThemeInput,
  type ThemeOverrides,
  type ThemePreview,
  type ThemeTokens,
} from "./types";
export {
  BUILTIN_FONT_PRESETS,
  DEFAULT_FONT_PRESET_ID,
  defineFontPreset,
  getAllFontPresets,
  getFontPresetById,
  ibmPlexSansFontPreset,
  interFontPreset,
  jetBrainsMonoFontPreset,
  plusJakartaSansFontPreset,
  registerFontPreset,
  resolveFontPreset,
  spaceGroteskFontPreset,
  subscribeFontRegistry,
  systemFontPreset,
  unregisterFontPreset,
} from "./fonts";
export {
  applyThemeToDocument,
  clearThemeFromDocument,
  defineTheme,
  deriveThemePreview,
  extendTheme,
  resolveThemeFonts,
  themeToCssVariables,
} from "./apply";
export {
  DEFAULT_LIGHT_THEME_ID,
  LIGHT_THEME_PRESETS,
  catppuccinLatteTheme,
  defaultLightTheme,
  nordLightTheme,
  rosePineDawnTheme,
  DEFAULT_DARK_THEME_ID,
  DARK_THEME_PRESETS,
  catppuccinMacchiatoTheme,
  catppuccinMochaTheme,
  midnightSlateTheme,
  nordDarkTheme,
};

/** All built-in themes in display order (light presets followed by dark presets). */
export const BUILTIN_THEMES: readonly ThemeDefinition[] = [
  ...LIGHT_THEME_PRESETS,
  ...DARK_THEME_PRESETS,
];

const themeRegistry = new Map<string, ThemeDefinition>(
  BUILTIN_THEMES.map((preset) => [preset.id, preset]),
);

const BUILTIN_IDS = new Set<string>(BUILTIN_THEMES.map((preset) => preset.id));
const registryListeners = new Set<() => void>();

function notifyRegistryListeners(): void {
  for (const listener of registryListeners) {
    listener();
  }
}

/** Subscribes to runtime `registerTheme` / `unregisterTheme` mutations. */
export function subscribeThemeRegistry(listener: () => void): () => void {
  registryListeners.add(listener);
  return () => {
    registryListeners.delete(listener);
  };
}

/** Returns the default preset ID for a given appearance (`"default-light"` or `"catppuccin-mocha"`). */
export function getDefaultThemeId(appearance: ThemeAppearance): string {
  return appearance === "dark" ? DEFAULT_DARK_THEME_ID : DEFAULT_LIGHT_THEME_ID;
}

/** Returns all currently registered themes across both appearances. */
export function getAllThemes(): ThemeDefinition[] {
  return Array.from(themeRegistry.values());
}

/** Returns all registered themes matching `"light"` or `"dark"`. */
export function getThemesByAppearance(appearance: ThemeAppearance): ThemeDefinition[] {
  const result: ThemeDefinition[] = [];
  for (const preset of themeRegistry.values()) {
    if (preset.appearance === appearance) {
      result.push(preset);
    }
  }
  return result;
}

/** Looks up a registered theme by its ID (case-insensitive). */
export function getThemeById(id: string | null | undefined): ThemeDefinition | undefined {
  if (!id) {
    return undefined;
  }
  return themeRegistry.get(id.trim().toLowerCase());
}

/** Checks whether `id` is registered for the given appearance (or either appearance if omitted). */
export function isRegisteredThemeId(
  id: unknown,
  appearance?: ThemeAppearance,
): id is string {
  if (typeof id !== "string") {
    return false;
  }
  const found = getThemeById(id);
  if (!found) {
    return false;
  }
  return appearance ? found.appearance === appearance : true;
}

/**
 * Resolves a theme ID for a specific appearance, falling back to the appearance's default theme
 * if the ID is missing, unknown, or belongs to the opposite appearance.
 */
export function resolveThemeForAppearance(
  id: string | null | undefined,
  appearance: ThemeAppearance,
): ThemeDefinition {
  const candidate = getThemeById(id);
  if (candidate && candidate.appearance === appearance) {
    return candidate;
  }
  return appearance === "dark" ? catppuccinMochaTheme : defaultLightTheme;
}

/**
 * Registers or overrides a theme preset at runtime (e.g. for future user/plugin themes).
 */
export function registerTheme(theme: ThemeDefinition): void {
  themeRegistry.set(theme.id.trim().toLowerCase(), theme);
  notifyRegistryListeners();
}

/**
 * Unregisters a previously registered custom theme. Built-in presets cannot be removed.
 */
export function unregisterTheme(id: string): boolean {
  const key = id.trim().toLowerCase();
  if (BUILTIN_IDS.has(key)) {
    return false;
  }
  const removed = themeRegistry.delete(key);
  if (removed) {
    notifyRegistryListeners();
  }
  return removed;
}
