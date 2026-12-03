/** Top-level workspace sections supported by the application architecture. */
export type AppSection = "dashboard" | "scanner" | "explorer" | "diff" | "monitor" | "settings";

/** Connection lifecycle between the Svelte frontend and the Tauri Rust backend. */
export type BackendConnectionState =
  | "idle"
  | "connecting"
  | "ready"
  | "browser_preview"
  | "error";

/** Resolved effective color theme applied to the document root. */
export type ResolvedTheme = "light" | "dark";

/** Semantic visual tone shared across UI primitives (badges, buttons, toasts). */
export type SemanticTone = "neutral" | "info" | "success" | "warning" | "danger";

/** Transient UI toast item managed by `WorkspaceStore`. */
export interface ToastItem {
  id: string;
  tone: SemanticTone;
  title: string;
  message?: string;
  durationMs: number;
  createdAt: number;
}

/** Input payload for creating a new toast notification. */
export interface ToastInput {
  tone?: SemanticTone;
  title: string;
  message?: string;
  /** Set to `0` for a persistent toast that requires manual dismissal. */
  durationMs?: number;
}
