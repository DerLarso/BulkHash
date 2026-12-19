import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  formatIpcError,
  getAppInfo,
  getAppStatus,
  getFileAssociationStatus,
  isTauriRuntime,
  onFilesOpened,
  onNotificationAction,
  onScanProgress,
  onSettingsChanged,
  pingBackend,
  takePendingOpenFiles,
  type FileAssociationStatus,
  type NotificationActionEvent,
  type OpenedFileEntry,
} from "../api";
import { isTerminalScanPhase, type AppInfo, type AppStatus } from "../types";
import type { AppSection, BackendConnectionState } from "../types/ui";
import type { SettingsStore } from "./settings.svelte";
import {
  TELEMETRY_IDLE_INTERVAL_MS,
  TELEMETRY_SAMPLE_INTERVAL_MS,
  type TelemetryStore,
} from "./telemetry.svelte";
import type { WorkspaceStore } from "./workspace.svelte";

/**
 * Root application runtime store coordinating backend bootstrap, Tauri IPC event subscriptions,
 * platform metadata, file-association state, and top-level view navigation.
 */
export class AppStore {
  connection = $state<BackendConnectionState>("idle");
  pingResult = $state<string | null>(null);
  info = $state<AppInfo | null>(null);
  status = $state<AppStatus | null>(null);
  fileAssociation = $state<FileAssociationStatus | null>(null);
  openedFiles = $state<OpenedFileEntry[]>([]);
  lastNotificationAction = $state<NotificationActionEvent | null>(null);
  activeSection = $state<AppSection>("dashboard");
  sidebarCollapsed = $state(false);
  error = $state<string | null>(null);
  lastSyncedAt = $state<number | null>(null);

  readonly isReady = $derived(this.connection === "ready");
  readonly isBrowserPreview = $derived(this.connection === "browser_preview");
  readonly isLoading = $derived(
    this.connection === "idle" || this.connection === "connecting",
  );
  readonly appName = $derived(this.info?.identity.name ?? "BulkHash");
  readonly appVersion = $derived(this.info?.identity.version ?? "0.1.0");

  #settings: SettingsStore;
  #workspace: WorkspaceStore;
  #telemetry: TelemetryStore;
  #unlisteners: UnlistenFn[] = [];
  #destroyed = false;
  #bootstrapInFlight: Promise<void> | null = null;
  #pollTimer: ReturnType<typeof setTimeout> | null = null;
  #currentPollIntervalMs: number | null = null;
  #visibilityListener: (() => void) | null = null;

  constructor(settings: SettingsStore, workspace: WorkspaceStore, telemetry: TelemetryStore) {
    this.#settings = settings;
    this.#workspace = workspace;
    this.#telemetry = telemetry;
  }

  /** Navigates to one of the top-level application sections. */
  navigate(section: AppSection): void {
    const prev = this.activeSection;
    this.activeSection = section;
    if (prev !== section && this.isReady && !this.#destroyed) {
      if (section === "monitor") {
        void this.refreshStatus();
      }
      this.#syncPollingCadence();
    }
  }

  /** Restores the persisted sidebar collapsed state from `localStorage`. */
  initSidebarState(): void {
    if (typeof window === "undefined") {
      return;
    }
    try {
      this.sidebarCollapsed = window.localStorage.getItem("bulkhash:sidebar-collapsed") === "1";
    } catch {
      this.sidebarCollapsed = false;
    }
  }

  /** Sets and persists whether the desktop sidebar is collapsed. */
  setSidebarCollapsed(collapsed: boolean): void {
    this.sidebarCollapsed = collapsed;
    if (typeof window === "undefined") {
      return;
    }
    try {
      window.localStorage.setItem("bulkhash:sidebar-collapsed", collapsed ? "1" : "0");
    } catch {
      // Ignore storage restrictions.
    }
  }

  /** Toggles the collapsed state of the desktop sidebar. */
  toggleSidebar(): void {
    this.setSidebarCollapsed(!this.sidebarCollapsed);
  }

  /** Drains externally opened OS file entries (e.g. `.hashed` double-click launches). */
  consumeOpenedFiles(): OpenedFileEntry[] {
    const entries = this.openedFiles;
    this.openedFiles = [];
    return entries;
  }

  /** Removes a single externally opened file entry from the pending queue. */
  dismissOpenedFile(path: string): void {
    this.openedFiles = this.openedFiles.filter((entry) => entry.path !== path);
  }

  /** Refreshes live runtime counters (`AppStatus`) and syncs loaded sessions into `WorkspaceStore`. */
  async refreshStatus(): Promise<AppStatus | null> {
    if (!isTauriRuntime()) {
      return null;
    }
    try {
      const nextStatus = await getAppStatus();
      this.status = nextStatus;
      this.lastSyncedAt = Date.now();
      this.#workspace.syncFromAppStatus(nextStatus);
      this.#telemetry.recordFromStatus(nextStatus, this.#workspace.scanProgress, this.lastSyncedAt);
      return nextStatus;
    } catch (err) {
      this.error = formatIpcError(err);
      return null;
    }
  }

