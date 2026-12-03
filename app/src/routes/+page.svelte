<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import {
    formatDialogError,
    pickSaveSnapshotFile,
    pickScanFolder,
    pickSingleHashFile,
    pickSnapshotFile,
    pickSnapshotFiles,
  } from "../lib/dialogs";
  import {
    formatNotificationError,
    getNotificationPermission,
    getNotificationSettings,
    onNotificationAction,
    requestNotificationPermission,
    sendTestNotification,
    updateNotificationSettings,
    type NotificationActionEvent,
    type NotificationLocale,
    type NotificationPermissionResponse,
    type NotificationSettings,
    type UpdateNotificationSettingsRequest,
  } from "../lib/notifications";
  import {
    getFileAssociationStatus,
    onFilesOpened,
    takePendingOpenFiles,
    type FileAssociationStatus,
    type OpenedFileEntry,
  } from "../lib/fileAssociation";
  import {
    formatSettingsError,
    getSettingsInfo,
    onSettingsChanged,
    resetSettings,
    updateSettings,
    type AppLocale,
    type AppSettings,
    type HashAlgorithm,
    type SettingsInfoResponse,
    type ThemeMode,
    type UpdateSettingsRequest,
  } from "../lib/settings";

  interface AppDirectories {
    config_dir: string | null;
    data_dir: string | null;
    cache_dir: string | null;
    log_dir: string | null;
  }

  interface AppInfo {
    identity: {
      name: string;
      version: string;
      identifier: string;
      description: string;
    };
    platform: {
      os: string;
      arch: string;
      wayland_detected: boolean;
      available_parallelism: number;
      default_rayon_threads: number;
    };
    capabilities: {
      file_extension: string;
      current_version: number;
      min_supported_version: number;
      supports_encryption: boolean;
      default_algorithm: string;
      supported_algorithms: Array<{
        id: string;
        name: string;
        hex_length: number;
        cryptographic: boolean;
        is_default: boolean;
      }>;
      compression_presets: Array<{
        id: string;
        level: number;
        is_default: boolean;
      }>;
    };
    directories: AppDirectories;
    initialized: boolean;
  }

  interface AppStatus {
    initialized: boolean;
    shutting_down: boolean;
    uptime_ms: number;
    active_scan_count: number;
    paused_scan_count: number;
    loaded_snapshot_count: number;
    loaded_diff_count: number;
    pending_startup_paths_count: number;
  }

  function formatIpcError(err: unknown): string {
    if (
      typeof err === "object" &&
      err !== null &&
      "message" in err &&
      typeof (err as { message?: unknown }).message === "string"
    ) {
      return (err as { message: string }).message;
    }
    if (err instanceof Error) {
      return err.message;
    }
    return String(err);
  }

  let appInfo = $state<AppInfo | null>(null);
  let appStatus = $state<AppStatus | null>(null);
  let openedFiles = $state<OpenedFileEntry[]>([]);
  let pingResult = $state<string | null>(null);
  let errorMsg = $state<string | null>(null);

  let fileAssocStatus = $state<FileAssociationStatus | null>(null);

  let dialogBusy = $state(false);
  let dialogLabel = $state<string | null>(null);
  let dialogPaths = $state<string[]>([]);
  let dialogNote = $state<string | null>(null);
  let dialogError = $state<string | null>(null);

  let notificationSettings = $state<NotificationSettings | null>(null);
  let notificationPermission = $state<NotificationPermissionResponse | null>(null);
  let notificationBusy = $state(false);
  let notificationNote = $state<string | null>(null);
  let notificationError = $state<string | null>(null);
  let lastNotificationAction = $state<NotificationActionEvent | null>(null);

  let settingsInfo = $state<SettingsInfoResponse | null>(null);
  let settingsBusy = $state(false);
  let settingsNote = $state<string | null>(null);
  let settingsError = $state<string | null>(null);

  async function runDialogAction(label: string, action: () => Promise<void>) {
    if (dialogBusy) {
      return;
    }
    dialogBusy = true;
    dialogLabel = label;
    dialogPaths = [];
    dialogNote = null;
    dialogError = null;
    try {
      await action();
    } catch (err) {
      dialogError = formatDialogError(err);
    } finally {
      dialogBusy = false;
    }
  }

  function handlePickFolder() {
    void runDialogAction("Ordner (nur ein Ordner)", async () => {
      const selected = await pickScanFolder();
      if (selected) {
        dialogPaths = [selected];
      } else {
        dialogNote = "Auswahl abgebrochen";
      }
    });
  }

  function handlePickSnapshot() {
    void runDialogAction("Snapshot öffnen (nur .hashed)", async () => {
      const selected = await pickSnapshotFile({
        title: "BulkHash-Snapshot (.hashed) öffnen",
      });
      if (selected) {
        dialogPaths = [selected];
      } else {
        dialogNote = "Auswahl abgebrochen";
      }
    });
  }

  function handlePickSnapshots() {
    void runDialogAction("Mehrere Snapshots (nur .hashed)", async () => {
      const selected = await pickSnapshotFiles({
        title: "BulkHash-Snapshots (.hashed) öffnen",
      });
      if (selected.length > 0) {
        dialogPaths = selected;
      } else {
        dialogNote = "Auswahl abgebrochen";
      }
    });
  }

  function handleSaveSnapshot() {
    void runDialogAction("Snapshot speichern (nur .hashed)", async () => {
      const result = await pickSaveSnapshotFile({
        title: "BulkHash-Snapshot (.hashed) speichern",
        default_file_name: "snapshot.hashed",
      });
      if (result.cancelled || !result.path) {
        dialogNote = "Speichern abgebrochen";
        return;
      }
      dialogPaths = [result.path];
      const hints: string[] = [];
      if (result.extension_appended) {
        hints.push(".hashed automatisch ergänzt");
      }
      if (result.already_exists) {
        hints.push("Datei existiert bereits");
      }
      if (hints.length > 0) {
        dialogNote = hints.join(" · ");
      }
    });
  }

  function handlePickSingleFile() {
    void runDialogAction("Einzeldatei (keine Ordner)", async () => {
      const selected = await pickSingleHashFile();
      if (selected) {
        dialogPaths = [selected];
      } else {
        dialogNote = "Auswahl abgebrochen";
      }
    });
  }

  async function patchNotificationSettings(patch: UpdateNotificationSettingsRequest) {
    notificationError = null;
    try {
      notificationSettings = await updateNotificationSettings(patch);
      notificationNote = "Einstellungen gespeichert";
    } catch (err) {
      notificationError = formatNotificationError(err);
    }
  }

  async function handleRequestNotificationPermission() {
    if (notificationBusy) {
      return;
    }
    notificationBusy = true;
    notificationError = null;
    notificationNote = null;
    try {
      notificationPermission = await requestNotificationPermission();
      notificationNote = notificationPermission.granted
        ? "Berechtigung erteilt"
        : `Status: ${notificationPermission.permission}`;
    } catch (err) {
      notificationError = formatNotificationError(err);
    } finally {
      notificationBusy = false;
    }
  }

  async function handleSendTestNotification() {
    if (notificationBusy) {
      return;
    }
    notificationBusy = true;
    notificationError = null;
    notificationNote = null;
    try {
      const result = await sendTestNotification({
        locale: notificationSettings?.locale ?? "de",
      });
      notificationNote = result.delivered
        ? `Test-Benachrichtigung gesendet (ID #${result.notification_id ?? "-"})`
        : `Nicht gesendet (${result.outcome})`;
    } catch (err) {
      notificationError = formatNotificationError(err);
    } finally {
      notificationBusy = false;
    }
  }

  async function patchAppSettings(patch: UpdateSettingsRequest) {
    settingsError = null;
    settingsNote = null;
    try {
      const updated = await updateSettings(patch);
      if (settingsInfo) {
        settingsInfo = { ...settingsInfo, settings: updated };
      }
      notificationSettings = updated.notifications;
      settingsNote = "Einstellungen in settings.json gespeichert";
    } catch (err) {
      settingsError = formatSettingsError(err);
    }
  }

  async function handleResetSettings() {
    if (settingsBusy) {
      return;
    }
    settingsBusy = true;
    settingsError = null;
    settingsNote = null;
    try {
      const updated = await resetSettings({ preserve_recent_files: true });
      if (settingsInfo) {
        settingsInfo = { ...settingsInfo, settings: updated };
      }
      notificationSettings = updated.notifications;
      settingsNote = "Standardwerte wiederhergestellt";
    } catch (err) {
      settingsError = formatSettingsError(err);
    } finally {
      settingsBusy = false;
    }
  }

  async function refreshBackendState() {
    errorMsg = null;
    try {
      const [pong, info, status, initialFiles, notifSettings, notifPerm, assocStatus, cfgInfo] =
        await Promise.all([
          invoke<string>("ping"),
          invoke<AppInfo>("get_app_info"),
          invoke<AppStatus>("get_app_status"),
          takePendingOpenFiles(),
          getNotificationSettings(),
          getNotificationPermission(),
          getFileAssociationStatus(),
          getSettingsInfo(),
        ]);
      pingResult = pong;
      appInfo = info;
      appStatus = status;
      notificationSettings = notifSettings;
      notificationPermission = notifPerm;
      fileAssocStatus = assocStatus;
      settingsInfo = cfgInfo;
      if (initialFiles.length > 0) {
        openedFiles = [...openedFiles, ...initialFiles];
      }
    } catch (err) {
      errorMsg = formatIpcError(err);
    }
  }

  onMount(() => {
    void refreshBackendState();
    let unlistenNotif: (() => void) | null = null;
    let unlistenFiles: (() => void) | null = null;
    let unlistenSettings: (() => void) | null = null;
    let active = true;
    void onNotificationAction((event) => {
      lastNotificationAction = event;
    }).then((fn) => {
      if (active) {
        unlistenNotif = fn;
      } else {
        fn();
      }
    });
    void onFilesOpened((event) => {
      if (event.entries.length > 0) {
        openedFiles = [...openedFiles, ...event.entries];
      }
    }).then((fn) => {
      if (active) {
        unlistenFiles = fn;
      } else {
        fn();
      }
    });
    void onSettingsChanged((updated: AppSettings) => {
      if (settingsInfo) {
        settingsInfo = { ...settingsInfo, settings: updated };
      }
      notificationSettings = updated.notifications;
    }).then((fn) => {
      if (active) {
        unlistenSettings = fn;
      } else {
        fn();
      }
    });
    return () => {
      active = false;
      unlistenNotif?.();
      unlistenFiles?.();
      unlistenSettings?.();
    };
  });
