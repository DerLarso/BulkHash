import type {
  CompressionLevelInput,
  EncryptionRequest,
  HashAlgorithm,
  HiddenFileFilter,
  IgnoreConfigRequest,
  IsoDateTimeUtc,
  RustDuration,
} from "./common";
import type { DirectoryNode, LoadedSnapshotSummary, MetaData, SingleFileHash } from "./snapshot";

/** Category of an active scan or verification job (`app::state::ScanJobKind`). */
export type ScanJobKind = "directory" | "single_file" | "live_compare" | "integrity_check";

/** Lifecycle phase of an active or finished scan job (`core::scan_control::ScanProgressPhase`). */
export type ScanProgressPhase =
  | "preparing"
  | "discovering"
  | "hashing"
  | "finalizing"
  | "completed"
  | "cancelled"
  | "failed";

/** Execution control state of an active scan job (`core::scan_control::ScanControlState`). */
export type ScanControlState = "Running" | "Paused" | "Cancelled";

/** Returns `true` when `phase` represents a terminal scan lifecycle outcome. */
export function isTerminalScanPhase(phase: ScanProgressPhase): boolean {
  return phase === "completed" || phase === "cancelled" || phase === "failed";
}

/** Summary of an active scan job tracked by Rust's `AppState`. */
export interface ActiveScanSummary {
  job_id: number;
  kind: ScanJobKind;
  target_path: string;
  algorithm: HashAlgorithm;
  phase: ScanProgressPhase;
  state: ScanControlState;
  started_at_utc: IsoDateTimeUtc;
  current_file?: string | null;
  files_discovered: number;
  files_completed: number;
  files_failed: number;
  bytes_total: number;
  bytes_hashed: number;
}

/** Live progress event emitted on `bulkhash:scan-progress` (`app::events::ScanProgressEvent`). */
export interface ScanProgressEvent {
  job_id: number;
  seq: number;
  kind: ScanJobKind;
  target_path: string;
  algorithm: HashAlgorithm;
  phase: ScanProgressPhase;
  state: ScanControlState;
  timestamp_utc: IsoDateTimeUtc;
  current_file?: string | null;
  files_discovered: number;
  files_completed: number;
  files_failed: number;
  bytes_total: number;
  bytes_hashed: number;
  percent: number;
  indeterminate: boolean;
  bytes_per_second: number;
  megabytes_per_second: number;
  elapsed_ms: number;
  paused_ms: number;
  eta_seconds?: number | null;
  error_kind?: string | null;
  error_message?: string | null;
}

/** Request payload for `scan_directory`. */
export interface ScanDirectoryRequest {
  path: string;
  algorithm?: HashAlgorithm | null;
  thread_count?: number | null;
  ignore?: IgnoreConfigRequest | null;
  hidden_filter?: HiddenFileFilter | null;
  store_in_session?: boolean;
  include_tree?: boolean;
  save_to_folder?: string | null;
  save_to_path?: string | null;
  compression_level?: CompressionLevelInput | null;
  encryption?: EncryptionRequest | null;
  elevated?: boolean;
}

/** Response payload returned by `scan_directory`. */
export interface ScanDirectoryResponse {
  job_id: number;
  snapshot_id?: number | null;
  summary?: LoadedSnapshotSummary | null;
  saved_path?: string | null;
  root_name: string;
  meta: MetaData;
  tree_hash: string;
  file_count: number;
  hashed_file_count: number;
  error_count: number;
  total_size: number;
  ignored_count: number;
  hidden_skipped_count: number;
  paused_time: RustDuration;
  tree?: DirectoryNode | null;
}

/** Request payload for `hash_single_file`. */
export interface HashSingleFileRequest {
  path: string;
  algorithm?: HashAlgorithm | null;
  expected_hash?: string | null;
}

/** Response payload returned by `hash_single_file`. */
export interface HashSingleFileResponse {
  job_id: number;
  file: SingleFileHash;
  verified?: boolean | null;
}
