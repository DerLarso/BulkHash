import { defineTheme } from "../apply";
import type { ThemeDefinition } from "../types";

/** Identifier of the default light mode theme (BulkHash's original crisp light look). */
export const DEFAULT_LIGHT_THEME_ID = "default-light";

/**
 * BulkHash Light (Default) — Exact original BulkHash light theme.
 * Preserves the crisp neutral slate canvas, pure white surfaces, and cobalt blue accents.
 */
export const defaultLightTheme: ThemeDefinition = defineTheme({
  id: DEFAULT_LIGHT_THEME_ID,
  appearance: "light",
  name: "BulkHash Light",
  description: "Crisp neutral surfaces with classic cobalt blue accents",
  nameKey: "theme.presets.defaultLight.name",
  descriptionKey: "theme.presets.defaultLight.description",
  tokens: {
    bgCanvas: "#f6f7f9",
    bgSurface: "#ffffff",
    bgElevated: "#ffffff",
    bgSubtle: "#f1f3f6",
    bgHover: "#eaedf2",
    bgActive: "#e2e7ef",

    bgGlass: "rgba(255, 255, 255, 0.72)",
    bgGlassElevated: "rgba(255, 255, 255, 0.8)",
    borderGlass: "rgba(15, 23, 42, 0.08)",
    blurGlass: "blur(14px) saturate(145%)",
    shadowGlassUp: "0 -6px 20px -10px rgba(15, 23, 42, 0.14)",

    borderSubtle: "#e6e9ef",
    borderDefault: "#d7dce4",
    borderStrong: "#bcc4d0",

    textPrimary: "#111827",
    textSecondary: "#475467",
    textMuted: "#667085",
    textInverse: "#ffffff",

    accent: "#2563eb",
    accentHover: "#1d4ed8",
    accentSoft: "rgba(37, 99, 235, 0.1)",
    accentBorder: "rgba(37, 99, 235, 0.28)",
    accentText: "#1d4ed8",

    toneNeutral: "#475467",
    toneNeutralBg: "#eef1f5",
    toneNeutralBorder: "#d7dce4",

    toneInfo: "#0369a1",
    toneInfoBg: "#eef7fd",
    toneInfoBorder: "#bae0f7",

    toneSuccess: "#15803d",
    toneSuccessBg: "#edf9f1",
    toneSuccessBorder: "#b8e6c7",

    toneWarning: "#b45309",
    toneWarningBg: "#fef7e8",
    toneWarningBorder: "#f5d89a",

    toneDanger: "#b91c1c",
    toneDangerBg: "#fef1f1",
    toneDangerBorder: "#f6c2c2",

    shadowXs: "0 1px 2px rgba(16, 24, 40, 0.04)",
    shadowSm: "0 1px 3px rgba(16, 24, 40, 0.07), 0 1px 2px rgba(16, 24, 40, 0.04)",
    shadowMd: "0 8px 24px rgba(16, 24, 40, 0.09), 0 2px 6px rgba(16, 24, 40, 0.04)",
    focusRing: "0 0 0 3px rgba(37, 99, 235, 0.28)",
  },
});

/**
 * Catppuccin Latte — Official soothing pastel light flavor from the Catppuccin palette.
 */
