import type {
  ActiveScanSummary,
  AppStatus,
  LoadedDiffSummary,
  LoadedSnapshotSummary,
  ScanProgressEvent,
} from "../types/app";
import type { ToastInput, ToastItem } from "../types/ui";

const DEFAULT_TOAST_DURATION_MS = 4_500;
const MAX_VISIBLE_TOASTS = 5;

let nextToastSeq = 1;

/**
 * Reactive workspace store managing live scan progress, loaded backend sessions
 * (snapshots & diffs), active selections, and transient UI toast notifications.
 */
export class WorkspaceStore {
  scanProgress = $state<Record<number, ScanProgressEvent>>({});
  activeScans = $state<ActiveScanSummary[]>([]);
  loadedSnapshots = $state<LoadedSnapshotSummary[]>([]);
  loadedDiffs = $state<LoadedDiffSummary[]>([]);
  selectedSnapshotId = $state<number | null>(null);
  selectedDiffId = $state<number | null>(null);
  toasts = $state<ToastItem[]>([]);

  #toastTimers = new Map<string, ReturnType<typeof setTimeout>>();

  readonly hasActiveScans = $derived(
    this.activeScans.length > 0 ||
      Object.values(this.scanProgress).some(
        (event) =>
          event.phase !== "completed" &&
          event.phase !== "cancelled" &&
          event.phase !== "failed",
      ),
  );

  readonly selectedSnapshot = $derived(
    this.selectedSnapshotId === null
      ? null
      : (this.loadedSnapshots.find((item) => item.snapshot_id === this.selectedSnapshotId) ??
          null),
  );

  readonly selectedDiff = $derived(
    this.selectedDiffId === null
      ? null
      : (this.loadedDiffs.find((item) => item.diff_id === this.selectedDiffId) ?? null),
  );

  /** Synchronizes session summaries from a fresh `get_app_status` response. */
  syncFromAppStatus(status: AppStatus): void {
    this.activeScans = status.active_scans;
    this.loadedSnapshots = status.loaded_snapshots;
    this.loadedDiffs = status.loaded_diffs;

    if (
      this.selectedSnapshotId !== null &&
      !status.loaded_snapshots.some((item) => item.snapshot_id === this.selectedSnapshotId)
    ) {
      this.selectedSnapshotId = status.loaded_snapshots[0]?.snapshot_id ?? null;
    }

    if (
      this.selectedDiffId !== null &&
      !status.loaded_diffs.some((item) => item.diff_id === this.selectedDiffId)
    ) {
      this.selectedDiffId = status.loaded_diffs[0]?.diff_id ?? null;
    }
  }

  /** Applies an incoming `bulkhash:scan-progress` event while guarding sequence monotonicity. */
  applyScanProgress(event: ScanProgressEvent): void {
    const existing = this.scanProgress[event.job_id];
    if (existing && event.seq < existing.seq) {
      return;
    }
    this.scanProgress = {
      ...this.scanProgress,
      [event.job_id]: event,
    };
  }

  /** Removes a completed/cancelled/failed scan progress record from the workspace map. */
  clearScanProgress(jobId: number): void {
    if (!(jobId in this.scanProgress)) {
      return;
    }
    const next = { ...this.scanProgress };
    delete next[jobId];
    this.scanProgress = next;
  }

  selectSnapshot(snapshotId: number | null): void {
    this.selectedSnapshotId = snapshotId;
  }

  selectDiff(diffId: number | null): void {
    this.selectedDiffId = diffId;
  }

  /** Pushes a transient UI toast notification and returns its unique identifier. */
  notify(input: ToastInput): string {
    const id = `toast-${nextToastSeq++}`;
    const durationMs = Math.max(0, input.durationMs ?? DEFAULT_TOAST_DURATION_MS);
    const toast: ToastItem = {
      id,
      tone: input.tone ?? "info",
      title: input.title,
      message: input.message,
      durationMs,
      createdAt: Date.now(),
    };

    const nextToasts = [...this.toasts, toast];
    while (nextToasts.length > MAX_VISIBLE_TOASTS) {
      const evicted = nextToasts.shift();
      if (evicted) {
        this.#clearToastTimer(evicted.id);
      }
    }
    this.toasts = nextToasts;

    if (durationMs > 0) {
      const timer = setTimeout(() => {
        this.dismissToast(id);
      }, durationMs);
      this.#toastTimers.set(id, timer);
    }

    return id;
  }

  dismissToast(id: string): void {
    this.#clearToastTimer(id);
    if (this.toasts.some((item) => item.id === id)) {
      this.toasts = this.toasts.filter((item) => item.id !== id);
    }
  }

  clearToasts(): void {
    for (const timer of this.#toastTimers.values()) {
      clearTimeout(timer);
    }
    this.#toastTimers.clear();
    this.toasts = [];
  }

  destroy(): void {
    this.clearToasts();
  }

  #clearToastTimer(id: string): void {
    const timer = this.#toastTimers.get(id);
    if (timer !== undefined) {
      clearTimeout(timer);
      this.#toastTimers.delete(id);
    }
  }
}
