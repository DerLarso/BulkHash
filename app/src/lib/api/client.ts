import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { BulkHashIpcError } from "../types/common";

/** Canonical file extension (without leading dot) for BulkHash snapshot archives. */
export const SNAPSHOT_FILE_EXTENSION = "hashed" as const;

export type { BulkHashIpcError };

/** Returns `true` when running inside the Tauri desktop WebView runtime. */
export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && typeof window.__TAURI_INTERNALS__ === "object";
}

/** Type guard for structured `BulkHashError` IPC rejections serialized by Rust. */
export function isBulkHashIpcError(err: unknown): err is BulkHashIpcError {
  return (
    typeof err === "object" &&
    err !== null &&
    "kind" in err &&
    "message" in err &&
    typeof (err as { kind?: unknown }).kind === "string" &&
    typeof (err as { message?: unknown }).message === "string"
  );
}

/** Formats any IPC or runtime error into a clean user-facing message. */
export function formatIpcError(err: unknown): string {
  if (isBulkHashIpcError(err)) {
    return err.message;
  }
  if (err instanceof Error) {
    return err.message;
  }
  return String(err);
}

/** Invokes a typed Tauri backend command. */
export async function invokeIpc<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  return invoke<T>(command, args);
}

/**
 * Subscribes to a typed Tauri event.
 *
 * Returns a safe no-op unlisten function when executed outside Tauri (e.g. `vite dev` in a browser).
 */
export async function listenIpc<T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<T>(eventName, (event) => {
    handler(event.payload);
  });
}
