use crate::app::{
    commands::{
        contains_ignore_case,
        dto::{
            CheckIntegrityRequest, CheckLiveIntegrityRequest, CompareLiveFolderRequest,
            CompareLiveFolderResponse, CompareSnapshotsRequest, CompareSnapshotsResponse,
            DiffDirectoryRequest, DiffDirectoryView, DiffFileDetailRequest, DiffFileDetailResponse,
            DiffFolderStorageRequest, DiffStatisticsRequest, DiffSubdirectoryRow,
            DuplicateReportResponse, DuplicateTarget, FindDuplicatesRequest,
            FolderStorageQueryMode, IntegrityReportResponse, IntegrityTarget,
            LiveIntegrityReportResponse, LiveScanInfo, PrecheckDiffRequest,
            PrecheckLiveCompareRequest, QueryDiffFilesRequest, QueryDiffFilesResponse,
            ReclassifyDiffRequest, ReclassifyDiffResponse, SaveLiveDiffSnapshotRequest,
            SaveLiveDiffSnapshotResponse, SecretString, SnapshotInput,
        },
        SaveDestination, file_matches_extension, normalize_extension_filter,
        normalize_relative_path, normalize_search_query, parse_save_destination, run_blocking,
        validate_ignore_config, validate_non_empty_path, verify_save_destination_fs,
    },
    events::ScanProgressSession,
    notifications::{ScanCompletionNotice, notify_scan_outcome},
    settings::RecentFileEntry,
    state::{AppState, LoadedDiffSummary, ScanJobKind},
};
use crate::core::{
    diff::{
        DiffDirectoryNode, DiffStatistics, FileStatusFilter, FolderStatusFilter,
        FolderStorageStats, LiveComparisonResult, PrecheckReport, TreeComparer, TreeDiff,
        check_diff_integrity_with_options, compare_archive_with_folder_with_options,
        compare_snapshot_with_folder_with_options, find_duplicates_in_archive_with_password,
        find_duplicates_in_diff_with_options, find_duplicates_in_snapshot_with_options,
        precheck_archive_files, precheck_archive_with_folder, precheck_snapshot_with_folder,
        precheck_snapshots,
        warnings::{PrecheckContext, evaluate_precheck},
    },
    hash_manager::HashAlgorithm,
    io::{
        bulk_hash_error::BulkHashError,
        file_manager::{ArchiveMetadataInfo, FileManager, SaveOptions},
        migration::MigrationReport,
    },
    structs::bulk_hash_file_struct::BulkHashFileStruct,
};
use std::fs;
use std::sync::Arc;
use tauri::ipc::{InvokeResponseBody, Response};

use tauri::Manager;

enum ResolvedSnapshotSource {
    Loaded {
        snapshot: Arc<BulkHashFileStruct>,
        label: String,
    },
    File {
        path: String,
        password: Option<SecretString>,
    },
}

impl ResolvedSnapshotSource {
    fn from_input(
        state: &AppState,
        input: SnapshotInput,
        field_name: &str,
    ) -> Result<Self, BulkHashError> {
        match input {
            SnapshotInput::Loaded { snapshot_id } => {
                let (snapshot, summary, _) = state.get_snapshot_record(snapshot_id)?;
                let label = summary
                    .source_path
                    .unwrap_or_else(|| format!("snapshot:{snapshot_id}"));
                Ok(Self::Loaded { snapshot, label })
            }
            SnapshotInput::File { path, password } => {
                let _ = validate_non_empty_path(&path, field_name)?;
                Ok(Self::File { path, password })
            }
        }
    }

    /// Resolves a snapshot input for passwordless precheck commands, dropping and zeroizing any
    /// caller-supplied `SecretString` immediately before `.await`.
    fn from_input_passwordless(
        state: &AppState,
        input: SnapshotInput,
        field_name: &str,
    ) -> Result<Self, BulkHashError> {
        match input {
            SnapshotInput::Loaded { snapshot_id } => {
                let (snapshot, summary, _) = state.get_snapshot_record(snapshot_id)?;
                let label = summary
                    .source_path
                    .unwrap_or_else(|| format!("snapshot:{snapshot_id}"));
                Ok(Self::Loaded { snapshot, label })
            }
            SnapshotInput::File { path, password } => {
                drop(password);
                let _ = validate_non_empty_path(&path, field_name)?;
                Ok(Self::File {
                    path,
                    password: None,
                })
            }
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Loaded { label, .. } => label.clone(),
            Self::File { path, .. } => path.clone(),
        }
    }

    fn known_algorithm(&self) -> Option<HashAlgorithm> {
        match self {
            Self::Loaded { snapshot, .. } => snapshot.get_meta().get_algorithm(),
            Self::File { .. } => None,
        }
    }

    fn load(self) -> Result<Arc<BulkHashFileStruct>, BulkHashError> {
        match self {
            Self::Loaded { snapshot, .. } => Ok(snapshot),
            Self::File { path, password } => {
                let loaded = match password.as_ref() {
                    Some(secret) => FileManager::open_file_with_password(&path, secret.as_str())?,
                    None => FileManager::open_file(&path)?,
                };
                drop(password);
                Ok(Arc::new(loaded))
            }
        }
    }
}

struct DiffFinalizeOptions {
    left_label: Option<String>,
    right_label: Option<String>,
    is_live_comparison: bool,
    live_snapshot: Option<BulkHashFileStruct>,
    store_in_session: bool,
    include_tree: bool,
}

