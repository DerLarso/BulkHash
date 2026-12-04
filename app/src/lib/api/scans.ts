import type {
  ActiveScanSummary,
  HashSingleFileRequest,
  HashSingleFileResponse,
  ScanControlState,
  ScanDirectoryRequest,
  ScanDirectoryResponse,
} from "../types/scan";
import { formatIpcError, invokeIpc } from "./client";

/** Formats a scan IPC or runtime error into a clean user-facing message. */
export function formatScanError(err: unknown): string {
  return formatIpcError(err);
}

/**
 * Scans a directory (or single file) on disk, optionally saves a `.hashed` snapshot archive,
 * and optionally registers the resulting snapshot in backend session memory.
 */
export async function scanDirectory(
  request: ScanDirectoryRequest,
): Promise<ScanDirectoryResponse> {
  return invokeIpc<ScanDirectoryResponse>("scan_directory", { request });
}

/**
 * Computes the hash of a single regular file on disk and optionally verifies it against a
 * caller-supplied expected hex digest.
 */
export async function hashSingleFile(
  request: HashSingleFileRequest,
): Promise<HashSingleFileResponse> {
  return invokeIpc<HashSingleFileResponse>("hash_single_file", { request });
}

/** Lists deterministic summaries of all currently active scan and verification jobs. */
export async function listActiveScans(): Promise<ActiveScanSummary[]> {
  return invokeIpc<ActiveScanSummary[]>("list_active_scans");
}

/** Pauses an active scan job by `jobId` and returns its resulting control state. */
export async function pauseScan(jobId: number): Promise<ScanControlState> {
  return invokeIpc<ScanControlState>("pause_scan", { job_id: jobId });
}

/** Resumes a paused scan job by `jobId` and returns its resulting control state. */
export async function resumeScan(jobId: number): Promise<ScanControlState> {
  return invokeIpc<ScanControlState>("resume_scan", { job_id: jobId });
}

/** Toggles pause/resume on an active scan job by `jobId` and returns its resulting control state. */
export async function togglePauseScan(jobId: number): Promise<ScanControlState> {
  return invokeIpc<ScanControlState>("toggle_pause_scan", { job_id: jobId });
}

/** Requests cancellation of an active scan job by `jobId` and returns its resulting control state. */
export async function cancelScan(jobId: number): Promise<ScanControlState> {
  return invokeIpc<ScanControlState>("cancel_scan", { job_id: jobId });
}

/** Requests cancellation on all currently active scan jobs and returns the number signalled. */
export async function cancelAllScans(): Promise<number> {
  return invokeIpc<number>("cancel_all_scans");
}
