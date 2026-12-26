import type {
  HashAlgorithm,
  HiddenFileFilter,
  IgnoreConfigRequest,
  IsoDateTimeUtc,
  RustDuration,
} from "./common";
import type { FileEntry, MetaData, SnapshotInput } from "./snapshot";

// ---------------------------------------------------------------------------
// File & Folder Statuses, Policies & Filters
// ---------------------------------------------------------------------------

/** How filenames and directory names are matched across left/right trees (`NameMatchingMode`). */
export type NameMatchingMode = "exact" | "case_insensitive";

/** Indicates which side(s) of a tree comparison contain an entry (`EntryPresence`). */
export type EntryPresence = "only_left" | "only_right" | "both";

/** Structural comparison outcome for a single file position (`FileComparisonOutcome`). */
export type FileComparisonOutcome =
  | "only_left"
  | "only_right"
  | "identical"
  | "metadata_changed"
  | "content_changed"
  | "error";

/** High-level semantic file status (`core::diff::FileStatus`). */
export type FileStatus = "unchanged" | "modified" | "added" | "removed" | "error";

/** File counts grouped by `FileStatus` (`core::diff::FileStatusCounts`). */
export interface FileStatusCounts {
  unchanged: number;
  modified: number;
  added: number;
  removed: number;
  error: number;
}

/**
 * Set filter selecting which `FileStatus` categories to include (`core::diff::FileStatusFilter`).
 * Serialized to/from JSON as an array of `FileStatus` strings.
 */
export type FileStatusFilter = FileStatus[];

/** Policy controlling edge-case file status classification (`core::diff::FileStatusPolicy`). */
export interface FileStatusPolicy {
  treat_metadata_only_as_modified?: boolean;
  classify_single_side_errors_as_error?: boolean;
}

/** Detailed explanation accompanying a `FileStatus` classification (`FileStatusDetail`). */
export type FileStatusDetail =
  | {
      kind: "unchanged";
      name_case_differs?: boolean;
      metadata_differs?: boolean;
    }
  | {
      kind: "modified";
      content_changed: boolean;
      size_changed?: boolean | null;
      modified_changed?: boolean | null;
    }
  | {
      kind: "added";
      type_conflict?: boolean;
      has_error?: boolean;
    }
  | {
      kind: "removed";
      type_conflict?: boolean;
      has_error?: boolean;
    }
  | {
      kind: "error";
      presence: EntryPresence;
      left_error?: string | null;
      right_error?: string | null;
    };

/** Combined `FileStatus` and `FileStatusDetail` (`core::diff::FileStatusInfo`). */
export interface FileStatusInfo {
  status: FileStatus;
  detail: FileStatusDetail;
}

/** Propagated semantic directory status (`core::diff::FolderStatus`). */
export type FolderStatus = "unchanged" | "modified" | "added" | "removed" | "error";

/** Directory counts grouped by `FolderStatus` (`core::diff::FolderStatusCounts`). */
export interface FolderStatusCounts {
  unchanged: number;
  modified: number;
  added: number;
  removed: number;
  error: number;
}

/** Precomputed bottom-up status summary for a directory subtree (`FolderStatusSummary`). */
export interface FolderStatusSummary {
  files: FileStatusCounts;
  directories: FolderStatusCounts;
}

/**
 * Set filter selecting which `FolderStatus` categories to include (`FolderStatusFilter`).
 * Serialized to/from JSON as an array of `FolderStatus` strings.
 */
export type FolderStatusFilter = FolderStatus[];

/** Configuration controlling how two trees/snapshots are compared (`ComparisonOptions`). */
export interface ComparisonOptions {
  name_matching?: NameMatchingMode;
  collect_warnings?: boolean;
  compare_metadata?: boolean;
  max_depth?: number | null;
  status_policy?: FileStatusPolicy;
}

// ---------------------------------------------------------------------------
// Aligned Diff Tree & Provenance
// ---------------------------------------------------------------------------