fn finalize_comparison_response(
    state: &AppState,
    diff: TreeDiff,
    statistics: DiffStatistics,
    inline_root: Option<DiffDirectoryNode>,
    opts: DiffFinalizeOptions,
) -> CompareSnapshotsResponse {
    if opts.store_in_session {
        let options = diff.options().clone();
        let left_info = diff.left_info().clone();
        let right_info = diff.right_info().clone();
        let warnings = diff.warnings().to_vec();
        let truncated = diff.is_truncated();
        let is_identical = diff.is_identical();
        let root = inline_root.or_else(|| opts.include_tree.then(|| diff.root().clone()));

        let (id, summary) = state.insert_diff_with_summary_and_live_snapshot(
            opts.left_label,
            opts.right_label,
            opts.is_live_comparison,
            diff,
            opts.live_snapshot,
        );

        CompareSnapshotsResponse {
            diff_id: Some(id),
            summary: Some(summary),
            options,
            left_info,
            right_info,
            statistics,
            warnings,
            truncated,
            is_identical,
            root,
        }
    } else {
        let is_identical = diff.is_identical();
        let TreeDiff {
            root,
            options,
            left_info,
            right_info,
            warnings,
            truncated,
        } = diff;

        CompareSnapshotsResponse {
            diff_id: None,
            summary: None,
            options,
            left_info,
            right_info,
            statistics,
            warnings,
            truncated,
            is_identical,
            root: opts.include_tree.then_some(root),
        }
    }
}

fn into_live_parts(
    live: LiveComparisonResult,
) -> (
    LiveScanInfo,
    TreeDiff,
    DiffStatistics,
    Option<BulkHashFileStruct>,
) {
    let live_snapshot = live
        .live_tree
        .map(|tree| BulkHashFileStruct::new(live.live_meta.clone(), tree, String::new()));
    let live_scan = LiveScanInfo {
        target_path: live.target_path,
        live_meta: live.live_meta,
        effective_algorithm: live.effective_algorithm,
        inherited_algorithm: live.inherited_algorithm,
        inherited_ignore_list: live.inherited_ignore_list,
        inherited_hidden_filter: live.inherited_hidden_filter,
        live_ignored_count: live.live_ignored_count,
        live_hidden_skipped_count: live.live_hidden_skipped_count,
        live_paused_time: live.live_paused_time,
    };
    (live_scan, live.diff, live.statistics, live_snapshot)
}

fn precheck_loaded_and_archive(
    loaded: &BulkHashFileStruct,
    probe: &ArchiveMetadataInfo,
    loaded_is_left: bool,
) -> PrecheckReport {
    let loaded_migrated = loaded
        .get_meta()
        .get_migrated_from()
        .or_else(|| loaded.get_migration().map(MigrationReport::original_version));
    let probe_migrated = probe
        .needs_migration
        .then_some(probe.version)
        .or_else(|| probe.meta.get_migrated_from());

    let loaded_empty =
        loaded.get_tree().files.is_empty() && loaded.get_tree().sub_directories.is_empty();
    let probe_empty = probe.meta.get_files_hashed() == 0;

    // Only compare hashes for identical-snapshot detection when the archive hash represents
    // plaintext `tree.json` (unencrypted), matching `loaded.get_hash()`.
    let (loaded_hash, probe_hash) = if probe.encrypted {
        (None, None)
    } else {
        (Some(loaded.get_hash()), Some(probe.archive_hash.as_str()))
    };

    let ctx = if loaded_is_left {
        PrecheckContext {
            left_root_name: Some(loaded.get_tree().name.as_str()),
            right_root_name: None,
            left_meta: Some(loaded.get_meta()),
            right_meta: Some(&probe.meta),
            left_snapshot_hash: loaded_hash,
            right_snapshot_hash: probe_hash,
            left_migrated_from: loaded_migrated,
            right_migrated_from: probe_migrated,
            left_is_empty: Some(loaded_empty),
            right_is_empty: Some(probe_empty),
            left_encrypted: loaded.is_encrypted(),
            right_encrypted: probe.encrypted,
        }
    } else {
        PrecheckContext {
            left_root_name: None,
            right_root_name: Some(loaded.get_tree().name.as_str()),
            left_meta: Some(&probe.meta),
            right_meta: Some(loaded.get_meta()),
            left_snapshot_hash: probe_hash,
            right_snapshot_hash: loaded_hash,
            left_migrated_from: probe_migrated,
            right_migrated_from: loaded_migrated,
            left_is_empty: Some(probe_empty),
            right_is_empty: Some(loaded_empty),
            left_encrypted: probe.encrypted,
            right_encrypted: loaded.is_encrypted(),
        }
    };

    evaluate_precheck(&ctx)
}

