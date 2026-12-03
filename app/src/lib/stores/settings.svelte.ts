import {
  addRecentFile,
  clearRecentFiles,
  formatIpcError,
  getNotificationPermission,
  getSettingsInfo,
  pruneMissingRecentFiles,
  reloadSettings,
  removeRecentFile,
  requestNotificationPermission,
  resetSettings,
  togglePinRecentFile,
  updateNotificationSettings,
  updateSettings,
  type AddRecentFileRequest,
  type AppSettings,
  type NotificationPermissionResponse,
  type NotificationSettings,
  type PinRecentFileRequest,
  type PruneRecentFilesResponse,
  type RecentFileEntry,
  type RemoveRecentFileRequest,
  type SettingsInfoResponse,
  type UpdateNotificationSettingsRequest,
  type UpdateSettingsRequest,
} from "../api";

/**
 * Reactive settings store backed by Rust's local `settings.json` persistence and synchronized
 * with live `bulkhash:settings-changed` backend events.
 */
export class SettingsStore {
  info = $state<SettingsInfoResponse | null>(null);
  notificationPermission = $state<NotificationPermissionResponse | null>(null);
  loading = $state(false);
  saving = $state(false);
  error = $state<string | null>(null);

  readonly settings = $derived<AppSettings | null>(this.info?.settings ?? null);
  readonly notifications = $derived<NotificationSettings | null>(
    this.info?.settings.notifications ?? null,
  );
  readonly recentFiles = $derived<RecentFileEntry[]>(this.info?.settings.recent_files ?? []);
  readonly persisted = $derived<boolean>(this.info?.persisted ?? false);
  readonly settingsPath = $derived<string | null>(this.info?.settings_path ?? null);

  /** Loads local settings metadata and OS notification permission from the backend. */
  async load(): Promise<void> {
    this.loading = true;
    this.error = null;
    try {
      const [settingsInfo, permission] = await Promise.all([
        getSettingsInfo(),
        getNotificationPermission(),
      ]);
      this.info = settingsInfo;
      this.notificationPermission = permission;
    } catch (err) {
      this.error = formatIpcError(err);
    } finally {
      this.loading = false;
    }
  }

  /** Applies an external settings snapshot pushed via `bulkhash:settings-changed`. */
  applyExternalUpdate(updated: AppSettings): void {
    if (this.info) {
      this.info = { ...this.info, settings: updated };
    } else {
      this.info = {
        settings: updated,
        settings_path: null,
        persisted: false,
      };
    }
  }

  /** Applies a partial patch to `settings.json` and updates reactive state. */
  async patch(changes: UpdateSettingsRequest): Promise<AppSettings | null> {
    this.saving = true;
    this.error = null;
    try {
      const updated = await updateSettings(changes);
      this.applyExternalUpdate(updated);
      return updated;
    } catch (err) {
      this.error = formatIpcError(err);
      return null;
    } finally {
      this.saving = false;
    }
  }

  /** Applies a partial patch to OS notification settings and syncs local settings state. */
  async patchNotifications(
    changes: UpdateNotificationSettingsRequest,
  ): Promise<NotificationSettings | null> {
    this.saving = true;
    this.error = null;
    try {
      const updatedNotif = await updateNotificationSettings(changes);
      if (this.info) {
        this.info = {
          ...this.info,
          settings: {
            ...this.info.settings,
            notifications: updatedNotif,
          },
        };
      }
      return updatedNotif;
    } catch (err) {
      this.error = formatIpcError(err);
      return null;
    } finally {
      this.saving = false;
    }
  }

  /** Resets settings back to defaults (preserving recent files by default). */
  async reset(preserveRecentFiles = true): Promise<AppSettings | null> {
    this.saving = true;
    this.error = null;
    try {
      const updated = await resetSettings({ preserve_recent_files: preserveRecentFiles });
      this.applyExternalUpdate(updated);
      return updated;
    } catch (err) {
      this.error = formatIpcError(err);
      return null;
    } finally {
      this.saving = false;
    }
  }

  /** Reloads settings directly from `settings.json` on disk. */
  async reload(): Promise<AppSettings | null> {
    this.loading = true;
    this.error = null;
    try {
      const updated = await reloadSettings();
      this.applyExternalUpdate(updated);
      return updated;
    } catch (err) {
      this.error = formatIpcError(err);
      return null;
    } finally {
      this.loading = false;
    }
  }

  /** Requests OS notification permission and updates reactive permission state. */
  async requestPermission(): Promise<NotificationPermissionResponse | null> {
    this.error = null;
    try {
      const permission = await requestNotificationPermission();
      this.notificationPermission = permission;
      return permission;
    } catch (err) {
      this.error = formatIpcError(err);
      return null;
    }
  }

  async addRecent(request: AddRecentFileRequest): Promise<RecentFileEntry[] | null> {
    return this.#mutateRecentFiles(() => addRecentFile(request));
  }

  async removeRecent(request: RemoveRecentFileRequest): Promise<RecentFileEntry[] | null> {
    return this.#mutateRecentFiles(() => removeRecentFile(request));
  }

  async togglePinRecent(request: PinRecentFileRequest): Promise<RecentFileEntry[] | null> {
    return this.#mutateRecentFiles(() => togglePinRecentFile(request));
  }

  async clearRecent(keepPinned = true): Promise<RecentFileEntry[] | null> {
    return this.#mutateRecentFiles(() => clearRecentFiles({ keep_pinned: keepPinned }));
  }

  async pruneMissingRecent(keepPinned = true): Promise<PruneRecentFilesResponse | null> {
    this.saving = true;
    this.error = null;
    try {
      const result = await pruneMissingRecentFiles({ keep_pinned: keepPinned });
      this.#setRecentFiles(result.recent_files);
      return result;
    } catch (err) {
      this.error = formatIpcError(err);
      return null;
    } finally {
      this.saving = false;
    }
  }

  async #mutateRecentFiles(
    operation: () => Promise<RecentFileEntry[]>,
  ): Promise<RecentFileEntry[] | null> {
    this.saving = true;
    this.error = null;
    try {
      const recent = await operation();
      this.#setRecentFiles(recent);
      return recent;
    } catch (err) {
      this.error = formatIpcError(err);
      return null;
    } finally {
      this.saving = false;
    }
  }

  #setRecentFiles(recentFiles: RecentFileEntry[]): void {
    if (!this.info) {
      return;
    }
    this.info = {
      ...this.info,
      settings: {
        ...this.info.settings,
        recent_files: recentFiles,
      },
    };
  }
}
