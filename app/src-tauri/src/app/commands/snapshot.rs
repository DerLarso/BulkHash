use crate::app::{
    commands::{
        SaveDestination, contains_ignore_case,
        dto::{
            DecryptSnapshotFileRequest, EncryptSnapshotFileRequest, LoadSnapshotRequest,
            LoadSnapshotResponse, MigrateSnapshotFileRequest, RecompressSnapshotFileRequest,
            ReencryptSnapshotFileRequest, SaveSnapshotRequest, SaveSnapshotResponse,
            SearchSnapshotFilesRequest, SearchSnapshotFilesResponse, SnapshotDetailsResponse,
            SnapshotDirectoryRequest, SnapshotDirectoryView, SnapshotFileRequest, SnapshotFileRow,
            SnapshotInspectionResponse, SnapshotSubdirectoryRow,
        },
        file_matches_extension, join_relative_path, normalize_extension_filter,
        normalize_relative_path, normalize_search_query, parent_relative_path,
        parse_save_destination, run_blocking, validate_non_empty_path, verify_save_destination_fs,
    },
    settings::RecentFileEntry,
    state::{AppState, LoadedSnapshotSummary, SnapshotSubtreeIndex},
};
use crate::core::io::{
    bulk_hash_error::BulkHashError, directory_node::DirectoryNode, file_manager::FileManager,
    migration::MigrationReport,
};
use std::collections::btree_map;
use std::fs;
use std::path::PathBuf;
use tauri::Manager;
use tauri::ipc::{InvokeResponseBody, Response};

/// Probes a `.hashed` snapshot archive on disk without decompressing or decrypting its file tree.
///
/// Returns format version compatibility, encryption status, ZIP compression statistics, and
/// (when supported) parsed `meta.json` & archive hash metadata in a single archive open pass so
/// the frontend knows whether a password or migration is required before loading the full snapshot.
///
/// # Errors
///
/// Returns [`BulkHashError`] if the path is invalid, missing, not a `.hashed` ZIP archive, or
/// has corrupted `meta.json` / compression metadata.
#[tauri::command]
pub async fn inspect_snapshot(
    state: tauri::State<'_, AppState>,
    path: String,
) -> Result<SnapshotInspectionResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let _ = validate_non_empty_path(&path, "path")?;
    let target_path = path;

    run_blocking(move || {
        let inspected = FileManager::inspect_archive(&target_path)?;
        let space_savings_percent = inspected.compression_stats.space_savings_percent();

        Ok(SnapshotInspectionResponse {
            path: target_path,
            version_info: inspected.version_info,
            compression_stats: inspected.compression_stats,
            space_savings_percent,
            metadata: inspected.metadata,
        })
    })
    .await
}

/// Loads, verifies, and (if older format v1/v2) transparently migrates a `.hashed` snapshot from
/// disk into [`AppState`], returning a session `snapshot_id`, metadata, counts, and optional full
/// tree.
///
/// # Errors
///
/// Returns [`BulkHashError::PasswordRequired`] if the archive is encrypted and no password was
/// provided, [`BulkHashError::DecryptionFailed`] on wrong password/tampering,
/// [`BulkHashError::HashMismatch`] on integrity failure, [`BulkHashError::UnsupportedVersion`],
/// or I/O / corruption errors.
#[tauri::command]
pub async fn load_snapshot<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: LoadSnapshotRequest,
) -> Result<LoadSnapshotResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let LoadSnapshotRequest {
        path,
        password,
        include_tree,
    } = request;

    let _ = validate_non_empty_path(&path, "path")?;
    let source_path = PathBuf::from(&path);

    let (snapshot, subtree_index, total_size, tree) = run_blocking(move || {
        let loaded = match password.as_ref() {
            Some(secret) => FileManager::open_file_with_password(&path, secret.as_str())?,
            None => FileManager::open_file(&path)?,
        };
        drop(password);

        let subtree_index = SnapshotSubtreeIndex::build(loaded.get_tree());
        let root_counts = subtree_index.root_counts();
        let total_size = loaded
            .get_meta()
            .get_total_size()
            .unwrap_or(root_counts.total_size);
        let inline_tree = include_tree.then(|| loaded.get_tree().clone());
        Ok((loaded, subtree_index, total_size, inline_tree))
    })
    .await?;

    let root_counts = subtree_index.root_counts();
    let root_name = snapshot.get_tree().name.clone();
    let meta = snapshot.get_meta().clone();
    let migration = snapshot.get_migration().cloned();

    let source_path_str = source_path.to_string_lossy().into_owned();
    let (snapshot_id, summary) =
        state.insert_snapshot_with_index_and_summary(Some(source_path), snapshot, subtree_index);
    let recent_entry = RecentFileEntry::snapshot(
        source_path_str,
        summary.algorithm,
        Some(root_counts.file_count),
        Some(summary.encrypted),
    );
    let _ = run_blocking(move || {
        let state = app.state::<AppState>();
        let _ = state.record_recent_file(recent_entry);
        Ok(())
    })
    .await;

    Ok(LoadSnapshotResponse {
        snapshot_id,
        summary,
        meta,
        root_name,
        file_count: root_counts.file_count,
        hashed_file_count: root_counts.hashed_file_count,
        error_count: root_counts.error_count,
        total_size,
        migration,
        tree,
    })
}