/// Runs a fast, passwordless pre-comparison compatibility check between two snapshots (loaded in
/// session memory, on-disk `.hashed` archives, or a mix of both), returning a single consolidated
/// [`PrecheckReport`] suitable for one confirmation dialog.
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`] for unknown session handles, or archive metadata
/// inspection errors for `.hashed` files on disk.
#[tauri::command]
pub async fn precheck_diff(
    state: tauri::State<'_, AppState>,
    request: PrecheckDiffRequest,
) -> Result<PrecheckReport, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let PrecheckDiffRequest { left, right } = request;
    let left = ResolvedSnapshotSource::from_input_passwordless(&state, left, "left.path")?;
    let right = ResolvedSnapshotSource::from_input_passwordless(&state, right, "right.path")?;

    run_blocking(move || match (left, right) {
        (
            ResolvedSnapshotSource::Loaded { snapshot: l, .. },
            ResolvedSnapshotSource::Loaded { snapshot: r, .. },
        ) => Ok(precheck_snapshots(&l, &r)),
        (
            ResolvedSnapshotSource::File { path: lp, .. },
            ResolvedSnapshotSource::File { path: rp, .. },
        ) => precheck_archive_files(lp, rp),
        (
            ResolvedSnapshotSource::Loaded { snapshot: l, .. },
            ResolvedSnapshotSource::File { path: rp, .. },
        ) => {
            let right_probe = FileManager::inspect_metadata(rp)?;
            Ok(precheck_loaded_and_archive(&l, &right_probe, true))
        }
        (
            ResolvedSnapshotSource::File { path: lp, .. },
            ResolvedSnapshotSource::Loaded { snapshot: r, .. },
        ) => {
            let left_probe = FileManager::inspect_metadata(lp)?;
            Ok(precheck_loaded_and_archive(&r, &left_probe, false))
        }
    })
    .await
}

/// Compares two snapshots (from session handles and/or `.hashed` archive files on disk), computes
/// change statistics and warnings, and optionally stores the [`TreeDiff`] in [`AppState`].
///
/// # Errors
///
/// Returns [`BulkHashError`] if a referenced snapshot handle does not exist or opening/decrypting
/// an on-disk `.hashed` archive fails.
#[tauri::command]
pub async fn compare_snapshots(
    state: tauri::State<'_, AppState>,
    request: CompareSnapshotsRequest,
) -> Result<CompareSnapshotsResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let CompareSnapshotsRequest {
        left,
        right,
        options,
        store_in_session,
        include_tree,
    } = request;

    let left = ResolvedSnapshotSource::from_input(&state, left, "left.path")?;
    let right = ResolvedSnapshotSource::from_input(&state, right, "right.path")?;
    let left_label = Some(left.label());
    let right_label = Some(right.label());

    let (diff, statistics, inline_root) = run_blocking(move || {
        let diff = {
            let left_snap = left.load()?;
            let right_snap = right.load()?;
            TreeComparer::with_options(options).compare_snapshots(&left_snap, &right_snap)
        };
        // Drop both snapshots immediately after diffing before computing statistics or cloning.
        let statistics = diff.statistics();
        let inline_root = (store_in_session && include_tree).then(|| diff.root().clone());
        Ok((diff, statistics, inline_root))
    })
    .await?;

    Ok(finalize_comparison_response(
        &state,
        diff,
        statistics,
        inline_root,
        DiffFinalizeOptions {
            left_label,
            right_label,
            is_live_comparison: false,
            live_snapshot: None,
            store_in_session,
            include_tree,
        },
    ))
}

/// Runs a fast, passwordless pre-comparison compatibility check between a baseline snapshot (or
/// `.hashed` archive file) and a live directory/file on disk without hashing any files.
///
/// # Errors
///
/// Returns [`BulkHashError`] if the baseline snapshot/archive or target path is invalid or cannot
/// be accessed.
#[tauri::command]
pub async fn precheck_live_compare(
    state: tauri::State<'_, AppState>,
    request: PrecheckLiveCompareRequest,
) -> Result<PrecheckReport, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let PrecheckLiveCompareRequest {
        baseline,
        target_path,
        options,
    } = request;

    let _ = validate_non_empty_path(&target_path, "target_path")?;
    let baseline =
        ResolvedSnapshotSource::from_input_passwordless(&state, baseline, "baseline.path")?;
    if let Some(ref ignore_cfg) = options.ignore_override {
        validate_ignore_config(ignore_cfg, "options.ignore_override.ignore_files")?;
    }

    run_blocking(move || {
        let live_options = options.to_live_options(None)?;
        match baseline {
            ResolvedSnapshotSource::Loaded { snapshot, .. } => {
                precheck_snapshot_with_folder(&snapshot, &target_path, &live_options)
            }
            ResolvedSnapshotSource::File { path, .. } => {
                precheck_archive_with_folder(&path, &target_path, &live_options)
            }
        }
    })
    .await
}

/// Scans a live folder (or file) on disk and compares it against a baseline snapshot (loaded or on
/// disk), tracking the live scan in [`AppState`] as a [`ScanJobKind::LiveCompare`] job for pause,
/// resume, and cancellation support.
///
/// # Errors
///
/// Returns [`BulkHashError`] if validation fails, the app is shutting down, the archive cannot be
/// opened/decrypted, the target path is inaccessible, or the live scan is cancelled.
#[tauri::command]
pub async fn compare_live_folder<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: CompareLiveFolderRequest,
) -> Result<CompareLiveFolderResponse, BulkHashError> {
    let CompareLiveFolderRequest {
        baseline,
        target_path,
        mut options,
        store_in_session,
        include_tree,
    } = request;

    let app_settings = state.settings();
    if options.fallback_algorithm.is_none() {
        options.fallback_algorithm = Some(app_settings.default_algorithm);
    }
    if options.thread_count.is_none() {
        options.thread_count = app_settings.default_thread_count;
    }

    let _ = validate_non_empty_path(&target_path, "target_path")?;
    let baseline = ResolvedSnapshotSource::from_input(&state, baseline, "baseline.path")?;
    if let Some(ref ignore_cfg) = options.ignore_override {
        validate_ignore_config(ignore_cfg, "options.ignore_override.ignore_files")?;
    }
    let left_label = Some(baseline.label());
    let right_label = Some(target_path.clone());

    let tracked_algorithm = options
        .algorithm_override
        .or_else(|| baseline.known_algorithm())
        .or(options.fallback_algorithm)
        .unwrap_or_default();

    let guard = state.register_scan(
        ScanJobKind::LiveCompare,
        target_path.clone(),
        tracked_algorithm,
    )?;
    let job_id = guard.job_id();
    let notify_target_path = target_path.clone();
    let progress = ScanProgressSession::start_tauri(
        app.clone(),
        job_id,
        ScanJobKind::LiveCompare,
        target_path.clone(),
        tracked_algorithm,
        guard.control(),
        state.progress_emit_interval(),
    );

    let work_result = run_blocking(move || {
        let active_guard = guard;
        let live_options = options.to_live_options(Some(active_guard.control()))?;
        let result = match baseline {
            ResolvedSnapshotSource::Loaded { snapshot, .. } => {
                compare_snapshot_with_folder_with_options(&snapshot, &target_path, &live_options)?
            }
            ResolvedSnapshotSource::File { path, password } => {
                compare_archive_with_folder_with_options(
                    &path,
                    password.as_ref().map(SecretString::as_str),
                    &target_path,
                    &live_options,
                )?
            }
        };
        let inline_root = (store_in_session && include_tree).then(|| result.diff.root().clone());
        active_guard.finish();
        Ok((result, inline_root))
    })
    .await;

    let (live_result, inline_root) = match work_result {
        Ok(res) => res,
        Err(err) => {
            let terminal = progress.finish_error(&err);
            let elapsed_ms = terminal.as_ref().map_or(0, |event| event.elapsed_ms);
            let _ = notify_scan_outcome(
                &app,
                &state,
                &ScanCompletionNotice::Failed {
                    job_id,
                    kind: ScanJobKind::LiveCompare,
                    target_path: notify_target_path,
                    error_kind: String::from(err.kind()),
                    error_message: err.to_string(),
                    is_cancelled: err.is_cancelled(),
                    is_shutting_down: err.is_shutting_down(),
                    elapsed_ms,
                },
            );
            return Err(err);
        }
    };

    let (live_scan, diff, statistics, live_snapshot) = into_live_parts(live_result);
    let comparison = finalize_comparison_response(
        &state,
        diff,
        statistics,
        inline_root,
        DiffFinalizeOptions {
            left_label,
            right_label,
            is_live_comparison: true,
            live_snapshot,
            store_in_session,
            include_tree,
        },
    );

    let terminal = progress.finish_completed();
    let elapsed_ms = terminal.as_ref().map_or(0, |event| event.elapsed_ms);
    let _ = notify_scan_outcome(
        &app,
        &state,
        &ScanCompletionNotice::LiveCompare {
            job_id,
            diff_id: comparison.diff_id,
            target_path: notify_target_path,
            is_identical: comparison.is_identical,
            added: comparison.statistics.files.added,
            modified: comparison.statistics.files.modified,
            removed: comparison.statistics.files.removed,
            errors: comparison.statistics.files.error,
            elapsed_ms,
        },
    );

    Ok(CompareLiveFolderResponse {
        job_id,
        live_scan,
        comparison,
    })
}

/// Saves the in-memory live-scanned snapshot captured during a `compare_live_folder` session to
/// disk as a `.hashed` archive without re-scanning the directory.
#[tauri::command]
pub async fn save_live_diff_snapshot<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: SaveLiveDiffSnapshotRequest,
) -> Result<SaveLiveDiffSnapshotResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    let compression_level = request
        .compression_level
        .unwrap_or_else(|| state.settings().default_compression_level);
    let destination = parse_save_destination(
        request.folder_path.as_deref(),
        request.destination_path.as_deref(),
        "folder_path",
        "destination_path",
        true,
    )?
    .ok_or_else(|| {
        BulkHashError::InvalidArgument(String::from(
            "must specify either 'folder_path' or 'destination_path'",
        ))
    })?;

    let diff_id = request.diff_id;
    let snapshot = state.get_diff_live_snapshot(diff_id)?;
    let algorithm = snapshot.get_meta().get_algorithm();
    let files_hashed = snapshot.get_meta().get_files_hashed();
    let save_options = SaveOptions::new().with_compression(compression_level);

    let (saved, archive_file_size) = run_blocking(move || {
        verify_save_destination_fs(&destination)?;
        let saved = match destination {
            SaveDestination::Folder(folder) => FileManager::save_snapshot_with_options(
                folder,
                snapshot.get_tree(),
                snapshot.get_meta(),
                &save_options,
            )?,
            SaveDestination::ExactFile(dest) => FileManager::save_snapshot_to_path_with_options(
                dest,
                snapshot.get_tree(),
                snapshot.get_meta(),
                &save_options,
            )?,
        };
        drop(snapshot);
        let archive_file_size = fs::metadata(&saved.path).ok().map(|meta| meta.len());
        Ok((saved, archive_file_size))
    })
    .await?;

    let saved_path_str = saved.path.to_string_lossy().into_owned();
    let recent_entry = RecentFileEntry::snapshot(
        &saved_path_str,
        algorithm,
        Some(files_hashed),
        Some(false),
    );
    let _ = run_blocking(move || {
        let state = app.state::<AppState>();
        let _ = state.record_recent_file(recent_entry);
        Ok(())
    })
    .await;

    Ok(SaveLiveDiffSnapshotResponse {
        diff_id,
        saved_path: saved_path_str,
        compression_level,
        archive_file_size,
    })
}

/// Lists summaries of all [`TreeDiff`] sessions currently stored in [`AppState`].
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn list_loaded_diffs(state: tauri::State<'_, AppState>) -> Vec<LoadedDiffSummary> {
    state.list_diffs()
}

/// Returns the summary for a specific loaded [`TreeDiff`] session by `diff_id`.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub fn get_diff_summary(
    state: tauri::State<'_, AppState>,
    diff_id: u64,
) -> Result<LoadedDiffSummary, BulkHashError> {
    state.get_diff_summary(diff_id)
}

/// Returns the complete [`TreeDiff`] structure for a loaded diff session as JSON, serializing
/// directly from the shared diff on the blocking thread pool without deep-cloning the tree.
///
/// For large trees (100,000+ entries), prefer [`get_diff_directory`] and [`query_diff_files`].
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn get_diff_tree(
    state: tauri::State<'_, AppState>,
    diff_id: u64,
) -> Result<Response, BulkHashError> {
    let diff = state.get_diff(diff_id)?;
    let json = run_blocking(move || Ok(serde_json::to_string(&*diff)?)).await?;
    Ok(Response::new(InvokeResponseBody::Json(json)))
}

/// Returns a single-level filtered view of a directory inside a loaded diff for lazy tree
/// rendering.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`] if `diff_id` is unknown,
/// [`BulkHashError::InvalidArgument`] if `relative_path` contains `..` traversal segments, or
/// [`BulkHashError::PathNotFound`] if `relative_path` does not exist in the diff.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn get_diff_directory(
    state: tauri::State<'_, AppState>,
    request: DiffDirectoryRequest,
) -> Result<DiffDirectoryView, BulkHashError> {
    const MAX_DIFF_DIRECTORY_PAGE_LIMIT: usize = 10_000;

    let normalized = normalize_relative_path(&request.relative_path, "relative_path")?;
    let diff = state.get_diff(request.diff_id)?;
    let dir = diff
        .find_directory(&normalized)
        .ok_or_else(|| BulkHashError::PathNotFound(request.relative_path.clone()))?;

    let mut file_filter = request.file_status_filter.unwrap_or_else(FileStatusFilter::all);
    let mut folder_filter = request
        .folder_status_filter
        .unwrap_or_else(FolderStatusFilter::all);
    if request.changes_only {
        file_filter = file_filter.exclude(crate::core::diff::FileStatus::Unchanged);
        folder_filter = folder_filter.exclude(crate::core::diff::FolderStatus::Unchanged);
    }

    let effective_limit = request.limit.map_or(MAX_DIFF_DIRECTORY_PAGE_LIMIT, |limit| {
        limit.min(MAX_DIFF_DIRECTORY_PAGE_LIMIT)
    });

    let mut total_files = 0usize;
    let mut files = Vec::new();
    for entry in dir
        .files()
        .values()
        .filter(|entry| file_filter.matches(entry.status()))
    {
        if total_files >= request.offset && files.len() < effective_limit {
            files.push(entry.clone());
        }
        total_files = total_files.saturating_add(1);
    }

    let mut total_sub_directories = 0usize;
    let mut sub_directories = Vec::new();
    for child in dir
        .sub_directories()
        .values()
        .filter(|child| folder_filter.matches(child.status()))
    {
        if total_sub_directories >= request.offset && sub_directories.len() < effective_limit {
            sub_directories.push(DiffSubdirectoryRow {
                name: child.name().to_owned(),
                left_name: child.left_name.clone(),
                relative_path: child.relative_path().to_owned(),
                depth: child.depth(),
                presence: child.presence(),
                status: child.status(),
                status_summary: *child.status_summary(),
                direct_file_count: child.files().len(),
                direct_subdir_count: child.sub_directories().len(),
                name_case_differs: child.name_case_differs(),
                type_conflict: child.has_type_conflict(),
            });
        }
        total_sub_directories = total_sub_directories.saturating_add(1);
    }

    let has_more_files = request.offset.saturating_add(files.len()) < total_files;
    let has_more_sub_directories =
        request.offset.saturating_add(sub_directories.len()) < total_sub_directories;

    Ok(DiffDirectoryView {
        diff_id: request.diff_id,
        name: dir.name().to_owned(),
        left_name: dir.left_name.clone(),
        relative_path: dir.relative_path().to_owned(),
        depth: dir.depth(),
        presence: dir.presence(),
        status: dir.status(),
        status_summary: *dir.status_summary(),
        name_case_differs: dir.name_case_differs(),
        type_conflict: dir.has_type_conflict(),
        files,
        sub_directories,
        total_files,
        total_sub_directories,
        has_more_files,
        has_more_sub_directories,
    })
}

