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
  "nav.monitor": "Resources",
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

  // Global status bar
  "statusbar.ariaLabel": "Application status bar",
  "statusbar.connecting": "Connecting…",
  "statusbar.preview": "Preview",
  "statusbar.error": "Backend error",
  "statusbar.scanning": "Scanning…",
  "statusbar.scanningPercent": "Scanning… {percent}%",
  "statusbar.paused": "Scan paused",
  "statusbar.sessionSummary": "{snapshots} Snapshots · {diffs} Diffs",
  "statusbar.readLabel": "Read",
  "statusbar.readTitle": "Current storage read speed: {speed}",
  "statusbar.readUnavailable": "—",
  "statusbar.cpuLabel": "CPU",
  "statusbar.cpuPercent": "{percent}%",
  "statusbar.cpuTitle": "Current BulkHash CPU usage: {cpu}",
  "statusbar.cpuUnavailable": "—",
  "statusbar.ramLabel": "RAM",
  "statusbar.ramTitle": "Current BulkHash memory usage: {ram}",
  "statusbar.ramUnavailable": "—",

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

  // Resource Monitor page
  "monitor.title": "Resource Monitor",
  "monitor.description":
    "Live BulkHash process utilization across the last {seconds} seconds.",
  "monitor.statusLive": "Live",
  "monitor.statusPaused": "Paused",
  "monitor.pause": "Pause",
  "monitor.resume": "Resume",
  "monitor.reset": "Clear",
  "monitor.now": "Now",
  "monitor.peak": "Peak",
  "monitor.average": "Avg 60s",
  "monitor.previewTitle": "Desktop runtime required",
  "monitor.previewDescription":
    "Process CPU, RAM, and storage read telemetry is available when running inside Tauri (`bun run tauri dev`).",
  "monitor.cpu.title": "CPU Usage",
  "monitor.cpu.subtitle": "Process utilization across all cores",
  "monitor.cpu.subtitleCores": "Normalized across {cores} logical cores",
  "monitor.cpu.ariaLabel": "CPU utilization over the last 60 seconds",
  "monitor.ram.title": "Memory Usage",
  "monitor.ram.subtitle": "Resident working set (RSS) of BulkHash",
  "monitor.ram.ariaLabel": "Memory usage over the last 60 seconds",
  "monitor.read.title": "SSD Read Speed",
  "monitor.read.subtitle": "Storage read throughput of the BulkHash process",
  "monitor.read.ariaLabel": "Storage read speed over the last 60 seconds",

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
  "settings.storageCard.defaultCompression": "Default compression",
  "settings.storageCard.recentCount": "Recent entries",

  // Keyboard shortcuts catalog
  "shortcuts.category.navigation": "Navigation",
  "shortcuts.category.scanner": "Scanner",
  "shortcuts.category.explorer": "Explorer",
  "shortcuts.category.diff": "Diff",
  "shortcuts.category.general": "General",
  "shortcuts.nav.scanner": "Open Scanner",
  "shortcuts.nav.explorer": "Open Explorer",
  "shortcuts.nav.diff": "Open Diff",
  "shortcuts.nav.monitor": "Open Resource Monitor",
  "shortcuts.nav.settings": "Open Settings",
  "shortcuts.ui.toggleSidebar": "Toggle sidebar",
  "shortcuts.action.openSnapshot": "Open snapshot (.hashed)",
  "shortcuts.action.search": "Search files",
  "shortcuts.action.cancel": "Cancel current action / close overlay",
} as const;

/** Union of all valid compile-time translation keys. */
export type TranslationKey = keyof typeof en;

/** Dictionary shape enforced for every supported locale catalog. */
export type TranslationCatalog = Record<TranslationKey, string>;
