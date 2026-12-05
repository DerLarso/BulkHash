import type { CompressionPreset, HashAlgorithm } from "./common";
import type { LoadedDiffSummary } from "./diff";
import type { ActiveScanSummary } from "./scan";
import type { LoadedSnapshotSummary } from "./snapshot";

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
  elevated_scan_supported: boolean;
  custom_titlebar_supported: boolean;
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
  custom_titlebar_active: boolean;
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
  memory_usage_bytes?: number | null;
  cpu_usage_percent?: number | null;
  read_bytes_per_second?: number | null;
}
