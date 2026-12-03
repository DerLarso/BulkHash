import type { TranslationCatalog } from "./en";

export const de: TranslationCatalog = {
  // Application & connection status
  "app.status.ready": "Verbunden",
  "app.status.connecting": "Verbindet…",
  "app.status.preview": "Vorschau",
  "app.status.error": "Fehler",

  // Navigation sections & sidebar chrome
  "nav.ariaLabel": "Hauptnavigation",
  "nav.collapse": "Seitenleiste einklappen",
  "nav.expand": "Seitenleiste ausklappen",
  "nav.scanner": "Scanner",
  "nav.explorer": "Explorer",
  "nav.diff": "Diff",
  "nav.monitor": "Ressourcen",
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

  // Global status bar
  "statusbar.ariaLabel": "Programm-Statusleiste",
  "statusbar.connecting": "Verbindet…",
  "statusbar.preview": "Vorschau",
  "statusbar.error": "Backend-Fehler",
  "statusbar.scanning": "Scanne…",
  "statusbar.scanningPercent": "Scanne… {percent} %",
  "statusbar.paused": "Scan pausiert",
  "statusbar.sessionSummary": "{snapshots} Snapshots · {diffs} Diffs",
  "statusbar.readLabel": "Lesen",
  "statusbar.readTitle": "Aktuelle Datenträger-Lesegeschwindigkeit: {speed}",
  "statusbar.readUnavailable": "—",
  "statusbar.cpuLabel": "CPU",
  "statusbar.cpuPercent": "{percent} %",
  "statusbar.cpuTitle": "Aktuelle BulkHash-CPU-Auslastung: {cpu}",
  "statusbar.cpuUnavailable": "—",
  "statusbar.ramLabel": "RAM",
  "statusbar.ramTitle": "Aktueller BulkHash-Speicherverbrauch: {ram}",
  "statusbar.ramUnavailable": "—",

  // Scanner page
  "scanner.title": "Scanner",
  "scanner.description":
    "Ordner oder Einzeldateien hashen und als verifizierte .hashed-Snapshots speichern.",
  "scanner.emptyTitle": "Bereit zum Scannen",
  "scanner.emptyDescription":
    "Hier erscheinen der interaktive Scan-Konfigurator, die Drag-&-Drop-Zone und die Live-Fortschrittsanzeige.",
  "scanner.activeTitle": "Aktive Scans ({count})",
  "scanner.activeSubtitle": "Laufende Vorgänge im Rust-Backend",
  "scanner.defaultsCard.title": "Aktive Scan-Standardwerte",
  "scanner.defaultsCard.subtitle": "Geladen aus lokalen Einstellungen und Systemerkennung",
  "scanner.defaultsCard.compression": "Komprimierungsgrad",
  "scanner.defaultsCard.threads": "Worker-Threads",
  "scanner.defaultsCard.threadsAuto": "Automatisch ({count})",
  "scanner.defaultsCard.hiddenFiles": "Versteckte Dateien",
  "scanner.defaultsCard.hiddenExcluded": "Standardmäßig ausgeschlossen",
  "scanner.defaultsCard.hiddenIncluded": "Standardmäßig enthalten",

  // Explorer page
  "explorer.title": "Snapshot-Explorer",
  "explorer.description":
    "Metadaten prüfen, Dateibäume durchsuchen und Prüfsummen in .hashed-Snapshots inspizieren.",
  "explorer.emptyTitle": "Keine Snapshots geladen",
  "explorer.emptyDescription":
    "Öffne eine .hashed-Datei oder starte einen Ordner-Scan, um Dateien und Hashes hier zu erkunden.",
  "explorer.loadedTitle": "Geladene Snapshots ({count})",
  "explorer.loadedSubtitle": "Aktuell im Backend-Speicher gehaltene Snapshots",
  "explorer.filesCount": "{count} Dateien",
  "explorer.encryptedBadge": "Verschlüsselt",
  "explorer.unencryptedBadge": "Unverschlüsselt",

  // Diff page
  "diff.title": "Visueller Diff",
  "diff.description":
    "Zwei .hashed-Snapshots vergleichen oder einen Live-Ordner gegen eine Basis prüfen.",
  "diff.emptyTitle": "Kein aktiver Vergleich",
  "diff.emptyDescription":
    "Wähle einen Vorher- und Nachher-Snapshot, um neue, geänderte, gelöschte und fehlerhafte Dateien zu prüfen.",
  "diff.loadedTitle": "Aktive Vergleiche ({count})",
  "diff.loadedSubtitle": "Aktuell im Backend-Speicher gehaltene Diff-Sitzungen",
  "diff.liveBadge": "Live",
  "diff.identicalBadge": "Identisch",
  "diff.changesSummary": "+{added} · ~{modified} · -{removed}",

  // Resource Monitor page
  "monitor.title": "Ressourcenmonitor",
  "monitor.description":
    "Echtzeit-Auslastung des BulkHash-Prozesses über die letzten {seconds} Sekunden.",
  "monitor.statusLive": "Live",
  "monitor.statusPaused": "Pausiert",
  "monitor.pause": "Pausieren",
  "monitor.resume": "Fortsetzen",
  "monitor.reset": "Leeren",
  "monitor.now": "Jetzt",
  "monitor.peak": "Spitze",
  "monitor.average": "Ø 60s",
  "monitor.previewTitle": "Desktop-Runtime erforderlich",
  "monitor.previewDescription":
    "CPU-, RAM- und SSD-Telemetrie des Prozesses ist in der Tauri-Desktop-App (`bun run tauri dev`) verfügbar.",
  "monitor.cpu.title": "CPU-Auslastung",
  "monitor.cpu.subtitle": "Prozess-Auslastung über alle Kerne",
  "monitor.cpu.subtitleCores": "Normiert auf {cores} logische Kerne",
  "monitor.cpu.ariaLabel": "CPU-Auslastung der letzten 60 Sekunden",
  "monitor.ram.title": "RAM-Verbrauch",
  "monitor.ram.subtitle": "Aktiver Arbeitsspeicher (RSS) von BulkHash",
  "monitor.ram.ariaLabel": "RAM-Verbrauch der letzten 60 Sekunden",
  "monitor.read.title": "SSD-Lesegeschwindigkeit",
  "monitor.read.subtitle": "Aktuelle Datenträger-Leserate des BulkHash-Prozesses",
  "monitor.read.ariaLabel": "SSD-Lesegeschwindigkeit der letzten 60 Sekunden",

  // Settings page
  "settings.title": "Einstellungen",
  "settings.description":
    "Erscheinungsbild, Oberflächensprache und lokalen Konfigurationsstatus verwalten.",
  "settings.appearanceCard.title": "Design & Sprache",
  "settings.appearanceCard.subtitle":
    "Änderungen werden sofort übernommen und in settings.json gespeichert",
  "settings.appearanceCard.themeLabel": "Farbschema",
  "settings.appearanceCard.themeHint":
    "Automatisch am System orientieren oder Hell / Dunkel fest auswählen.",
  "settings.appearanceCard.languageLabel": "Oberflächensprache",
  "settings.appearanceCard.languageHint":
    "Gilt sowohl für die Benutzeroberfläche als auch für OS-Benachrichtigungen.",
  "settings.storageCard.title": "Konfigurationsdatei",
  "settings.storageCard.subtitle": "Lokale JSON-Persistenz verwaltet durch das Rust-Backend",
  "settings.storageCard.status": "Speichermodus",
  "settings.storageCard.persisted": "settings.json aktiv",
  "settings.storageCard.inMemory": "In-Memory",
  "settings.storageCard.path": "Dateipfad",
  "settings.storageCard.pathUnavailable": "Nicht auf Festplatte gespeichert",
  "settings.storageCard.defaultCompression": "Standard-Komprimierung",
  "settings.storageCard.recentCount": "Zuletzt verwendet",

  // Keyboard shortcuts catalog
  "shortcuts.category.navigation": "Navigation",
  "shortcuts.category.scanner": "Scanner",
  "shortcuts.category.explorer": "Explorer",
  "shortcuts.category.diff": "Diff",
  "shortcuts.category.general": "Allgemein",
  "shortcuts.nav.scanner": "Scanner öffnen",
  "shortcuts.nav.explorer": "Explorer öffnen",
  "shortcuts.nav.diff": "Diff öffnen",
  "shortcuts.nav.monitor": "Ressourcenmonitor öffnen",
  "shortcuts.nav.settings": "Einstellungen öffnen",
  "shortcuts.ui.toggleSidebar": "Seitenleiste ein-/ausklappen",
  "shortcuts.action.openSnapshot": "Snapshot (.hashed) öffnen",
  "shortcuts.action.search": "Dateien durchsuchen",
  "shortcuts.action.cancel": "Aktuelle Aktion abbrechen / schließen",
};
