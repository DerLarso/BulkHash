import type { CompressionPreset, HashAlgorithm } from "../api/settings";
import type { ScanJobKind } from "../api/notifications";

/** Structured error object serialized by Rust's `BulkHashError`. */
export interface BulkHashIpcError {
  kind: string;
  message: string;
}

/** Static application identity metadata returned by `get_app_info`. */
export interface AppIdentity {
  name: string;
  version: string;
  identifier: string;
  description: string;
}

/** Host operating system, CPU parallelism, and graphics-runtime metadata. */
export interface PlatformInfo {
  os: string;
  arch: string;
  family: string;
  available_parallelism: number;
  default_rayon_threads: number;
  wayland_detected: boolean;
  webkit_dmabuf_disabled: boolean;
}

/** Descriptor for a supported hash algorithm exposed by Rust's `FormatCapabilities`. */
export interface AlgorithmDescriptor {
  id: HashAlgorithm;
  name: string;
  hex_len: number;
  digest_bytes: number;
  cryptographic: boolean;
  is_default: boolean;
}

/** Descriptor for a named `.hashed` ZIP compression preset. */
export interface CompressionPresetDescriptor {
  preset: CompressionPreset;
  name: string;
  level: number;
  is_default: boolean;
}

/** Snapshot format and hashing capabilities exposed by the Rust backend. */
export interface FormatCapabilities {
  file_extension: string;
  current_version: number;
  min_supported_version: number;
  supports_encryption: boolean;
  default_algorithm: HashAlgorithm;
  supported_algorithms: AlgorithmDescriptor[];
  default_compression_level: number;
  compression_presets: CompressionPresetDescriptor[];
}

/** OS-standard application directories resolved by Tauri. */
export interface AppDirectories {
  config_dir?: string | null;
  data_dir?: string | null;
  local_data_dir?: string | null;
  cache_dir?: string | null;
  log_dir?: string | null;
}

/** Complete bootstrap information payload returned by `get_app_info`. */
export interface AppInfo {
  identity: AppIdentity;
  platform: PlatformInfo;
  capabilities: FormatCapabilities;
  directories: AppDirectories;
  initialized: boolean;
}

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

/** Summary of an active scan job tracked by Rust's `AppState`. */
export interface ActiveScanSummary {
  job_id: number;
  kind: ScanJobKind;
  target_path: string;
  algorithm: HashAlgorithm;
  phase: ScanProgressPhase;
  state: ScanControlState;
  started_at_utc: string;
  current_file?: string | null;
  files_discovered: number;
  files_completed: number;
  files_failed: number;
  bytes_total: number;
  bytes_hashed: number;
}

/** Summary of a `.hashed` snapshot currently loaded in Rust's `AppState`. */
export interface LoadedSnapshotSummary {
  snapshot_id: number;
  source_path?: string | null;
  opened_at_utc: string;
  files_hashed: number;
  total_size?: number | null;
  algorithm?: HashAlgorithm | null;
  encrypted: boolean;
  compression_level?: number | null;
  version: number;
  was_migrated: boolean;
  tree_hash: string;
}

/** Aggregate folder status returned in `LoadedDiffSummary` (`core::diff::FolderStatus`). */
export type FolderStatus = "unchanged" | "modified" | "added" | "removed" | "error";

/** File status breakdown counters returned in `LoadedDiffSummary` (`core::diff::FileStatusCounts`). */
export interface FileStatusCounts {
  unchanged: number;
  modified: number;
  added: number;
  removed: number;
  error: number;
}

/** Directory status breakdown counters returned in `LoadedDiffSummary` (`core::diff::FolderStatusCounts`). */
export interface FolderStatusCounts {
  unchanged: number;
  modified: number;
  added: number;
  removed: number;
  error: number;
}

/** Summary of a diff session currently loaded in Rust's `AppState`. */
export interface LoadedDiffSummary {
  diff_id: number;
  created_at_utc: string;
  left_label?: string | null;
  right_label?: string | null;
  left_root_name: string;
  right_root_name: string;
  is_live_comparison: boolean;
  is_identical: boolean;
  truncated: boolean;
  root_status: FolderStatus;
  file_counts: FileStatusCounts;
  directory_counts: FolderStatusCounts;
  warning_count: number;
  critical_warning_count: number;
}

/** Live runtime status snapshot returned by `get_app_status`. */
export interface AppStatus {
  initialized: boolean;
  shutting_down: boolean;
  uptime_ms: number;
  active_scan_count: number;
  paused_scan_count: number;
  active_scans: ActiveScanSummary[];
  loaded_snapshot_count: number;
  loaded_snapshots: LoadedSnapshotSummary[];
  loaded_diff_count: number;
  loaded_diffs: LoadedDiffSummary[];
  pending_startup_paths_count: number;
}

/** Live progress event emitted on `bulkhash:scan-progress`. */
export interface ScanProgressEvent {
  job_id: number;
  seq: number;
  kind: ScanJobKind;
  target_path: string;
  algorithm: HashAlgorithm;
  phase: ScanProgressPhase;
  state: ScanControlState;
  timestamp_utc: string;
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
