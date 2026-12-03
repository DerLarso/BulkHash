import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isBulkHashIpcError } from "./dialogs";
import type { NotificationSettings, UpdateNotificationSettingsRequest } from "./notifications";

/** Tauri event emitted whenever persisted local settings or recent files change. */
export const SETTINGS_CHANGED_EVENT = "bulkhash:settings-changed" as const;

/** Supported hash algorithms matching `core::hash_manager::HashAlgorithm`. */
export type HashAlgorithm =
  | "Sha256"
  | "Sha512"
  | "Blake3"
  | "Md5"
  | "XxHash64"
  | "XxHash3"
  | "XxHash128";

/** Named compression presets accepted when updating `default_compression_level`. */
export type CompressionPreset = "none" | "fast" | "balanced" | "best";

/** Compression level input (`0..=9` or preset name). */
export type CompressionLevelInput = number | CompressionPreset;

/** Preferred UI color theme. */
export type ThemeMode = "system" | "light" | "dark";

/** Preferred UI display language. */
export type AppLocale = "en" | "de";

/** Default layout mode for visual diff comparisons. */
export type DiffViewMode = "unified" | "side_by_side";

/** Category of a recent file/folder entry. */
export type RecentEntryKind = "snapshot" | "directory" | "file";

/** Hidden/system file exclusion filter matching `core::hidden_filter::HiddenFileFilter`. */
export interface HiddenFileFilter {
  exclude_dotfiles: boolean;
  exclude_os_hidden: boolean;
  exclude_system_files: boolean;
}

/** Single entry in the persisted recent files & directories list. */
export interface RecentFileEntry {
  path: string;
  kind: RecentEntryKind;
  label?: string | null;
  last_opened_at_utc: string;
  algorithm?: HashAlgorithm | null;
  file_count?: number | null;
  encrypted?: boolean | null;
  pinned: boolean;
}

/** Complete persisted user preferences stored in `settings.json`. */
export interface AppSettings {
  schema_version: number;
  default_algorithm: HashAlgorithm;
  default_compression_level: number;
  default_thread_count?: number | null;
  default_hidden_filter: HiddenFileFilter;
  default_ignore_patterns: string[];
  default_ignore_case_insensitive: boolean;
  default_save_directory?: string | null;
  default_scan_directory?: string | null;
  theme: ThemeMode;
  locale: AppLocale;
  sound_effects_enabled: boolean;
  onboarding_completed: boolean;
  diff_view_mode: DiffViewMode;
  diff_hide_unchanged: boolean;
  notifications: NotificationSettings;
  max_recent_files: number;
  recent_files: RecentFileEntry[];
}

/** Response returned by `getSettingsInfo`. */
export interface SettingsInfoResponse {
  settings: AppSettings;
  settings_path?: string | null;
  persisted: boolean;
}

/** Partial update payload for `updateSettings`. */
export interface UpdateSettingsRequest {
  default_algorithm?: HashAlgorithm;
  default_compression_level?: CompressionLevelInput;
  /** Pass `null` or `0` to reset to automatic thread count; omit to leave unchanged. */
  default_thread_count?: number | null;
  default_hidden_filter?: HiddenFileFilter;
  default_ignore_patterns?: string[];
  default_ignore_case_insensitive?: boolean;
  /** Pass `null` or `""` to clear; omit to leave unchanged. */
  default_save_directory?: string | null;
  /** Pass `null` or `""` to clear; omit to leave unchanged. */
  default_scan_directory?: string | null;
  theme?: ThemeMode;
  locale?: AppLocale;
  sound_effects_enabled?: boolean;
  onboarding_completed?: boolean;
  diff_view_mode?: DiffViewMode;
  diff_hide_unchanged?: boolean;
  max_recent_files?: number;
  notifications?: UpdateNotificationSettingsRequest;
}

/** Optional payload for `resetSettings`. */
export interface ResetSettingsRequest {
  preserve_recent_files?: boolean;
}

/** Optional filter payload for `listRecentFiles`. */
export interface ListRecentFilesRequest {
  kind?: RecentEntryKind;
  limit?: number;
}

/** Request payload for `addRecentFile`. */
export interface AddRecentFileRequest {
  path: string;
  kind?: RecentEntryKind;
  label?: string;
  algorithm?: HashAlgorithm;
  file_count?: number;
  encrypted?: boolean;
  pinned?: boolean;
}

/** Request payload for `removeRecentFile`. */
export interface RemoveRecentFileRequest {
  path: string;
  kind?: RecentEntryKind;
}

/** Request payload for `togglePinRecentFile`. */
export interface PinRecentFileRequest {
  path: string;
  kind?: RecentEntryKind;
  pinned: boolean;
}

/** Optional payload for `clearRecentFiles`. */
export interface ClearRecentFilesRequest {
  keep_pinned?: boolean;
}

/** Optional payload for `pruneMissingRecentFiles`. */
export interface PruneRecentFilesRequest {
  keep_pinned?: boolean;
}

/** Response returned by `pruneMissingRecentFiles`. */
export interface PruneRecentFilesResponse {
  removed_count: number;
  recent_files: RecentFileEntry[];
}

