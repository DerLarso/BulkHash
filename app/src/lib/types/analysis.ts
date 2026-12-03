import type { HashAlgorithm, IsoDateTimeUtc, RustDuration } from "./common";
import type {
  CompareSnapshotsResponse,
  ComparisonOptions,
  EntryPresence,
  FileStatus,
  LiveComparisonRequestOptions,
  LiveScanInfo,
} from "./diff";
import type { SnapshotInput } from "./snapshot";

// ---------------------------------------------------------------------------
// Duplicate Finder Models (`core::diff::duplicates`)
// ---------------------------------------------------------------------------

/** Which side(s) of a `TreeDiff` are scanned for duplicates (`DiffDuplicateScope`). */
export type DiffDuplicateScope = "left" | "right" | "unified";

/** Sorting strategy for `DuplicateReport.groups` (`DuplicateSortOrder`). */
export type DuplicateSortOrder =
  | "wasted_bytes_desc"
  | "copy_count_desc"
  | "file_size_desc"
  | "hash_asc";

/** Configuration controlling duplicate detection (`DuplicateOptions`). */
export interface DuplicateOptions {
  ignore_empty_files?: boolean;
  min_file_size?: number | null;
  min_copies?: number;
  sort_order?: DuplicateSortOrder;
  max_groups?: number | null;
}

/** Provenance identifying which tree, snapshot, or diff produced a `DuplicateReport`. */
export type DuplicateSource =
  | { kind: "tree"; root_name: string }
  | {
      kind: "snapshot";
      root_name: string;
      os?: string | null;
      algorithm?: HashAlgorithm | null;
    }
  | {
      kind: "diff";
      scope: DiffDuplicateScope;
      left_root_name: string;
      right_root_name: string;
    };

/** Single file occurrence inside a `DuplicateGroup` (`DuplicateOccurrence`). */
export interface DuplicateOccurrence {
  name: string;
  relative_path: string;
  parent_path: string;
  size?: number | null;
  modified_utc?: IsoDateTimeUtc | null;
  presence?: EntryPresence | null;
  status?: FileStatus | null;
}

/** Group of two or more files sharing an identical hash digest (`DuplicateGroup`). */
export interface DuplicateGroup {
  group_id: number;
  hash: string;
  copy_count: number;
  file_size?: number | null;
  total_bytes?: number | null;
  wasted_bytes?: number | null;
  size_mismatch?: boolean;
  files: DuplicateOccurrence[];
}

/** Summary totals across all discovered duplicate groups (`DuplicateSummary`). */
export interface DuplicateSummary {
  total_files_scanned: number;
  hashed_files_considered: number;
  errored_files_skipped: number;
  empty_files_skipped: number;
  below_min_size_skipped: number;
  duplicate_group_count: number;
  duplicate_file_count: number;
  redundant_file_count: number;
  total_duplicate_bytes: number;
  total_wasted_bytes: number;
  groups_with_unknown_size: number;
  groups_with_size_mismatch: number;
}

/** Per-folder duplicate overlay metrics (`FolderDuplicateSummary`). */
export interface FolderDuplicateSummary {
  direct_duplicate_files: number;
  recursive_duplicate_files: number;
  distinct_groups: number;
  recursive_duplicate_bytes: number;
}

/** Complete duplicate detection report (`DuplicateReport`). */
export interface DuplicateReport {
  source: DuplicateSource;
  options: DuplicateOptions;
  summary: DuplicateSummary;
  groups?: DuplicateGroup[];
  truncated?: boolean;
}

/** Target source for `find_duplicates` (`DuplicateTarget`). */
export type DuplicateTarget =
  | { kind: "snapshot"; snapshot_id: number }
  | { kind: "archive"; path: string; password?: string | null }
  | { kind: "diff"; diff_id: number; scope?: DiffDuplicateScope };

/** Request payload for `find_duplicates`. */
export interface FindDuplicatesRequest {
  target: DuplicateTarget;
  options?: DuplicateOptions;
  include_folder_summaries?: boolean;
}

/** Response payload returned by `find_duplicates`. */
export interface DuplicateReportResponse {
  report: DuplicateReport;
  folder_summaries?: Record<string, FolderDuplicateSummary> | null;
}

