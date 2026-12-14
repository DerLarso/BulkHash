pub mod dialog;
pub mod diff;
pub mod dto;
pub mod export;
pub mod file_association;
pub mod notification;
pub mod scan;
pub mod settings;
pub mod snapshot;

pub use dialog::{
    DEFAULT_PICK_FILE_TITLE, DEFAULT_PICK_FOLDER_TITLE, DEFAULT_PICK_SNAPSHOT_TITLE,
    DEFAULT_PICK_SNAPSHOTS_TITLE, DEFAULT_SAVE_SNAPSHOT_TITLE, DialogBackend, NativeDialogMode,
    NativeDialogSpec, RawDialogResult, SNAPSHOT_DIALOG_FILTER_NAME, export_dialog_filters,
    pick_file, pick_folder, pick_save_export_file, pick_save_snapshot_file, pick_snapshot_file,
    pick_snapshot_files, platform_extension_variants, reveal_in_file_manager,
    snapshot_dialog_filters,
};
pub use diff::{
    check_integrity, check_live_integrity, clear_diffs, close_diff, compare_live_folder,
    compare_snapshots, find_duplicates, get_diff_directory, get_diff_file_detail,
    get_diff_folder_storage_stats, get_diff_statistics, get_diff_summary, get_diff_tree,
    list_loaded_diffs, precheck_diff, precheck_live_compare, query_diff_files, reclassify_diff,
};
pub use dto::*;
pub use export::{
    DEFAULT_PREVIEW_MAX_DATA_ENTRIES, DEFAULT_PREVIEW_MAX_ENTRIES_PER_SECTION, export_diff_csv,
    export_diff_html, export_diff_json, export_diff_markdown, preview_diff_csv, preview_diff_html,
    preview_diff_json, preview_diff_markdown,
};
pub use file_association::{
    ClassifiedPathEntry, classify_paths, get_file_association_status, take_pending_open_files,
};
pub use notification::{
    get_notification_permission, get_notification_settings, request_notification_permission,
    send_notification, send_test_notification, update_notification_settings,
};
pub use scan::{
    cancel_all_scans, cancel_scan, hash_single_file, list_active_scans, pause_scan, resume_scan,
    scan_directory, toggle_pause_scan,
};
pub use settings::{
    add_recent_file, clear_recent_files, get_settings, get_settings_info, list_recent_files,
    prune_missing_recent_files, reload_settings, remove_recent_file, reset_settings,
    toggle_pin_recent_file, update_settings,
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
use std::path::{Component, Path, PathBuf};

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

fn has_parent_dir_segment(path: &str) -> bool {
    Path::new(path)
        .components()
        .any(|component| matches!(component, Component::ParentDir))
        || path.split(['/', '\\']).any(|segment| segment == "..")
}

/// Validates that a caller-supplied path string is not empty or whitespace-only, contains no NUL
/// bytes, and contains no parent-directory (`..`) traversal segments, while returning the raw
/// string verbatim (preserving intentional leading/trailing whitespace in real filenames).
pub(crate) fn validate_non_empty_path<'a>(
    path: &'a str,
    field_name: &str,
) -> Result<&'a str, BulkHashError> {
    if path.trim().is_empty() {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not be empty"
        )));
    }
    if path.contains('\0') {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not contain NUL bytes"
        )));
    }
    if has_parent_dir_segment(path) {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not contain '..' path traversal segments"
        )));
    }
    Ok(path)
}

/// Validates all `ignore_files` paths inside an [`IgnoreConfigRequest`] without performing
/// blocking filesystem I/O.
pub(crate) fn validate_ignore_config(
    config: &IgnoreConfigRequest,
    field_name: &str,
) -> Result<(), BulkHashError> {
    for path in &config.ignore_files {
        let _ = validate_non_empty_path(path, field_name)?;
    }
    Ok(())
}

