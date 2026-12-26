import {
  DEFAULT_THEME_FONTS,
  type FontPreset,
  type FontPresetInput,
} from "./types";

/** Identifier of the default UI font preset (`Inter`). */
export const DEFAULT_FONT_PRESET_ID = "inter";

/** Defines a normalized font preset. */
export function defineFontPreset(input: FontPresetInput): FontPreset {
  return {
    id: input.id.trim().toLowerCase(),
    name: input.name,
    description: input.description,
    nameKey: input.nameKey,
    descriptionKey: input.descriptionKey,
    category: input.category,
    sans: input.sans,
    mono: input.mono,
    previewSample: input.previewSample,
  };
}

/** Inter (Default) — Crisp, neutral neo-grotesque crafted for high-density desktop UIs. */
export const interFontPreset: FontPreset = defineFontPreset({
  id: DEFAULT_FONT_PRESET_ID,
  name: "Inter",
  description: "Balanced modern UI sans-serif with crisp tabular legibility",
  nameKey: "font.presets.inter.name",
  descriptionKey: "font.presets.inter.description",
  category: "sans",
  sans: DEFAULT_THEME_FONTS.sans,
});

/** IBM Plex Sans — Engineered neo-grotesque with distinct technical precision. */
export const ibmPlexSansFontPreset: FontPreset = defineFontPreset({
  id: "ibm-plex-sans",
  name: "IBM Plex Sans",
  description: "Engineered technical grotesque with clean letterforms",
  nameKey: "font.presets.ibmPlexSans.name",
  descriptionKey: "font.presets.ibmPlexSans.description",
  category: "sans",
  sans: '"IBM Plex Sans Variable", "IBM Plex Sans", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
});

/** Plus Jakarta Sans — Modern, friendly geometric sans-serif with soft proportions. */
export const plusJakartaSansFontPreset: FontPreset = defineFontPreset({
  id: "plus-jakarta-sans",
  name: "Plus Jakarta Sans",
  description: "Smooth geometric sans-serif with contemporary clarity",
  nameKey: "font.presets.plusJakartaSans.name",
  descriptionKey: "font.presets.plusJakartaSans.description",
  category: "sans",
  sans: '"Plus Jakarta Sans Variable", "Plus Jakarta Sans", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
});

/** Space Grotesk — Expressive, tech-forward proportional grotesque inspired by monospace grids. */
export const spaceGroteskFontPreset: FontPreset = defineFontPreset({
  id: "space-grotesk",
  name: "Space Grotesk",
  description: "Distinctive tech-geometric sans with monospace heritage",
  nameKey: "font.presets.spaceGrotesk.name",
  descriptionKey: "font.presets.spaceGrotesk.description",
  category: "sans",
  sans: '"Space Grotesk Variable", "Space Grotesk", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
});

/** JetBrains Mono — Developer monospace across the entire UI for a focused terminal aesthetic. */
export const jetBrainsMonoFontPreset: FontPreset = defineFontPreset({
  id: "jetbrains-mono",
  name: "JetBrains Mono",
  description: "Full developer monospace aesthetic for crisp alignment",
  nameKey: "font.presets.jetbrainsMono.name",
  descriptionKey: "font.presets.jetbrainsMono.description",
  category: "mono",
  sans: DEFAULT_THEME_FONTS.mono,
  mono: DEFAULT_THEME_FONTS.mono,
});

/** System UI — Native operating system interface font stack. */
export const systemFontPreset: FontPreset = defineFontPreset({
  id: "system",
  name: "System UI",
  description: "Uses your operating system's native interface typeface",
  nameKey: "font.presets.system.name",
  descriptionKey: "font.presets.system.description",
  category: "system",
  sans: '-apple-system, BlinkMacSystemFont, "Segoe UI", "Adwaita Sans", "Cantarell", "Ubuntu", Roboto, "Helvetica Neue", Arial, sans-serif',
});

/** Ordered list of built-in font presets. Add new entries here to expose them in Settings. */
export const BUILTIN_FONT_PRESETS: readonly FontPreset[] = [
  interFontPreset,
  ibmPlexSansFontPreset,
  plusJakartaSansFontPreset,
  spaceGroteskFontPreset,
  jetBrainsMonoFontPreset,
  systemFontPreset,
];

const fontRegistry = new Map<string, FontPreset>(
  BUILTIN_FONT_PRESETS.map((preset) => [preset.id, preset]),
);

const BUILTIN_FONT_IDS = new Set<string>(BUILTIN_FONT_PRESETS.map((preset) => preset.id));
const fontRegistryListeners = new Set<() => void>();

function notifyFontRegistryListeners(): void {
  for (const listener of fontRegistryListeners) {
    listener();
  }
}

/** Subscribes to runtime `registerFontPreset` / `unregisterFontPreset` mutations. */
export function subscribeFontRegistry(listener: () => void): () => void {
  fontRegistryListeners.add(listener);
  return () => {
    fontRegistryListeners.delete(listener);
  };
}

/** Returns all currently registered UI font presets. */
export function getAllFontPresets(): FontPreset[] {
  return Array.from(fontRegistry.values());
}

/** Looks up a registered font preset by ID (case-insensitive). */
export function getFontPresetById(id: string | null | undefined): FontPreset | undefined {
  if (!id) {
    return undefined;
  }
  return fontRegistry.get(id.trim().toLowerCase());
}

/** Resolves a font preset ID, falling back to the default `Inter` preset if unknown. */
export function resolveFontPreset(id: string | null | undefined): FontPreset {
  return getFontPresetById(id) ?? interFontPreset;
}

/** Registers or overrides a font preset at runtime. */
export function registerFontPreset(preset: FontPreset): void {
  fontRegistry.set(preset.id.trim().toLowerCase(), preset);
  notifyFontRegistryListeners();
}

/** Unregisters a custom font preset. Built-in presets cannot be removed. */
export function unregisterFontPreset(id: string): boolean {
  const key = id.trim().toLowerCase();
  if (BUILTIN_FONT_IDS.has(key)) {
    return false;
  }
  const removed = fontRegistry.delete(key);
  if (removed) {
    notifyFontRegistryListeners();
  }
  return removed;
}