/** Single compared file position inside a `DiffDirectoryNode` (`DiffFileEntry`). */
export interface DiffFileEntry {
  name: string;
  left_name?: string | null;
  relative_path: string;
  presence: EntryPresence;
  outcome: FileComparisonOutcome;
  status: FileStatus;
  left?: FileEntry | null;
  right?: FileEntry | null;
  name_case_differs?: boolean;
  type_conflict?: boolean;
}

/** Aligned directory node in a `TreeDiff` (`core::diff::DiffDirectoryNode`). */
export interface DiffDirectoryNode {
  name: string;
  left_name?: string | null;
  relative_path: string;
  depth: number;
  presence: EntryPresence;
  status: FolderStatus;
  status_summary: FolderStatusSummary;
  name_case_differs?: boolean;
  type_conflict?: boolean;
  files: Record<string, DiffFileEntry>;
  sub_directories: Record<string, DiffDirectoryNode>;
}

/** Summary metadata about one side (left/baseline or right/target) of a `TreeDiff`. */
export interface TreeSideInfo {
  root_name: string;
  os?: string | null;
  algorithm?: HashAlgorithm | null;
  date_utc?: IsoDateTimeUtc | null;
  format_version?: number | null;
  migrated_from?: number | null;
  total_files: number;
  total_directories: number;
  error_files: number;
}

/** Complete aligned comparison result (`core::diff::TreeDiff`). */
export interface TreeDiff {
  root: DiffDirectoryNode;
  options: ComparisonOptions;
  left_info: TreeSideInfo;
  right_info: TreeSideInfo;
  warnings?: ComparisonWarning[];
  truncated?: boolean;
}

/** Summary of a diff session currently loaded in Rust's `AppState` (`LoadedDiffSummary`). */
export interface LoadedDiffSummary {
  diff_id: number;
  created_at_utc: IsoDateTimeUtc;
  left_label?: string | null;
  right_label?: string | null;
  left_root_name: string;
  right_root_name: string;
  is_live_comparison: boolean;
  has_live_snapshot?: boolean;
  is_identical: boolean;
  truncated: boolean;
  root_status: FolderStatus;
  file_counts: FileStatusCounts;
  directory_counts: FolderStatusCounts;
  warning_count: number;
  critical_warning_count: number;
}

/** Request payload for `save_live_diff_snapshot`. */
export interface SaveLiveDiffSnapshotRequest {
  diff_id: number;
  folder_path?: string | null;
  destination_path?: string | null;
  compression_level?: number | null;
}

/** Response payload returned by `save_live_diff_snapshot`. */
export interface SaveLiveDiffSnapshotResponse {
  diff_id: number;
  saved_path: string;
  compression_level: number;
  archive_file_size?: number | null;
}

// ---------------------------------------------------------------------------
// Warnings & Pre-Comparison Checks
// ---------------------------------------------------------------------------

/** Severity level of a comparison warning (`core::diff::WarningSeverity`). */
export type WarningSeverity = "info" | "warning" | "critical";

/** Stable machine-readable warning category (`core::diff::WarningCode`). */
export type WarningCode =
  | "different_hash_algorithm"
  | "inconsistent_hash_lengths"
  | "different_operating_system"
  | "unknown_hash_algorithm"
  | "different_ignore_lists"
  | "different_hidden_file_filter"
  | "reversed_chronological_order"
  | "case_collision"
  | "case_only_path_difference"
  | "file_directory_type_conflict"
  | "scan_errors_present"
  | "no_common_entries"
  | "case_only_name_matched"
  | "os_metadata_files_in_diff"
  | "different_root_name"
  | "missing_extended_metadata"
  | "migrated_snapshot"
  | "identical_snapshot"
  | "empty_tree";

