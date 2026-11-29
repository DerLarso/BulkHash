pub mod diff;
pub mod dto;
pub mod scan;
pub mod snapshot;

pub use diff::{
    check_integrity, check_live_integrity, clear_diffs, close_diff, compare_live_folder,
    compare_snapshots, find_duplicates, get_diff_directory, get_diff_file_detail,
    get_diff_folder_storage_stats, get_diff_statistics, get_diff_summary, get_diff_tree,
    list_loaded_diffs, precheck_diff, precheck_live_compare, query_diff_files, reclassify_diff,
};
pub use dto::*;
pub use scan::{
    cancel_all_scans, cancel_scan, hash_single_file, list_active_scans, pause_scan, resume_scan,
    scan_directory, toggle_pause_scan,
};
pub use snapshot::{
    clear_snapshots, close_snapshot, decrypt_snapshot_file, encrypt_snapshot_file,
    get_snapshot_details, get_snapshot_directory, get_snapshot_file, get_snapshot_tree,
    inspect_snapshot, list_loaded_snapshots, load_snapshot, migrate_snapshot_file,
    recompress_snapshot_file, reencrypt_snapshot_file, save_snapshot, search_snapshot_files,
};

use crate::app::{
    info::{AppInfo, AppStatus, SNAPSHOT_FILE_EXTENSION},
    state::AppState,
};
use crate::core::io::{bulk_hash_error::BulkHashError, directory_node::DirectoryNode};
use sha2::{Digest, Sha256};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Lightweight IPC connectivity check for the desktop frontend.
#[tauri::command]
#[must_use]
pub const fn ping() -> &'static str {
    "pong"
}

/// Returns application identity, host platform info, supported hashing/format capabilities, and
/// resolved OS application directories.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn get_app_info(state: tauri::State<'_, AppState>) -> AppInfo {
    state.app_info()
}

/// Returns a live runtime status snapshot (initialization state, uptime, active scans, loaded
/// snapshots, loaded diffs, and pending startup paths).
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn get_app_status(state: tauri::State<'_, AppState>) -> AppStatus {
    state.app_status()
}

/// Drains and returns any queued startup paths (e.g. `.hashed` files or directories passed via
/// file association or OS context menu) in FIFO order.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn take_startup_paths(state: tauri::State<'_, AppState>) -> Vec<String> {
    state
        .take_startup_paths()
        .into_iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect()
}

// ---------------------------------------------------------------------------
// Shared internal command helpers
// ---------------------------------------------------------------------------

pub(crate) enum SaveDestination {
    Folder(PathBuf),
    ExactFile(PathBuf),
}

/// Executes a blocking CPU/I/O closure on Tauri's async blocking pool without stalling the main
/// UI/IPC thread.
pub(crate) async fn run_blocking<T, F>(task: F) -> Result<T, BulkHashError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, BulkHashError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task).await?
}

/// Validates that a caller-supplied path string is not empty or whitespace-only, while returning
/// the raw string verbatim (preserving intentional leading/trailing whitespace in real filenames).
pub(crate) fn validate_non_empty_path<'a>(
    path: &'a str,
    field_name: &str,
) -> Result<&'a str, BulkHashError> {
    if path.trim().is_empty() {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not be empty"
        )));
    }
    Ok(path)
}

/// Validates mutual exclusion, `.hashed` extension, and target parent/folder existence prior to
/// running potentially expensive scan or save operations.
pub(crate) fn validate_save_destination(
    folder: Option<&str>,
    exact_file: Option<&str>,
    folder_field: &str,
    file_field: &str,
    require_one: bool,
) -> Result<Option<SaveDestination>, BulkHashError> {
    match (folder, exact_file) {
        (Some(_), Some(_)) => Err(BulkHashError::InvalidArgument(format!(
            "cannot specify both '{folder_field}' and '{file_field}'"
        ))),
        (None, None) => {
            if require_one {
                Err(BulkHashError::InvalidArgument(format!(
                    "must specify either '{folder_field}' or '{file_field}'"
                )))
            } else {
                Ok(None)
            }
        }
        (Some(dir_str), None) => {
            let dir_raw = validate_non_empty_path(dir_str, folder_field)?;
            let dir_path = PathBuf::from(dir_raw);
            let exists = dir_path
                .try_exists()
                .map_err(|err| BulkHashError::from_io(err, dir_raw))?;
            if !exists {
                return Err(BulkHashError::PathNotFound(dir_raw.to_owned()));
            }
            if !dir_path.is_dir() {
                return Err(BulkHashError::NotADirectory(dir_raw.to_owned()));
            }
            Ok(Some(SaveDestination::Folder(dir_path)))
        }
        (None, Some(file_str)) => {
            let file_raw = validate_non_empty_path(file_str, file_field)?;
            let dest_path = PathBuf::from(file_raw);
            let has_valid_ext = dest_path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case(SNAPSHOT_FILE_EXTENSION));
            if !has_valid_ext {
                return Err(BulkHashError::InvalidEnding(file_raw.to_owned()));
            }

            let parent_dir = match dest_path.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => parent,
                _ => Path::new("."),
            };
            let parent_display = parent_dir.to_string_lossy().into_owned();
            let parent_exists = parent_dir
                .try_exists()
                .map_err(|err| BulkHashError::from_io(err, parent_display.clone()))?;
            if !parent_exists {
                return Err(BulkHashError::PathNotFound(parent_display));
            }
            if !parent_dir.is_dir() {
                return Err(BulkHashError::NotADirectory(parent_display));
            }

            let dest_exists = dest_path
                .try_exists()
                .map_err(|err| BulkHashError::from_io(err, file_raw))?;
            if dest_exists && dest_path.is_dir() {
                return Err(BulkHashError::NotAFile(file_raw.to_owned()));
            }

            Ok(Some(SaveDestination::ExactFile(dest_path)))
        }
    }
}

struct Sha256Sink(Sha256);

impl Write for Sha256Sink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Computes the canonical hex SHA-256 digest of a [`DirectoryNode`]'s compact JSON representation
/// in a streaming pass (matching `FileManager`'s plaintext `tree.json` hash).
pub(crate) fn compute_tree_sha256(tree: &DirectoryNode) -> Result<String, BulkHashError> {
    let mut sink = Sha256Sink(Sha256::new());
    serde_json::to_writer(&mut sink, tree)?;
    Ok(hex::encode(sink.0.finalize()))
}

pub(crate) fn normalize_relative_path(raw: &str) -> String {
    let mut out = String::new();
    for segment in raw
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty() && *segment != ".")
    {
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(segment);
    }
    out
}

pub(crate) fn join_relative_path(parent: &str, child: &str) -> String {
    if parent.is_empty() {
        child.to_owned()
    } else {
        let mut combined = String::with_capacity(parent.len() + 1 + child.len());
        combined.push_str(parent);
        combined.push('/');
        combined.push_str(child);
        combined
    }
}

pub(crate) fn parent_relative_path(relative_path: &str) -> String {
    match relative_path.rsplit_once('/') {
        Some((parent, _)) => parent.to_owned(),
        None => String::new(),
    }
}

pub(crate) fn normalize_extension_filter(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim().trim_start_matches('.');
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

pub(crate) fn normalize_search_query(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

pub(crate) fn file_matches_extension(name: &str, normalized_ext_lower: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.to_lowercase() == normalized_ext_lower)
}