/// Returns detailed status classification, hash/size delta, and timestamp comparison metadata for
/// a single file inside a loaded diff (for the file inspector sidebar).
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`], [`BulkHashError::InvalidArgument`], or
/// [`BulkHashError::FileNotFound`].
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn get_diff_file_detail(
    state: tauri::State<'_, AppState>,
    request: DiffFileDetailRequest,
) -> Result<DiffFileDetailResponse, BulkHashError> {
    let _ = validate_non_empty_path(&request.relative_path, "relative_path")?;
    let normalized = normalize_relative_path(&request.relative_path, "relative_path")?;
    if normalized.is_empty() {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'relative_path' must point to a file inside the diff",
        )));
    }
    let diff = state.get_diff(request.diff_id)?;

    let entry = diff
        .find_file(&normalized)
        .ok_or_else(|| BulkHashError::FileNotFound(request.relative_path.clone()))?;

    Ok(DiffFileDetailResponse {
        diff_id: request.diff_id,
        status_detail: diff.file_status_detail(entry),
        size_delta: entry.size_delta(),
        modified_changed: entry.modified_changed(),
        hashes_equal: entry.hashes_equal(),
        entry: entry.clone(),
    })
}

/// Hard upper bound on items returned per page by `query_diff_files`.
const MAX_DIFF_QUERY_LIMIT: usize = 5_000;
/// Hard upper bound on entries returned by `FolderStorageQueryMode::TopChanges`.
const MAX_TOP_STORAGE_CHANGES_LIMIT: usize = 1_000;

/// Queries, filters, searches, and paginates file entries across a loaded [`TreeDiff`] in
/// deterministic sorted tree order using zero-allocation substring/extension matching.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
#[tauri::command]
pub async fn query_diff_files(
    state: tauri::State<'_, AppState>,
    request: QueryDiffFilesRequest,
) -> Result<QueryDiffFilesResponse, BulkHashError> {
    let diff_id = request.diff_id;
    let diff = state.get_diff(diff_id)?;
    let mut filter = request.status_filter.unwrap_or_else(FileStatusFilter::all);
    if request.changes_only {
        filter = filter.exclude(crate::core::diff::FileStatus::Unchanged);
    }
    let query_lower = normalize_search_query(request.query.as_deref());
    let ext_lower = normalize_extension_filter(request.extension.as_deref());
    let offset = request.offset;
    let requested_limit = request.limit;
    let effective_limit =
        requested_limit.map_or(MAX_DIFF_QUERY_LIMIT, |n| n.min(MAX_DIFF_QUERY_LIMIT));

    run_blocking(move || {
        let mut items = Vec::new();
        let mut total_matched = 0usize;

        for entry in diff.iter_files_matching_filter(filter) {
            if let Some(ext) = ext_lower.as_deref() {
                let matches_ext = file_matches_extension(entry.name(), ext)
                    || entry
                        .left_name()
                        .is_some_and(|left_name| file_matches_extension(left_name, ext));
                if !matches_ext {
                    continue;
                }
            }

            if let Some(q) = query_lower.as_deref() {
                let matches_query = contains_ignore_case(entry.relative_path(), q)
                    || entry
                        .left_name()
                        .is_some_and(|left_name| contains_ignore_case(left_name, q));
                if !matches_query {
                    continue;
                }
            }

            let match_idx = total_matched;
            total_matched = total_matched.saturating_add(1);

            let within_page = match_idx >= offset && items.len() < effective_limit;
            if within_page {
                items.push(entry.clone());
            }
        }

        let has_more = offset.saturating_add(items.len()) < total_matched;

        Ok(QueryDiffFilesResponse {
            diff_id,
            total_matched,
            offset,
            limit: requested_limit.map(|n| n.min(MAX_DIFF_QUERY_LIMIT)),
            has_more,
            items,
        })
    })
    .await
}

/// Computes comprehensive [`DiffStatistics`] for the entire diff or a specific subdirectory
/// subtree.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`], [`BulkHashError::InvalidArgument`], or
/// [`BulkHashError::PathNotFound`].
#[tauri::command]
pub async fn get_diff_statistics(
    state: tauri::State<'_, AppState>,
    request: DiffStatisticsRequest,
) -> Result<DiffStatistics, BulkHashError> {
    let normalized = match request.relative_path.as_deref() {
        None => None,
        Some(raw) => Some((raw.to_owned(), normalize_relative_path(raw, "relative_path")?)),
    };
    let diff = state.get_diff(request.diff_id)?;

    run_blocking(move || match normalized {
        None => Ok(diff.statistics()),
        Some((raw, norm)) => {
            if norm.is_empty() {
                Ok(diff.statistics())
            } else {
                let dir = diff
                    .find_directory(&norm)
                    .ok_or(BulkHashError::PathNotFound(raw))?;
                let mut dir_stats = dir.statistics();
                dir_stats.truncated = diff.is_truncated();
                Ok(dir_stats)
            }
        }
    })
    .await
}