/// Saves a loaded in-memory snapshot (`snapshot_id`) to disk as a `.hashed` archive with optional
/// custom ZIP compression level and AES-256-GCM + Argon2id password encryption.
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`] if `snapshot_id` is unknown,
/// [`BulkHashError::InvalidArgument`] if neither or both of `folder_path` and `destination_path`
/// are supplied, or validation / encryption / I/O errors.
#[tauri::command]
pub async fn save_snapshot<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    mut request: SaveSnapshotRequest,
) -> Result<SaveSnapshotResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    if request.compression_level.is_none() {
        request.compression_level = Some(state.settings().default_compression_level);
    }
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

    let save_options = request.build_save_options()?;
    let compression_level = save_options.compression();
    let encrypted = save_options.encryption().is_some();
    let snapshot_id = request.snapshot_id;
    let update_source_path = request.update_source_path;
    // Drop `request` (and any `SecretString` inside `request.encryption`) before `.await`.
    drop(request);

    let snapshot = state.get_snapshot(snapshot_id)?;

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
        drop(save_options);
        drop(snapshot);
        let archive_file_size = fs::metadata(&saved.path).ok().map(|meta| meta.len());
        Ok((saved, archive_file_size))
    })
    .await?;

    let saved_path_str = saved.path.to_string_lossy().into_owned();
    let summary = if update_source_path {
        state.update_snapshot_after_save(snapshot_id, Some(saved.path), saved.meta)?
    } else {
        state.get_snapshot_summary(snapshot_id)?
    };
    let recent_entry = RecentFileEntry::snapshot(
        &saved_path_str,
        summary.algorithm,
        Some(summary.files_hashed),
        Some(encrypted),
    );
    let _ = run_blocking(move || {
        let state = app.state::<AppState>();
        let _ = state.record_recent_file(recent_entry);
        Ok(())
    })
    .await;

    Ok(SaveSnapshotResponse {
        snapshot_id,
        saved_path: saved_path_str,
        encrypted,
        compression_level,
        archive_file_size,
        summary,
    })
}

/// Lists summaries of all snapshots currently held in [`AppState`], ordered by `snapshot_id`.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn list_loaded_snapshots(state: tauri::State<'_, AppState>) -> Vec<LoadedSnapshotSummary> {
    state.list_snapshots()
}

/// Returns metadata, summary, aggregate counts, and migration details for a loaded snapshot in
/// $O(1)$ time using its precomputed [`SnapshotSubtreeIndex`].
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`] if no loaded snapshot matches `snapshot_id`.
#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub fn get_snapshot_details(
    state: tauri::State<'_, AppState>,
    snapshot_id: u64,
) -> Result<SnapshotDetailsResponse, BulkHashError> {
    let (snapshot, summary, subtree_index) = state.get_snapshot_record(snapshot_id)?;
    let counts = subtree_index.root_counts();
    let total_size = snapshot
        .get_meta()
        .get_total_size()
        .unwrap_or(counts.total_size);

    Ok(SnapshotDetailsResponse {
        snapshot_id,
        summary,
        meta: snapshot.get_meta().clone(),
        root_name: snapshot.get_tree().name.clone(),
        file_count: counts.file_count,
        hashed_file_count: counts.hashed_file_count,
        error_count: counts.error_count,
        total_size,
        migration: snapshot.get_migration().cloned(),
    })
}

