import { defineTheme } from "../apply";
import type { ThemeDefinition } from "../types";

/** Identifier of the default dark mode theme (Catppuccin Mocha). */
export const DEFAULT_DARK_THEME_ID = "catppuccin-mocha";

/**
 * Catppuccin Mocha (Default Dark) — Official soothing pastel dark flavor from Catppuccin.
 * Uses Mantle (#181825) canvas, Base (#1e1e2e) surfaces, Surface0/1 interactions,
 * Text (#cdd6f4), and signature Mauve (#cba6f7) accents.
 */
export const catppuccinMochaTheme: ThemeDefinition = defineTheme({
  id: DEFAULT_DARK_THEME_ID,
  appearance: "dark",
  name: "Catppuccin Mocha",
  description: "Rich dark pastel palette with Catppuccin Mauve accents",
  nameKey: "theme.presets.catppuccinMocha.name",
  descriptionKey: "theme.presets.catppuccinMocha.description",
  tokens: {
    bgCanvas: "#181825",
    bgSurface: "#1e1e2e",
    bgElevated: "#252638",
    bgSubtle: "#28293b",
    bgHover: "#313244",
    bgActive: "#45475a",

    bgGlass: "rgba(30, 30, 46, 0.74)",
    bgGlassElevated: "rgba(37, 38, 56, 0.84)",
    borderGlass: "rgba(205, 214, 244, 0.1)",
    blurGlass: "blur(14px) saturate(145%)",
    shadowGlassUp: "0 -8px 24px -10px rgba(17, 17, 27, 0.62)",

    borderSubtle: "#2b2c3e",
    borderDefault: "#313244",
    borderStrong: "#45475a",

    textPrimary: "#cdd6f4",
    textSecondary: "#bac2de",
    textMuted: "#9399b2",
    textInverse: "#11111b",

    accent: "#cba6f7",
    accentHover: "#d8bbf9",
    accentSoft: "rgba(203, 166, 247, 0.16)",
    accentBorder: "rgba(203, 166, 247, 0.36)",
    accentText: "#cba6f7",

    toneNeutral: "#bac2de",
    toneNeutralBg: "#2a2b3d",
    toneNeutralBorder: "#45475a",

    toneInfo: "#89dceb",
    toneInfoBg: "rgba(137, 220, 235, 0.14)",
    toneInfoBorder: "rgba(137, 220, 235, 0.32)",

    toneSuccess: "#a6e3a1",
    toneSuccessBg: "rgba(166, 227, 161, 0.14)",
    toneSuccessBorder: "rgba(166, 227, 161, 0.3)",

    toneWarning: "#f9e2af",
    toneWarningBg: "rgba(249, 226, 175, 0.14)",
    toneWarningBorder: "rgba(249, 226, 175, 0.3)",

    toneDanger: "#f38ba8",
    toneDangerBg: "rgba(243, 139, 168, 0.15)",
    toneDangerBorder: "rgba(243, 139, 168, 0.34)",

    shadowXs: "0 1px 2px rgba(17, 17, 27, 0.32)",
    shadowSm: "0 1px 3px rgba(17, 17, 27, 0.42), 0 1px 2px rgba(17, 17, 27, 0.28)",
    shadowMd: "0 10px 28px rgba(17, 17, 27, 0.54), 0 2px 6px rgba(17, 17, 27, 0.34)",
    focusRing: "0 0 0 3px rgba(203, 166, 247, 0.34)",
  },
});

/**
 * Catppuccin Macchiato — Slightly softer medium-dark Catppuccin flavor with Blue accents.
 */
