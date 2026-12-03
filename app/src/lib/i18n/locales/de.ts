import type { TranslationCatalog } from "./en";

export const de: TranslationCatalog = {
  // Application & connection status
  "app.status.ready": "Verbunden",
  "app.status.connecting": "Verbindet…",
  "app.status.preview": "Vorschau",
  "app.status.error": "Fehler",

  // Navigation sections (prepared for sidebar/tab bar)
  "nav.dashboard": "Übersicht",
  "nav.scanner": "Scanner",
  "nav.explorer": "Explorer",
  "nav.diff": "Diff",
  "nav.settings": "Einstellungen",

  // Common actions & labels
  "common.refresh": "Aktualisieren",
  "common.retry": "Erneut prüfen",
  "common.reconnect": "Erneut verbinden",
  "common.cancel": "Abbrechen",
  "common.save": "Speichern",
  "common.close": "Schließen",
  "common.unknown": "Unbekannt",
  "common.enabled": "Aktiviert",
  "common.disabled": "Deaktiviert",
  "common.entriesCount": "{count} Einträge",
  "common.pathKind.snapshot": "Snapshot",
  "common.pathKind.directory": "Ordner",
  "common.pathKind.file": "Datei",
  "common.permission.granted": "Erlaubt",
  "common.permission.denied": "Abgelehnt",
  "common.permission.prompt": "Nachfragen",
  "common.permission.prompt_with_rationale": "Nachfragen",
  "common.permission.unknown": "Unbekannt",

  // Theme switcher
  "theme.label": "Design",
  "theme.selectorLabel": "Farbschema auswählen",
  "theme.system": "System",
  "theme.light": "Hell",
  "theme.dark": "Dunkel",
  "theme.systemResolved": "System ({resolved})",
  "theme.systemTitle": "System-Design automatisch übernehmen",
  "theme.lightTitle": "Helles Design aktivieren",
  "theme.darkTitle": "Dunkles Design aktivieren",
  "theme.compactTitle": "Design: {mode} – Klicken zum Wechseln",
  "theme.compactSystemTitle": "Design: System ({resolved}) – Klicken zum Wechseln",
  "theme.saveErrorTitle": "Design konnte nicht gespeichert werden",

  // Language switcher
  "language.label": "Sprache",
  "language.selectorLabel": "Oberflächensprache auswählen",
  "language.de": "Deutsch",
  "language.en": "English",
  "language.short.de": "DE",
  "language.short.en": "EN",
  "language.switchTo": "Sprache auf {language} umstellen",
  "language.compactTitle": "Sprache: {language} – Klicken zum Wechseln",
  "language.saveErrorTitle": "Sprache konnte nicht gespeichert werden",

  // Toast host
  "toast.regionLabel": "Benachrichtigungen",
  "toast.dismiss": "Meldung schließen",

  // Workspace overview
  "overview.title": "Arbeitsbereich",
  "overview.description":
    "Svelte 5 & TypeScript Basis-Architektur mit reaktivem State-Management und Tauri-IPC.",
  "overview.refreshStatus": "Status aktualisieren",
  "overview.refreshToastTitle": "Status aktualisiert",
  "overview.refreshToastMessage": "{snapshots} Snapshots · {diffs} Diffs im Speicher",
  "overview.connectingTitle": "Verbinde mit Rust-Backend…",
  "overview.connectingDescription":
    "Initialisiere Laufzeitstatus, lokale Einstellungen und Tauri-Ereigniskanäle.",
  "overview.errorTitle": "IPC-Verbindung fehlgeschlagen",
  "overview.errorFallback": "Das Tauri-Backend konnte nicht erreicht werden.",
  "overview.previewTitle": "Browser-Vorschau aktiv",
  "overview.previewDescription":
    "Die Oberfläche läuft außerhalb der Tauri-Desktop-Runtime. Starte die App mit `bun run tauri dev`, um alle nativen Rust-Kommandos zu nutzen.",

  // Overview metric tiles
  "overview.metric.backend": "Backend",
  "overview.metric.backendReady": "Bereit",
  "overview.metric.backendInitializing": "Initialisiert",
  "overview.metric.defaultAlgorithm": "Standard-Algorithmus",
  "overview.metric.cpuThreads": "CPU-Threads",
  "overview.metric.activeSession": "Aktive Sitzung",
  "overview.metric.sessionDetail": "Snapshots · {diffs} Diffs",

  // Overview runtime & format card
  "overview.runtimeCard.title": "Laufzeit & Format",
  "overview.runtimeCard.subtitle":
    "Vom Rust-Backend gemeldete Fähigkeiten und Systemumgebung",
  "overview.runtimeCard.platform": "Plattform",
  "overview.runtimeCard.archiveFormat": "Archivformat",
  "overview.runtimeCard.archiveVersion": ".{ext} v{current} (ab v{min})",
  "overview.runtimeCard.encryption": "Verschlüsselung",
  "overview.runtimeCard.encryptionAvailable": "AES-GCM verfügbar",
  "overview.runtimeCard.encryptionDisabled": "Deaktiviert",
  "overview.runtimeCard.fileAssociation": "Dateityp-Verknüpfung",
  "overview.runtimeCard.registered": "Registriert",
  "overview.runtimeCard.notRegistered": "Nicht registriert",
  "overview.runtimeCard.supportedAlgorithms": "Unterstützte Hash-Verfahren",

  // Overview local state card
  "overview.stateCard.title": "Lokaler Zustand",
  "overview.stateCard.subtitle": "Synchronisiert über SettingsStore & WorkspaceStore",
  "overview.stateCard.language": "Sprache",
  "overview.stateCard.theme": "Design",
  "overview.stateCard.configuration": "Konfiguration",
  "overview.stateCard.configPersisted": "settings.json aktiv",
  "overview.stateCard.configMemory": "In-Memory",
  "overview.stateCard.activeScans": "Aktive Scans",
  "overview.stateCard.recentFiles": "Zuletzt verwendet",
  "overview.stateCard.notifications": "Benachrichtigungen",
  "overview.stateCard.openedFiles": "Übergebene Dateien ({count})",
};