/// Returns the complete [`DirectoryNode`] tree of a loaded snapshot as JSON, streaming directly
/// from the shared snapshot on the blocking thread pool without deep-cloning the tree.
///
/// For very large snapshots (100,000+ files), prefer [`get_snapshot_directory`] and
/// [`search_snapshot_files`] to avoid transferring the entire tree over IPC.
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`] if no loaded snapshot matches `snapshot_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn get_snapshot_tree(
    state: tauri::State<'_, AppState>,
    snapshot_id: u64,
) -> Result<Response, BulkHashError> {
    let snapshot = state.get_snapshot(snapshot_id)?;
    let json = run_blocking(move || {
        let mut buf = Vec::new();
        snapshot.get_tree().write_json_to(&mut buf)?;
        String::from_utf8(buf).map_err(|err| {
            BulkHashError::InvalidArgument(format!("snapshot tree JSON was not valid UTF-8: {err}"))
        })
    })
    .await?;
    Ok(Response::new(InvokeResponseBody::Json(json)))
}

/// Returns a single-level directory view (direct files + lightweight subdirectory summaries) for
/// lazy interactive tree exploration of a loaded snapshot, using pre-indexed $O(1)$ subtree counts.
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`] if `snapshot_id` is unknown,
/// [`BulkHashError::InvalidArgument`] if `relative_path` contains `..` traversal segments, or
/// [`BulkHashError::PathNotFound`] if `relative_path` does not exist inside the snapshot.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn get_snapshot_directory(
    state: tauri::State<'_, AppState>,
    request: SnapshotDirectoryRequest,
) -> Result<SnapshotDirectoryView, BulkHashError> {
    const MAX_DIRECTORY_PAGE_LIMIT: usize = 10_000;

    let normalized = normalize_relative_path(&request.relative_path, "relative_path")?;
    let (snapshot, subtree_index) = state.get_snapshot_with_index(request.snapshot_id)?;
    let dir = snapshot
        .get_tree()
        .find_directory(&normalized)
        .ok_or_else(|| BulkHashError::PathNotFound(request.relative_path.clone()))?;

    let effective_limit = request
        .limit
        .map_or(MAX_DIRECTORY_PAGE_LIMIT, |limit| limit.min(MAX_DIRECTORY_PAGE_LIMIT));
    let total_files = dir.files.len();
    let total_sub_directories = dir.sub_directories.len();

    let files: Vec<SnapshotFileRow> = dir
        .files
        .iter()
        .skip(request.offset)
        .take(effective_limit)
        .map(|(name, entry)| SnapshotFileRow {
            name: name.clone(),
            relative_path: join_relative_path(&normalized, name),
            parent_path: normalized.clone(),
            entry: entry.clone(),
        })
        .collect();

    let sub_directories: Vec<SnapshotSubdirectoryRow> = dir
        .sub_directories
        .iter()
        .skip(request.offset)
        .take(effective_limit)
        .map(|(name, child)| {
            let child_rel = join_relative_path(&normalized, name);
            let counts = subtree_index
                .get(&child_rel)
                .unwrap_or_else(|| child.summary_counts());
            SnapshotSubdirectoryRow {
                name: name.clone(),
                relative_path: child_rel,
                direct_file_count: child.files.len(),
                direct_subdir_count: child.sub_directories.len(),
                total_file_count: counts.file_count,
                error_count: counts.error_count,
                total_size: counts.total_size,
            }
        })
        .collect();

    let has_more_files = request.offset.saturating_add(files.len()) < total_files;
    let has_more_sub_directories =
        request.offset.saturating_add(sub_directories.len()) < total_sub_directories;

    Ok(SnapshotDirectoryView {
        snapshot_id: request.snapshot_id,
        name: dir.name.clone(),
        relative_path: normalized,
        files,
        sub_directories,
        total_files,
        total_sub_directories,
        has_more_files,
        has_more_sub_directories,
    })
}

/// Looks up a single file entry by relative path inside a loaded snapshot.
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`] if `snapshot_id` is unknown,
/// [`BulkHashError::InvalidArgument`] if `relative_path` is empty or contains `..`, or
/// [`BulkHashError::FileNotFound`] if the file does not exist in the snapshot.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn get_snapshot_file(
    state: tauri::State<'_, AppState>,
    request: SnapshotFileRequest,
) -> Result<SnapshotFileRow, BulkHashError> {
    let _ = validate_non_empty_path(&request.relative_path, "relative_path")?;
    let normalized = normalize_relative_path(&request.relative_path, "relative_path")?;
    if normalized.is_empty() {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'relative_path' must point to a file inside the snapshot",
        )));
    }
    let snapshot = state.get_snapshot(request.snapshot_id)?;

    let entry = snapshot
        .get_tree()
        .find_file(&normalized)
        .ok_or_else(|| BulkHashError::FileNotFound(request.relative_path.clone()))?;
    let name = normalized
        .rsplit_once('/')
        .map_or(normalized.as_str(), |(_, file_name)| file_name)
        .to_owned();

    Ok(SnapshotFileRow {
        name,
        parent_path: parent_relative_path(&normalized),
        relative_path: normalized,
        entry: entry.clone(),
    })
}

