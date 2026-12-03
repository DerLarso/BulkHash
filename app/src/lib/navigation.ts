import type { TranslationKey } from "./i18n";
import type { AppSection } from "./types";

/** Navigation group placement within the desktop sidebar. */
export type NavigationGroup = "primary" | "secondary";

/** Descriptor for a top-level application route and sidebar navigation entry. */
export interface NavigationItem {
  id: AppSection;
  href: string;
  labelKey: TranslationKey;
  descriptionKey: TranslationKey;
  group: NavigationGroup;
}

/** Primary workspace sections displayed in the upper sidebar area. */
export const PRIMARY_NAV_ITEMS: readonly NavigationItem[] = [
  {
    id: "dashboard",
    href: "/",
    labelKey: "nav.dashboard",
    descriptionKey: "dashboard.description",
    group: "primary",
  },
  {
    id: "scanner",
    href: "/scanner",
    labelKey: "nav.scanner",
    descriptionKey: "scanner.description",
    group: "primary",
  },
  {
    id: "explorer",
    href: "/explorer",
    labelKey: "nav.explorer",
    descriptionKey: "explorer.description",
    group: "primary",
  },
  {
    id: "diff",
    href: "/diff",
    labelKey: "nav.diff",
    descriptionKey: "diff.description",
    group: "primary",
  },
  {
    id: "monitor",
    href: "/monitor",
    labelKey: "nav.monitor",
    descriptionKey: "monitor.description",
    group: "primary",
  },
];

/** Secondary utility sections pinned to the bottom of the sidebar. */
export const SECONDARY_NAV_ITEMS: readonly NavigationItem[] = [
  {
    id: "settings",
    href: "/settings",
    labelKey: "nav.settings",
    descriptionKey: "settings.description",
    group: "secondary",
  },
];

/** All top-level application navigation items in canonical order. */
export const ALL_NAV_ITEMS: readonly NavigationItem[] = [
  ...PRIMARY_NAV_ITEMS,
  ...SECONDARY_NAV_ITEMS,
];

/** Resolves a SvelteKit route pathname (e.g. `"/diff"`, `"/settings/"`) to its `AppSection`. */
export function resolveSectionFromPath(pathname: string): AppSection {
  const normalized = pathname.replace(/\/+$/, "") || "/";
  for (const item of ALL_NAV_ITEMS) {
    if (item.href === "/") {
      continue;
    }
    if (normalized === item.href || normalized.startsWith(`${item.href}/`)) {
      return item.id;
    }
  }
  return "dashboard";
}

/** Returns the canonical route href for a given `AppSection`. */
export function getSectionHref(section: AppSection): string {
  return ALL_NAV_ITEMS.find((item) => item.id === section)?.href ?? "/";
}

/** Returns the navigation descriptor for a given `AppSection`. */
export function getNavigationItem(section: AppSection): NavigationItem {
  return ALL_NAV_ITEMS.find((item) => item.id === section) ?? PRIMARY_NAV_ITEMS[0];
}