export const catppuccinMacchiatoTheme: ThemeDefinition = defineTheme({
  id: "catppuccin-macchiato",
  appearance: "dark",
  name: "Catppuccin Macchiato",
  description: "Medium-dark Catppuccin surfaces with soft Blue accents",
  nameKey: "theme.presets.catppuccinMacchiato.name",
  descriptionKey: "theme.presets.catppuccinMacchiato.description",
  tokens: {
    bgCanvas: "#1e2030",
    bgSurface: "#24273a",
    bgElevated: "#2c3046",
    bgSubtle: "#2f334a",
    bgHover: "#363a4f",
    bgActive: "#494d64",

    bgGlass: "rgba(36, 39, 58, 0.74)",
    bgGlassElevated: "rgba(44, 48, 70, 0.84)",
    borderGlass: "rgba(202, 211, 245, 0.1)",
    blurGlass: "blur(14px) saturate(145%)",
    shadowGlassUp: "0 -8px 24px -10px rgba(24, 25, 38, 0.58)",

    borderSubtle: "#31354a",
    borderDefault: "#363a4f",
    borderStrong: "#494d64",

    textPrimary: "#cad3f5",
    textSecondary: "#b8c0e0",
    textMuted: "#939ab7",
    textInverse: "#181926",

    accent: "#8aadf4",
    accentHover: "#a3bff7",
    accentSoft: "rgba(138, 173, 244, 0.16)",
    accentBorder: "rgba(138, 173, 244, 0.36)",
    accentText: "#8aadf4",

    toneNeutral: "#b8c0e0",
    toneNeutralBg: "#30344b",
    toneNeutralBorder: "#494d64",

    toneInfo: "#91d7e3",
    toneInfoBg: "rgba(145, 215, 227, 0.14)",
    toneInfoBorder: "rgba(145, 215, 227, 0.32)",

    toneSuccess: "#a6da95",
    toneSuccessBg: "rgba(166, 218, 149, 0.14)",
    toneSuccessBorder: "rgba(166, 218, 149, 0.3)",

    toneWarning: "#eed49f",
    toneWarningBg: "rgba(238, 212, 159, 0.14)",
    toneWarningBorder: "rgba(238, 212, 159, 0.3)",

    toneDanger: "#ed8796",
    toneDangerBg: "rgba(237, 135, 150, 0.15)",
    toneDangerBorder: "rgba(237, 135, 150, 0.34)",

    shadowXs: "0 1px 2px rgba(24, 25, 38, 0.28)",
    shadowSm: "0 1px 3px rgba(24, 25, 38, 0.38), 0 1px 2px rgba(24, 25, 38, 0.24)",
    shadowMd: "0 10px 28px rgba(24, 25, 38, 0.5), 0 2px 6px rgba(24, 25, 38, 0.3)",
    focusRing: "0 0 0 3px rgba(138, 173, 244, 0.34)",
  },
});

/**
 * Midnight Slate — Classic high-contrast dark slate surfaces with vibrant blue accents
 * (preserves BulkHash's previous built-in dark theme).
 */
export const midnightSlateTheme: ThemeDefinition = defineTheme({
  id: "midnight-slate",
  appearance: "dark",
  name: "Midnight Slate",
  description: "Deep obsidian slate surfaces with vibrant cobalt blue accents",
  nameKey: "theme.presets.midnightSlate.name",
  descriptionKey: "theme.presets.midnightSlate.description",
  tokens: {
    bgCanvas: "#0f1217",
    bgSurface: "#161b22",
    bgElevated: "#1c222b",
    bgSubtle: "#1d242f",
    bgHover: "#242c38",
    bgActive: "#2b3544",

    bgGlass: "rgba(22, 27, 34, 0.68)",
    bgGlassElevated: "rgba(28, 34, 43, 0.78)",
    borderGlass: "rgba(241, 245, 249, 0.09)",
    blurGlass: "blur(14px) saturate(145%)",
    shadowGlassUp: "0 -8px 24px -10px rgba(0, 0, 0, 0.52)",

    borderSubtle: "#232a35",
    borderDefault: "#2e3746",
    borderStrong: "#424f63",

    textPrimary: "#f1f5f9",
    textSecondary: "#b0bccd",
    textMuted: "#7f8ea3",
    textInverse: "#0f1217",

    accent: "#3b82f6",
    accentHover: "#60a5fa",
    accentSoft: "rgba(59, 130, 246, 0.16)",
    accentBorder: "rgba(96, 165, 250, 0.35)",
    accentText: "#93c5fd",

    toneNeutral: "#b0bccd",
    toneNeutralBg: "#222935",
    toneNeutralBorder: "#323c4c",

    toneInfo: "#7dd3fc",
    toneInfoBg: "rgba(14, 165, 233, 0.14)",
    toneInfoBorder: "rgba(56, 189, 248, 0.3)",

    toneSuccess: "#4ade80",
    toneSuccessBg: "rgba(34, 197, 94, 0.14)",
    toneSuccessBorder: "rgba(74, 222, 128, 0.3)",

    toneWarning: "#fbbf24",
    toneWarningBg: "rgba(245, 158, 11, 0.14)",
    toneWarningBorder: "rgba(251, 191, 36, 0.3)",

    toneDanger: "#f87171",
    toneDangerBg: "rgba(239, 68, 68, 0.15)",
    toneDangerBorder: "rgba(248, 113, 113, 0.32)",

    shadowXs: "0 1px 2px rgba(0, 0, 0, 0.24)",
    shadowSm: "0 1px 3px rgba(0, 0, 0, 0.32), 0 1px 2px rgba(0, 0, 0, 0.24)",
    shadowMd: "0 10px 28px rgba(0, 0, 0, 0.44), 0 2px 6px rgba(0, 0, 0, 0.28)",
    focusRing: "0 0 0 3px rgba(59, 130, 246, 0.35)",
  },
});