/// Hard upper bound on items returned per page by `search_snapshot_files`.
const MAX_SEARCH_PAGE_LIMIT: usize = 5_000;

/// Performs a stack-safe, zero-allocation-matching, paginated search over all files inside a
/// loaded snapshot in deterministic sorted tree order.
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`] if `snapshot_id` is unknown.
#[tauri::command]
pub async fn search_snapshot_files(
    state: tauri::State<'_, AppState>,
    request: SearchSnapshotFilesRequest,
) -> Result<SearchSnapshotFilesResponse, BulkHashError> {
    let snapshot_id = request.snapshot_id;
    let snapshot = state.get_snapshot(snapshot_id)?;
    let query_lower = normalize_search_query(request.query.as_deref());
    let ext_lower = normalize_extension_filter(request.extension.as_deref());
    let errors_only = request.errors_only;
    let offset = request.offset;
    let requested_limit = request.limit;
    let effective_limit =
        requested_limit.map_or(MAX_SEARCH_PAGE_LIMIT, |n| n.min(MAX_SEARCH_PAGE_LIMIT));

    run_blocking(move || {
        struct DirFrame<'a> {
            subdirs: btree_map::Iter<'a, String, DirectoryNode>,
            path_len: usize,
            parent_matched_query: bool,
        }

        let query_has_slash = query_lower.as_deref().is_some_and(|q| q.contains('/'));
        let mut items = Vec::new();
        let mut total_matched = 0usize;
        let mut current_dir_path = String::new();
        let mut scratch_rel_path = String::new();

        let mut scan_dir_files =
            |dir: &DirectoryNode, dir_path: &str, dir_matched_query: bool| {
                for (file_name, entry) in &dir.files {
                    if errors_only && !entry.is_err() {
                        continue;
                    }
                    if let Some(ext) = ext_lower.as_deref()
                        && !file_matches_extension(file_name, ext)
                    {
                        continue;
                    }

                    if let Some(q) = query_lower.as_deref()
                        && !dir_matched_query
                    {
                        let matched = if dir_path.is_empty() || !query_has_slash {
                            contains_ignore_case(file_name, q)
                        } else {
                            scratch_rel_path.clear();
                            scratch_rel_path.push_str(dir_path);
                            scratch_rel_path.push('/');
                            scratch_rel_path.push_str(file_name);
                            contains_ignore_case(&scratch_rel_path, q)
                        };
                        if !matched {
                            continue;
                        }
                    }

                    let match_idx = total_matched;
                    total_matched = total_matched.saturating_add(1);

                    let within_page = match_idx >= offset && items.len() < effective_limit;
                    if within_page {
                        items.push(SnapshotFileRow {
                            name: file_name.clone(),
                            relative_path: join_relative_path(dir_path, file_name),
                            parent_path: dir_path.to_owned(),
                            entry: entry.clone(),
                        });
                    }
                }
            };

        let root = snapshot.get_tree();
        scan_dir_files(root, &current_dir_path, false);

        let mut stack = vec![DirFrame {
            subdirs: root.sub_directories.iter(),
            path_len: 0,
            parent_matched_query: false,
        }];

        while let Some(top) = stack.last_mut() {
            if let Some((child_name, child_dir)) = top.subdirs.next() {
                let prev_len = current_dir_path.len();
                if prev_len > 0 {
                    current_dir_path.push('/');
                }
                current_dir_path.push_str(child_name);

                let child_matched_query = top.parent_matched_query
                    || query_lower
                        .as_deref()
                        .is_some_and(|q| contains_ignore_case(&current_dir_path, q));

                scan_dir_files(child_dir, &current_dir_path, child_matched_query);

                if child_dir.sub_directories.is_empty() {
                    current_dir_path.truncate(prev_len);
                } else {
                    stack.push(DirFrame {
                        subdirs: child_dir.sub_directories.iter(),
                        path_len: prev_len,
                        parent_matched_query: child_matched_query,
                    });
                }
            } else if let Some(finished) = stack.pop() {
                current_dir_path.truncate(finished.path_len);
            }
        }

        let has_more = offset.saturating_add(items.len()) < total_matched;

        Ok(SearchSnapshotFilesResponse {
            snapshot_id,
            total_matched,
            offset,
            limit: requested_limit.map(|n| n.min(MAX_SEARCH_PAGE_LIMIT)),
            has_more,
            items,
        })
    })
    .await
}

/// Closes and frees a loaded snapshot from session memory by `snapshot_id`.
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`] if no loaded snapshot matches `snapshot_id`.
#[tauri::command(rename_all = "snake_case")]
#[allow(clippy::needless_pass_by_value)]
pub fn close_snapshot(
    state: tauri::State<'_, AppState>,
    snapshot_id: u64,
) -> Result<(), BulkHashError> {
    state.remove_snapshot(snapshot_id)
}

