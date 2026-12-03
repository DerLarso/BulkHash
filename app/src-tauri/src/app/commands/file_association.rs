use crate::app::{
    commands::run_blocking,
    file_association::{
        FileAssociationBackend, FileAssociationStatus, OpenedFileEntry, OpenedPathKind,
        SystemFileAssociationBackend, is_snapshot_path,
    },
    state::AppState,
};
use crate::core::io::bulk_hash_error::BulkHashError;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

const MAX_CLASSIFY_PATHS: usize = 256;

/// Lightweight classification of a filesystem path (e.g. from native Drag & Drop events).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClassifiedPathEntry {
    pub path: String,
    pub kind: OpenedPathKind,
    pub is_snapshot: bool,
    pub exists: bool,
}

fn classify_single_path(raw: &str) -> ClassifiedPathEntry {
    let path = PathBuf::from(raw);
    let exists = path.try_exists().unwrap_or(false);
    let is_dir = exists && path.is_dir();
    let is_snapshot = !is_dir && is_snapshot_path(&path);
    let kind = if is_dir {
        OpenedPathKind::Directory
    } else if is_snapshot {
        OpenedPathKind::Snapshot
    } else {
        OpenedPathKind::File
    };

    ClassifiedPathEntry {
        path: raw.to_owned(),
        kind,
        is_snapshot,
        exists,
    }
}

fn resolve_backend(state: &AppState) -> Arc<dyn FileAssociationBackend> {
    state
        .file_association_backend()
        .unwrap_or_else(|| Arc::new(SystemFileAssociationBackend))
}

/// Drains and returns all queued externally opened files and directories (from cold-start CLI
/// arguments, single-instance forwarding, or macOS `RunEvent::Opened`) as structured entries in
/// FIFO order.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
#[must_use]
pub fn take_pending_open_files(state: tauri::State<'_, AppState>) -> Vec<OpenedFileEntry> {
    state.take_pending_open_files()
}

/// Inspects the current OS-level `.hashed` file association registration status.
///
/// # Errors
///
/// Returns [`BulkHashError::FileAssociationError`] if the host OS state cannot be queried.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub async fn get_file_association_status(
    state: tauri::State<'_, AppState>,
) -> Result<FileAssociationStatus, BulkHashError> {
    let backend = resolve_backend(&state);
    run_blocking(move || backend.status()).await
}

/// Classifies up to 256 raw filesystem paths (e.g. from native window Drag & Drop) into
/// snapshots (`.hashed`), directories, or regular files along with existence checks.
///
/// Empty or NUL-containing entries are skipped and duplicates are deduplicated in input order.
///
/// # Errors
///
/// Returns [`BulkHashError::TauriError`] only if the blocking worker pool fails to join.
#[tauri::command]
pub async fn classify_paths(paths: Vec<String>) -> Result<Vec<ClassifiedPathEntry>, BulkHashError> {
    run_blocking(move || {
        let mut seen = HashSet::with_capacity(paths.len().min(MAX_CLASSIFY_PATHS));
        let mut classified = Vec::with_capacity(paths.len().min(MAX_CLASSIFY_PATHS));

        for raw in paths {
            if classified.len() >= MAX_CLASSIFY_PATHS {
                break;
            }
            if raw.trim().is_empty() || raw.contains('\0') {
                continue;
            }
            if seen.insert(raw.clone()) {
                classified.push(classify_single_path(&raw));
            }
        }

        Ok(classified)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "bulkhash-classify-{label}-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp test dir");
            Self(path)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn classify_single_path_identifies_directory_snapshot_file_and_missing() {
        let dir = TempDirGuard::new("single");
        let sub = dir.path().join("project");
        fs::create_dir(&sub).expect("create subdir");

        let snap = dir.path().join("backup.hashed");
        fs::write(&snap, b"placeholder").expect("create snapshot");

        let plain = dir.path().join("notes.txt");
        fs::write(&plain, b"hello").expect("create plain file");

        let missing = dir.path().join("missing.hashed");

        let sub_entry = classify_single_path(&sub.to_string_lossy());
        assert_eq!(sub_entry.kind, OpenedPathKind::Directory);
        assert!(!sub_entry.is_snapshot);
        assert!(sub_entry.exists);

        let snap_entry = classify_single_path(&snap.to_string_lossy());
        assert_eq!(snap_entry.kind, OpenedPathKind::Snapshot);
        assert!(snap_entry.is_snapshot);
        assert!(snap_entry.exists);

        let plain_entry = classify_single_path(&plain.to_string_lossy());
        assert_eq!(plain_entry.kind, OpenedPathKind::File);
        assert!(!plain_entry.is_snapshot);
        assert!(plain_entry.exists);

        let missing_entry = classify_single_path(&missing.to_string_lossy());
        assert_eq!(missing_entry.kind, OpenedPathKind::Snapshot);
        assert!(missing_entry.is_snapshot);
        assert!(!missing_entry.exists);
    }

    #[test]
    fn classify_paths_command_deduplicates_and_skips_invalid_entries() {
        let dir = TempDirGuard::new("batch");
        let snap = dir.path().join("archive.HASHED");
        fs::write(&snap, b"data").expect("create snapshot");
        let snap_str = snap.to_string_lossy().into_owned();

        let result = tauri::async_runtime::block_on(classify_paths(vec![
            String::new(),
            String::from("   "),
            String::from("bad\0path"),
            snap_str.clone(),
            snap_str.clone(),
            dir.path().to_string_lossy().into_owned(),
        ]))
        .expect("classify_paths");

        assert_eq!(result.len(), 2);
        assert_eq!(result[0].path, snap_str);
        assert_eq!(result[0].kind, OpenedPathKind::Snapshot);
        assert!(result[0].is_snapshot);
        assert_eq!(result[1].kind, OpenedPathKind::Directory);
    }
}
