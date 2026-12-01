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
    LiveComparer, LiveComparisonOptions, LiveComparisonResult, LiveDiffMut,
    compare_archive_with_folder, compare_archive_with_folder_with_options,
    compare_snapshot_with_folder, compare_snapshot_with_folder_with_options,
    precheck_archive_with_folder, precheck_snapshot_with_folder,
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

use crate::core::hash_manager::HashAlgorithm;
use std::borrow::Cow;

pub(crate) fn algorithm_for_empty_file_hash(hash: &str) -> Option<HashAlgorithm> {
    match hash.len() {
        16 => {
            if hash.eq_ignore_ascii_case("ef46db3751d8e999") {
                Some(HashAlgorithm::XxHash64)
            } else if hash.eq_ignore_ascii_case("2d06800538d394c2") {
                Some(HashAlgorithm::XxHash3)
            } else {
                None
            }
        }
        32 => {
            if hash.eq_ignore_ascii_case("d41d8cd98f00b204e9800998ecf8427e") {
                Some(HashAlgorithm::Md5)
            } else if hash.eq_ignore_ascii_case("99aa06d3014798d86001c324468d497f") {
                Some(HashAlgorithm::XxHash128)
            } else {
                None
            }
        }
        64 => {
            if hash.eq_ignore_ascii_case(
                "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
            ) {
                Some(HashAlgorithm::Blake3)
            } else if hash.eq_ignore_ascii_case(
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ) {
                Some(HashAlgorithm::Sha256)
            } else {
                None
            }
        }
        128 => {
            if hash.eq_ignore_ascii_case(
                "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e",
            ) {
                Some(HashAlgorithm::Sha512)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(crate) fn is_known_empty_file_hash(hash: &str) -> bool {
    algorithm_for_empty_file_hash(hash).is_some()
}

pub(crate) fn normalize_rel_path(path: &str, split_backslash: bool) -> Cow<'_, str> {
    let needs_normalization = path.starts_with('/')
        || path.ends_with('/')
        || path.contains("//")
        || (split_backslash && path.contains('\\'))
        || path == "."
        || path.starts_with("./")
        || path.ends_with("/.")
        || path.contains("/./");

    if !needs_normalization {
        return Cow::Borrowed(path);
    }

    let mut out = String::with_capacity(path.len());
    for segment in path
        .split(|c| c == '/' || (split_backslash && c == '\\'))
        .filter(|segment| !segment.is_empty() && *segment != ".")
    {
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(segment);
    }
    Cow::Owned(out)
}

pub(crate) fn for_each_ancestor_folder<'a>(folder_rel_path: &'a str, mut visit: impl FnMut(&'a str)) {
    let mut current = folder_rel_path.trim_matches('/');
    if current.is_empty() {
        visit("");
        return;
    }

    loop {
        visit(current);
        let Some((parent, _)) = current.rsplit_once('/') else {
            visit("");
            break;
        };
        let trimmed_parent = parent.trim_end_matches('/');
        if trimmed_parent.is_empty() {
            visit("");
            break;
        }
        current = trimmed_parent;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_empty_file_hashes_match_every_hash_algorithm() {
        for &algo in HashAlgorithm::ALL {
            let digest = algo.get_hash_from_bytes(b"");
            assert_eq!(
                algorithm_for_empty_file_hash(&digest),
                Some(algo),
                "lowercase empty digest mismatch for {algo}"
            );
            assert_eq!(
                algorithm_for_empty_file_hash(&digest.to_ascii_uppercase()),
                Some(algo),
                "uppercase empty digest mismatch for {algo}"
            );
            assert!(is_known_empty_file_hash(&digest));
        }

        assert_eq!(algorithm_for_empty_file_hash(""), None);
        assert_eq!(algorithm_for_empty_file_hash("deadbeef"), None);
    }

    #[test]
    fn ancestor_folder_iteration_handles_canonical_and_malformed_slashes_without_duplicates() {
        let collect = |path: &str| {
            let mut visited = Vec::new();
            for_each_ancestor_folder(path, |ancestor| visited.push(ancestor.to_string()));
            visited
        };

        assert_eq!(collect(""), vec![""]);
        assert_eq!(collect("/"), vec![""]);
        assert_eq!(collect("///"), vec![""]);
        assert_eq!(collect("a"), vec!["a", ""]);
        assert_eq!(collect("/a"), vec!["a", ""]);
        assert_eq!(collect("/a/"), vec!["a", ""]);
        assert_eq!(collect("a/b/c"), vec!["a/b/c", "a/b", "a", ""]);
        assert_eq!(collect("/a/b/c/"), vec!["a/b/c", "a/b", "a", ""]);
        assert_eq!(collect("a//b"), vec!["a//b", "a", ""]);
    }

    #[test]
    fn normalize_rel_path_avoids_allocation_on_canonical_paths_and_preserves_literal_backslash() {
        let borrowed = normalize_rel_path("photos/2026/a.jpg", false);
        assert!(matches!(borrowed, Cow::Borrowed("photos/2026/a.jpg")));

        let unix_backslash = normalize_rel_path(r"dir/file\name.txt", false);
        assert!(matches!(
            unix_backslash,
            Cow::Borrowed(r"dir/file\name.txt")
        ));

        let win_sep = normalize_rel_path(r"dir\sub\.\file.txt", true);
        assert_eq!(win_sep.as_ref(), "dir/sub/file.txt");

        assert_eq!(normalize_rel_path("./a//b/./", false).as_ref(), "a/b");
        assert_eq!(normalize_rel_path(".", false).as_ref(), "");
    }
}