/// Closes all loaded snapshots from session memory and returns how many were removed.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn clear_snapshots(state: tauri::State<'_, AppState>) -> usize {
    state.clear_snapshots()
}

/// Encrypts an existing unencrypted `.hashed` archive on disk using AES-256-GCM + Argon2id,
/// writing atomically to `destination_path` (safe even when `source_path == destination_path`).
///
/// # Errors
///
/// Propagates validation, encryption, migration, or I/O errors from [`FileManager::encrypt_file`].
#[tauri::command]
pub async fn encrypt_snapshot_file(
    state: tauri::State<'_, AppState>,
    request: EncryptSnapshotFileRequest,
) -> Result<MigrationReport, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let EncryptSnapshotFileRequest {
        source_path,
        destination_path,
        encryption,
    } = request;

    let _ = validate_non_empty_path(&source_path, "source_path")?;
    let _ = validate_non_empty_path(&destination_path, "destination_path")?;
    let options = encryption.to_encryption_options()?;
    drop(encryption);

    run_blocking(move || FileManager::encrypt_file(source_path, destination_path, &options)).await
}

/// Decrypts a password-protected `.hashed` archive on disk and writes an unencrypted `.hashed`
/// archive atomically to `destination_path` (safe even when `source_path == destination_path`).
///
/// # Errors
///
/// Propagates validation, decryption, or I/O errors from [`FileManager::decrypt_file`].
#[tauri::command]
pub async fn decrypt_snapshot_file(
    state: tauri::State<'_, AppState>,
    request: DecryptSnapshotFileRequest,
) -> Result<MigrationReport, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let DecryptSnapshotFileRequest {
        source_path,
        destination_path,
        password,
    } = request;

    let _ = validate_non_empty_path(&source_path, "source_path")?;
    let _ = validate_non_empty_path(&destination_path, "destination_path")?;

    run_blocking(move || FileManager::decrypt_file(source_path, destination_path, password.as_str()))
        .await
}

