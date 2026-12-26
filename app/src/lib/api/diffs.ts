import type {
  CompareLiveFolderRequest,
  CompareLiveFolderResponse,
  CompareSnapshotsRequest,
  CompareSnapshotsResponse,
  DiffDirectoryRequest,
  DiffDirectoryView,
  DiffFileDetailRequest,
  DiffFileDetailResponse,
  DiffFolderStorageRequest,
  DiffStatistics,
  DiffStatisticsRequest,
  FolderStorageStats,
  LoadedDiffSummary,
  PrecheckDiffRequest,
  PrecheckLiveCompareRequest,
  PrecheckReport,
  QueryDiffFilesRequest,
  QueryDiffFilesResponse,
  ReclassifyDiffRequest,
  ReclassifyDiffResponse,
  SaveLiveDiffSnapshotRequest,
  SaveLiveDiffSnapshotResponse,
} from "../types/diff";
import { formatIpcError, invokeIpc } from "./client";

/** Formats a diff IPC or runtime error into a clean user-facing message. */
export function formatDiffError(err: unknown): string {
  return formatIpcError(err);
}

/** Runs a fast, passwordless compatibility precheck between two snapshots. */
export async function precheckDiff(request: PrecheckDiffRequest): Promise<PrecheckReport> {
  return invokeIpc<PrecheckReport>("precheck_diff", { request });
}

/** Compares two snapshots (loaded handles and/or `.hashed` files on disk) and stores the diff session. */
export async function compareSnapshots(
  request: CompareSnapshotsRequest,
): Promise<CompareSnapshotsResponse> {
  return invokeIpc<CompareSnapshotsResponse>("compare_snapshots", { request });
}

/** Runs a fast, passwordless compatibility precheck between a baseline snapshot and a live folder. */
export async function precheckLiveCompare(
  request: PrecheckLiveCompareRequest,
): Promise<PrecheckReport> {
  return invokeIpc<PrecheckReport>("precheck_live_compare", { request });
}

/** Scans a live folder on disk and compares it against a baseline snapshot. */
export async function compareLiveFolder(
  request: CompareLiveFolderRequest,
): Promise<CompareLiveFolderResponse> {
  return invokeIpc<CompareLiveFolderResponse>("compare_live_folder", { request });
}

/** Saves the in-memory live snapshot captured during a live folder comparison to disk. */
export async function saveLiveDiffSnapshot(
  request: SaveLiveDiffSnapshotRequest,
): Promise<SaveLiveDiffSnapshotResponse> {
  return invokeIpc<SaveLiveDiffSnapshotResponse>("save_live_diff_snapshot", { request });
}

/** Lists summaries of all diff sessions currently held in backend memory. */
export async function listLoadedDiffs(): Promise<LoadedDiffSummary[]> {
  return invokeIpc<LoadedDiffSummary[]>("list_loaded_diffs");
}

/** Returns the summary for a specific loaded diff session. */
export async function getDiffSummary(diffId: number): Promise<LoadedDiffSummary> {
  return invokeIpc<LoadedDiffSummary>("get_diff_summary", { diff_id: diffId });
}

/** Returns a single-level aligned directory view for a loaded diff session. */
export async function getDiffDirectory(
  request: DiffDirectoryRequest,
): Promise<DiffDirectoryView> {
  return invokeIpc<DiffDirectoryView>("get_diff_directory", { request });
}

/** Returns rich comparison metadata for a single file inside a loaded diff session. */
export async function getDiffFileDetail(
  request: DiffFileDetailRequest,
): Promise<DiffFileDetailResponse> {
  return invokeIpc<DiffFileDetailResponse>("get_diff_file_detail", { request });
}

/** Queries/searches files across a loaded diff session with pagination. */
export async function queryDiffFiles(
  request: QueryDiffFilesRequest,
): Promise<QueryDiffFilesResponse> {
  return invokeIpc<QueryDiffFilesResponse>("query_diff_files", { request });
}

/** Returns aggregated change counts and byte-level storage deltas for a diff or subtree. */
export async function getDiffStatistics(
  request: DiffStatisticsRequest,
): Promise<DiffStatistics> {
  return invokeIpc<DiffStatistics>("get_diff_statistics", { request });
}

/** Returns per-folder storage change statistics for a loaded diff session. */
export async function getDiffFolderStorageStats(
  request: DiffFolderStorageRequest,
): Promise<FolderStorageStats[]> {
  return invokeIpc<FolderStorageStats[]>("get_diff_folder_storage_stats", { request });
}

/** Reclassifies file/folder statuses in an existing diff session using a new status policy. */
export async function reclassifyDiff(
  request: ReclassifyDiffRequest,
): Promise<ReclassifyDiffResponse> {
  return invokeIpc<ReclassifyDiffResponse>("reclassify_diff", { request });
}

/** Removes a loaded diff session from backend memory. */
export async function closeDiff(diffId: number): Promise<void> {
  return invokeIpc<void>("close_diff", { diff_id: diffId });
}

/** Clears all loaded diff sessions from backend memory and returns the count removed. */
export async function clearDiffs(): Promise<number> {
  return invokeIpc<number>("clear_diffs");
}
