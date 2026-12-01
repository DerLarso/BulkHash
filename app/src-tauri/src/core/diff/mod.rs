pub mod duplicates;
pub mod file_status;
pub mod folder_status;
pub mod integrity;
pub mod live_compare;
pub mod statistics;
pub mod tree_diff;
pub mod warnings;

pub use duplicates::{
    DiffDuplicateScope, DuplicateFinder, DuplicateGroup, DuplicateOccurrence, DuplicateOptions,
    DuplicateReport, DuplicateSortOrder, DuplicateSource, DuplicateSummary,
    FolderDuplicateSummary, find_duplicates_in_archive, find_duplicates_in_archive_with_password,
    find_duplicates_in_diff, find_duplicates_in_diff_with_options, find_duplicates_in_snapshot,
    find_duplicates_in_snapshot_with_options, find_duplicates_in_tree,
    find_duplicates_in_tree_with_options,
};
pub use file_status::{
    FileStatus, FileStatusCounts, FileStatusDetail, FileStatusFilter, FileStatusInfo,
    FileStatusPolicy, ParseFileStatusError, classify_file_entry, classify_file_entry_detailed,
    classify_pair,
};
pub use folder_status::{
    FolderStatus, FolderStatusCounts, FolderStatusFilter, FolderStatusSummary,
    ParseFolderStatusError, derive_folder_status, propagate_folder_statuses,
};
pub use integrity::{
    BitrotConfidence, FolderIntegritySummary, IntegrityCheckOptions, IntegrityChecker,
    IntegrityFinding, IntegrityFindingKind, IntegrityReport, IntegrityStatus, IntegritySummary,
    LiveIntegrityReport, check_archive_integrity_live, check_archives_integrity,
    check_diff_integrity, check_diff_integrity_with_options, check_snapshot_integrity_live,
};
pub use live_compare::{
    LiveComparer, LiveComparisonOptions, LiveComparisonResult, compare_archive_with_folder,
    compare_archive_with_folder_with_options, compare_snapshot_with_folder,
    compare_snapshot_with_folder_with_options, precheck_archive_with_folder,
    precheck_snapshot_with_folder,
};
pub use statistics::{
    DiffStatistics, FolderStorageStats, StorageStatistics, compute_diff_statistics,
    compute_folder_storage_stats, compute_storage_statistics, compute_subtree_statistics,
    compute_top_folder_storage_changes, format_bytes, format_signed_bytes,
};
pub use tree_diff::{
    ComparisonOptions, DiffDirIter, DiffDirectoryNode, DiffFileEntry, DiffFileIter, EntryPresence,
    FileComparisonOutcome, NameMatchingMode, TreeComparer, TreeDiff, TreeSideInfo,
    compare_snapshots, compare_snapshots_with_options, compare_trees, compare_trees_with_options,
    precheck_archive_files, precheck_metadata, precheck_snapshots, precheck_trees,
    precheck_trees_with_metadata,
};
pub use warnings::{
    ComparisonWarning, MAX_WARNING_SAMPLES, PrecheckReport, PrecheckSideInfo, WarningCode,
    WarningDetails, WarningSeverity, extract_path_basename, infer_os_from_path,
};
