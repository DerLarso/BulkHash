import type { ThemeMode } from "../api";
import {
  DEFAULT_THEME_FONTS,
  THEME_FONT_CSS_VARS,
  THEME_TOKEN_CSS_VARS,
  type FontPreset,
  type ThemeDefinition,
  type ThemeFonts,
  type ThemeInput,
  type ThemeOverrides,
  type ThemePreview,
  type ThemeTokens,
} from "./types";

/** Derives a preview swatch palette directly from a theme's semantic tokens. */
export function deriveThemePreview(
  tokens: Readonly<ThemeTokens>,
  overrides?: Partial<ThemePreview>,
): ThemePreview {
  return {
    canvas: overrides?.canvas ?? tokens.bgCanvas,
    surface: overrides?.surface ?? tokens.bgSurface,
    subtle: overrides?.subtle ?? tokens.bgSubtle,
    border: overrides?.border ?? tokens.borderDefault,
    text: overrides?.text ?? tokens.textPrimary,
    muted: overrides?.muted ?? tokens.textMuted,
    accent: overrides?.accent ?? tokens.accent,
    success: overrides?.success ?? tokens.toneSuccess,
    warning: overrides?.warning ?? tokens.toneWarning,
    danger: overrides?.danger ?? tokens.toneDanger,
  };
}

/**
 * Defines a normalized theme preset. Automatically derives preview swatches from `tokens`
 * unless explicitly overridden.
 */
export function defineTheme(input: ThemeInput): ThemeDefinition {
  const tokens: ThemeTokens = { ...input.tokens };
  const fonts = input.fonts ? { ...input.fonts } : undefined;
  return {
    id: input.id.trim().toLowerCase(),
    appearance: input.appearance,
    name: input.name,
    description: input.description,
    nameKey: input.nameKey,
    descriptionKey: input.descriptionKey,
    fonts,
    tokens,
    preview: deriveThemePreview(tokens, input.preview),
  };
}

/**
 * Creates a new theme preset by extending an existing one and overriding only the desired
 * color tokens, font stacks, or metadata.
 */
export function extendTheme(
  base: ThemeDefinition,
  overrides: ThemeOverrides,
): ThemeDefinition {
  const mergedTokens: ThemeTokens = {
    ...base.tokens,
    ...overrides.tokens,
  };
  const mergedFonts: Partial<ThemeFonts> | undefined =
    base.fonts || overrides.fonts
      ? {
          ...base.fonts,
          ...overrides.fonts,
        }
      : undefined;

  return defineTheme({
    id: overrides.id,
    appearance: overrides.appearance ?? base.appearance,
    name: overrides.name,
    description: overrides.description ?? base.description,
    nameKey: overrides.nameKey,
    descriptionKey: overrides.descriptionKey,
    fonts: mergedFonts,
    tokens: mergedTokens,
    preview: overrides.preview,
  });
}

/**
 * Resolves effective sans & mono font stacks for a theme, applying an explicit user font
 * preset override when provided and falling back to theme/default stacks.
 */
export function resolveThemeFonts(
  theme: ThemeDefinition,
  fontPreset?: FontPreset | null,
): ThemeFonts {
  return {
    sans: fontPreset?.sans ?? theme.fonts?.sans ?? DEFAULT_THEME_FONTS.sans,
    mono: fontPreset?.mono ?? theme.fonts?.mono ?? DEFAULT_THEME_FONTS.mono,
  };
}

/** Converts a `ThemeDefinition` (and optional font preset) into CSS custom property assignments. */
export function themeToCssVariables(
  theme: ThemeDefinition,
  fontPreset?: FontPreset | null,
): Record<string, string> {
  const vars: Record<string, string> = {};
  const fonts = resolveThemeFonts(theme, fontPreset);

  for (const [key, cssVar] of Object.entries(THEME_FONT_CSS_VARS) as Array<
    [keyof ThemeFonts, `--${string}`]
  >) {
    vars[cssVar] = fonts[key];
  }

  for (const [key, cssVar] of Object.entries(THEME_TOKEN_CSS_VARS) as Array<
    [keyof ThemeTokens, `--${string}`]
  >) {
    vars[cssVar] = theme.tokens[key];
  }

  return vars;
}

/**
 * Applies the active theme's visual tokens and typography stacks to `document.documentElement`.
 * Layout tokens (spacing, radii, font scale, bar heights) are never mutated.
 */
export function applyThemeToDocument(
  theme: ThemeDefinition,
  mode: ThemeMode,
  fontPreset?: FontPreset | null,
): void {
  if (typeof document === "undefined") {
    return;
  }
  const root = document.documentElement;
  root.dataset.theme = theme.appearance;
  root.dataset.themeMode = mode;
  root.dataset.themeId = theme.id;
  if (fontPreset) {
    root.dataset.fontId = fontPreset.id;
  }
  root.style.colorScheme = theme.appearance;

  const cssVars = themeToCssVariables(theme, fontPreset);
  for (const [cssVar, value] of Object.entries(cssVars)) {
    root.style.setProperty(cssVar, value);
  }
}

/** Removes inline theme CSS custom properties from `document.documentElement`. */
export function clearThemeFromDocument(): void {
  if (typeof document === "undefined") {
    return;
  }
  const root = document.documentElement;
  for (const cssVar of Object.values(THEME_FONT_CSS_VARS)) {
    root.style.removeProperty(cssVar);
  }
  for (const cssVar of Object.values(THEME_TOKEN_CSS_VARS)) {
    root.style.removeProperty(cssVar);
  }
  root.style.removeProperty("color-scheme");
}
