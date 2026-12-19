use crate::app::{
    commands::{
        SaveDestination, compute_tree_sha256,
        dto::{
            HashSingleFileRequest, HashSingleFileResponse, IgnoreConfigRequest,
            ScanDirectoryRequest, ScanDirectoryResponse,
        },
        parse_save_destination, run_blocking, validate_ignore_config, validate_non_empty_path,
        verify_save_destination_fs,
    },
    events::ScanProgressSession,
    elevated_scan::{ElevatedScanWorkerRequest, run_elevated_directory_scan},
    notifications::{ScanCompletionNotice, notify_scan_outcome},
    settings::RecentFileEntry,
    state::{ActiveScanSummary, AppState, ScanJobKind, SnapshotSubtreeIndex, reclaim_unused_heap},
};
use crate::core::{
    hash_manager::HashAlgorithm,
    ignore_list::IgnoreList,
    io::{
        bulk_hash_error::BulkHashError,
        directory_node::DirectoryNode,
        file_manager::{FileManager, SaveOptions},
        meta_data::MetaData,
    },
    scan_control::{ScanControlState, ScanProgressPhase},
    scan_manager::ScanManager,
    structs::bulk_hash_file_struct::BulkHashFileStruct,
};
use chrono::Utc;
use std::path::PathBuf;
use tauri::Manager;
use std::time::Duration;