export const catppuccinLatteTheme: ThemeDefinition = defineTheme({
  id: "catppuccin-latte",
  appearance: "light",
  name: "Catppuccin Latte",
  description: "Soothing pastel daylight palette with Catppuccin Mauve accents",
  nameKey: "theme.presets.catppuccinLatte.name",
  descriptionKey: "theme.presets.catppuccinLatte.description",
  tokens: {
    bgCanvas: "#e6e9ef",
    bgSurface: "#eff1f5",
    bgElevated: "#f7f8fc",
    bgSubtle: "#dce0e8",
    bgHover: "#d4d8e2",
    bgActive: "#ccd0da",

    bgGlass: "rgba(239, 241, 245, 0.76)",
    bgGlassElevated: "rgba(247, 248, 252, 0.86)",
    borderGlass: "rgba(76, 79, 105, 0.1)",
    blurGlass: "blur(14px) saturate(145%)",
    shadowGlassUp: "0 -6px 20px -10px rgba(76, 79, 105, 0.16)",

    borderSubtle: "#d5d9e3",
    borderDefault: "#c5cad6",
    borderStrong: "#acb0be",

    textPrimary: "#4c4f69",
    textSecondary: "#5c5f77",
    textMuted: "#6c6f85",
    textInverse: "#ffffff",

    accent: "#8839ef",
    accentHover: "#7628dc",
    accentSoft: "rgba(136, 57, 239, 0.11)",
    accentBorder: "rgba(136, 57, 239, 0.3)",
    accentText: "#7226d6",

    toneNeutral: "#5c5f77",
    toneNeutralBg: "#dce0e8",
    toneNeutralBorder: "#bcc0cc",

    toneInfo: "#04789c",
    toneInfoBg: "rgba(32, 159, 181, 0.12)",
    toneInfoBorder: "rgba(32, 159, 181, 0.34)",

    toneSuccess: "#2f8420",
    toneSuccessBg: "rgba(64, 160, 43, 0.12)",
    toneSuccessBorder: "rgba(64, 160, 43, 0.32)",

    toneWarning: "#b76d0b",
    toneWarningBg: "rgba(223, 142, 29, 0.14)",
    toneWarningBorder: "rgba(223, 142, 29, 0.36)",

    toneDanger: "#d20f39",
    toneDangerBg: "rgba(210, 15, 57, 0.11)",
    toneDangerBorder: "rgba(210, 15, 57, 0.3)",

    shadowXs: "0 1px 2px rgba(76, 79, 105, 0.06)",
    shadowSm: "0 1px 3px rgba(76, 79, 105, 0.09), 0 1px 2px rgba(76, 79, 105, 0.05)",
    shadowMd: "0 8px 24px rgba(76, 79, 105, 0.12), 0 2px 6px rgba(76, 79, 105, 0.06)",
    focusRing: "0 0 0 3px rgba(136, 57, 239, 0.28)",
  },
});

/**
 * Nord Light — Crisp Arctic Snow Storm light surfaces with Polar Night text and Frost blue accents.
 */
export const nordLightTheme: ThemeDefinition = defineTheme({
  id: "nord-light",
  appearance: "light",
  name: "Nord Light",
  description: "Cool arctic Snow Storm surfaces with Nord Frost accents",
  nameKey: "theme.presets.nordLight.name",
  descriptionKey: "theme.presets.nordLight.description",
  tokens: {
    bgCanvas: "#e5e9f0",
    bgSurface: "#eceff4",
    bgElevated: "#f5f7fa",
    bgSubtle: "#dce2ec",
    bgHover: "#d2d9e6",
    bgActive: "#c8d0df",

    bgGlass: "rgba(236, 239, 244, 0.78)",
    bgGlassElevated: "rgba(245, 247, 250, 0.88)",
    borderGlass: "rgba(46, 52, 64, 0.1)",
    blurGlass: "blur(14px) saturate(140%)",
    shadowGlassUp: "0 -6px 20px -10px rgba(46, 52, 64, 0.16)",

    borderSubtle: "#d4dbe6",
    borderDefault: "#c4cddb",
    borderStrong: "#aeb9ca",

    textPrimary: "#2e3440",
    textSecondary: "#3b4252",
    textMuted: "#4c566a",
    textInverse: "#eceff4",

    accent: "#5e81ac",
    accentHover: "#4c6f9b",
    accentSoft: "rgba(94, 129, 172, 0.14)",
    accentBorder: "rgba(94, 129, 172, 0.34)",
    accentText: "#43628a",

    toneNeutral: "#434c5e",
    toneNeutralBg: "#dce2ec",
    toneNeutralBorder: "#c4cddb",

    toneInfo: "#3f7491",
    toneInfoBg: "rgba(129, 161, 193, 0.18)",
    toneInfoBorder: "rgba(94, 129, 172, 0.34)",

    toneSuccess: "#4c783c",
    toneSuccessBg: "rgba(163, 190, 140, 0.2)",
    toneSuccessBorder: "rgba(121, 158, 96, 0.38)",

    toneWarning: "#9b6b1c",
    toneWarningBg: "rgba(235, 203, 139, 0.24)",
    toneWarningBorder: "rgba(196, 152, 67, 0.42)",

    toneDanger: "#a93d49",
    toneDangerBg: "rgba(191, 97, 106, 0.14)",
    toneDangerBorder: "rgba(191, 97, 106, 0.34)",

    shadowXs: "0 1px 2px rgba(46, 52, 64, 0.06)",
    shadowSm: "0 1px 3px rgba(46, 52, 64, 0.09), 0 1px 2px rgba(46, 52, 64, 0.05)",
    shadowMd: "0 8px 24px rgba(46, 52, 64, 0.12), 0 2px 6px rgba(46, 52, 64, 0.06)",
    focusRing: "0 0 0 3px rgba(94, 129, 172, 0.32)",
  },
});

