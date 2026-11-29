use crate::app::{
    commands::{
        SaveDestination, compute_tree_sha256,
        dto::{
            HashSingleFileRequest, HashSingleFileResponse, ScanDirectoryRequest,
            ScanDirectoryResponse,
        },
        run_blocking, validate_non_empty_path, validate_save_destination,
    },
    state::{ActiveScanSummary, AppState, ScanJobKind},
};
use crate::core::{
    hash_manager::HashAlgorithm,
    hidden_filter::HiddenFileFilter,
    ignore_list::IgnoreList,
    io::{
        bulk_hash_error::BulkHashError,
        directory_node::DirectoryNode,
        file_manager::{FileManager, SaveOptions},
        meta_data::MetaData,
    },
    scan_control::ScanControlState,
    scan_manager::ScanManager,
    structs::bulk_hash_file_struct::BulkHashFileStruct,
};
use chrono::Utc;
use std::path::PathBuf;
use std::time::Duration;

struct CompletedDirectoryScan {
    snapshot: BulkHashFileStruct,
    saved_path: Option<PathBuf>,
    file_count: usize,
    hashed_file_count: usize,
    error_count: usize,
    total_size: u64,
    ignored_count: usize,
    hidden_skipped_count: usize,
    paused_time: Duration,
}

/// Scans a directory (or single file) on disk using [`ScanManager`], optionally saves a `.hashed`
/// archive, and optionally registers the resulting snapshot in [`AppState`].
///
/// The scan is tracked as an active [`ScanJobKind::Directory`] job in [`AppState`], allowing
/// live pause, resume, cancellation, and automatic cancellation on application shutdown.
///
/// # Errors
///
/// Returns [`BulkHashError`] if input validation fails, the application is shutting down, the scan
/// is cancelled, the target path cannot be accessed, or saving the `.hashed` archive fails.
#[tauri::command]
pub async fn scan_directory(
    state: tauri::State<'_, AppState>,
    request: ScanDirectoryRequest,
) -> Result<ScanDirectoryResponse, BulkHashError> {
    let target_path = validate_non_empty_path(&request.path, "path")?.to_owned();
    let algorithm = request.algorithm.unwrap_or_default();
    let thread_count = request.thread_count.filter(|&count| count > 0);
    let hidden_filter = request
        .hidden_filter
        .unwrap_or_else(HiddenFileFilter::include_all);
    let ignore_list = match &request.ignore {
        Some(cfg) => cfg.build_ignore_list()?,
        None => IgnoreList::new(),
    };

    let save_dest = validate_save_destination(
        request.save_to_folder.as_deref(),
        request.save_to_path.as_deref(),
        "save_to_folder",
        "save_to_path",
        false,
    )?;

    if save_dest.is_none() && request.encryption.is_some() {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'encryption' requires either 'save_to_folder' or 'save_to_path'",
        )));
    }

    let save_options = if save_dest.is_some() {
        let mut opts =
            SaveOptions::new().with_compression(request.compression_level.unwrap_or_default());
        if let Some(enc) = &request.encryption {
            opts = opts.with_encryption(enc.to_encryption_options()?);
        }
        opts.validate()?;
        Some(opts)
    } else {
        None
    };

    let store_in_session = request.store_in_session;
    let include_tree = request.include_tree;

    let guard = state.register_scan(ScanJobKind::Directory, target_path.clone(), algorithm)?;
    let job_id = guard.job_id();

    let completed = run_blocking(move || {
        // Hold `guard` inside the blocking worker so RAII drop unregisters the scan cleanly
        // on completion, cancellation, error, or panic.
        let active_guard = guard;
        let control = active_guard.control();

        let mut scanner = ScanManager::new(algorithm)
            .with_control(control.clone())
            .with_ignore_list(ignore_list.clone())
            .with_hidden_filter(hidden_filter);
        if let Some(threads) = thread_count {
            scanner.set_thread_count(Some(threads));
        }

        scanner.start_hash(target_path)?;
        control.checkpoint()?;

        let tree = DirectoryNode::build_tree(scanner.get_path(), scanner.get_list());
        let file_count = tree.file_count();
        let hashed_file_count = tree.hashed_file_count();
        let error_count = tree.error_count();
        let total_size = scanner.get_total_size();
        let ignored_count = scanner.get_ignored_count();
        let hidden_skipped_count = scanner.get_hidden_skipped_count();
        let paused_time = scanner.get_paused_time();

        let mut meta = MetaData::new(
            scanner.get_hash_manager().get_files_counted(),
            scanner.get_hash_time(),
            Utc::now(),
        )
        .with_algorithm(algorithm)
        .with_total_size(total_size)
        .with_hidden_filter(hidden_filter);
        if !ignore_list.is_empty() {
            meta = meta.with_ignore_list(ignore_list);
        }

        let tree_hash = compute_tree_sha256(&tree)?;

        let saved_path = match (save_dest, save_options) {
            (Some(SaveDestination::Folder(folder)), Some(opts)) => {
                control.checkpoint()?;
                Some(FileManager::save_file_with_options(
                    folder, &tree, &meta, &opts,
                )?)
            }
            (Some(SaveDestination::ExactFile(dest)), Some(opts)) => {
                control.checkpoint()?;
                Some(FileManager::save_file_to_path_with_options(
                    dest, &tree, &meta, &opts,
                )?)
            }
            _ => None,
        };

        let snapshot = BulkHashFileStruct::new(meta, tree, tree_hash);
        active_guard.finish();

        Ok(CompletedDirectoryScan {
            snapshot,
            saved_path,
            file_count,
            hashed_file_count,
            error_count,
            total_size,
            ignored_count,
            hidden_skipped_count,
            paused_time,
        })
    })
    .await?;

    let root_name = completed.snapshot.get_tree().name.clone();
    let meta = completed.snapshot.get_meta().clone();
    let tree_hash = completed.snapshot.get_hash().to_owned();
    let tree = include_tree.then(|| completed.snapshot.get_tree().clone());
    let saved_path_str = completed
        .saved_path
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned());

    let (snapshot_id, summary) = if store_in_session {
        let id = state.insert_snapshot(completed.saved_path, completed.snapshot);
        let summary = state.get_snapshot_summary(id).ok();
        (Some(id), summary)
    } else {
        (None, None)
    };

    Ok(ScanDirectoryResponse {
        job_id,
        snapshot_id,
        summary,
        saved_path: saved_path_str,
        root_name,
        meta,
        tree_hash,
        file_count: completed.file_count,
        hashed_file_count: completed.hashed_file_count,
        error_count: completed.error_count,
        total_size: completed.total_size,
        ignored_count: completed.ignored_count,
        hidden_skipped_count: completed.hidden_skipped_count,
        paused_time: completed.paused_time,
        tree,
    })
}