/**
 * Nord Polar — Official Nord Polar Night dark palette with arctic Frost accents.
 */
export const nordDarkTheme: ThemeDefinition = defineTheme({
  id: "nord-dark",
  appearance: "dark",
  name: "Nord Polar",
  description: "Arctic Polar Night surfaces with calm cyan Frost accents",
  nameKey: "theme.presets.nordDark.name",
  descriptionKey: "theme.presets.nordDark.description",
  tokens: {
    bgCanvas: "#242933",
    bgSurface: "#2e3440",
    bgElevated: "#353c4a",
    bgSubtle: "#3b4252",
    bgHover: "#434c5e",
    bgActive: "#4c566a",

    bgGlass: "rgba(46, 52, 64, 0.74)",
    bgGlassElevated: "rgba(53, 60, 74, 0.84)",
    borderGlass: "rgba(236, 239, 244, 0.09)",
    blurGlass: "blur(14px) saturate(140%)",
    shadowGlassUp: "0 -8px 24px -10px rgba(15, 18, 24, 0.56)",

    borderSubtle: "#373e4d",
    borderDefault: "#434c5e",
    borderStrong: "#556075",

    textPrimary: "#eceff4",
    textSecondary: "#d8dee9",
    textMuted: "#9aa5b8",
    textInverse: "#242933",

    accent: "#88c0d0",
    accentHover: "#9bd0de",
    accentSoft: "rgba(136, 192, 208, 0.16)",
    accentBorder: "rgba(136, 192, 208, 0.36)",
    accentText: "#88c0d0",

    toneNeutral: "#d8dee9",
    toneNeutralBg: "#3b4252",
    toneNeutralBorder: "#4c566a",

    toneInfo: "#81a1c1",
    toneInfoBg: "rgba(129, 161, 193, 0.16)",
    toneInfoBorder: "rgba(129, 161, 193, 0.34)",

    toneSuccess: "#a3be8c",
    toneSuccessBg: "rgba(163, 190, 140, 0.15)",
    toneSuccessBorder: "rgba(163, 190, 140, 0.32)",

    toneWarning: "#ebcb8b",
    toneWarningBg: "rgba(235, 203, 139, 0.15)",
    toneWarningBorder: "rgba(235, 203, 139, 0.32)",

    toneDanger: "#d06c76",
    toneDangerBg: "rgba(191, 97, 106, 0.18)",
    toneDangerBorder: "rgba(208, 108, 118, 0.36)",

    shadowXs: "0 1px 2px rgba(15, 18, 24, 0.28)",
    shadowSm: "0 1px 3px rgba(15, 18, 24, 0.36), 0 1px 2px rgba(15, 18, 24, 0.24)",
    shadowMd: "0 10px 28px rgba(15, 18, 24, 0.48), 0 2px 6px rgba(15, 18, 24, 0.28)",
    focusRing: "0 0 0 3px rgba(136, 192, 208, 0.34)",
  },
});

/** Ordered list of built-in dark mode themes. Add new dark presets here to expose them in Settings. */
export const DARK_THEME_PRESETS: readonly ThemeDefinition[] = [
  catppuccinMochaTheme,
  catppuccinMacchiatoTheme,
  midnightSlateTheme,
  nordDarkTheme,
];