/// Pure, non-blocking validation of save destination arguments (mutual exclusion, non-empty,
/// `..` traversal rejection, and `.hashed` extension check).
///
/// Pair with [`verify_save_destination_fs`] inside [`run_blocking`] before writing to disk.
pub(crate) fn parse_save_destination(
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
            Ok(Some(SaveDestination::Folder(PathBuf::from(dir_raw))))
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
            Ok(Some(SaveDestination::ExactFile(dest_path)))
        }
    }
}

/// Blocking filesystem existence and directory-type verification for a parsed [`SaveDestination`].
///
/// Must only be invoked inside [`run_blocking`].
pub(crate) fn verify_save_destination_fs(dest: &SaveDestination) -> Result<(), BulkHashError> {
    match dest {
        SaveDestination::Folder(dir_path) => {
            let dir_display = dir_path.to_string_lossy().into_owned();
            let exists = dir_path
                .try_exists()
                .map_err(|err| BulkHashError::from_io(err, dir_display.clone()))?;
            if !exists {
                return Err(BulkHashError::PathNotFound(dir_display));
            }
            if !dir_path.is_dir() {
                return Err(BulkHashError::NotADirectory(dir_display));
            }
            Ok(())
        }
        SaveDestination::ExactFile(dest_path) => {
            let file_display = dest_path.to_string_lossy().into_owned();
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
                .map_err(|err| BulkHashError::from_io(err, file_display.clone()))?;
            if dest_exists && dest_path.is_dir() {
                return Err(BulkHashError::NotAFile(file_display));
            }

            Ok(())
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
/// in a single iterative, stack-safe streaming pass (matching `FileManager`'s plaintext
/// `tree.json` hash).
pub(crate) fn compute_tree_sha256(tree: &DirectoryNode) -> Result<String, BulkHashError> {
    let mut sink = Sha256Sink(Sha256::new());
    tree.write_json_to(&mut sink)?;
    Ok(hex::encode(sink.0.finalize()))
}

/// Normalizes a relative path inside a snapshot or diff tree to canonical `/`-separated form,
/// rejecting NUL bytes and `..` parent-directory traversal segments.
pub(crate) fn normalize_relative_path(
    raw: &str,
    field_name: &str,
) -> Result<String, BulkHashError> {
    if raw.contains('\0') {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not contain NUL bytes"
        )));
    }
    let mut out = String::new();
    for segment in raw.split(['/', '\\']) {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(BulkHashError::InvalidArgument(format!(
                "'{field_name}' must not contain '..' path traversal segments"
            )));
        }
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(segment);
    }
    Ok(out)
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

/// Zero-allocation case-insensitive extension match against an already-lowercased extension filter.
pub(crate) fn file_matches_extension(name: &str, normalized_ext_lower: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            if ext.is_ascii() && normalized_ext_lower.is_ascii() {
                ext.eq_ignore_ascii_case(normalized_ext_lower)
            } else {
                ext.chars()
                    .flat_map(char::to_lowercase)
                    .eq(normalized_ext_lower.chars())
            }
        })
}

/// Zero-allocation case-insensitive substring match against an already-lowercased needle.
///
/// Uses a byte-slice fast path when both inputs are ASCII and an allocation-free Unicode
/// `char::to_lowercase` iterator lookahead otherwise.
pub(crate) fn contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }

    if haystack.is_ascii() && needle_lower.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        let Some((&first, rest)) = n.split_first() else {
            return true;
        };
        return h.windows(n.len()).any(|window| {
            window[0].to_ascii_lowercase() == first && window[1..].eq_ignore_ascii_case(rest)
        });
    }

    let mut needle_chars = needle_lower.chars();
    let Some(first_needle) = needle_chars.next() else {
        return true;
    };

    let mut h_iter = haystack.chars().flat_map(char::to_lowercase);
    while let Some(hc) = h_iter.next() {
        if hc == first_needle {
            let mut lookahead = h_iter.clone();
            if needle_chars.clone().all(|nc| lookahead.next() == Some(nc)) {
                return true;
            }
        }
    }
    false
}
