import {
  isTerminalScanPhase,
  type ActiveScanSummary,
  type AppStatus,
  type DiffDirectoryView,
  type FileStatus,
  type LoadedDiffSummary,
  type LoadedSnapshotSummary,
  type ScanProgressEvent,
  type SnapshotDirectoryView,
  type ToastInput,
  type ToastItem,
} from "../types";
import { normalizePathKey } from "../utils/paths";

/** Persisted interactive file tree state for a loaded snapshot across tab switches. */
export interface ExplorerTreeSnapshotState {
  dirCache: Record<string, SnapshotDirectoryView>;
  expandedPaths: string[];
  selectedKey: string | null;
  onlyErrors: boolean;
  scrollTop: number;
}

/** Persisted interactive color-coded diff tree state for a loaded diff across tab switches. */
export interface DiffTreeSessionState {
  dirCache: Record<string, DiffDirectoryView>;
  expandedPaths: string[];
  selectedKey: string | null;
  statusFilter: FileStatus[];
  searchQuery: string;
  scrollTop: number;
}

/** Callback registered by the root UI host to open a `.hashed` snapshot (with file picker / password modal). */
export type SnapshotOpenHandler = (path?: string) => Promise<boolean>;

/** Directory or regular file staged via Drag & Drop or picker for the Scanner view. */
export interface StagedScanTarget {
  path: string;
  kind: "directory" | "file";
  addedAt: number;
}

/** Right-hand comparison target mode in the Visual Diff selection bar. */
export type DiffTargetMode = "snapshot" | "live";

/** Selected snapshot source for either side of the Visual Diff selection bar. */
export type DiffSnapshotSelection =
  | {
      kind: "loaded";
      snapshotId: number;
      sourcePath?: string | null;
      label: string;
    }
  | {
      kind: "file";
      path: string;
      label: string;
    };

/** Persisted Visual Diff selection state (Before Update vs. After Update / Live folder). */
export interface DiffSelectionState {
  left: DiffSnapshotSelection | null;
  rightMode: DiffTargetMode;
  rightSnapshot: DiffSnapshotSelection | null;
  rightLivePath: string | null;
}

const DEFAULT_TOAST_DURATION_MS = 4_500;
const MAX_VISIBLE_TOASTS = 5;

let nextToastSeq = 1;

function activeScansEqual(a: ActiveScanSummary[], b: ActiveScanSummary[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const x = a[i];
    const y = b[i];
    if (
      x.job_id !== y.job_id ||
      x.state !== y.state ||
      x.phase !== y.phase ||
      x.files_discovered !== y.files_discovered ||
      x.files_completed !== y.files_completed ||
      x.files_failed !== y.files_failed ||
      x.bytes_total !== y.bytes_total ||
      x.bytes_hashed !== y.bytes_hashed ||
      x.current_file !== y.current_file
    ) {
      return false;
    }
  }
  return true;
}

function loadedSnapshotsEqual(a: LoadedSnapshotSummary[], b: LoadedSnapshotSummary[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const x = a[i];
    const y = b[i];
    if (
      x.snapshot_id !== y.snapshot_id ||
      x.source_path !== y.source_path ||
      x.opened_at_utc !== y.opened_at_utc ||
      x.files_hashed !== y.files_hashed ||
      x.total_size !== y.total_size ||
      x.algorithm !== y.algorithm ||
      x.encrypted !== y.encrypted ||
      x.compression_level !== y.compression_level ||
      x.version !== y.version ||
      x.was_migrated !== y.was_migrated
    ) {
      return false;
    }
  }
  return true;
}

function loadedDiffsEqual(a: LoadedDiffSummary[], b: LoadedDiffSummary[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    const x = a[i];
    const y = b[i];
    if (
      x.diff_id !== y.diff_id ||
      x.created_at_utc !== y.created_at_utc ||
      x.left_label !== y.left_label ||
      x.right_label !== y.right_label ||
      x.is_identical !== y.is_identical ||
      x.truncated !== y.truncated ||
      x.root_status !== y.root_status ||
      x.warning_count !== y.warning_count ||
      x.critical_warning_count !== y.critical_warning_count ||
      x.file_counts.added !== y.file_counts.added ||
      x.file_counts.removed !== y.file_counts.removed ||
      x.file_counts.modified !== y.file_counts.modified ||
      x.file_counts.unchanged !== y.file_counts.unchanged ||
      x.file_counts.error !== y.file_counts.error
    ) {
      return false;
    }
  }
  return true;
}