/**
 * Rosé Pine Dawn — Warm parchment light palette with deep pine accents.
 */
export const rosePineDawnTheme: ThemeDefinition = defineTheme({
  id: "rose-pine-dawn",
  appearance: "light",
  name: "Rosé Pine Dawn",
  description: "Warm cream surfaces with muted pine and plum accents",
  nameKey: "theme.presets.rosePineDawn.name",
  descriptionKey: "theme.presets.rosePineDawn.description",
  tokens: {
    bgCanvas: "#faf4ed",
    bgSurface: "#fffaf3",
    bgElevated: "#fffdf9",
    bgSubtle: "#f2e9e1",
    bgHover: "#eae0d6",
    bgActive: "#e1d6cb",

    bgGlass: "rgba(255, 250, 243, 0.78)",
    bgGlassElevated: "rgba(255, 253, 249, 0.88)",
    borderGlass: "rgba(87, 82, 121, 0.1)",
    blurGlass: "blur(14px) saturate(140%)",
    shadowGlassUp: "0 -6px 20px -10px rgba(87, 82, 121, 0.14)",

    borderSubtle: "#ebe1d7",
    borderDefault: "#dfd3c8",
    borderStrong: "#c8bbc0",

    textPrimary: "#575279",
    textSecondary: "#6e6a86",
    textMuted: "#797593",
    textInverse: "#fffaf3",

    accent: "#286983",
    accentHover: "#1f556b",
    accentSoft: "rgba(40, 105, 131, 0.11)",
    accentBorder: "rgba(40, 105, 131, 0.3)",
    accentText: "#235c73",

    toneNeutral: "#6e6a86",
    toneNeutralBg: "#f2e9e1",
    toneNeutralBorder: "#dfd3c8",

    toneInfo: "#286983",
    toneInfoBg: "rgba(86, 148, 159, 0.14)",
    toneInfoBorder: "rgba(86, 148, 159, 0.34)",

    toneSuccess: "#3d7a6e",
    toneSuccessBg: "rgba(86, 148, 159, 0.14)",
    toneSuccessBorder: "rgba(61, 122, 110, 0.32)",

    toneWarning: "#b26f16",
    toneWarningBg: "rgba(234, 157, 52, 0.15)",
    toneWarningBorder: "rgba(234, 157, 52, 0.38)",

    toneDanger: "#b4637a",
    toneDangerBg: "rgba(180, 99, 122, 0.12)",
    toneDangerBorder: "rgba(180, 99, 122, 0.32)",

    shadowXs: "0 1px 2px rgba(87, 82, 121, 0.05)",
    shadowSm: "0 1px 3px rgba(87, 82, 121, 0.08), 0 1px 2px rgba(87, 82, 121, 0.04)",
    shadowMd: "0 8px 24px rgba(87, 82, 121, 0.11), 0 2px 6px rgba(87, 82, 121, 0.05)",
    focusRing: "0 0 0 3px rgba(40, 105, 131, 0.28)",
  },
});

/** Ordered list of built-in light mode themes. Add new light presets here to expose them in Settings. */
export const LIGHT_THEME_PRESETS: readonly ThemeDefinition[] = [
  defaultLightTheme,
  catppuccinLatteTheme,
  nordLightTheme,
  rosePineDawnTheme,
];