</script>

<main class="shell">
  <header class="header">
    <h1>{appInfo?.identity.name ?? "BulkHash"}</h1>
    <p class="subtitle">
      {#if appInfo}
        v{appInfo.identity.version} · {appInfo.platform.os} ({appInfo.platform.arch})
      {:else}
        Desktop Runtime
      {/if}
    </p>
  </header>

  {#if errorMsg}
    <section class="card error">
      <h2>IPC Verbindung fehlgeschlagen</h2>
      <p>{errorMsg}</p>
      <button type="button" onclick={refreshBackendState}>Erneut prüfen</button>
    </section>
  {:else if appInfo && appStatus}
    <section class="card">
      <div class="row">
        <span>Backend-Status</span>
        <strong>{appStatus.initialized && pingResult === "pong" ? "Bereit" : "Initialisiert..."}</strong>
      </div>
      <div class="row">
        <span>Format</span>
        <strong>
          .{appInfo.capabilities.file_extension} v{appInfo.capabilities.current_version}
          (ab v{appInfo.capabilities.min_supported_version})
        </strong>
      </div>
      <div class="row">
        <span>Threads</span>
        <strong>{appInfo.platform.default_rayon_threads} / {appInfo.platform.available_parallelism}</strong>
      </div>
      <div class="row">
        <span>Algorithmen</span>
        <strong>{appInfo.capabilities.supported_algorithms.map((a) => a.name).join(", ")}</strong>
      </div>
      <div class="row">
        <span>Aktive Scans / Geladene Snapshots</span>
        <strong>{appStatus.active_scan_count} / {appStatus.loaded_snapshot_count}</strong>
      </div>
    </section>

    <section class="card dialog-card">
      <div class="card-head">
        <h2>Native Dateidialoge</h2>
        <span class="hint">System-Explorer mit strikter Ordner- &amp; .hashed-Filterung</span>
      </div>

      <div class="actions">
        <button type="button" disabled={dialogBusy} onclick={handlePickFolder}>
          Ordner auswählen
        </button>
        <button type="button" disabled={dialogBusy} onclick={handlePickSnapshot}>
          .hashed öffnen
        </button>
        <button type="button" disabled={dialogBusy} onclick={handlePickSnapshots}>
          Mehrere .hashed
        </button>
        <button type="button" disabled={dialogBusy} onclick={handleSaveSnapshot}>
          .hashed speichern
        </button>
        <button type="button" disabled={dialogBusy} onclick={handlePickSingleFile}>
          Einzeldatei
        </button>
      </div>

      {#if dialogError}
        <p class="dialog-error">{dialogError}</p>
      {:else if dialogLabel}
        <div class="dialog-result">
          <span class="result-label">{dialogLabel}</span>
          {#if dialogPaths.length > 0}
            <ul class="path-list">
              {#each dialogPaths as selectedPath}
                <li><code>{selectedPath}</code></li>
              {/each}
            </ul>
          {/if}
          {#if dialogNote}
            <span class="hint">{dialogNote}</span>
          {/if}
        </div>
      {/if}
    </section>

    {#if settingsInfo}
      {@const cfg = settingsInfo.settings}
      <section class="card dialog-card">
        <div class="card-head">
          <h2>Lokale Einstellungen</h2>
          <span class="hint">
            {#if settingsInfo.settings_path}
              Gespeichert in <code>{settingsInfo.settings_path}</code>
            {:else}
              In-Memory (keine Konfigurationsdatei aktiv)
            {/if}
          </span>
        </div>

        <div class="notif-options">
          <div class="notif-selects">
            <label class="select-field">
              <span>Standard-Hashverfahren</span>
              <select
                value={cfg.default_algorithm}
                onchange={(event) =>
                  void patchAppSettings({
                    default_algorithm: (event.currentTarget as HTMLSelectElement)
                      .value as HashAlgorithm,
                  })}
              >
                {#each appInfo.capabilities.supported_algorithms as algo}
                  <option value={algo.id}>{algo.name}</option>
                {/each}
              </select>
            </label>

            <label class="select-field">
              <span>Standard-Komprimierung</span>
              <select
                value={String(cfg.default_compression_level)}
                onchange={(event) =>
                  void patchAppSettings({
                    default_compression_level: Number(
                      (event.currentTarget as HTMLSelectElement).value,
                    ),
                  })}
              >
                <option value="0">Keine (0)</option>
                <option value="1">Schnell (1)</option>
                <option value="6">Ausgewogen (6)</option>
                <option value="9">Maximal (9)</option>
              </select>
            </label>

            <label class="select-field">
              <span>Standard-Threads</span>
              <select
                value={cfg.default_thread_count ? String(cfg.default_thread_count) : "0"}
                onchange={(event) => {
                  const val = Number((event.currentTarget as HTMLSelectElement).value);
                  void patchAppSettings({ default_thread_count: val > 0 ? val : null });
                }}
              >
                <option value="0">Automatisch ({appInfo.platform.default_rayon_threads})</option>
                <option value="1">1 Thread</option>
                <option value="2">2 Threads</option>
                <option value="4">4 Threads</option>
                <option value="8">8 Threads</option>
                <option value="16">16 Threads</option>
              </select>
            </label>

            <label class="select-field">
              <span>Theme</span>
              <select
                value={cfg.theme}
                onchange={(event) =>
                  void patchAppSettings({
                    theme: (event.currentTarget as HTMLSelectElement).value as ThemeMode,
                  })}
              >
                <option value="system">System</option>
                <option value="dark">Dunkel</option>
                <option value="light">Hell</option>
              </select>
            </label>

            <label class="select-field">
              <span>App-Sprache</span>
              <select
                value={cfg.locale}
                onchange={(event) =>
                  void patchAppSettings({
                    locale: (event.currentTarget as HTMLSelectElement).value as AppLocale,
                  })}
              >
                <option value="de">Deutsch</option>
                <option value="en">English</option>
              </select>
            </label>
          </div>

          <label class="toggle">
            <input
              type="checkbox"
              checked={cfg.default_hidden_filter.exclude_dotfiles}
              onchange={(event) => {
                const checked = (event.currentTarget as HTMLInputElement).checked;
                void patchAppSettings({
                  default_hidden_filter: {
                    ...cfg.default_hidden_filter,
                    exclude_dotfiles: checked,
                    exclude_os_hidden: checked,
                  },
                });
              }}
            />
            <span>Versteckte Dateien standardmäßig überspringen</span>
          </label>
        </div>

        <div class="actions">
          <button type="button" disabled={settingsBusy} onclick={handleResetSettings}>
            Standardwerte wiederherstellen
          </button>
        </div>

        {#if settingsError}
          <p class="dialog-error">{settingsError}</p>
        {:else if settingsNote}
          <span class="hint">{settingsNote}</span>
        {/if}

        {#if cfg.recent_files.length > 0}
          <div class="dialog-result">
            <span class="result-label">Zuletzt verwendete Dateien ({cfg.recent_files.length})</span>
            <ul class="path-list">
              {#each cfg.recent_files.slice(0, 5) as recent}
                <li>
                  <code>{recent.path}</code>
                  <span class="hint">({recent.kind}{recent.pinned ? " · angepinnt" : ""})</span>
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      </section>
    {/if}

    {#if notificationSettings && notificationPermission}
      <section class="card dialog-card">
        <div class="card-head">
          <h2>OS-Benachrichtigungen</h2>
          <span class="hint">
            Desktop-Meldung nach langen Hintergrund-Scans · Berechtigung:
            <strong>{notificationPermission.granted ? "Erlaubt" : notificationPermission.permission}</strong>
          </span>
        </div>

        <div class="notif-options">
          <label class="toggle">
            <input
              type="checkbox"
              checked={notificationSettings.enabled}
              onchange={(event) =>
                void patchNotificationSettings({
                  enabled: (event.currentTarget as HTMLInputElement).checked,
                })}
            />
            <span>Automatische Benachrichtigungen aktiv</span>
          </label>

          <label class="toggle">
            <input
              type="checkbox"
              checked={notificationSettings.only_when_unfocused}
              onchange={(event) =>
                void patchNotificationSettings({
                  only_when_unfocused: (event.currentTarget as HTMLInputElement).checked,
                })}
            />
            <span>Nur wenn App im Hintergrund ist</span>
          </label>

          <label class="toggle">
            <input
              type="checkbox"
              checked={notificationSettings.notify_on_error}
              onchange={(event) =>
                void patchNotificationSettings({
                  notify_on_error: (event.currentTarget as HTMLInputElement).checked,
                })}
            />
            <span>Auch bei Scan-Fehlern benachrichtigen</span>
          </label>

          <div class="notif-selects">
            <label class="select-field">
              <span>Mindestdauer</span>
              <select
                value={String(notificationSettings.min_duration_ms)}
                onchange={(event) =>
                  void patchNotificationSettings({
                    min_duration_ms: Number((event.currentTarget as HTMLSelectElement).value),
                  })}
              >
                <option value="0">Sofort (0 s)</option>
                <option value="5000">Ab 5 Sekunden</option>
                <option value="15000">Ab 15 Sekunden</option>
                <option value="30000">Ab 30 Sekunden</option>
                <option value="60000">Ab 1 Minute</option>
              </select>
            </label>

            <label class="select-field">
              <span>Sprache</span>
              <select
                value={notificationSettings.locale}
                onchange={(event) =>
                  void patchNotificationSettings({
                    locale: (event.currentTarget as HTMLSelectElement).value as NotificationLocale,
                  })}
              >
                <option value="de">Deutsch</option>
                <option value="en">English</option>
              </select>
            </label>
          </div>
        </div>

        <div class="actions">
          <button type="button" disabled={notificationBusy} onclick={handleSendTestNotification}>
            Test-Benachrichtigung senden
          </button>
          {#if !notificationPermission.granted}
            <button
              type="button"
              disabled={notificationBusy}
              onclick={handleRequestNotificationPermission}
            >
              Berechtigung anfordern
            </button>
          {/if}
        </div>

        {#if notificationError}
          <p class="dialog-error">{notificationError}</p>
        {:else if notificationNote}
          <span class="hint">{notificationNote}</span>
        {/if}

        {#if lastNotificationAction}
          <div class="dialog-result">
            <span class="result-label">
              Letzte Benachrichtigungs-Aktion: <code>{lastNotificationAction.action_id}</code>
              {#if lastNotificationAction.category}
                ({lastNotificationAction.category})
              {/if}
            </span>
          </div>
        {/if}
      </section>
    {/if}

    {#if fileAssocStatus}
      <section class="card dialog-card">
        <div class="card-head">
          <h2>Dateityp-Verknüpfung (.{fileAssocStatus.extension})</h2>
          <span class="hint">
            Doppelklick auf .{fileAssocStatus.extension}-Dateien öffnet BulkHash (Single-Instance) ·
            Status:
            <strong>{fileAssocStatus.registered ? "Registriert" : "Nicht registriert"}</strong>
          </span>
        </div>

        <div class="row">
          <span>MIME-Typ / Bereich</span>
          <strong>{fileAssocStatus.mime_type} ({fileAssocStatus.scope})</strong>
        </div>

        <span class="hint">{fileAssocStatus.detail}</span>

        {#if openedFiles.length > 0}
          <div class="dialog-result">
            <span class="result-label">Übergebene Dateien / Pfade ({openedFiles.length})</span>
            <ul class="path-list">
              {#each openedFiles as entry}
                <li>
                  <code>{entry.path}</code>
                  <span class="hint"> ({entry.kind} · {entry.source})</span>
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      </section>
    {/if}
  {:else}
    <section class="card">
      <p>Verbinde mit Tauri-Backend…</p>
    </section>
  {/if}
</main>

<style>
  :global(:root) {
    font-family: Inter, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
    color: #0f172a;
    background-color: #f8fafc;
  }

  .shell {
    max-width: 720px;
    margin: 0 auto;
    padding: 3rem 1.5rem;
  }

  .header {
    margin-bottom: 1.5rem;
  }

  h1 {
    margin: 0;
    font-size: 2rem;
  }

  .subtitle {
    margin: 0.25rem 0 0;
    color: #475569;
  }

  .card {
    background: #ffffff;
    border: 1px solid #e2e8f0;
    border-radius: 12px;
    padding: 1.25rem 1.5rem;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  .card.error {
    border-color: #f87171;
  }

  .dialog-card {
    margin-top: 1rem;
  }

  .card-head {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }

  .card-head h2 {
    margin: 0;
    font-size: 1.05rem;
  }

  .hint,
  .result-label {
    font-size: 0.875rem;
    color: #475569;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .notif-options {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }

  .toggle {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-size: 0.92rem;
    cursor: pointer;
  }

  .notif-selects {
    display: flex;
    flex-wrap: wrap;
    gap: 1rem;
    margin-top: 0.25rem;
  }

  .select-field {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-size: 0.9rem;
    color: #475569;
  }

  select {
    padding: 0.35rem 0.6rem;
    border-radius: 6px;
    border: 1px solid #cbd5e1;
    background: #ffffff;
    font: inherit;
    color: inherit;
  }

  .dialog-result {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding-top: 0.5rem;
    border-top: 1px solid #e2e8f0;
  }

  .path-list {
    margin: 0;
    padding-left: 1.25rem;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }

  .path-list code {
    font-size: 0.85rem;
    word-break: break-all;
  }

  .dialog-error {
    margin: 0;
    color: #dc2626;
    font-size: 0.9rem;
  }

  .row {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
    flex-wrap: wrap;
  }

  .row span {
    color: #475569;
  }

  button {
    align-self: flex-start;
    padding: 0.5rem 1rem;
    border-radius: 8px;
    border: 1px solid #cbd5e1;
    background: #ffffff;
    cursor: pointer;
    font: inherit;
  }

  button:disabled {
    opacity: 0.6;
    cursor: wait;
  }

  @media (prefers-color-scheme: dark) {
    :global(:root) {
      color: #f1f5f9;
      background-color: #0f172a;
    }

    .subtitle,
    .row span,
    .hint,
    .result-label {
      color: #94a3b8;
    }

    .card {
      background: #1e293b;
      border-color: #334155;
    }

    .dialog-result {
      border-top-color: #334155;
    }

    .dialog-error {
      color: #f87171;
    }

    button {
      background: #0f172a;
      color: #f1f5f9;
      border-color: #475569;
    }

    .select-field {
      color: #94a3b8;
    }

    select {
      background: #0f172a;
      color: #f1f5f9;
      border-color: #475569;
    }
  }
</style>
