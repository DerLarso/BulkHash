import type {
  LoadSnapshotRequest,
  LoadSnapshotResponse,
  LoadedSnapshotSummary,
  SaveSnapshotRequest,
  SaveSnapshotResponse,
  SearchSnapshotFilesRequest,
  SearchSnapshotFilesResponse,
  SnapshotDetailsResponse,
  SnapshotDirectoryRequest,
  SnapshotDirectoryView,
  SnapshotFileRequest,
  SnapshotFileRow,
  SnapshotInspectionResponse,
} from "../types/snapshot";
import { formatIpcError, invokeIpc } from "./client";

/** Formats a snapshot IPC or runtime error into a clean user-facing message. */
export function formatSnapshotError(err: unknown): string {
  return formatIpcError(err);
}

/** Probes a `.hashed` snapshot archive on disk without decrypting or loading its full tree. */
export async function inspectSnapshot(path: string): Promise<SnapshotInspectionResponse> {
  return invokeIpc<SnapshotInspectionResponse>("inspect_snapshot", { path });
}

/** Loads, verifies, and (if older format) migrates a `.hashed` snapshot archive into backend memory. */
export async function loadSnapshot(request: LoadSnapshotRequest): Promise<LoadSnapshotResponse> {
  return invokeIpc<LoadSnapshotResponse>("load_snapshot", { request });
}

/** Lists summaries of all snapshots currently held in backend memory. */
export async function listLoadedSnapshots(): Promise<LoadedSnapshotSummary[]> {
  return invokeIpc<LoadedSnapshotSummary[]>("list_loaded_snapshots");
}

/** Returns metadata, counts, and migration details for a loaded snapshot session. */
export async function getSnapshotDetails(snapshotId: number): Promise<SnapshotDetailsResponse> {
  return invokeIpc<SnapshotDetailsResponse>("get_snapshot_details", { snapshot_id: snapshotId });
}

/** Returns a single-level directory view (direct files and subdirectory summaries) for a loaded snapshot. */
export async function getSnapshotDirectory(
  request: SnapshotDirectoryRequest,
): Promise<SnapshotDirectoryView> {
  return invokeIpc<SnapshotDirectoryView>("get_snapshot_directory", { request });
}

/** Looks up a single file entry by relative path inside a loaded snapshot. */
export async function getSnapshotFile(request: SnapshotFileRequest): Promise<SnapshotFileRow> {
  return invokeIpc<SnapshotFileRow>("get_snapshot_file", { request });
}

/** Searches files inside a loaded snapshot with optional query, extension, and error filters. */
export async function searchSnapshotFiles(
  request: SearchSnapshotFilesRequest,
): Promise<SearchSnapshotFilesResponse> {
  return invokeIpc<SearchSnapshotFilesResponse>("search_snapshot_files", { request });
}

/** Saves an in-memory loaded snapshot archive to disk as a `.hashed` file. */
export async function saveSnapshot(request: SaveSnapshotRequest): Promise<SaveSnapshotResponse> {
  return invokeIpc<SaveSnapshotResponse>("save_snapshot", { request });
}

/** Closes and removes a loaded snapshot session from backend memory. */
export async function closeSnapshot(snapshotId: number): Promise<void> {
  return invokeIpc<void>("close_snapshot", { snapshot_id: snapshotId });
}