/**
 * Reactive workspace store managing live scan progress, loaded backend sessions
 * (snapshots & diffs), active selections, and transient UI toast notifications.
 */
export class WorkspaceStore {
  scanProgress = $state.raw<Record<number, ScanProgressEvent>>({});
  activeScans = $state.raw<ActiveScanSummary[]>([]);
  loadedSnapshots = $state.raw<LoadedSnapshotSummary[]>([]);
  loadedDiffs = $state.raw<LoadedDiffSummary[]>([]);
  selectedSnapshotId = $state<number | null>(null);
  selectedDiffId = $state<number | null>(null);
  explorerViewingSnapshotId = $state<number | null>(null);
  diffViewingId = $state<number | null>(null);
  explorerTreeStates = $state.raw<Record<number, ExplorerTreeSnapshotState>>({});
  diffTreeStates = $state.raw<Record<number, DiffTreeSessionState>>({});
  diffSelection = $state<DiffSelectionState>({
    left: null,
    rightMode: "snapshot",
    rightSnapshot: null,
    rightLivePath: null,
  });
  stagedScanTarget = $state<StagedScanTarget | null>(null);
  openingSnapshotPath = $state<string | null>(null);
  toasts = $state<ToastItem[]>([]);

  #toastTimers = new Map<string, ReturnType<typeof setTimeout>>();
  #snapshotOpenHandler: SnapshotOpenHandler | null = null;

