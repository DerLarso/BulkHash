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
import type { AppInfo, AppStatus } from "../types/app";
import type { AppSection, BackendConnectionState } from "../types/ui";
import type { SettingsStore } from "./settings.svelte";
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
  #unlisteners: UnlistenFn[] = [];
  #destroyed = false;
  #bootstrapInFlight: Promise<void> | null = null;

  constructor(settings: SettingsStore, workspace: WorkspaceStore) {
    this.#settings = settings;
    this.#workspace = workspace;
  }

  /** Navigates to one of the top-level application sections. */
  navigate(section: AppSection): void {
    this.activeSection = section;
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

  /** Tears down all active Tauri event subscriptions. */
  destroy(): void {
    this.#destroyed = true;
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

      if (pendingFiles.length > 0) {
        this.#appendOpenedFiles(pendingFiles);
      }

      await this.#attachEventListeners();

      if (this.#destroyed) {
        this.#clearListeners();
        return;
      }

      this.connection = "ready";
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
        if (
          event.phase === "completed" ||
          event.phase === "cancelled" ||
          event.phase === "failed"
        ) {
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

  #clearListeners(): void {
    for (const unlisten of this.#unlisteners) {
      unlisten();
    }
    this.#unlisteners = [];
  }
}
