use crate::app::{
    commands::{
        SaveDestination,
        dto::{
            DecryptSnapshotFileRequest, EncryptSnapshotFileRequest, LoadSnapshotRequest,
            LoadSnapshotResponse, MigrateSnapshotFileRequest, RecompressSnapshotFileRequest,
            ReencryptSnapshotFileRequest, SaveSnapshotRequest, SaveSnapshotResponse,
            SearchSnapshotFilesRequest, SearchSnapshotFilesResponse, SnapshotDetailsResponse,
            SnapshotDirectoryRequest, SnapshotDirectoryView, SnapshotFileRequest, SnapshotFileRow,
            SnapshotInspectionResponse, SnapshotSubdirectoryRow,
        },
        file_matches_extension, join_relative_path, normalize_extension_filter,
        normalize_relative_path, normalize_search_query, parent_relative_path, run_blocking,
        validate_non_empty_path, validate_save_destination,
    },
    state::{AppState, LoadedSnapshotSummary},
};
use crate::core::io::{
    bulk_hash_error::BulkHashError, directory_node::DirectoryNode, file_manager::FileManager,
    migration::MigrationReport,
};
use std::fs;
use std::path::PathBuf;

/// Probes a `.hashed` snapshot archive on disk without decompressing or decrypting its file tree.
///
/// Returns format version compatibility, encryption status, ZIP compression statistics, and
/// (when supported) parsed `meta.json` & archive hash metadata so the frontend knows whether a
/// password or migration is required before loading the full snapshot.
///
/// # Errors
///
/// Returns [`BulkHashError`] if the path is invalid, missing, not a `.hashed` ZIP archive, or
/// has corrupted `meta.json` / compression metadata.
#[tauri::command]
pub async fn inspect_snapshot(path: String) -> Result<SnapshotInspectionResponse, BulkHashError> {
    let target_path = validate_non_empty_path(&path, "path")?.to_owned();

    run_blocking(move || {
        let version_info = FileManager::inspect_version(&target_path)?;
        let compression_stats = FileManager::inspect_compression(&target_path)?;
        let space_savings_percent = compression_stats.space_savings_percent();
        let metadata = if version_info.is_supported() {
            Some(FileManager::inspect_metadata(&target_path)?)
        } else {
            None
        };

        Ok(SnapshotInspectionResponse {
            path: target_path,
            version_info,
            compression_stats,
            space_savings_percent,
            metadata,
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
pub async fn load_snapshot(
    state: tauri::State<'_, AppState>,
    request: LoadSnapshotRequest,
) -> Result<LoadSnapshotResponse, BulkHashError> {
    let target_path = validate_non_empty_path(&request.path, "path")?.to_owned();
    let password = request.password;
    let include_tree = request.include_tree;

    let (snapshot, file_count, hashed_file_count, error_count, total_size) =
        run_blocking(move || {
            let loaded = match password.as_ref() {
                Some(secret) => FileManager::open_file_with_password(&target_path, secret.as_str())?,
                None => FileManager::open_file(&target_path)?,
            };
            let tree = loaded.get_tree();
            let file_count = tree.file_count();
            let hashed_file_count = tree.hashed_file_count();
            let error_count = tree.error_count();
            let total_size = loaded
                .get_meta()
                .get_total_size()
                .unwrap_or_else(|| tree.total_size());
            Ok((loaded, file_count, hashed_file_count, error_count, total_size))
        })
        .await?;

    let root_name = snapshot.get_tree().name.clone();
    let meta = snapshot.get_meta().clone();
    let migration = snapshot.get_migration().cloned();
    let tree = include_tree.then(|| snapshot.get_tree().clone());

    let snapshot_id = state.insert_snapshot(Some(PathBuf::from(&request.path)), snapshot);
    let summary = state.get_snapshot_summary(snapshot_id)?;

    Ok(LoadSnapshotResponse {
        snapshot_id,
        summary,
        meta,
        root_name,
        file_count,
        hashed_file_count,
        error_count,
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
pub async fn save_snapshot(
    state: tauri::State<'_, AppState>,
    request: SaveSnapshotRequest,
) -> Result<SaveSnapshotResponse, BulkHashError> {
    let destination = validate_save_destination(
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
    let snapshot = state.get_snapshot(snapshot_id)?;

    let (saved_path, archive_file_size) = run_blocking(move || {
        let written_path = match destination {
            SaveDestination::Folder(folder) => FileManager::save_file_with_options(
                folder,
                snapshot.get_tree(),
                snapshot.get_meta(),
                &save_options,
            )?,
            SaveDestination::ExactFile(dest) => FileManager::save_file_to_path_with_options(
                dest,
                snapshot.get_tree(),
                snapshot.get_meta(),
                &save_options,
            )?,
        };
        let archive_file_size = fs::metadata(&written_path).ok().map(|meta| meta.len());
        Ok((written_path, archive_file_size))
    })
    .await?;

    let summary = if update_source_path {
        state.set_snapshot_source_path(snapshot_id, Some(saved_path.clone()))?
    } else {
        state.get_snapshot_summary(snapshot_id)?
    };

    Ok(SaveSnapshotResponse {
        snapshot_id,
        saved_path: saved_path.to_string_lossy().into_owned(),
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

/// Returns metadata, summary, aggregate counts, and migration details for a loaded snapshot.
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
    let snapshot = state.get_snapshot(snapshot_id)?;
    let summary = state.get_snapshot_summary(snapshot_id)?;
    let tree = snapshot.get_tree();
    let total_size = snapshot
        .get_meta()
        .get_total_size()
        .unwrap_or_else(|| tree.total_size());

    Ok(SnapshotDetailsResponse {
        snapshot_id,
        summary,
        meta: snapshot.get_meta().clone(),
        root_name: tree.name.clone(),
        file_count: tree.file_count(),
        hashed_file_count: tree.hashed_file_count(),
        error_count: tree.error_count(),
        total_size,
        migration: snapshot.get_migration().cloned(),
    })
}

/// Returns the complete [`DirectoryNode`] tree of a loaded snapshot.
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
) -> Result<DirectoryNode, BulkHashError> {
    let snapshot = state.get_snapshot(snapshot_id)?;
    run_blocking(move || Ok(snapshot.get_tree().clone())).await
}

/// Returns a single-level directory view (direct files + lightweight subdirectory summaries) for
/// lazy interactive tree exploration of a loaded snapshot.
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`] if `snapshot_id` is unknown, or
/// [`BulkHashError::PathNotFound`] if `relative_path` does not exist inside the snapshot.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn get_snapshot_directory(
    state: tauri::State<'_, AppState>,
    request: SnapshotDirectoryRequest,
) -> Result<SnapshotDirectoryView, BulkHashError> {
    let snapshot = state.get_snapshot(request.snapshot_id)?;
    let normalized = normalize_relative_path(&request.relative_path);
    let dir = snapshot
        .get_tree()
        .find_directory(&normalized)
        .ok_or_else(|| BulkHashError::PathNotFound(request.relative_path.clone()))?;

    let files = dir
        .files
        .iter()
        .map(|(name, entry)| SnapshotFileRow {
            name: name.clone(),
            relative_path: join_relative_path(&normalized, name),
            parent_path: normalized.clone(),
            entry: entry.clone(),
        })
        .collect();

    let sub_directories = dir
        .sub_directories
        .iter()
        .map(|(name, child)| SnapshotSubdirectoryRow {
            name: name.clone(),
            relative_path: join_relative_path(&normalized, name),
            direct_file_count: child.files.len(),
            direct_subdir_count: child.sub_directories.len(),
            total_file_count: child.file_count(),
            error_count: child.error_count(),
            total_size: child.total_size(),
        })
        .collect();

    Ok(SnapshotDirectoryView {
        snapshot_id: request.snapshot_id,
        name: dir.name.clone(),
        relative_path: normalized,
        files,
        sub_directories,
    })
}

/// Looks up a single file entry by relative path inside a loaded snapshot.
///
/// # Errors
///
/// Returns [`BulkHashError::SnapshotNotFound`] if `snapshot_id` is unknown,
/// [`BulkHashError::InvalidArgument`] if `relative_path` is empty, or
/// [`BulkHashError::FileNotFound`] if the file does not exist in the snapshot.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn get_snapshot_file(
    state: tauri::State<'_, AppState>,
    request: SnapshotFileRequest,
) -> Result<SnapshotFileRow, BulkHashError> {
    let _ = validate_non_empty_path(&request.relative_path, "relative_path")?;
    let snapshot = state.get_snapshot(request.snapshot_id)?;
    let normalized = normalize_relative_path(&request.relative_path);
    if normalized.is_empty() {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'relative_path' must point to a file inside the snapshot",
        )));
    }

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

/// Performs a stack-safe, paginated search over all files inside a loaded snapshot.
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
    let limit = request.limit;

    run_blocking(move || {
        let mut items = Vec::new();
        let mut total_matched = 0usize;
        let mut dir_paths: Vec<String> = vec![String::new()];
        let mut stack: Vec<(&DirectoryNode, usize)> = vec![(snapshot.get_tree(), 0)];

        while let Some((dir, dir_idx)) = stack.pop() {
            for (file_name, entry) in &dir.files {
                if errors_only && !entry.is_err() {
                    continue;
                }
                if let Some(ext) = ext_lower.as_deref()
                    && !file_matches_extension(file_name, ext)
                {
                    continue;
                }

                let parent_path = &dir_paths[dir_idx];
                let rel_path = join_relative_path(parent_path, file_name);
                if let Some(q) = query_lower.as_deref()
                    && !rel_path.to_lowercase().contains(q)
                {
                    continue;
                }

                let match_idx = total_matched;
                total_matched = total_matched.saturating_add(1);

                let within_page =
                    match_idx >= offset && limit.is_none_or(|max_items| items.len() < max_items);
                if within_page {
                    items.push(SnapshotFileRow {
                        name: file_name.clone(),
                        relative_path: rel_path,
                        parent_path: parent_path.clone(),
                        entry: entry.clone(),
                    });
                }
            }

            // Push subdirectories in reverse BTreeMap order so DFS visits entries in sorted order.
            for (child_name, child_dir) in dir.sub_directories.iter().rev() {
                let child_rel = join_relative_path(&dir_paths[dir_idx], child_name);
                let child_idx = dir_paths.len();
                dir_paths.push(child_rel);
                stack.push((child_dir, child_idx));
            }
        }

        let has_more = offset.saturating_add(items.len()) < total_matched;

        Ok(SearchSnapshotFilesResponse {
            snapshot_id,
            total_matched,
            offset,
            limit,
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
    request: EncryptSnapshotFileRequest,
) -> Result<MigrationReport, BulkHashError> {
    let source = validate_non_empty_path(&request.source_path, "source_path")?.to_owned();
    let destination =
        validate_non_empty_path(&request.destination_path, "destination_path")?.to_owned();
    let options = request.encryption.to_encryption_options()?;

    run_blocking(move || FileManager::encrypt_file(source, destination, &options)).await
}

/// Decrypts a password-protected `.hashed` archive on disk and writes an unencrypted `.hashed`
/// archive atomically to `destination_path` (safe even when `source_path == destination_path`).
///
/// # Errors
///
/// Propagates validation, decryption, or I/O errors from [`FileManager::decrypt_file`].
#[tauri::command]
pub async fn decrypt_snapshot_file(
    request: DecryptSnapshotFileRequest,
) -> Result<MigrationReport, BulkHashError> {
    let source = validate_non_empty_path(&request.source_path, "source_path")?.to_owned();
    let destination =
        validate_non_empty_path(&request.destination_path, "destination_path")?.to_owned();
    let password = request.password;

    run_blocking(move || FileManager::decrypt_file(source, destination, password.as_str())).await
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
    request: ReencryptSnapshotFileRequest,
) -> Result<MigrationReport, BulkHashError> {
    let source = validate_non_empty_path(&request.source_path, "source_path")?.to_owned();
    let destination =
        validate_non_empty_path(&request.destination_path, "destination_path")?.to_owned();
    let current_password = request.current_password;
    let new_options = request.new_encryption.to_encryption_options()?;

    run_blocking(move || {
        FileManager::reencrypt_file(source, destination, current_password.as_str(), &new_options)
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
    request: RecompressSnapshotFileRequest,
) -> Result<MigrationReport, BulkHashError> {
    let source = validate_non_empty_path(&request.source_path, "source_path")?.to_owned();
    let destination =
        validate_non_empty_path(&request.destination_path, "destination_path")?.to_owned();
    let compression = request.compression_level;
    let password = request.password;

    run_blocking(move || {
        FileManager::recompress_file_with_password(
            source,
            destination,
            compression,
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
    request: MigrateSnapshotFileRequest,
) -> Result<MigrationReport, BulkHashError> {
    let source = validate_non_empty_path(&request.source_path, "source_path")?.to_owned();
    let password = request.password;

    if request.in_place {
        if request.destination_path.is_some() {
            return Err(BulkHashError::InvalidArgument(String::from(
                "cannot specify 'destination_path' when 'in_place' is true",
            )));
        }
        let create_backup = request.create_backup;
        run_blocking(move || {
            FileManager::migrate_file_in_place_with_password(
                source,
                create_backup,
                password.as_deref_str(),
            )
        })
        .await
    } else {
        let dest = request
            .destination_path
            .as_deref()
            .ok_or_else(|| {
                BulkHashError::InvalidArgument(String::from(
                    "must specify 'destination_path' or set 'in_place' to true",
                ))
            })
            .and_then(|path| validate_non_empty_path(path, "destination_path"))?
            .to_owned();

        run_blocking(move || {
            FileManager::migrate_file_with_password(source, dest, password.as_deref_str())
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