/** Structured payload associated with a `ComparisonWarning` (`core::diff::WarningDetails`). */
export type WarningDetails =
  | {
      type: "different_operating_system";
      left_os: string;
      right_os: string;
      inferred_from_paths: boolean;
    }
  | {
      type: "different_hash_algorithm";
      left_algorithm: HashAlgorithm;
      right_algorithm: HashAlgorithm;
    }
  | {
      type: "unknown_hash_algorithm";
      left_algorithm?: HashAlgorithm | null;
      right_algorithm?: HashAlgorithm | null;
    }
  | {
      type: "inconsistent_hash_lengths";
      left_lengths: number[];
      right_lengths: number[];
    }
  | {
      type: "different_ignore_lists";
      left_pattern_count: number;
      right_pattern_count: number;
      left_case_insensitive: boolean;
      right_case_insensitive: boolean;
    }
  | {
      type: "different_hidden_file_filter";
      left_filter: HiddenFileFilter;
      right_filter: HiddenFileFilter;
    }
  | {
      type: "reversed_chronological_order";
      left_date_utc: IsoDateTimeUtc;
      right_date_utc: IsoDateTimeUtc;
    }
  | {
      type: "identical_snapshot";
      hash: string;
      date_utc: IsoDateTimeUtc;
    }
  | {
      type: "different_root_name";
      left_root: string;
      right_root: string;
      left_basename: string;
      right_basename: string;
    }
  | {
      type: "no_common_entries";
      left_file_count: number;
      right_file_count: number;
      left_directory_count: number;
      right_directory_count: number;
    }
  | {
      type: "case_only_path_difference";
      count: number;
      sample_pairs?: [string, string][];
    }
  | {
      type: "case_only_name_matched";
      count: number;
      sample_pairs?: [string, string][];
    }
  | {
      type: "case_collision";
      count: number;
      sample_paths?: string[];
    }
  | {
      type: "file_directory_type_conflict";
      count: number;
      sample_paths?: string[];
    }
  | {
      type: "scan_errors_present";
      left_error_count: number;
      right_error_count: number;
    }
  | {
      type: "missing_extended_metadata";
      left_missing_size: number;
      right_missing_size: number;
      left_missing_modified: number;
      right_missing_modified: number;
    }
  | {
      type: "migrated_snapshot";
      left_migrated_from?: number | null;
      right_migrated_from?: number | null;
    }
  | {
      type: "os_metadata_files_in_diff";
      count: number;
      sample_paths?: string[];
    }
  | {
      type: "empty_tree";
      left_empty: boolean;
      right_empty: boolean;
    };

/** Compatibility, integrity, or sanity warning emitted during comparison (`ComparisonWarning`). */
export interface ComparisonWarning {
  severity: WarningSeverity;
  code: WarningCode;
  message: string;
  details: WarningDetails;
}

/** Lightweight summary of one side inspected during precheck (`PrecheckSideInfo`). */
export interface PrecheckSideInfo {
  root_name?: string | null;
  os?: string | null;
  algorithm?: HashAlgorithm | null;
  date_utc?: IsoDateTimeUtc | null;
  files_hashed?: number | null;
  format_version?: number | null;
  migrated_from?: number | null;
  encrypted: boolean;
}

/** Consolidated pre-comparison compatibility report (`core::diff::PrecheckReport`). */
export interface PrecheckReport {
  warnings?: ComparisonWarning[];
  highest_severity?: WarningSeverity | null;
  critical_count: number;
  warning_count: number;
  info_count: number;
  left: PrecheckSideInfo;
  right: PrecheckSideInfo;
}

// ---------------------------------------------------------------------------
// Diff & Storage Statistics
// ---------------------------------------------------------------------------

