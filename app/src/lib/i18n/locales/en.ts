export const en = {
  // Application & connection status
  "app.status.ready": "Connected",
  "app.status.connecting": "Connecting…",
  "app.status.preview": "Preview",
  "app.status.error": "Error",

  // Navigation sections (prepared for sidebar/tab bar)
  "nav.dashboard": "Dashboard",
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

  // Workspace overview
  "overview.title": "Workspace",
  "overview.description":
    "Svelte 5 & TypeScript foundation with reactive state management and Tauri IPC.",
  "overview.refreshStatus": "Refresh status",
  "overview.refreshToastTitle": "Status refreshed",
  "overview.refreshToastMessage": "{snapshots} snapshots · {diffs} diffs in memory",
  "overview.connectingTitle": "Connecting to Rust backend…",
  "overview.connectingDescription":
    "Initializing runtime state, local settings, and Tauri event channels.",
  "overview.errorTitle": "IPC connection failed",
  "overview.errorFallback": "Could not reach the Tauri backend.",
  "overview.previewTitle": "Browser preview active",
  "overview.previewDescription":
    "The interface is running outside the Tauri desktop runtime. Start the app with `bun run tauri dev` to use all native Rust commands.",

  // Overview metric tiles
  "overview.metric.backend": "Backend",
  "overview.metric.backendReady": "Ready",
  "overview.metric.backendInitializing": "Initializing",
  "overview.metric.defaultAlgorithm": "Default algorithm",
  "overview.metric.cpuThreads": "CPU threads",
  "overview.metric.activeSession": "Active session",
  "overview.metric.sessionDetail": "Snapshots · {diffs} Diffs",

  // Overview runtime & format card
  "overview.runtimeCard.title": "Runtime & Format",
  "overview.runtimeCard.subtitle":
    "Capabilities and host environment reported by the Rust backend",
  "overview.runtimeCard.platform": "Platform",
  "overview.runtimeCard.archiveFormat": "Archive format",
  "overview.runtimeCard.archiveVersion": ".{ext} v{current} (from v{min})",
  "overview.runtimeCard.encryption": "Encryption",
  "overview.runtimeCard.encryptionAvailable": "AES-GCM available",
  "overview.runtimeCard.encryptionDisabled": "Disabled",
  "overview.runtimeCard.fileAssociation": "File association",
  "overview.runtimeCard.registered": "Registered",
  "overview.runtimeCard.notRegistered": "Not registered",
  "overview.runtimeCard.supportedAlgorithms": "Supported hash algorithms",

  // Overview local state card
  "overview.stateCard.title": "Local State",
  "overview.stateCard.subtitle": "Synchronized via SettingsStore & WorkspaceStore",
  "overview.stateCard.language": "Language",
  "overview.stateCard.theme": "Appearance",
  "overview.stateCard.configuration": "Configuration",
  "overview.stateCard.configPersisted": "settings.json active",
  "overview.stateCard.configMemory": "In-Memory",
  "overview.stateCard.activeScans": "Active scans",
  "overview.stateCard.recentFiles": "Recent files",
  "overview.stateCard.notifications": "Notifications",
  "overview.stateCard.openedFiles": "Opened files ({count})",
} as const;

/** Union of all valid compile-time translation keys. */
export type TranslationKey = keyof typeof en;

/** Dictionary shape enforced for every supported locale catalog. */
export type TranslationCatalog = Record<TranslationKey, string>;