/// Returns per-folder storage change statistics (`all`, `children`, or `top_changes`) for storage
/// charts and treemap visualizations.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`], [`BulkHashError::InvalidArgument`], or
/// [`BulkHashError::PathNotFound`] (when `mode` is `children` and `parent_relative_path` does not
/// exist).
#[tauri::command]
pub async fn get_diff_folder_storage_stats(
    state: tauri::State<'_, AppState>,
    request: DiffFolderStorageRequest,
) -> Result<Vec<FolderStorageStats>, BulkHashError> {
    const MAX_FOLDER_STORAGE_STATS_LIMIT: usize = 5_000;

    enum ValidatedStorageQuery {
        All {
            offset: usize,
            limit: usize,
        },
        Children {
            raw: String,
            normalized: String,
            offset: usize,
            limit: usize,
        },
        TopChanges {
            limit: usize,
        },
    }

    let query = match request.query {
        FolderStorageQueryMode::All { offset, limit } => ValidatedStorageQuery::All {
            offset,
            limit: limit.map_or(MAX_FOLDER_STORAGE_STATS_LIMIT, |val| {
                val.min(MAX_FOLDER_STORAGE_STATS_LIMIT)
            }),
        },
        FolderStorageQueryMode::Children {
            parent_relative_path,
            offset,
            limit,
        } => {
            let normalized =
                normalize_relative_path(&parent_relative_path, "parent_relative_path")?;
            ValidatedStorageQuery::Children {
                raw: parent_relative_path,
                normalized,
                offset,
                limit: limit.map_or(MAX_FOLDER_STORAGE_STATS_LIMIT, |val| {
                    val.min(MAX_FOLDER_STORAGE_STATS_LIMIT)
                }),
            }
        }
        FolderStorageQueryMode::TopChanges { limit } => ValidatedStorageQuery::TopChanges {
            limit: limit.min(MAX_TOP_STORAGE_CHANGES_LIMIT),
        },
    };
    let diff = state.get_diff(request.diff_id)?;

    run_blocking(move || match query {
        ValidatedStorageQuery::All { offset, limit } => Ok(diff
            .folder_storage_stats()
            .into_iter()
            .skip(offset)
            .take(limit)
            .collect()),
        ValidatedStorageQuery::Children {
            raw,
            normalized,
            offset,
            limit,
        } => diff
            .child_folder_storage_stats(&normalized)
            .map(|items| items.into_iter().skip(offset).take(limit).collect())
            .ok_or(BulkHashError::PathNotFound(raw)),
        ValidatedStorageQuery::TopChanges { limit } => Ok(diff.top_folder_storage_changes(limit)),
    })
    .await
}

