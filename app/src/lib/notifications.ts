import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isBulkHashIpcError } from "./dialogs";

/** Tauri event emitted when the user clicks a delivered OS notification or one of its actions. */
export const NOTIFICATION_ACTION_EVENT = "bulkhash:notification-action" as const;

/** Default minimum active scan duration (5 s) before automatic background notifications fire. */
export const DEFAULT_NOTIFICATION_MIN_DURATION_MS = 5_000 as const;

/** Maximum configurable `min_duration_ms` threshold (1 hour). */
export const MAX_NOTIFICATION_MIN_DURATION_MS = 3_600_000 as const;

/** Supported locales for automatically generated OS desktop notifications. */
export type NotificationLocale = "en" | "de";

/** Cross-platform notification permission state mirrored from Rust. */
export type NotificationPermissionState =
  | "granted"
  | "denied"
  | "prompt"
  | "prompt_with_rationale"
  | "unknown";

/** Semantic notification category describing why a notification was sent. */
export type NotificationCategory =
  | "scan_completed"
  | "single_file_completed"
  | "live_compare_completed"
  | "integrity_check_completed"
  | "scan_failed"
  | "custom"
  | "test";

/** Result classification of an automatic or manual OS notification dispatch. */
export type NotificationDispatchOutcome =
  | "sent"
  | "suppressed_disabled"
  | "suppressed_window_focused"
  | "suppressed_below_min_duration"
  | "suppressed_shutting_down"
  | "suppressed_cancelled"
  | "suppressed_error_notifications_disabled"
  | "suppressed_permission_denied"
  | "failed";

/** Scan job kind matching `app::state::ScanJobKind`. */
export type ScanJobKind = "directory" | "single_file" | "live_compare" | "integrity_check";

/** Active runtime settings controlling automatic OS desktop notifications. */
export interface NotificationSettings {
  enabled: boolean;
  only_when_unfocused: boolean;
  min_duration_ms: number;
  notify_on_error: boolean;
  locale: NotificationLocale;
  sound?: string | null;
}

/** Partial update payload for `updateNotificationSettings`. */
export interface UpdateNotificationSettingsRequest {
  enabled?: boolean;
  only_when_unfocused?: boolean;
  min_duration_ms?: number;
  notify_on_error?: boolean;
  locale?: NotificationLocale;
  /** Pass `null` or `""` to clear the configured sound; omit to leave unchanged. */
  sound?: string | null;
}

/** Response returned by `getNotificationPermission` and `requestNotificationPermission`. */
export interface NotificationPermissionResponse {
  permission: NotificationPermissionState;
  granted: boolean;
  supported: boolean;
}

/** Request payload for `sendNotification`. */
export interface SendNotificationRequest {
  title: string;
  body: string;
  sound?: string;
  category?: NotificationCategory;
  /** Suppress delivery when the primary BulkHash window is already focused. */
  only_when_unfocused?: boolean;
  /** Suppress delivery when automatic notifications are disabled in settings. */
  respect_enabled_setting?: boolean;
}

/** Optional request payload for `sendTestNotification`. */
export interface SendTestNotificationRequest {
  locale?: NotificationLocale;
}

/** Response returned by `sendNotification` and `sendTestNotification`. */
export interface SendNotificationResponse {
  delivered: boolean;
  notification_id?: number;
  outcome: NotificationDispatchOutcome;
  permission: NotificationPermissionState;
}

/** Payload emitted on `bulkhash:notification-action` when the user clicks an OS notification. */
export interface NotificationActionEvent {
  action_id: string;
  notification_id?: number;
  category?: NotificationCategory;
  job_id?: number;
  job_kind?: ScanJobKind;
  snapshot_id?: number;
  diff_id?: number;
  target_path?: string;
}

/** Formats an IPC or runtime notification error into a clean user-facing message. */
export function formatNotificationError(err: unknown): string {
  if (isBulkHashIpcError(err)) {
    return err.message;
  }
  if (err instanceof Error) {
    return err.message;
  }
  return String(err);
}

/** Reads the current OS notification settings from the Rust backend. */
export async function getNotificationSettings(): Promise<NotificationSettings> {
  return invoke<NotificationSettings>("get_notification_settings");
}

/** Applies a partial patch to the OS notification settings and returns the normalized result. */
export async function updateNotificationSettings(
  patch: UpdateNotificationSettingsRequest,
): Promise<NotificationSettings> {
  const request: UpdateNotificationSettingsRequest = {};
  if (patch.enabled !== undefined) {
    request.enabled = patch.enabled;
  }
  if (patch.only_when_unfocused !== undefined) {
    request.only_when_unfocused = patch.only_when_unfocused;
  }
  if (patch.min_duration_ms !== undefined) {
    request.min_duration_ms = Math.max(0, Math.round(patch.min_duration_ms));
  }
  if (patch.notify_on_error !== undefined) {
    request.notify_on_error = patch.notify_on_error;
  }
  if (patch.locale !== undefined) {
    request.locale = patch.locale;
  }
  if ("sound" in patch && patch.sound !== undefined) {
    request.sound = patch.sound;
  }
  return invoke<NotificationSettings>("update_notification_settings", { request });
}

/** Checks the current OS notification permission state without prompting the user. */
export async function getNotificationPermission(): Promise<NotificationPermissionResponse> {
  return invoke<NotificationPermissionResponse>("get_notification_permission");
}

/** Requests OS notification permission from the operating system. */
export async function requestNotificationPermission(): Promise<NotificationPermissionResponse> {
  return invoke<NotificationPermissionResponse>("request_notification_permission");
}

/** Ensures OS notification permission is granted, requesting it only when needed. */
export async function ensureNotificationPermission(): Promise<NotificationPermissionResponse> {
  const current = await getNotificationPermission();
  if (current.granted) {
    return current;
  }
  return requestNotificationPermission();
}

/** Sends a validated OS desktop notification via the Rust backend. */
export async function sendNotification(
  options: SendNotificationRequest,
): Promise<SendNotificationResponse> {
  const request: SendNotificationRequest = {
    title: options.title.trim(),
    body: options.body.trim(),
  };
  if (options.sound !== undefined && options.sound.trim().length > 0) {
    request.sound = options.sound.trim();
  }
  if (options.category !== undefined) {
    request.category = options.category;
  }
  if (options.only_when_unfocused !== undefined) {
    request.only_when_unfocused = options.only_when_unfocused;
  }
  if (options.respect_enabled_setting !== undefined) {
    request.respect_enabled_setting = options.respect_enabled_setting;
  }
  return invoke<SendNotificationResponse>("send_notification", { request });
}

/** Sends an immediate localized test OS notification to verify desktop delivery. */
export async function sendTestNotification(
  options?: SendTestNotificationRequest,
): Promise<SendNotificationResponse> {
  const request = options?.locale ? { locale: options.locale } : undefined;
  return invoke<SendNotificationResponse>(
    "send_test_notification",
    request ? { request } : {},
  );
}

/**
 * Subscribes to user interactions on delivered BulkHash OS notifications (e.g. clicking the toast
 * to focus the app and open the completed snapshot or diff).
 */
export async function onNotificationAction(
  handler: (event: NotificationActionEvent) => void,
): Promise<UnlistenFn> {
  return listen<NotificationActionEvent>(NOTIFICATION_ACTION_EVENT, (event) => {
    handler(event.payload);
  });
}