  /**
   * Initializes the frontend against the Rust backend and subscribes to live Tauri events.
   * Safe to invoke multiple times (re-syncs cleanly without leaking listeners).
   */
  async bootstrap(): Promise<void> {
    if (this.#bootstrapInFlight) {
      return this.#bootstrapInFlight;
    }
    this.#destroyed = false;
    this.#bootstrapInFlight = this.#runBootstrap().finally(() => {
      this.#bootstrapInFlight = null;
    });
    return this.#bootstrapInFlight;
  }

  /** Tears down all active Tauri event subscriptions and status polling timers. */
  destroy(): void {
    this.#destroyed = true;
    this.#stopStatusPolling();
    this.#clearListeners();
    this.#workspace.destroy();
  }

  async #runBootstrap(): Promise<void> {
    this.error = null;

    if (!isTauriRuntime()) {
      this.connection = "browser_preview";
      return;
    }

    this.connection = "connecting";

    try {
      const [pong, appInfo, appStatus, pendingFiles, assocStatus] = await Promise.all([
        pingBackend(),
        getAppInfo(),
        getAppStatus(),
        takePendingOpenFiles(),
        getFileAssociationStatus(),
        this.#settings.load(),
      ]);

      if (this.#destroyed) {
        return;
      }

      this.pingResult = pong;
      this.info = appInfo;
      this.status = appStatus;
      this.fileAssociation = assocStatus;
      this.lastSyncedAt = Date.now();
      this.#workspace.syncFromAppStatus(appStatus);
      this.#telemetry.recordFromStatus(appStatus, this.#workspace.scanProgress, this.lastSyncedAt);

      if (pendingFiles.length > 0) {
        this.#appendOpenedFiles(pendingFiles);
      }

      await this.#attachEventListeners();

      if (this.#destroyed) {
        this.#clearListeners();
        return;
      }

      this.connection = "ready";
      this.#startStatusPolling();
    } catch (err) {
      if (this.#destroyed) {
        return;
      }
      this.error = formatIpcError(err);
      this.connection = "error";
    }
  }

  async #attachEventListeners(): Promise<void> {
    this.#clearListeners();

    const listeners = await Promise.all([
      onFilesOpened((event) => {
        if (event.entries.length > 0) {
          this.#appendOpenedFiles(event.entries);
        }
      }),
      onSettingsChanged((updated) => {
        this.#settings.applyExternalUpdate(updated);
      }),
      onNotificationAction((event) => {
        this.lastNotificationAction = event;
      }),
      onScanProgress((event) => {
        this.#workspace.applyScanProgress(event);
        this.#syncPollingCadence();
        if (isTerminalScanPhase(event.phase)) {
          void this.refreshStatus();
        }
      }),
    ]);

    if (this.#destroyed) {
      for (const unlisten of listeners) {
        unlisten();
      }
      return;
    }

    this.#unlisteners = listeners;
  }

  #appendOpenedFiles(entries: OpenedFileEntry[]): void {
    const existingKeys = new Set(
      this.openedFiles.map((entry) => `${entry.source}:${entry.path}`),
    );
    const fresh = entries.filter(
      (entry) => !existingKeys.has(`${entry.source}:${entry.path}`),
    );
    if (fresh.length > 0) {
      this.openedFiles = [...this.openedFiles, ...fresh];
    }
  }

  #desiredPollIntervalMs(): number {
    if (this.activeSection === "monitor" || this.#workspace.hasActiveScans) {
      return TELEMETRY_SAMPLE_INTERVAL_MS;
    }
    return TELEMETRY_IDLE_INTERVAL_MS;
  }

  #scheduleNextPoll(): void {
    if (this.#destroyed || typeof window === "undefined") {
      return;
    }
    if (this.#pollTimer !== null) {
      clearTimeout(this.#pollTimer);
      this.#pollTimer = null;
    }
    const intervalMs = this.#desiredPollIntervalMs();
    this.#currentPollIntervalMs = intervalMs;
    this.#pollTimer = setTimeout(() => {
      this.#pollTimer = null;
      if (this.#destroyed || !this.isReady) {
        return;
      }
      if (typeof document === "undefined" || !document.hidden) {
        void this.refreshStatus().finally(() => {
          this.#scheduleNextPoll();
        });
      } else {
        this.#scheduleNextPoll();
      }
    }, intervalMs);
  }

  #syncPollingCadence(): void {
    if (this.#destroyed || !this.isReady || typeof window === "undefined") {
      return;
    }
    const desired = this.#desiredPollIntervalMs();
    if (this.#currentPollIntervalMs !== desired) {
      this.#scheduleNextPoll();
    }
  }

  #startStatusPolling(): void {
    this.#stopStatusPolling();
    if (typeof window === "undefined") {
      return;
    }

    this.#scheduleNextPoll();

    if (typeof document !== "undefined") {
      this.#visibilityListener = () => {
        if (!document.hidden && !this.#destroyed && this.isReady) {
          void this.refreshStatus();
          this.#scheduleNextPoll();
        }
      };
      document.addEventListener("visibilitychange", this.#visibilityListener);
    }
  }

  #stopStatusPolling(): void {
    if (this.#pollTimer !== null) {
      clearTimeout(this.#pollTimer);
      this.#pollTimer = null;
    }
    this.#currentPollIntervalMs = null;
    if (typeof document !== "undefined" && this.#visibilityListener) {
      document.removeEventListener("visibilitychange", this.#visibilityListener);
    }
    this.#visibilityListener = null;
  }

  #clearListeners(): void {
    for (const unlisten of this.#unlisteners) {
      unlisten();
    }
    this.#unlisteners = [];
  }
}