/** Byte-level storage totals and disk-space deltas (`core::diff::StorageStatistics`). */
export interface StorageStatistics {
  left_total_bytes: number;
  right_total_bytes: number;
  net_delta_bytes: number;
  added_bytes: number;
  removed_bytes: number;
  modified_before_bytes: number;
  modified_after_bytes: number;
  modified_net_delta_bytes: number;
  modified_growth_bytes: number;
  modified_shrink_bytes: number;
  unchanged_bytes: number;
  left_unknown_size_files: number;
  right_unknown_size_files: number;
}

/** Comprehensive change counts and storage-space deltas (`core::diff::DiffStatistics`). */
export interface DiffStatistics {
  files: FileStatusCounts;
  directories: FolderStatusCounts;
  total_file_changes: number;
  total_affected_directories: number;
  content_modified_files: number;
  metadata_only_modified_files: number;
  type_conflict_files: number;
  case_mismatch_files: number;
  storage: StorageStatistics;
  truncated?: boolean;
}

/** Per-directory change counts and storage deltas (`core::diff::FolderStorageStats`). */
export interface FolderStorageStats {
  name: string;
  relative_path: string;
  depth: number;
  status: FolderStatus;
  direct_files: FileStatusCounts;
  recursive_files: FileStatusCounts;
  direct_storage: StorageStatistics;
  recursive_storage: StorageStatistics;
}

// ---------------------------------------------------------------------------
// Diff & Live Comparison IPC Request / Response DTOs
// ---------------------------------------------------------------------------

/** Request payload for `precheck_diff`. */
export interface PrecheckDiffRequest {
  left: SnapshotInput;
  right: SnapshotInput;
}

/** Request payload for `compare_snapshots`. */
export interface CompareSnapshotsRequest {
  left: SnapshotInput;
  right: SnapshotInput;
  options?: ComparisonOptions;
  store_in_session?: boolean;
  include_tree?: boolean;
}

/** Response payload returned by `compare_snapshots` and embedded in live-comparison responses. */
export interface CompareSnapshotsResponse {
  diff_id?: number | null;
  summary?: LoadedDiffSummary | null;
  options: ComparisonOptions;
  left_info: TreeSideInfo;
  right_info: TreeSideInfo;
  statistics: DiffStatistics;
  warnings?: ComparisonWarning[];
  truncated: boolean;
  is_identical: boolean;
  root?: DiffDirectoryNode | null;
}

/** IPC options for live folder comparisons (`LiveComparisonRequestOptions`). */
export interface LiveComparisonRequestOptions {
  algorithm_override?: HashAlgorithm | null;
  fallback_algorithm?: HashAlgorithm | null;
  inherit_ignore_list?: boolean;
  ignore_override?: IgnoreConfigRequest | null;
  inherit_hidden_filter?: boolean;
  hidden_filter_override?: HiddenFileFilter | null;
  thread_count?: number | null;
  comparison?: ComparisonOptions;
}

/** Live-scan execution metadata embedded in live comparison and integrity responses (`LiveScanInfo`). */
export interface LiveScanInfo {
  target_path: string;
  live_meta: MetaData;
  effective_algorithm: HashAlgorithm;
  inherited_algorithm: boolean;
  inherited_ignore_list: boolean;
  inherited_hidden_filter: boolean;
  live_ignored_count: number;
  live_hidden_skipped_count: number;
  live_paused_time: RustDuration;
}

/** Core live comparison result (`core::diff::LiveComparisonResult`). */
export interface LiveComparisonResult {
  diff: TreeDiff;
  statistics: DiffStatistics;
  target_path: string;
  live_meta: MetaData;
  effective_algorithm: HashAlgorithm;
  inherited_algorithm: boolean;
  inherited_ignore_list: boolean;
  inherited_hidden_filter: boolean;
  live_ignored_count: number;
  live_hidden_skipped_count: number;
  live_paused_time: RustDuration;
}

/** Request payload for `precheck_live_compare`. */
export interface PrecheckLiveCompareRequest {
  baseline: SnapshotInput;
  target_path: string;
  options?: LiveComparisonRequestOptions;
}