// ---------------------------------------------------------------------------
// Bitrot & Integrity Check Models (`core::diff::integrity`)
// ---------------------------------------------------------------------------

/** Overall verdict of an integrity verification pass (`IntegrityStatus`). */
export type IntegrityStatus = "healthy" | "issues_detected" | "unreliable";

/** Confidence level assigned to an `IntegrityFinding` (`BitrotConfidence`). */
export type BitrotConfidence = "medium" | "high";

/** Specific category of integrity issue detected for a file (`IntegrityFindingKind`). */
export type IntegrityFindingKind =
  | "silent_corruption"
  | "unchanged_timestamp_content_mismatch"
  | "timestamp_regressed_content_mismatch"
  | "read_error"
  | "size_hash_inconsistency";

/** Configuration controlling bitrot/integrity heuristics (`IntegrityCheckOptions`). */
export interface IntegrityCheckOptions {
  timestamp_tolerance?: RustDuration;
  ignore_subsec_timestamps?: boolean;
  flag_timestamp_regression?: boolean;
  include_read_errors?: boolean;
  max_findings?: number | null;
}

/** Detailed integrity finding for a single flagged file (`IntegrityFinding`). */
export interface IntegrityFinding {
  name: string;
  relative_path: string;
  parent_path: string;
  kind: IntegrityFindingKind;
  confidence: BitrotConfidence;
  reason: string;
  left_hash?: string | null;
  right_hash?: string | null;
  left_size?: number | null;
  right_size?: number | null;
  left_modified_utc?: IsoDateTimeUtc | null;
  right_modified_utc?: IsoDateTimeUtc | null;
  error_message?: string | null;
}

/** Summary counters produced by an integrity check (`IntegritySummary`). */
export interface IntegritySummary {
  total_common_files: number;
  verified_intact_files: number;
  expected_modified_files: number;
  silent_corruption_files: number;
  unchanged_timestamp_mismatch_files: number;
  timestamp_regressed_files: number;
  read_error_files: number;
  size_hash_inconsistency_files: number;
  total_findings: number;
  unverifiable_missing_timestamp_files: number;
  unverifiable_baseline_error_files: number;
  affected_bytes: number;
  removed_files: number;
  added_files: number;
}

/** Per-folder integrity overlay metrics (`FolderIntegritySummary`). */
export interface FolderIntegritySummary {
  direct_findings: number;
  recursive_findings: number;
  recursive_bitrot_suspects: number;
  recursive_read_errors: number;
  recursive_affected_bytes: number;
}

/** Complete bitrot & integrity verification report (`IntegrityReport`). */
export interface IntegrityReport {
  status: IntegrityStatus;
  algorithm_compatible: boolean;
  options: IntegrityCheckOptions;
  summary: IntegritySummary;
  findings?: IntegrityFinding[];
  reliability_notes?: string[];
  truncated?: boolean;
}

/** Target source for `check_integrity` (`IntegrityTarget`). */
export type IntegrityTarget =
  | { kind: "diff"; diff_id: number }
  | {
      kind: "snapshots";
      left: SnapshotInput;
      right: SnapshotInput;
      comparison_options?: ComparisonOptions;
    };

/** Request payload for `check_integrity`. */
export interface CheckIntegrityRequest {
  target: IntegrityTarget;
  options?: IntegrityCheckOptions;
  include_folder_summaries?: boolean;
}

/** Response payload returned by `check_integrity`. */
export interface IntegrityReportResponse {
  report: IntegrityReport;
  folder_summaries?: Record<string, FolderIntegritySummary> | null;
}

/** Request payload for `check_live_integrity`. */
export interface CheckLiveIntegrityRequest {
  baseline: SnapshotInput;
  target_path: string;
  live_options?: LiveComparisonRequestOptions;
  integrity_options?: IntegrityCheckOptions;
  store_diff_in_session?: boolean;
  include_tree?: boolean;
  include_folder_summaries?: boolean;
}

/** Response payload returned by `check_live_integrity`. */
export interface LiveIntegrityReportResponse {
  job_id: number;
  live_scan: LiveScanInfo;
  comparison: CompareSnapshotsResponse;
  integrity: IntegrityReport;
  folder_summaries?: Record<string, FolderIntegritySummary> | null;
}