/// Re-encrypts an encrypted `.hashed` archive on disk with a new password and/or updated Argon2id
/// KDF parameters, generating a fresh random salt and nonce.
///
/// # Errors
///
/// Propagates validation, decryption, encryption, or I/O errors from
/// [`FileManager::reencrypt_file`].
#[tauri::command]
pub async fn reencrypt_snapshot_file(
    state: tauri::State<'_, AppState>,
    request: ReencryptSnapshotFileRequest,
) -> Result<MigrationReport, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let ReencryptSnapshotFileRequest {
        source_path,
        destination_path,
        current_password,
        new_encryption,
    } = request;

    let _ = validate_non_empty_path(&source_path, "source_path")?;
    let _ = validate_non_empty_path(&destination_path, "destination_path")?;
    let new_options = new_encryption.to_encryption_options()?;
    drop(new_encryption);

    run_blocking(move || {
        FileManager::reencrypt_file(
            source_path,
            destination_path,
            current_password.as_str(),
            &new_options,
        )
    })
    .await
}

/// Rewrites an existing `.hashed` archive (plain or encrypted) at a new [`CompressionLevel`],
/// preserving encryption settings when a password is supplied.
///
/// # Errors
///
/// Propagates validation, decryption, compression, or I/O errors from
/// [`FileManager::recompress_file_with_password`].
#[tauri::command]
pub async fn recompress_snapshot_file(
    state: tauri::State<'_, AppState>,
    request: RecompressSnapshotFileRequest,
) -> Result<MigrationReport, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let RecompressSnapshotFileRequest {
        source_path,
        destination_path,
        compression_level,
        password,
    } = request;

    let _ = validate_non_empty_path(&source_path, "source_path")?;
    let _ = validate_non_empty_path(&destination_path, "destination_path")?;

    run_blocking(move || {
        FileManager::recompress_file_with_password(
            source_path,
            destination_path,
            compression_level,
            password.as_deref_str(),
        )
    })
    .await
}

/// Migrates a legacy `.hashed` archive to the latest format version, either atomically in place
/// (with optional `.v<N>.bak` backup) or to a new `destination_path`.
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] if `in_place` and `destination_path` conflict, or
/// propagates migration, decryption, or I/O errors from [`FileManager`].
#[tauri::command]
pub async fn migrate_snapshot_file(
    state: tauri::State<'_, AppState>,
    request: MigrateSnapshotFileRequest,
) -> Result<MigrationReport, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }
    let MigrateSnapshotFileRequest {
        source_path,
        destination_path,
        in_place,
        create_backup,
        password,
    } = request;

    let _ = validate_non_empty_path(&source_path, "source_path")?;

    if in_place {
        if destination_path.is_some() {
            return Err(BulkHashError::InvalidArgument(String::from(
                "cannot specify 'destination_path' when 'in_place' is true",
            )));
        }
        run_blocking(move || {
            FileManager::migrate_file_in_place_with_password(
                source_path,
                create_backup,
                password.as_deref_str(),
            )
        })
        .await
    } else {
        let dest = destination_path.ok_or_else(|| {
            BulkHashError::InvalidArgument(String::from(
                "must specify 'destination_path' or set 'in_place' to true",
            ))
        })?;
        let _ = validate_non_empty_path(&dest, "destination_path")?;

        run_blocking(move || {
            FileManager::migrate_file_with_password(source_path, dest, password.as_deref_str())
        })
        .await
    }
}

trait OptionalSecretExt {
    fn as_deref_str(&self) -> Option<&str>;
}

impl OptionalSecretExt for Option<crate::app::commands::dto::SecretString> {
    fn as_deref_str(&self) -> Option<&str> {
        self.as_ref()
            .map(crate::app::commands::dto::SecretString::as_str)
    }
}
