import type { TranslationKey } from "../i18n";

/** Base brightness mode of a theme preset. */
export type ThemeAppearance = "light" | "dark";

/**
 * Typography stacks a theme can customize without altering layout dimensions or spacing.
 * Omit either field in a preset to inherit BulkHash's default font stack.
 */
export interface ThemeFonts {
  sans: string;
  mono: string;
}

/** Default BulkHash UI (`Inter`) and monospace (`JetBrains Mono`) font stacks. */
export const DEFAULT_THEME_FONTS: Readonly<ThemeFonts> = {
  sans: '"Inter Variable", "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif',
  mono: '"JetBrains Mono Variable", "JetBrains Mono", "Fira Code", ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace',
};

/** Stylistic category badge shown for a selectable font preset. */
export type FontPresetCategory = "sans" | "mono" | "system";

/** Selectable UI font preset registered in BulkHash's font registry. */
export interface FontPreset {
  /** Stable kebab-case identifier persisted in `settings.json` (e.g. `"inter"`, `"ibm-plex-sans"`). */
  readonly id: string;
  /** Fallback display name shown when no `nameKey` translation is provided. */
  readonly name: string;
  /** Optional fallback short description. */
  readonly description?: string;
  /** Optional i18n key for localized preset name. */
  readonly nameKey?: TranslationKey;
  /** Optional i18n key for localized description. */
  readonly descriptionKey?: TranslationKey;
  /** Broad typographic classification used for subtle badges in Settings. */
  readonly category: FontPresetCategory;
  /** CSS `font-family` stack applied to `--font-sans`. */
  readonly sans: string;
  /** Optional `--font-mono` override (inherits the theme/default monospace stack when omitted). */
  readonly mono?: string;
  /** Optional custom specimen preview text shown inside the Font Selector card. */
  readonly previewSample?: string;
}

/** Input accepted by `defineFontPreset()`. */
export interface FontPresetInput {
  id: string;
  name: string;
  description?: string;
  nameKey?: TranslationKey;
  descriptionKey?: TranslationKey;
  category: FontPresetCategory;
  sans: string;
  mono?: string;
  previewSample?: string;
}

/**
 * Complete set of visual CSS tokens controlled by a theme preset.
 *
 * Intentionally excludes layout metrics (spacing, radii, font sizes, titlebar/statusbar heights)
 * so switching themes keeps layout and geometry identical while changing colors, elevation,
 * glass tinting, and typography.
 */
export interface ThemeTokens {
  // Surfaces & backgrounds
  bgCanvas: string;
  bgSurface: string;
  bgElevated: string;
  bgSubtle: string;
  bgHover: string;
  bgActive: string;

  // Frosted glass overlays
  bgGlass: string;
  bgGlassElevated: string;
  borderGlass: string;
  blurGlass: string;
  shadowGlassUp: string;

  // Borders
  borderSubtle: string;
  borderDefault: string;
  borderStrong: string;

  // Text colors
  textPrimary: string;
  textSecondary: string;
  textMuted: string;
  textInverse: string;

  // Brand / interactive accent
  accent: string;
  accentHover: string;
  accentSoft: string;
  accentBorder: string;
  accentText: string;

  // Semantic status tones
  toneNeutral: string;
  toneNeutralBg: string;
  toneNeutralBorder: string;

  toneInfo: string;
  toneInfoBg: string;
  toneInfoBorder: string;

  toneSuccess: string;
  toneSuccessBg: string;
  toneSuccessBorder: string;

  toneWarning: string;
  toneWarningBg: string;
  toneWarningBorder: string;

  toneDanger: string;
  toneDangerBg: string;
  toneDangerBorder: string;

  // Elevation & focus ring
  shadowXs: string;
  shadowSm: string;
  shadowMd: string;
  focusRing: string;
}

/** Swatch palette rendered inside the Settings Theme Selector preview cards. */
export interface ThemePreview {
  canvas: string;
  surface: string;
  subtle: string;
  border: string;
  text: string;
  muted: string;
  accent: string;
  success: string;
  warning: string;
  danger: string;
}