/// Reclassifies file and folder statuses in a loaded diff using a new
/// [`crate::core::diff::FileStatusPolicy`], commits the updated diff atomically via optimistic
/// `revision` CAS in [`AppState`] (preventing lost updates under concurrent reclassification), and
/// returns refreshed summary and statistics.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`] if `diff_id` is unknown or was closed concurrently, or
/// [`BulkHashError::InvalidArgument`] if concurrent updates persistently conflict.
#[tauri::command]
pub async fn reclassify_diff<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: ReclassifyDiffRequest,
) -> Result<ReclassifyDiffResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let diff_id = request.diff_id;
    let policy = request.policy;

    let (summary, options, statistics) = run_blocking(move || {
        let state = app.state::<AppState>();
        state.reclassify_diff(diff_id, policy)
    })
    .await?;

    Ok(ReclassifyDiffResponse {
        diff_id,
        summary,
        options,
        statistics,
    })
}

/// Removes a loaded [`TreeDiff`] from session memory by `diff_id`.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub fn close_diff(
    state: tauri::State<'_, AppState>,
    diff_id: u64,
) -> Result<(), BulkHashError> {
    state.remove_diff(diff_id)
}

/// Removes all loaded [`TreeDiff`] sessions from memory and returns how many were cleared.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn clear_diffs(state: tauri::State<'_, AppState>) -> usize {
    state.clear_diffs()
}

