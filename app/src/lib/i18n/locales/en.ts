export const en = {
  // Application & connection status
  "app.status.ready": "Connected",
  "app.status.connecting": "Connecting…",
  "app.status.preview": "Preview",
  "app.status.error": "Error",

  // Navigation sections & sidebar chrome
  "nav.ariaLabel": "Main navigation",
  "nav.collapse": "Collapse sidebar",
  "nav.expand": "Expand sidebar",
  "nav.scanner": "Scanner",
  "nav.explorer": "Explorer",
  "nav.diff": "Diff",
  "nav.settings": "Settings",

  // Common actions & labels
  "common.refresh": "Refresh",
  "common.retry": "Retry",
  "common.reconnect": "Reconnect",
  "common.cancel": "Cancel",
  "common.save": "Save",
  "common.close": "Close",
  "common.unknown": "Unknown",
  "common.enabled": "Enabled",
  "common.disabled": "Disabled",
  "common.entriesCount": "{count} entries",
  "common.pathKind.snapshot": "Snapshot",
  "common.pathKind.directory": "Directory",
  "common.pathKind.file": "File",
  "common.permission.granted": "Allowed",
  "common.permission.denied": "Denied",
  "common.permission.prompt": "Prompt",
  "common.permission.prompt_with_rationale": "Prompt",
  "common.permission.unknown": "Unknown",

  // Theme switcher
  "theme.label": "Appearance",
  "theme.selectorLabel": "Select color theme",
  "theme.system": "System",
  "theme.light": "Light",
  "theme.dark": "Dark",
  "theme.systemResolved": "System ({resolved})",
  "theme.systemTitle": "Follow operating system theme automatically",
  "theme.lightTitle": "Switch to light theme",
  "theme.darkTitle": "Switch to dark theme",
  "theme.compactTitle": "Theme: {mode} – Click to switch",
  "theme.compactSystemTitle": "Theme: System ({resolved}) – Click to switch",
  "theme.saveErrorTitle": "Could not save theme",

  // Language switcher
  "language.label": "Language",
  "language.selectorLabel": "Select interface language",
  "language.de": "Deutsch",
  "language.en": "English",
  "language.short.de": "DE",
  "language.short.en": "EN",
  "language.switchTo": "Switch language to {language}",
  "language.compactTitle": "Language: {language} – Click to switch",
  "language.saveErrorTitle": "Could not save language",

  // Toast host
  "toast.regionLabel": "Notifications",
  "toast.dismiss": "Dismiss notification",

  // Scanner page
  "scanner.title": "Scanner",
  "scanner.description":
    "Hash directories or individual files into verified .hashed snapshot archives.",
  "scanner.emptyTitle": "Ready to scan",
  "scanner.emptyDescription":
    "The interactive scan configurator, drag-and-drop dropzone, and live progress view will appear here.",
  "scanner.activeTitle": "Active scans ({count})",
  "scanner.activeSubtitle": "Live jobs currently tracked by the Rust backend",
  "scanner.defaultsCard.title": "Active Scan Defaults",
  "scanner.defaultsCard.subtitle": "Loaded from local settings and platform detection",
  "scanner.defaultsCard.algorithm": "Algorithm",
  "scanner.defaultsCard.compression": "Compression level",
  "scanner.defaultsCard.threads": "Worker threads",
  "scanner.defaultsCard.threadsAuto": "Auto ({count})",
  "scanner.defaultsCard.hiddenFiles": "Hidden files",
  "scanner.defaultsCard.hiddenExcluded": "Excluded by default",
  "scanner.defaultsCard.hiddenIncluded": "Included by default",

  // Explorer page
  "explorer.title": "Snapshot Explorer",
  "explorer.description":
    "Inspect metadata, browse directory trees, and search files inside .hashed snapshots.",
  "explorer.emptyTitle": "No snapshots loaded",
  "explorer.emptyDescription":
    "Open a .hashed snapshot or run a directory scan to explore its files and checksums here.",
  "explorer.loadedTitle": "Loaded Snapshots ({count})",
  "explorer.loadedSubtitle": "Snapshots currently held in backend memory",
  "explorer.filesCount": "{count} files",
  "explorer.encryptedBadge": "Encrypted",
  "explorer.unencryptedBadge": "Plaintext",

  // Diff page
  "diff.title": "Visual Diff",
  "diff.description":
    "Compare two .hashed snapshots or verify a live directory against a baseline snapshot.",
  "diff.emptyTitle": "No active comparison",
  "diff.emptyDescription":
    "Select a before and after snapshot to inspect added, modified, removed, and errored files.",
  "diff.loadedTitle": "Active Comparisons ({count})",
  "diff.loadedSubtitle": "Diff sessions currently held in backend memory",
  "diff.liveBadge": "Live",
  "diff.identicalBadge": "Identical",
  "diff.changesSummary": "+{added} · ~{modified} · -{removed}",

  // Settings page
  "settings.title": "Settings",
  "settings.description":
    "Configure appearance, display language, and inspect local configuration status.",
  "settings.appearanceCard.title": "Appearance & Language",
  "settings.appearanceCard.subtitle":
    "Changes apply immediately and are persisted to settings.json",
  "settings.appearanceCard.themeLabel": "Color theme",
  "settings.appearanceCard.themeHint":
    "Follow your operating system preference or pick Light / Dark manually.",
  "settings.appearanceCard.languageLabel": "Interface language",
  "settings.appearanceCard.languageHint":
    "Applies to the desktop UI as well as OS desktop notifications.",
  "settings.storageCard.title": "Configuration File",
  "settings.storageCard.subtitle": "Local JSON persistence managed by the Rust backend",
  "settings.storageCard.status": "Storage mode",
  "settings.storageCard.persisted": "settings.json active",
  "settings.storageCard.inMemory": "In-Memory",
  "settings.storageCard.path": "File path",
  "settings.storageCard.pathUnavailable": "Not persisted on disk",
  "settings.storageCard.defaultAlgorithm": "Default algorithm",
  "settings.storageCard.defaultCompression": "Default compression",
  "settings.storageCard.recentCount": "Recent entries",
} as const;

/** Union of all valid compile-time translation keys. */
export type TranslationKey = keyof typeof en;

/** Dictionary shape enforced for every supported locale catalog. */
export type TranslationCatalog = Record<TranslationKey, string>;