/** Formats an IPC or runtime settings error into a clean user-facing message. */
export function formatSettingsError(err: unknown): string {
  if (isBulkHashIpcError(err)) {
    return err.message;
  }
  if (err instanceof Error) {
    return err.message;
  }
  return String(err);
}

/** Reads the current local settings from the Rust backend. */
export async function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("get_settings");
}

/** Reads the current local settings along with the `settings.json` path and persistence status. */
export async function getSettingsInfo(): Promise<SettingsInfoResponse> {
  return invoke<SettingsInfoResponse>("get_settings_info");
}

/** Applies a partial update to local settings, persists `settings.json`, and returns the result. */
export async function updateSettings(patch: UpdateSettingsRequest): Promise<AppSettings> {
  const request: Record<string, unknown> = {};
  if (patch.default_algorithm !== undefined) {
    request.default_algorithm = patch.default_algorithm;
  }
  if (patch.default_compression_level !== undefined) {
    request.default_compression_level = patch.default_compression_level;
  }
  if ("default_thread_count" in patch && patch.default_thread_count !== undefined) {
    request.default_thread_count =
      patch.default_thread_count === null
        ? null
        : Math.max(0, Math.round(patch.default_thread_count));
  }
  if (patch.default_hidden_filter !== undefined) {
    request.default_hidden_filter = patch.default_hidden_filter;
  }
  if (patch.default_ignore_patterns !== undefined) {
    request.default_ignore_patterns = patch.default_ignore_patterns;
  }
  if (patch.default_ignore_case_insensitive !== undefined) {
    request.default_ignore_case_insensitive = patch.default_ignore_case_insensitive;
  }
  if ("default_save_directory" in patch && patch.default_save_directory !== undefined) {
    request.default_save_directory = patch.default_save_directory;
  }
  if ("default_scan_directory" in patch && patch.default_scan_directory !== undefined) {
    request.default_scan_directory = patch.default_scan_directory;
  }
  if (patch.theme !== undefined) {
    request.theme = patch.theme;
  }
  if (patch.locale !== undefined) {
    request.locale = patch.locale;
  }
  if (patch.sound_effects_enabled !== undefined) {
    request.sound_effects_enabled = patch.sound_effects_enabled;
  }
  if (patch.onboarding_completed !== undefined) {
    request.onboarding_completed = patch.onboarding_completed;
  }
  if (patch.diff_view_mode !== undefined) {
    request.diff_view_mode = patch.diff_view_mode;
  }
  if (patch.diff_hide_unchanged !== undefined) {
    request.diff_hide_unchanged = patch.diff_hide_unchanged;
  }
  if (patch.max_recent_files !== undefined) {
    request.max_recent_files = Math.max(0, Math.round(patch.max_recent_files));
  }
  if (patch.notifications !== undefined) {
    request.notifications = patch.notifications;
  }
  return invoke<AppSettings>("update_settings", { request });
}

/** Resets local settings back to factory defaults (optionally keeping `recent_files`). */
export async function resetSettings(options?: ResetSettingsRequest): Promise<AppSettings> {
  return invoke<AppSettings>("reset_settings", options ? { request: options } : {});
}

/** Reloads `settings.json` from disk into backend memory. */
export async function reloadSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("reload_settings");
}

/** Lists persisted recent files/directories, optionally filtered by kind and limit. */
export async function listRecentFiles(
  options?: ListRecentFilesRequest,
): Promise<RecentFileEntry[]> {
  return invoke<RecentFileEntry[]>("list_recent_files", options ? { request: options } : {});
}

/** Adds or updates an entry in the persisted recent files list. */
export async function addRecentFile(request: AddRecentFileRequest): Promise<RecentFileEntry[]> {
  return invoke<RecentFileEntry[]>("add_recent_file", { request });
}

/** Removes matching entries from the persisted recent files list. */
export async function removeRecentFile(
  request: RemoveRecentFileRequest,
): Promise<RecentFileEntry[]> {
  return invoke<RecentFileEntry[]>("remove_recent_file", { request });
}

/** Pins or unpins a matching entry in the persisted recent files list. */
export async function togglePinRecentFile(
  request: PinRecentFileRequest,
): Promise<RecentFileEntry[]> {
  return invoke<RecentFileEntry[]>("toggle_pin_recent_file", { request });
}

/** Clears persisted recent entries (optionally preserving pinned entries). */
export async function clearRecentFiles(
  options?: ClearRecentFilesRequest,
): Promise<RecentFileEntry[]> {
  return invoke<RecentFileEntry[]>("clear_recent_files", options ? { request: options } : {});
}

/** Removes recent entries whose paths no longer exist on disk. */
export async function pruneMissingRecentFiles(
  options?: PruneRecentFilesRequest,
): Promise<PruneRecentFilesResponse> {
  return invoke<PruneRecentFilesResponse>(
    "prune_missing_recent_files",
    options ? { request: options } : {},
  );
}

/** Subscribes to live `bulkhash:settings-changed` updates emitted by the Rust backend. */
export async function onSettingsChanged(
  handler: (settings: AppSettings) => void,
): Promise<UnlistenFn> {
  return listen<AppSettings>(SETTINGS_CHANGED_EVENT, (event) => {
    handler(event.payload);
  });
}