/// Finds duplicate files (identical hashes) within a loaded snapshot, `.hashed` archive on disk,
/// or loaded [`TreeDiff`] scope, optionally computing bottom-up per-folder overlay summaries.
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`], [`BulkHashError::DiffNotFound`], or archive
/// open/decryption errors.
#[tauri::command]
pub async fn find_duplicates(
    state: tauri::State<'_, AppState>,
    request: FindDuplicatesRequest,
) -> Result<DuplicateReportResponse, BulkHashError> {
    enum ResolvedDuplicateTarget {
        Snapshot(Arc<BulkHashFileStruct>),
        Archive {
            path: String,
            password: Option<SecretString>,
        },
        Diff {
            diff: Arc<TreeDiff>,
            scope: crate::core::diff::DiffDuplicateScope,
        },
    }

    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    let FindDuplicatesRequest {
        target,
        options,
        include_folder_summaries,
    } = request;

    let resolved = match target {
        DuplicateTarget::Snapshot { snapshot_id } => {
            ResolvedDuplicateTarget::Snapshot(state.get_snapshot(snapshot_id)?)
        }
        DuplicateTarget::Archive { path, password } => {
            let _ = validate_non_empty_path(&path, "target.path")?;
            ResolvedDuplicateTarget::Archive { path, password }
        }
        DuplicateTarget::Diff { diff_id, scope } => ResolvedDuplicateTarget::Diff {
            diff: state.get_diff(diff_id)?,
            scope,
        },
    };

    run_blocking(move || {
        let report = match resolved {
            ResolvedDuplicateTarget::Snapshot(snapshot) => {
                find_duplicates_in_snapshot_with_options(&snapshot, &options)
            }
            ResolvedDuplicateTarget::Archive { path, password } => {
                find_duplicates_in_archive_with_password(
                    path,
                    password.as_ref().map(SecretString::as_str),
                    &options,
                )?
            }
            ResolvedDuplicateTarget::Diff { diff, scope } => {
                find_duplicates_in_diff_with_options(&diff, scope, &options)
            }
        };

        let folder_summaries =
            include_folder_summaries.then(|| report.folder_duplicate_summaries());

        Ok(DuplicateReportResponse {
            report,
            folder_summaries,
        })
    })
    .await
}

/// Runs a bitrot and file integrity verification check on a loaded [`TreeDiff`] or a pair of
/// snapshots/archives, optionally computing per-folder integrity overlay summaries.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`], [`BulkHashError::SnapshotNotFound`], or archive
/// open/decryption errors.
#[tauri::command]
pub async fn check_integrity(
    state: tauri::State<'_, AppState>,
    request: CheckIntegrityRequest,
) -> Result<IntegrityReportResponse, BulkHashError> {
    enum ResolvedIntegrityTarget {
        Diff(Arc<TreeDiff>),
        Snapshots {
            left: ResolvedSnapshotSource,
            right: ResolvedSnapshotSource,
            comparison_options: crate::core::diff::ComparisonOptions,
        },
    }

    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    let CheckIntegrityRequest {
        target,
        options,
        include_folder_summaries,
    } = request;

    let resolved = match target {
        IntegrityTarget::Diff { diff_id } => ResolvedIntegrityTarget::Diff(state.get_diff(diff_id)?),
        IntegrityTarget::Snapshots {
            left,
            right,
            comparison_options,
        } => ResolvedIntegrityTarget::Snapshots {
            left: ResolvedSnapshotSource::from_input(&state, left, "target.left.path")?,
            right: ResolvedSnapshotSource::from_input(&state, right, "target.right.path")?,
            comparison_options,
        },
    };

    run_blocking(move || {
        let report = match resolved {
            ResolvedIntegrityTarget::Diff(diff) => {
                check_diff_integrity_with_options(&diff, &options)
            }
            ResolvedIntegrityTarget::Snapshots {
                left,
                right,
                comparison_options,
            } => {
                let diff = {
                    let left_snap = left.load()?;
                    let right_snap = right.load()?;
                    TreeComparer::with_options(comparison_options)
                        .compare_snapshots(&left_snap, &right_snap)
                };
                // Drop both snapshots immediately after diffing before integrity analysis.
                check_diff_integrity_with_options(&diff, &options)
            }
        };

        let folder_summaries =
            include_folder_summaries.then(|| report.folder_integrity_summaries());

        Ok(IntegrityReportResponse {
            report,
            folder_summaries,
        })
    })
    .await
}