struct CompletedDirectoryScan {
    snapshot: BulkHashFileStruct,
    subtree_index: Option<SnapshotSubtreeIndex>,
    inline_tree: Option<DirectoryNode>,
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
pub async fn scan_directory<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: ScanDirectoryRequest,
) -> Result<ScanDirectoryResponse, BulkHashError> {
    let ScanDirectoryRequest {
        path,
        algorithm,
        thread_count,
        ignore,
        hidden_filter,
        store_in_session,
        include_tree,
        save_to_folder,
        save_to_path,
        compression_level,
        encryption,
        elevated,
    } = request;

    let _ = validate_non_empty_path(&path, "path")?;
    let app_settings = state.settings();
    let target_path = path;
    let algorithm = algorithm.unwrap_or(app_settings.default_algorithm);
    let thread_count = thread_count
        .or(app_settings.default_thread_count)
        .filter(|&count| count > 0);
    let hidden_filter = hidden_filter.unwrap_or(app_settings.default_hidden_filter);
    let ignore = ignore.or_else(|| {
        if app_settings.default_ignore_patterns.is_empty() {
            None
        } else {
            Some(IgnoreConfigRequest {
                patterns: app_settings.default_ignore_patterns.clone(),
                ignore_files: Vec::new(),
                case_insensitive: app_settings.default_ignore_case_insensitive,
            })
        }
    });

    if let Some(ref cfg) = ignore {
        validate_ignore_config(cfg, "ignore.ignore_files")?;
    }

    let save_dest = parse_save_destination(
        save_to_folder.as_deref(),
        save_to_path.as_deref(),
        "save_to_folder",
        "save_to_path",
        false,
    )?;

    if save_dest.is_none() && encryption.is_some() {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'encryption' requires either 'save_to_folder' or 'save_to_path'",
        )));
    }

    // Convert and explicitly drop `EncryptionRequest` (and its `SecretString`) before `.await`
    // so the raw password wrapper never stays alive in the async state machine.
    let save_options = if save_dest.is_some() {
        let mut opts = SaveOptions::new()
            .with_compression(compression_level.unwrap_or(app_settings.default_compression_level));
        if let Some(enc) = encryption {
            opts = opts.with_encryption(enc.to_encryption_options()?);
            drop(enc);
        }
        opts.validate()?;
        Some(opts)
    } else {
        drop(encryption);
        None
    };

    let guard = state.register_scan(ScanJobKind::Directory, target_path.clone(), algorithm)?;
    let job_id = guard.job_id();
    let notify_target_path = target_path.clone();
    let progress_emit_interval_ms =
        u64::try_from(state.progress_emit_interval().as_millis()).unwrap_or(100);
    let progress = ScanProgressSession::start_tauri(
        app.clone(),
        job_id,
        ScanJobKind::Directory,
        target_path.clone(),
        algorithm,
        guard.control(),
        state.progress_emit_interval(),
    );

    let work_result = run_blocking(move || {
        // Hold `guard` inside the blocking worker so RAII drop unregisters the scan cleanly
        // on completion, cancellation, error, or panic.
        let active_guard = guard;
        let control = active_guard.control();

        if let Some(ref dest) = save_dest {
            verify_save_destination_fs(dest)?;
        }

        let ignore_list = match ignore {
            Some(cfg) => cfg.build_ignore_list()?,
            None => IgnoreList::new(),
        };

        let (
            tree,
            total_size,
            ignored_count,
            hidden_skipped_count,
            paused_time,
            files_counted,
            hash_time,
        ) = if elevated {
            let worker_req = ElevatedScanWorkerRequest {
                path: target_path,
                algorithm,
                thread_count,
                ignore_list: ignore_list.clone(),
                hidden_filter,
                progress_interval_ms: progress_emit_interval_ms,
            };
            let output = run_elevated_directory_scan(&worker_req, &control)?;
            control.checkpoint()?;
            control.set_phase(ScanProgressPhase::Finalizing);
            (
                output.tree,
                output.total_size,
                output.ignored_count,
                output.hidden_skipped_count,
                output.paused_time,
                output.files_counted,
                output.hash_time,
            )
        } else {
            let mut scanner = ScanManager::new(algorithm)
                .with_control(control.clone())
                .with_hidden_filter(hidden_filter);
            if !ignore_list.is_empty() {
                scanner = scanner.with_ignore_list(ignore_list.clone());
            }
            if let Some(threads) = thread_count {
                scanner.set_thread_count(Some(threads));
            }

            scanner.start_hash(target_path)?;
            control.checkpoint()?;
            control.set_phase(ScanProgressPhase::Finalizing);

            let tree = DirectoryNode::build_tree(scanner.get_path(), scanner.get_list());
            let total_size = scanner.get_total_size();
            let ignored_count = scanner.get_ignored_count();
            let hidden_skipped_count = scanner.get_hidden_skipped_count();
            let paused_time = scanner.get_paused_time();
            let files_counted = scanner.get_hash_manager().get_files_counted();
            let hash_time = scanner.get_hash_time();
            // Release the flat `Vec<FileInfo>` before building the subtree index and saving so peak
            // memory stays low and temporary scan buffers can be reclaimed promptly.
            drop(scanner);
            (
                tree,
                total_size,
                ignored_count,
                hidden_skipped_count,
                paused_time,
                files_counted,
                hash_time,
            )
        };

        let (subtree_index, counts) = if store_in_session {
            let index = SnapshotSubtreeIndex::build(&tree);
            let counts = index.root_counts();
            (Some(index), counts)
        } else {
            (None, tree.summary_counts())
        };

        let mut meta = MetaData::new(files_counted, hash_time, Utc::now())
            .with_algorithm(algorithm)
            .with_total_size(total_size)
            .with_hidden_filter(hidden_filter);
        if !ignore_list.is_empty() {
            meta = meta.with_ignore_list(ignore_list);
        }

        let (saved_path, snapshot) = if let (Some(dest), Some(opts)) = (save_dest, save_options) {
            control.checkpoint()?;
            let saved = match dest {
                SaveDestination::Folder(folder) => {
                    FileManager::save_snapshot_with_options(folder, &tree, &meta, &opts)?
                }
                SaveDestination::ExactFile(dest_path) => {
                    FileManager::save_snapshot_to_path_with_options(
                        dest_path, &tree, &meta, &opts,
                    )?
                }
            };
            drop(opts);
            let mut snap = BulkHashFileStruct::new(meta, tree, saved.tree_hash);
            snap.set_meta(saved.meta);
            (Some(saved.path), snap)
        } else {
            let tree_hash = compute_tree_sha256(&tree)?;
            (None, BulkHashFileStruct::new(meta, tree, tree_hash))
        };

        let inline_tree = (store_in_session && include_tree).then(|| snapshot.get_tree().clone());
        active_guard.finish();
        reclaim_unused_heap();

        Ok(CompletedDirectoryScan {
            snapshot,
            subtree_index,
            inline_tree,
            saved_path,
            file_count: counts.file_count,
            hashed_file_count: counts.hashed_file_count,
            error_count: counts.error_count,
            total_size,
            ignored_count,
            hidden_skipped_count,
            paused_time,
        })
    })
    .await;

    let completed = match work_result {
        Ok(completed) => completed,
        Err(err) => {
            let terminal = progress.finish_error(&err);
            let elapsed_ms = terminal.as_ref().map_or(0, |event| event.elapsed_ms);
            let _ = notify_scan_outcome(
                &app,
                &state,
                &ScanCompletionNotice::Failed {
                    job_id,
                    kind: ScanJobKind::Directory,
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

    let saved_path_str = completed
        .saved_path
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned());
    let saved_encrypted = completed.snapshot.is_encrypted();

    let (snapshot_id, summary, root_name, meta, tree_hash, tree) = if store_in_session {
        let root_name = completed.snapshot.get_tree().name.clone();
        let meta = completed.snapshot.get_meta().clone();
        let tree_hash = completed.snapshot.get_hash().to_owned();
        let index = completed
            .subtree_index
            .unwrap_or_else(|| SnapshotSubtreeIndex::build(completed.snapshot.get_tree()));
        let (id, summary) =
            state.insert_snapshot_with_index_and_summary(completed.saved_path, completed.snapshot, index);
        (
            Some(id),
            Some(summary),
            root_name,
            meta,
            tree_hash,
            completed.inline_tree,
        )
    } else {
        let (meta, tree_node, tree_hash, _) = completed.snapshot.into_parts();
        let root_name = tree_node.name.clone();
        let tree = include_tree.then_some(tree_node);
        (None, None, root_name, meta, tree_hash, tree)
    };

    let app_for_recent = app.clone();
    let recent_dir_entry = RecentFileEntry::directory(&notify_target_path, Some(algorithm));
    let recent_snap_entry = saved_path_str.as_ref().map(|saved_path| {
        RecentFileEntry::snapshot(
            saved_path,
            Some(algorithm),
            Some(completed.file_count),
            Some(saved_encrypted),
        )
    });
    let _ = run_blocking(move || {
        let state = app_for_recent.state::<AppState>();
        let _ = state.record_recent_file(recent_dir_entry);
        if let Some(snap_entry) = recent_snap_entry {
            let _ = state.record_recent_file(snap_entry);
        }
        Ok(())
    })
    .await;

    let terminal = progress.finish_completed();
    let elapsed_ms = terminal.as_ref().map_or_else(
        || u64::try_from(meta.get_hash_time().as_millis()).unwrap_or(u64::MAX),
        |event| event.elapsed_ms,
    );
    let _ = notify_scan_outcome(
        &app,
        &state,
        &ScanCompletionNotice::DirectoryScan {
            job_id,
            snapshot_id,
            target_path: notify_target_path,
            root_name: root_name.clone(),
            file_count: completed.file_count,
            error_count: completed.error_count,
            total_size: completed.total_size,
            saved: saved_path_str.is_some(),
            elapsed_ms,
        },
    );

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
pub async fn hash_single_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: HashSingleFileRequest,
) -> Result<HashSingleFileResponse, BulkHashError> {
    let HashSingleFileRequest {
        path,
        algorithm,
        expected_hash,
    } = request;

    let _ = validate_non_empty_path(&path, "path")?;
    let target_path = path;
    let algorithm: HashAlgorithm =
        algorithm.unwrap_or_else(|| state.settings().default_algorithm);
    let expected_hash = match expected_hash {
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
    let notify_target_path = target_path.clone();
    let progress = ScanProgressSession::start_tauri(
        app.clone(),
        job_id,
        ScanJobKind::SingleFile,
        target_path.clone(),
        algorithm,
        guard.control(),
        state.progress_emit_interval(),
    );

    let work_result = run_blocking(move || {
        let active_guard = guard;
        let mut scanner = ScanManager::new(algorithm).with_control(active_guard.control());
        let hashed = scanner.hash_single_file(&target_path)?;
        let verified = expected_hash
            .as_deref()
            .map(|expected| hashed.verify_hash(expected).is_ok());
        active_guard.finish();
        Ok((hashed, verified))
    })
    .await;

    let (file, verified) = match work_result {
        Ok(res) => res,
        Err(err) => {
            let terminal = progress.finish_error(&err);
            let elapsed_ms = terminal.as_ref().map_or(0, |event| event.elapsed_ms);
            let _ = notify_scan_outcome(
                &app,
                &state,
                &ScanCompletionNotice::Failed {
                    job_id,
                    kind: ScanJobKind::SingleFile,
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

    let terminal = progress.finish_completed();
    let elapsed_ms = terminal.as_ref().map_or(0, |event| event.elapsed_ms);
    let _ = notify_scan_outcome(
        &app,
        &state,
        &ScanCompletionNotice::SingleFileHash {
            job_id,
            target_path: notify_target_path,
            file_size: file.get_file_size(),
            algorithm,
            verified,
            elapsed_ms,
        },
    );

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