/** Request payload for `compare_live_folder`. */
export interface CompareLiveFolderRequest {
  baseline: SnapshotInput;
  target_path: string;
  options?: LiveComparisonRequestOptions;
  store_in_session?: boolean;
  include_tree?: boolean;
}

/** Response payload returned by `compare_live_folder`. */
export interface CompareLiveFolderResponse {
  job_id: number;
  live_scan: LiveScanInfo;
  comparison: CompareSnapshotsResponse;
}

/** Request payload for `get_diff_directory`. */
export interface DiffDirectoryRequest {
  diff_id: number;
  relative_path?: string;
  file_status_filter?: FileStatusFilter | null;
  folder_status_filter?: FolderStatusFilter | null;
  changes_only?: boolean;
  offset?: number;
  limit?: number | null;
}

/** Lightweight subdirectory summary row inside `DiffDirectoryView`. */
export interface DiffSubdirectoryRow {
  name: string;
  left_name?: string | null;
  relative_path: string;
  depth: number;
  presence: EntryPresence;
  status: FolderStatus;
  status_summary: FolderStatusSummary;
  direct_file_count: number;
  direct_subdir_count: number;
  name_case_differs: boolean;
  type_conflict: boolean;
}

/** Single-level directory view returned by `get_diff_directory`. */
export interface DiffDirectoryView {
  diff_id: number;
  name: string;
  left_name?: string | null;
  relative_path: string;
  depth: number;
  presence: EntryPresence;
  status: FolderStatus;
  status_summary: FolderStatusSummary;
  name_case_differs: boolean;
  type_conflict: boolean;
  files: DiffFileEntry[];
  sub_directories: DiffSubdirectoryRow[];
  total_files?: number;
  total_sub_directories?: number;
  has_more_files?: boolean;
  has_more_sub_directories?: boolean;
}

/** Request payload for `get_diff_file_detail`. */
export interface DiffFileDetailRequest {
  diff_id: number;
  relative_path: string;
}

/** Rich file detail payload returned by `get_diff_file_detail`. */
export interface DiffFileDetailResponse {
  diff_id: number;
  entry: DiffFileEntry;
  status_detail: FileStatusDetail;
  size_delta?: number | null;
  modified_changed?: boolean | null;
  hashes_equal?: boolean | null;
}

/** Request payload for `query_diff_files`. */
export interface QueryDiffFilesRequest {
  diff_id: number;
  status_filter?: FileStatusFilter | null;
  changes_only?: boolean;
  query?: string | null;
  extension?: string | null;
  offset?: number;
  limit?: number | null;
}

/** Paginated response returned by `query_diff_files`. */
export interface QueryDiffFilesResponse {
  diff_id: number;
  total_matched: number;
  offset: number;
  limit?: number | null;
  has_more: boolean;
  items: DiffFileEntry[];
}

/** Request payload for `get_diff_statistics`. */
export interface DiffStatisticsRequest {
  diff_id: number;
  relative_path?: string | null;
}

/** Query mode for `get_diff_folder_storage_stats` (`FolderStorageQueryMode`). */
export type FolderStorageQueryMode =
  | { mode: "all"; offset?: number; limit?: number | null }
  | { mode: "children"; parent_relative_path?: string; offset?: number; limit?: number | null }
  | { mode: "top_changes"; limit: number };

/** Request payload for `get_diff_folder_storage_stats` (flattened `FolderStorageQueryMode`). */
export type DiffFolderStorageRequest = { diff_id: number } & FolderStorageQueryMode;

/** Request payload for `reclassify_diff`. */
export interface ReclassifyDiffRequest {
  diff_id: number;
  policy: FileStatusPolicy;
}

/** Response payload returned by `reclassify_diff`. */
export interface ReclassifyDiffResponse {
  diff_id: number;
  summary: LoadedDiffSummary;
  options: ComparisonOptions;
  statistics: DiffStatistics;
}
