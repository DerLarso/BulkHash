import type { UnlistenFn } from "@tauri-apps/api/event";
import type { AppInfo, AppStatus } from "../types/app";
import type { ScanProgressEvent } from "../types/scan";
import { invokeIpc, listenIpc } from "./client";

/** Tauri event emitted for live scan, single-file, live-compare, and integrity progress updates. */
export const SCAN_PROGRESS_EVENT = "bulkhash:scan-progress" as const;

/** Lightweight IPC connectivity check (`"pong"`). */
export async function pingBackend(): Promise<string> {
  return invokeIpc<string>("ping");
}

/** Fetches static app identity, host platform info, format capabilities, and OS directories. */
export async function getAppInfo(): Promise<AppInfo> {
  return invokeIpc<AppInfo>("get_app_info");
}

/** Fetches a live runtime status snapshot (active scans, loaded snapshots/diffs, uptime). */
export async function getAppStatus(): Promise<AppStatus> {
  return invokeIpc<AppStatus>("get_app_status");
}

/** Drains raw startup paths queued from OS launch arguments. */
export async function takeStartupPaths(): Promise<string[]> {
  return invokeIpc<string[]>("take_startup_paths");
}

/** Subscribes to live `bulkhash:scan-progress` updates from the Rust backend. */
export async function onScanProgress(
  handler: (event: ScanProgressEvent) => void,
): Promise<UnlistenFn> {
  return listenIpc<ScanProgressEvent>(SCAN_PROGRESS_EVENT, handler);
}