/// Scans a live folder (or file) on disk against a baseline snapshot (loaded or on disk) and runs
/// bitrot & integrity verification, tracking the scan in [`AppState`] as a
/// [`ScanJobKind::IntegrityCheck`] job.
///
/// # Errors
///
/// Returns [`BulkHashError`] if validation fails, the app is shutting down, the archive cannot be
/// opened/decrypted, the target path is inaccessible, or the live scan is cancelled.
#[tauri::command]
pub async fn check_live_integrity<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: CheckLiveIntegrityRequest,
) -> Result<LiveIntegrityReportResponse, BulkHashError> {
    let CheckLiveIntegrityRequest {
        baseline,
        target_path,
        mut live_options,
        integrity_options,
        store_diff_in_session,
        include_tree,
        include_folder_summaries,
    } = request;

    let app_settings = state.settings();
    if live_options.fallback_algorithm.is_none() {
        live_options.fallback_algorithm = Some(app_settings.default_algorithm);
    }
    if live_options.thread_count.is_none() {
        live_options.thread_count = app_settings.default_thread_count;
    }

    let _ = validate_non_empty_path(&target_path, "target_path")?;
    let baseline = ResolvedSnapshotSource::from_input(&state, baseline, "baseline.path")?;
    if let Some(ref ignore_cfg) = live_options.ignore_override {
        validate_ignore_config(ignore_cfg, "live_options.ignore_override.ignore_files")?;
    }
    let left_label = Some(baseline.label());
    let right_label = Some(target_path.clone());

    let tracked_algorithm = live_options
        .algorithm_override
        .or_else(|| baseline.known_algorithm())
        .or(live_options.fallback_algorithm)
        .unwrap_or_default();

    let guard = state.register_scan(
        ScanJobKind::IntegrityCheck,
        target_path.clone(),
        tracked_algorithm,
    )?;
    let job_id = guard.job_id();
    let notify_target_path = target_path.clone();
    let progress = ScanProgressSession::start_tauri(
        app.clone(),
        job_id,
        ScanJobKind::IntegrityCheck,
        target_path.clone(),
        tracked_algorithm,
        guard.control(),
        state.progress_emit_interval(),
    );

    let work_result = run_blocking(move || {
        let active_guard = guard;
        let built_live_options = live_options.to_live_options(Some(active_guard.control()))?;
        let live_result = match baseline {
            ResolvedSnapshotSource::Loaded { snapshot, .. } => {
                compare_snapshot_with_folder_with_options(
                    &snapshot,
                    &target_path,
                    &built_live_options,
                )?
            }
            ResolvedSnapshotSource::File { path, password } => {
                compare_archive_with_folder_with_options(
                    &path,
                    password.as_ref().map(SecretString::as_str),
                    &target_path,
                    &built_live_options,
                )?
            }
        };

        let integrity = check_diff_integrity_with_options(live_result.diff(), &integrity_options);
        let folder_summaries =
            include_folder_summaries.then(|| integrity.folder_integrity_summaries());
        let inline_root =
            (store_diff_in_session && include_tree).then(|| live_result.diff.root().clone());

        active_guard.finish();
        Ok((live_result, inline_root, integrity, folder_summaries))
    })
    .await;

    let (live_result, inline_root, integrity, folder_summaries) = match work_result {
        Ok(res) => res,
        Err(err) => {
            let terminal = progress.finish_error(&err);
            let elapsed_ms = terminal.as_ref().map_or(0, |event| event.elapsed_ms);
            let _ = notify_scan_outcome(
                &app,
                &state,
                &ScanCompletionNotice::Failed {
                    job_id,
                    kind: ScanJobKind::IntegrityCheck,
                    target_path: notify_target_path,
                    error_kind: String::from(err.kind()),
                    error_message: err.to_string(),
                    is_cancelled: err.is_cancelled(),
                    is_shutting_down: err.is_shutting_down(),
                    elapsed_ms,
                },
            );
            return Err(err);
        }
    };

    let (live_scan, diff, statistics, live_snapshot) = into_live_parts(live_result);
    let comparison = finalize_comparison_response(
        &state,
        diff,
        statistics,
        inline_root,
        DiffFinalizeOptions {
            left_label,
            right_label,
            is_live_comparison: true,
            live_snapshot,
            store_in_session: store_diff_in_session,
            include_tree,
        },
    );

    let terminal = progress.finish_completed();
    let elapsed_ms = terminal.as_ref().map_or(0, |event| event.elapsed_ms);
    let _ = notify_scan_outcome(
        &app,
        &state,
        &ScanCompletionNotice::LiveIntegrity {
            job_id,
            diff_id: comparison.diff_id,
            target_path: notify_target_path,
            status: integrity.status(),
            suspected_bitrot: integrity.summary().suspected_bitrot_files(),
            total_findings: integrity.summary().total_findings,
            read_errors: integrity.summary().read_error_files,
            elapsed_ms,
        },
    );

    Ok(LiveIntegrityReportResponse {
        job_id,
        live_scan,
        comparison,
        integrity,
        folder_summaries,
    })
}
