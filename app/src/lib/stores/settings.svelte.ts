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
    const previous = this.info;
    if (this.info) {
      const next: AppSettings = { ...this.info.settings };
      if (changes.default_algorithm !== undefined) {
        next.default_algorithm = changes.default_algorithm;
      }
      if (typeof changes.default_compression_level === "number") {
        next.default_compression_level = changes.default_compression_level;
      }
      if ("default_thread_count" in changes && changes.default_thread_count !== undefined) {
        next.default_thread_count =
          changes.default_thread_count === null || changes.default_thread_count <= 0
            ? null
            : Math.round(changes.default_thread_count);
      }
      if (changes.default_hidden_filter !== undefined) {
        next.default_hidden_filter = { ...changes.default_hidden_filter };
      }
      if (changes.default_ignore_patterns !== undefined) {
        next.default_ignore_patterns = [...changes.default_ignore_patterns];
      }
      if (changes.default_ignore_case_insensitive !== undefined) {
        next.default_ignore_case_insensitive = changes.default_ignore_case_insensitive;
      }
      if ("default_save_directory" in changes && changes.default_save_directory !== undefined) {
        next.default_save_directory = changes.default_save_directory || null;
      }
      if ("default_scan_directory" in changes && changes.default_scan_directory !== undefined) {
        next.default_scan_directory = changes.default_scan_directory || null;
      }
      if (changes.theme !== undefined) {
        next.theme = changes.theme;
      }
      if (changes.light_theme !== undefined) {
        next.light_theme = changes.light_theme;
      }
      if (changes.dark_theme !== undefined) {
        next.dark_theme = changes.dark_theme;
      }
      if (changes.font_family !== undefined) {
        next.font_family = changes.font_family;
      }
      if (changes.locale !== undefined) {
        next.locale = changes.locale;
      }
      if (changes.custom_titlebar_enabled !== undefined) {
        next.custom_titlebar_enabled = changes.custom_titlebar_enabled;
      }
      if (changes.diff_view_mode !== undefined) {
        next.diff_view_mode = changes.diff_view_mode;
      }
      if (changes.diff_hide_unchanged !== undefined) {
        next.diff_hide_unchanged = changes.diff_hide_unchanged;
      }
      if (changes.max_recent_files !== undefined) {
        next.max_recent_files = Math.max(0, Math.round(changes.max_recent_files));
      }
      this.info = { ...this.info, settings: next };
    }

    this.saving = true;
    this.error = null;
    try {
      const updated = await updateSettings(changes);
      this.applyExternalUpdate(updated);
      return updated;
    } catch (err) {
      if (previous) {
        this.info = previous;
      }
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
    const previous = this.info;
    if (this.info) {
      this.info = {
        ...this.info,
        settings: {
          ...this.info.settings,
          notifications: {
            ...this.info.settings.notifications,
            ...changes,
          },
        },
      };
    }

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
      if (previous) {
        this.info = previous;
      }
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