/** Normalized, immutable theme preset registered in BulkHash. */
export interface ThemeDefinition {
  /** Stable kebab-case identifier persisted in `settings.json` (e.g. `"catppuccin-mocha"`). */
  readonly id: string;
  /** Whether this preset belongs to Light mode or Dark mode. */
  readonly appearance: ThemeAppearance;
  /** Fallback display name used if no `nameKey` translation is provided. */
  readonly name: string;
  /** Fallback short description used if no `descriptionKey` translation is provided. */
  readonly description?: string;
  /** Optional i18n key for localized theme name. */
  readonly nameKey?: TranslationKey;
  /** Optional i18n key for localized theme description. */
  readonly descriptionKey?: TranslationKey;
  /** Optional typography overrides (`--font-sans`, `--font-mono`). */
  readonly fonts?: Readonly<Partial<ThemeFonts>>;
  /** Full semantic color, glass, shadow, and focus tokens. */
  readonly tokens: Readonly<ThemeTokens>;
  /** Preview swatch palette (auto-derived from `tokens` when omitted in `defineTheme`). */
  readonly preview: Readonly<ThemePreview>;
}

/** Input accepted by `defineTheme()` when creating a new theme preset. */
export interface ThemeInput {
  id: string;
  appearance: ThemeAppearance;
  name: string;
  description?: string;
  nameKey?: TranslationKey;
  descriptionKey?: TranslationKey;
  fonts?: Partial<ThemeFonts>;
  tokens: ThemeTokens;
  preview?: Partial<ThemePreview>;
}

/** Input accepted by `extendTheme()` to derive a new preset by overriding select tokens or fonts. */
export interface ThemeOverrides {
  id: string;
  appearance?: ThemeAppearance;
  name: string;
  description?: string;
  nameKey?: TranslationKey;
  descriptionKey?: TranslationKey;
  fonts?: Partial<ThemeFonts>;
  tokens?: Partial<ThemeTokens>;
  preview?: Partial<ThemePreview>;
}

/** Mapping from `ThemeFonts` keys to CSS custom property names. */
export const THEME_FONT_CSS_VARS: Readonly<Record<keyof ThemeFonts, `--${string}`>> = {
  sans: "--font-sans",
  mono: "--font-mono",
};

/** Mapping from `ThemeTokens` keys to CSS custom property names. */
export const THEME_TOKEN_CSS_VARS: Readonly<Record<keyof ThemeTokens, `--${string}`>> = {
  bgCanvas: "--bg-canvas",
  bgSurface: "--bg-surface",
  bgElevated: "--bg-elevated",
  bgSubtle: "--bg-subtle",
  bgHover: "--bg-hover",
  bgActive: "--bg-active",

  bgGlass: "--bg-glass",
  bgGlassElevated: "--bg-glass-elevated",
  borderGlass: "--border-glass",
  blurGlass: "--blur-glass",
  shadowGlassUp: "--shadow-glass-up",

  borderSubtle: "--border-subtle",
  borderDefault: "--border-default",
  borderStrong: "--border-strong",

  textPrimary: "--text-primary",
  textSecondary: "--text-secondary",
  textMuted: "--text-muted",
  textInverse: "--text-inverse",

  accent: "--accent",
  accentHover: "--accent-hover",
  accentSoft: "--accent-soft",
  accentBorder: "--accent-border",
  accentText: "--accent-text",

  toneNeutral: "--tone-neutral",
  toneNeutralBg: "--tone-neutral-bg",
  toneNeutralBorder: "--tone-neutral-border",

  toneInfo: "--tone-info",
  toneInfoBg: "--tone-info-bg",
  toneInfoBorder: "--tone-info-border",

  toneSuccess: "--tone-success",
  toneSuccessBg: "--tone-success-bg",
  toneSuccessBorder: "--tone-success-border",

  toneWarning: "--tone-warning",
  toneWarningBg: "--tone-warning-bg",
  toneWarningBorder: "--tone-warning-border",

  toneDanger: "--tone-danger",
  toneDangerBg: "--tone-danger-bg",
  toneDangerBorder: "--tone-danger-border",

  shadowXs: "--shadow-xs",
  shadowSm: "--shadow-sm",
  shadowMd: "--shadow-md",
  focusRing: "--focus-ring",
};