  readonly hasActiveScans = $derived(
    this.activeScans.length > 0 ||
      Object.values(this.scanProgress).some((event) => !isTerminalScanPhase(event.phase)),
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
    if (!activeScansEqual(this.activeScans, status.active_scans)) {
      this.activeScans = status.active_scans;
    }

    if (!loadedSnapshotsEqual(this.loadedSnapshots, status.loaded_snapshots)) {
      this.loadedSnapshots = status.loaded_snapshots;
    }

    if (!loadedDiffsEqual(this.loadedDiffs, status.loaded_diffs)) {
      this.loadedDiffs = status.loaded_diffs;
    }

    if (
      this.selectedSnapshotId !== null &&
      !status.loaded_snapshots.some((item) => item.snapshot_id === this.selectedSnapshotId)
    ) {
      this.selectedSnapshotId = status.loaded_snapshots[0]?.snapshot_id ?? null;
    }

    const activeSnapshotIds = new Set(status.loaded_snapshots.map((item) => item.snapshot_id));
    if (
      this.explorerViewingSnapshotId !== null &&
      !activeSnapshotIds.has(this.explorerViewingSnapshotId)
    ) {
      this.explorerViewingSnapshotId = null;
    }
    const cachedTreeIds = Object.keys(this.explorerTreeStates).map(Number);
    if (cachedTreeIds.some((id) => !activeSnapshotIds.has(id))) {
      const nextStates: Record<number, ExplorerTreeSnapshotState> = {};
      for (const id of cachedTreeIds) {
        if (activeSnapshotIds.has(id)) {
          nextStates[id] = this.explorerTreeStates[id];
        }
      }
      this.explorerTreeStates = nextStates;
    }

    if (
      this.selectedDiffId !== null &&
      !status.loaded_diffs.some((item) => item.diff_id === this.selectedDiffId)
    ) {
      this.selectedDiffId = status.loaded_diffs[0]?.diff_id ?? null;
    }

    const activeDiffIds = new Set(status.loaded_diffs.map((item) => item.diff_id));
    if (this.diffViewingId !== null && !activeDiffIds.has(this.diffViewingId)) {
      this.diffViewingId = null;
    }
    const cachedDiffTreeIds = Object.keys(this.diffTreeStates).map(Number);
    if (cachedDiffTreeIds.some((id) => !activeDiffIds.has(id))) {
      const nextDiffStates: Record<number, DiffTreeSessionState> = {};
      for (const id of cachedDiffTreeIds) {
        if (activeDiffIds.has(id)) {
          nextDiffStates[id] = this.diffTreeStates[id];
        }
      }
      this.diffTreeStates = nextDiffStates;
    }

    this.#syncDiffSelectionSnapshots(status.loaded_snapshots);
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

  /** Opens or closes the Explorer file-tree view for a specific loaded snapshot. */
  setExplorerViewingSnapshot(snapshotId: number | null): void {
    this.explorerViewingSnapshotId = snapshotId;
    if (snapshotId !== null) {
      this.selectedSnapshotId = snapshotId;
    }
  }

  /** Updates persisted interactive file-tree state for a loaded snapshot. */
  updateExplorerTreeState(
    snapshotId: number,
    patch: Partial<ExplorerTreeSnapshotState>,
  ): void {
    const existing = this.explorerTreeStates[snapshotId] ?? {
      dirCache: {},
      expandedPaths: [],
      selectedKey: null,
      onlyErrors: false,
      scrollTop: 0,
    };
    this.explorerTreeStates = {
      ...this.explorerTreeStates,
      [snapshotId]: {
        ...existing,
        ...patch,
      },
    };
  }

  /** Removes persisted file-tree state for a snapshot (e.g. when unloaded). */
  clearExplorerTreeState(snapshotId: number): void {
    if (this.explorerViewingSnapshotId === snapshotId) {
      this.explorerViewingSnapshotId = null;
    }
    if (!(snapshotId in this.explorerTreeStates)) {
      return;
    }
    const next = { ...this.explorerTreeStates };
    delete next[snapshotId];
    this.explorerTreeStates = next;
  }

  selectDiff(diffId: number | null): void {
    this.selectedDiffId = diffId;
  }

  /** Opens or closes the Diff file-tree modal for a specific loaded diff session. */
  setDiffViewing(diffId: number | null): void {
    this.diffViewingId = diffId;
    if (diffId !== null) {
      this.selectedDiffId = diffId;
    }
  }

  /** Updates persisted interactive diff-tree state for a loaded diff session. */
  updateDiffTreeState(diffId: number, patch: Partial<DiffTreeSessionState>): void {
    const existing = this.diffTreeStates[diffId] ?? {
      dirCache: {},
      expandedPaths: [],
      selectedKey: null,
      statusFilter: [],
      searchQuery: "",
      scrollTop: 0,
    };
    this.diffTreeStates = {
      ...this.diffTreeStates,
      [diffId]: {
        ...existing,
        ...patch,
      },
    };
  }

  /** Removes persisted diff-tree state when a diff session is closed. */
  clearDiffTreeState(diffId: number): void {
    if (this.diffViewingId === diffId) {
      this.diffViewingId = null;
    }
    if (!(diffId in this.diffTreeStates)) {
      return;
    }
    const next = { ...this.diffTreeStates };
    delete next[diffId];
    this.diffTreeStates = next;
  }

  /** Sets the Left ("Before Update") snapshot selection in the Diff view. */
  setDiffLeft(selection: DiffSnapshotSelection | null): void {
    this.diffSelection = {
      ...this.diffSelection,
      left: selection,
    };
  }

  /** Sets the Right ("After Update") snapshot selection and switches target mode to snapshot. */
  setDiffRightSnapshot(selection: DiffSnapshotSelection | null): void {
    this.diffSelection = {
      ...this.diffSelection,
      rightMode: selection ? "snapshot" : this.diffSelection.rightMode,
      rightSnapshot: selection,
    };
  }

  /** Sets the Right live folder target path and switches target mode to live when non-empty. */
  setDiffRightLivePath(path: string | null): void {
    const trimmed = path?.trim() || null;
    this.diffSelection = {
      ...this.diffSelection,
      rightMode: trimmed ? "live" : this.diffSelection.rightMode,
      rightLivePath: trimmed,
    };
  }

  /** Switches the Right comparison target mode between `.hashed` snapshot and live directory. */
  setDiffRightMode(mode: DiffTargetMode): void {
    if (this.diffSelection.rightMode === mode) {
      return;
    }
    this.diffSelection = {
      ...this.diffSelection,
      rightMode: mode,
    };
  }

  /** Swaps Left and Right snapshot selections (only applies in snapshot-to-snapshot mode). */
  swapDiffSnapshots(): void {
    if (this.diffSelection.rightMode !== "snapshot") {
      return;
    }
    this.diffSelection = {
      ...this.diffSelection,
      left: this.diffSelection.rightSnapshot,
      rightSnapshot: this.diffSelection.left,
    };
  }

  /** Clears both sides of the Visual Diff selection bar. */
  clearDiffSelection(): void {
    this.diffSelection = {
      ...this.diffSelection,
      left: null,
      rightSnapshot: null,
      rightLivePath: null,
    };
  }

  /** Stages a folder or single file to be configured and scanned in the Scanner view. */
  setStagedScanTarget(path: string, kind: "directory" | "file"): void {
    const trimmed = path.trim();
    if (!trimmed) {
      return;
    }
    this.stagedScanTarget = {
      path: trimmed,
      kind,
      addedAt: Date.now(),
    };
  }

  /** Clears the currently staged Scanner target path. */
  clearStagedScanTarget(): void {
    this.stagedScanTarget = null;
  }

  /** Finds a currently loaded snapshot session matching the given filesystem path, if any. */
  findLoadedSnapshotByPath(path: string): LoadedSnapshotSummary | null {
    const key = normalizePathKey(path);
    if (!key) {
      return null;
    }
    return (
      this.loadedSnapshots.find(
        (item) => item.source_path && normalizePathKey(item.source_path) === key,
      ) ?? null
    );
  }

  /** Registers the root snapshot-opening flow handler (invoked by `openSnapshot`). */
  registerSnapshotOpener(handler: SnapshotOpenHandler): () => void {
    this.#snapshotOpenHandler = handler;
    return () => {
      if (this.#snapshotOpenHandler === handler) {
        this.#snapshotOpenHandler = null;
      }
    };
  }

  /**
   * Opens a `.hashed` snapshot either by explicit path or via the native OS snapshot picker,
   * prompting for a password if encrypted and navigating to Explorer on success.
   */
  async openSnapshot(path?: string): Promise<boolean> {
    if (!this.#snapshotOpenHandler) {
      return false;
    }
    return this.#snapshotOpenHandler(path);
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

  #syncDiffSelectionSnapshots(loadedSnapshots: LoadedSnapshotSummary[]): void {
    const byId = new Map<number, LoadedSnapshotSummary>();
    const byPath = new Map<string, LoadedSnapshotSummary>();
    for (const snap of loadedSnapshots) {
      byId.set(snap.snapshot_id, snap);
      if (snap.source_path) {
        const key = normalizePathKey(snap.source_path);
        if (key) {
          byPath.set(key, snap);
        }
      }
    }

    const reconcile = (
      current: DiffSnapshotSelection | null,
    ): { next: DiffSnapshotSelection | null; changed: boolean } => {
      if (!current) {
        return { next: null, changed: false };
      }
      if (current.kind === "loaded") {
        const live = byId.get(current.snapshotId);
        if (live) {
          if (live.source_path !== current.sourcePath) {
            return {
              next: { ...current, sourcePath: live.source_path ?? null },
              changed: true,
            };
          }
          return { next: current, changed: false };
        }
        if (current.sourcePath) {
          return {
            next: { kind: "file", path: current.sourcePath, label: current.label },
            changed: true,
          };
        }
        return { next: null, changed: true };
      }

      const key = normalizePathKey(current.path);
      const matched = key ? byPath.get(key) : undefined;
      if (matched) {
        return {
          next: {
            kind: "loaded",
            snapshotId: matched.snapshot_id,
            sourcePath: matched.source_path ?? current.path,
            label: current.label,
          },
          changed: true,
        };
      }
      return { next: current, changed: false };
    };

    const leftRes = reconcile(this.diffSelection.left);
    const rightRes = reconcile(this.diffSelection.rightSnapshot);
    if (leftRes.changed || rightRes.changed) {
      this.diffSelection = {
        ...this.diffSelection,
        left: leftRes.next,
        rightSnapshot: rightRes.next,
      };
    }
  }

  #clearToastTimer(id: string): void {
    const timer = this.#toastTimers.get(id);
    if (timer !== undefined) {
      clearTimeout(timer);
      this.#toastTimers.delete(id);
    }
  }
}
