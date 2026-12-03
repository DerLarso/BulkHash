use crate::app::{
    commands::run_blocking,
    file_association::{
        FileAssociationActionResult, FileAssociationBackend, FileAssociationStatus,
        OpenedFileEntry, SystemFileAssociationBackend,
    },
    state::AppState,
};
use crate::core::io::bulk_hash_error::BulkHashError;
use std::sync::Arc;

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

/// Registers `.hashed` file association with `BulkHash` at user scope (no root/admin required on
/// Linux XDG or Windows `HKCU`).
///
/// # Errors
///
/// Returns [`BulkHashError::FileAssociationError`] if registration fails or is unsupported.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub async fn register_file_association(
    state: tauri::State<'_, AppState>,
) -> Result<FileAssociationActionResult, BulkHashError> {
    let backend = resolve_backend(&state);
    run_blocking(move || backend.register()).await
}

/// Removes `BulkHash`'s user-scope `.hashed` file association registration.
///
/// # Errors
///
/// Returns [`BulkHashError::FileAssociationError`] if unregistration fails or is unsupported.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub async fn unregister_file_association(
    state: tauri::State<'_, AppState>,
) -> Result<FileAssociationActionResult, BulkHashError> {
    let backend = resolve_backend(&state);
    run_blocking(move || backend.unregister()).await
}