/// Computes the hash of a single regular file on disk and optionally verifies it against a
/// caller-supplied expected digest.
///
/// Tracked as a [`ScanJobKind::SingleFile`] job in [`AppState`] so large files can be paused,
/// resumed, or cancelled cleanly.
///
/// # Errors
///
/// Returns [`BulkHashError`] if the path is empty/missing/not a regular file, `expected_hash` is
/// blank when provided, the application is shutting down, or hashing is cancelled.
#[tauri::command]
pub async fn hash_single_file(
    state: tauri::State<'_, AppState>,
    request: HashSingleFileRequest,
) -> Result<HashSingleFileResponse, BulkHashError> {
    let target_path = validate_non_empty_path(&request.path, "path")?.to_owned();
    let algorithm: HashAlgorithm = request.algorithm.unwrap_or_default();
    let expected_hash = match request.expected_hash {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(BulkHashError::InvalidArgument(String::from(
                    "'expected_hash' must not be empty when provided",
                )));
            }
            Some(trimmed.to_owned())
        }
        None => None,
    };

    let guard = state.register_scan(ScanJobKind::SingleFile, target_path.clone(), algorithm)?;
    let job_id = guard.job_id();

    let (file, verified) = run_blocking(move || {
        let active_guard = guard;
        let mut scanner = ScanManager::new(algorithm).with_control(active_guard.control());
        let hashed = scanner.hash_single_file(&target_path)?;
        let verified = expected_hash
            .as_deref()
            .map(|expected| hashed.verify_hash(expected).is_ok());
        active_guard.finish();
        Ok((hashed, verified))
    })
    .await?;

    Ok(HashSingleFileResponse {
        job_id,
        file,
        verified,
    })
}

/// Lists deterministic summaries of all currently active scan and verification jobs.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn list_active_scans(state: tauri::State<'_, AppState>) -> Vec<ActiveScanSummary> {
    state.list_active_scans()
}

/// Pauses an active scan job by `job_id` and returns its resulting [`ScanControlState`].
///
/// # Errors
///
/// Returns [`BulkHashError::ScanJobNotFound`] if no active job matches `job_id`.
#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub fn pause_scan(
    state: tauri::State<'_, AppState>,
    job_id: u64,
) -> Result<ScanControlState, BulkHashError> {
    state.pause_scan(job_id)
}

/// Resumes a paused scan job by `job_id` and returns its resulting [`ScanControlState`].
///
/// # Errors
///
/// Returns [`BulkHashError::ScanJobNotFound`] if no active job matches `job_id`.
#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub fn resume_scan(
    state: tauri::State<'_, AppState>,
    job_id: u64,
) -> Result<ScanControlState, BulkHashError> {
    state.resume_scan(job_id)
}

/// Toggles pause/resume on an active scan job by `job_id` and returns its resulting
/// [`ScanControlState`].
///
/// # Errors
///
/// Returns [`BulkHashError::ScanJobNotFound`] if no active job matches `job_id`.
#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub fn toggle_pause_scan(
    state: tauri::State<'_, AppState>,
    job_id: u64,
) -> Result<ScanControlState, BulkHashError> {
    state.toggle_pause_scan(job_id)
}

/// Requests cancellation of an active scan job by `job_id` and returns its resulting
/// [`ScanControlState`].
///
/// # Errors
///
/// Returns [`BulkHashError::ScanJobNotFound`] if no active job matches `job_id`.
#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub fn cancel_scan(
    state: tauri::State<'_, AppState>,
    job_id: u64,
) -> Result<ScanControlState, BulkHashError> {
    state.cancel_scan(job_id)
}

/// Requests cancellation on all currently active scan jobs and returns the number of jobs
/// signalled.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn cancel_all_scans(state: tauri::State<'_, AppState>) -> usize {
    state.cancel_all_scans()
}
