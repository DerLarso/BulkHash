use crate::app::{
    commands::{
        dto::{
            DialogFileFilter, DialogPathResponse, DialogPathsResponse, DialogSavePathResponse,
            ExportDialogFormat, PickFileRequest, PickFolderRequest, PickSnapshotFileRequest,
            RevealInFileManagerRequest, RevealInFileManagerResponse, SaveExportDialogRequest,
            SaveSnapshotDialogRequest,
        },
        normalize_relative_path, run_blocking, validate_non_empty_path,
    },
    info::SNAPSHOT_FILE_EXTENSION,
    state::AppState,
};
use crate::core::io::bulk_hash_error::BulkHashError;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::future::Future;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_opener::OpenerExt;

/// Human-readable OS file filter label used for all `.hashed` snapshot dialogs.
pub const SNAPSHOT_DIALOG_FILTER_NAME: &str = "BulkHash Snapshot (*.hashed)";

/// Default window title for [`pick_folder`].
pub const DEFAULT_PICK_FOLDER_TITLE: &str = "Select Folder";

/// Default window title for [`pick_snapshot_file`].
pub const DEFAULT_PICK_SNAPSHOT_TITLE: &str = "Open BulkHash Snapshot (.hashed)";

/// Default window title for [`pick_snapshot_files`].
pub const DEFAULT_PICK_SNAPSHOTS_TITLE: &str = "Open BulkHash Snapshots (.hashed)";

/// Default window title for [`pick_save_snapshot_file`].
pub const DEFAULT_SAVE_SNAPSHOT_TITLE: &str = "Save BulkHash Snapshot (.hashed)";

/// Default window title for [`pick_file`].
pub const DEFAULT_PICK_FILE_TITLE: &str = "Select File";

/// Native OS file dialog interaction mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeDialogMode {
    /// Strict single-directory selection (`pick_folder`).
    PickFolder,
    /// Strict single-file selection (`pick_file`).
    PickFile,
    /// Multi-file selection (`pick_files`).
    PickFiles,
    /// File save destination selection (`save_file`).
    SaveFile,
}

/// Normalized specification dispatched to the native OS file dialog backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeDialogSpec {
    pub mode: NativeDialogMode,
    pub title: String,
    pub filters: Vec<DialogFileFilter>,
    pub starting_directory: Option<PathBuf>,
    pub file_name: Option<String>,
    pub can_create_directories: Option<bool>,
}

/// Raw selection returned by a native OS file dialog before `BulkHash` post-selection validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawDialogResult {
    Cancelled,
    Single(PathBuf),
    Multiple(Vec<PathBuf>),
}

/// Injectable execution backend for native file dialogs.
///
/// Production builds use `tauri_plugin_dialog` directly. Automated tests can register a custom
/// [`DialogBackend`] on [`AppState`] via [`AppState::with_dialog_backend`] to inspect the exact
/// [`NativeDialogSpec`] and return deterministic mock selections without spawning OS GUI windows.
pub trait DialogBackend: fmt::Debug + Send + Sync + 'static {
    fn run(&self, spec: &NativeDialogSpec) -> Result<RawDialogResult, BulkHashError>;
}

// ---------------------------------------------------------------------------
// Zero-dependency async oneshot bridge for `tauri_plugin_dialog` callbacks
// ---------------------------------------------------------------------------

struct OneshotState<T> {
    value: Option<T>,
    closed: bool,
    waker: Option<Waker>,
}

struct DialogOneshotSender<T> {
    inner: Arc<Mutex<OneshotState<T>>>,
    sent: bool,
}

impl<T> DialogOneshotSender<T> {
    fn send(mut self, value: T) {
        self.sent = true;
        let waker = {
            let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            state.value = Some(value);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl<T> Drop for DialogOneshotSender<T> {
    fn drop(&mut self) {
        if self.sent {
            return;
        }
        let waker = {
            let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
            state.closed = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

struct DialogOneshotReceiver<T> {
    inner: Arc<Mutex<OneshotState<T>>>,
}

impl<T> Future for DialogOneshotReceiver<T> {
    type Output = Result<T, ()>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(value) = state.value.take() {
            return Poll::Ready(Ok(value));
        }
        if state.closed {
            return Poll::Ready(Err(()));
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

fn dialog_oneshot<T>() -> (DialogOneshotSender<T>, DialogOneshotReceiver<T>) {
    let inner = Arc::new(Mutex::new(OneshotState {
        value: None,
        closed: false,
        waker: None,
    }));
    (
        DialogOneshotSender {
            inner: Arc::clone(&inner),
            sent: false,
        },
        DialogOneshotReceiver { inner },
    )
}

// ---------------------------------------------------------------------------
// Dialog specification builders, filter normalization & post-selection checks
// ---------------------------------------------------------------------------

/// Builds OS-appropriate extension filter patterns for a canonical lowercase extension.
///
/// On Windows and macOS, OS file filters match extensions case-insensitively so only the canonical
/// lowercase extension is emitted (also ensuring Windows sets a clean default extension).
/// On Linux/BSD (`GTK3`), `GtkFileFilter` pattern matching is case-sensitive, so common case
/// variants (`ext`, `EXT`, `Ext`) are included with the canonical lowercase extension first.
#[must_use]
pub fn platform_extension_variants(canonical_lower_ext: &str) -> Vec<String> {
    let lower = canonical_lower_ext.to_ascii_lowercase();

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut variants = Vec::with_capacity(3);
        variants.push(lower.clone());

        let upper = lower.to_ascii_uppercase();
        if !variants.contains(&upper) {
            variants.push(upper);
        }

        let mut chars = lower.chars();
        if let Some(first) = chars.next() {
            let mut capitalized = String::with_capacity(lower.len());
            capitalized.extend(first.to_uppercase());
            capitalized.push_str(chars.as_str());
            if !variants.contains(&capitalized) {
                variants.push(capitalized);
            }
        }
        variants
    }

    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        vec![lower]
    }
}

/// Returns the strict `.hashed`-only filter list passed to snapshot open/save dialogs.
///
/// Intentionally omits any wildcard `"All Files (*.*)"` fallback filter.
#[must_use]
pub fn snapshot_dialog_filters() -> Vec<DialogFileFilter> {
    vec![DialogFileFilter {
        name: String::from(SNAPSHOT_DIALOG_FILTER_NAME),
        extensions: platform_extension_variants(SNAPSHOT_FILE_EXTENSION),
    }]
}

/// Returns the strict single-format filter list passed to [`pick_save_export_file`].
#[must_use]
pub fn export_dialog_filters(format: ExportDialogFormat) -> Vec<DialogFileFilter> {
    vec![DialogFileFilter {
        name: String::from(format.filter_name()),
        extensions: platform_extension_variants(format.extension()),
    }]
}

fn normalize_title(raw: Option<&str>, default_title: &str) -> Result<String, BulkHashError> {
    let Some(raw) = raw else {
        return Ok(String::from(default_title));
    };
    if raw.contains('\0') {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'title' must not contain NUL bytes",
        )));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        Ok(String::from(default_title))
    } else {
        Ok(trimmed.to_owned())
    }
}

/// Validates and normalizes an optional `default_directory` input string before resolving it on disk.
fn validate_optional_default_directory(
    raw: Option<String>,
) -> Result<Option<String>, BulkHashError> {
    let Some(dir) = raw else {
        return Ok(None);
    };
    if dir.trim().is_empty() {
        return Ok(None);
    }
    let _ = validate_non_empty_path(&dir, "default_directory")?;
    Ok(Some(dir))
}

/// Resolves a validated optional starting directory to an existing directory on disk.
///
/// If a remembered path points to an existing regular file, falls back to its parent directory.
/// If the path no longer exists (e.g. a deleted previously-used folder), checks its immediate
/// parent directory and otherwise returns `None` so the OS falls back cleanly to its default
/// directory instead of failing to open the picker.
fn resolve_starting_directory_fs(raw: Option<String>) -> Option<PathBuf> {
    let dir_str = raw?;
    let candidate: PathBuf = Path::new(&dir_str).components().collect();
    if candidate.as_os_str().is_empty() {
        return None;
    }

    if let Ok(meta) = fs::metadata(&candidate) {
        if meta.is_dir() {
            return Some(candidate);
        }
        if meta.is_file() {
            return candidate
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty() && parent.is_dir())
                .map(Path::to_path_buf);
        }
        return None;
    }

    candidate
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty() && parent.is_dir())
        .map(Path::to_path_buf)
}

/// Validates and normalizes a suggested save filename so it is strictly a bare file name (no path
/// separators or traversal segments) ending with `.{required_ext}`.
fn normalize_default_file_name(
    raw: Option<&str>,
    required_ext: &str,
) -> Result<Option<String>, BulkHashError> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    if raw.contains('\0') {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'default_file_name' must not contain NUL bytes",
        )));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'default_file_name' must be a file name without path separators",
        )));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'default_file_name' must not be '.' or '..'",
        )));
    }

    let path = Path::new(trimmed);
    let mut components = path.components();
    if !matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    ) {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'default_file_name' must be a single file name component",
        )));
    }

    let has_required_ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(required_ext));
    if has_required_ext {
        return Ok(Some(trimmed.to_owned()));
    }

    if trimmed
        .strip_prefix('.')
        .is_some_and(|rest| rest.eq_ignore_ascii_case(required_ext))
    {
        return Err(BulkHashError::InvalidArgument(format!(
            "'default_file_name' must include a file name before '.{required_ext}'"
        )));
    }

    let stem = trimmed.trim_end_matches('.');
    if stem.is_empty() {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'default_file_name' must contain characters other than '.'",
        )));
    }

    Ok(Some(format!("{stem}.{required_ext}")))
}

/// Validates caller-supplied extension filters for [`pick_file`], rejecting wildcards, empty
/// names/extensions, path separators, and control characters.
///
/// Returns `(os_filters, canonical_lowercase_allowed_extensions)`.
fn normalize_custom_filters(
    filters: Vec<DialogFileFilter>,
) -> Result<(Vec<DialogFileFilter>, Vec<String>), BulkHashError> {
    let mut os_filters = Vec::with_capacity(filters.len());
    let mut allowed_lower = Vec::new();
    let mut seen_allowed = HashSet::new();

    for filter in filters {
        if filter.name.contains('\0') {
            return Err(BulkHashError::InvalidArgument(String::from(
                "filter name must not contain NUL bytes",
            )));
        }
        let name = filter.name.trim();
        if name.is_empty() {
            return Err(BulkHashError::InvalidArgument(String::from(
                "filter name must not be empty",
            )));
        }
        if filter.extensions.is_empty() {
            return Err(BulkHashError::InvalidArgument(format!(
                "filter '{name}' must specify at least one extension"
            )));
        }

        let mut normalized_exts = Vec::new();
        let mut seen_filter_exts = HashSet::new();

        for raw_ext in filter.extensions {
            if raw_ext.contains('\0') {
                return Err(BulkHashError::InvalidArgument(String::from(
                    "filter extension must not contain NUL bytes",
                )));
            }
            let cleaned = raw_ext.trim().trim_start_matches('.');
            if cleaned.is_empty() {
                return Err(BulkHashError::InvalidArgument(format!(
                    "filter '{name}' contains an empty extension"
                )));
            }
            if cleaned.contains(['*', '?', '/', '\\', ' ', '\t', '\r', '\n'])
                || cleaned.chars().any(char::is_control)
            {
                return Err(BulkHashError::InvalidArgument(format!(
                    "filter '{name}' contains invalid extension '{raw_ext}'"
                )));
            }

            let canonical = cleaned.to_lowercase();
            if seen_allowed.insert(canonical.clone()) {
                allowed_lower.push(canonical.clone());
            }

            for variant in platform_extension_variants(&canonical) {
                if seen_filter_exts.insert(variant.clone()) {
                    normalized_exts.push(variant);
                }
            }
        }

        os_filters.push(DialogFileFilter {
            name: name.to_owned(),
            extensions: normalized_exts,
        });
    }

    Ok((os_filters, allowed_lower))
}

fn path_buf_to_validated_string(path: &Path) -> Result<String, BulkHashError> {
    let display = path.to_string_lossy().into_owned();
    let _ = validate_non_empty_path(&display, "path")?;
    Ok(display)
}

fn has_matching_extension(path: &Path, expected_lower: &str) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| crate::app::commands::file_matches_extension(name, expected_lower))
}

/// Strictly validates a folder returned by [`pick_folder`]: it must exist and be a real directory.
fn validate_selected_folder(path: &Path) -> Result<String, BulkHashError> {
    let display = path_buf_to_validated_string(path)?;
    let metadata = fs::metadata(path).map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            BulkHashError::PathNotFound(display.clone())
        } else {
            BulkHashError::from_io(err, display.clone())
        }
    })?;
    if !metadata.is_dir() {
        return Err(BulkHashError::NotADirectory(display));
    }
    Ok(display)
}

/// Strictly validates a `.hashed` snapshot file returned by [`pick_snapshot_file`] or
/// [`pick_snapshot_files`]: it must exist, be a regular file (never a directory), and carry the
/// `.hashed` extension (case-insensitive).
fn validate_selected_snapshot_file(path: &Path) -> Result<String, BulkHashError> {
    let display = path_buf_to_validated_string(path)?;
    let metadata = fs::metadata(path).map_err(|err| BulkHashError::from_io(err, display.clone()))?;
    if !metadata.is_file() {
        return Err(BulkHashError::NotAFile(display));
    }
    if !has_matching_extension(path, SNAPSHOT_FILE_EXTENSION) {
        return Err(BulkHashError::InvalidEnding(display));
    }
    Ok(display)
}

/// Validates and deduplicates multiple `.hashed` snapshot files while preserving selection order.
fn validate_selected_snapshot_files(paths: &[PathBuf]) -> Result<Vec<String>, BulkHashError> {
    let mut validated = Vec::with_capacity(paths.len());
    let mut seen = HashSet::with_capacity(paths.len());

    for path in paths {
        let verified = validate_selected_snapshot_file(path)?;
        if seen.insert(verified.clone()) {
            validated.push(verified);
        }
    }

    Ok(validated)
}

/// Strictly validates a single regular file returned by [`pick_file`]: it must exist, be a regular
/// file (never a directory), and match one of `allowed_extensions_lower` when non-empty.
fn validate_selected_regular_file(
    path: &Path,
    allowed_extensions_lower: &[String],
) -> Result<String, BulkHashError> {
    let display = path_buf_to_validated_string(path)?;
    let metadata = fs::metadata(path).map_err(|err| BulkHashError::from_io(err, display.clone()))?;
    if !metadata.is_file() {
        return Err(BulkHashError::NotAFile(display));
    }
    if !allowed_extensions_lower.is_empty()
        && !allowed_extensions_lower
            .iter()
            .any(|expected| has_matching_extension(path, expected))
    {
        return Err(BulkHashError::InvalidFileExtension {
            path: display,
            expected: allowed_extensions_lower.to_vec(),
        });
    }
    Ok(display)
}

/// Strictly validates a save destination returned by [`pick_save_snapshot_file`] or
/// [`pick_save_export_file`].
///
/// - Rejects existing directories (`NotAFile`).
/// - Preserves paths already ending in `.{required_ext}` (case-insensitive).
/// - Automatically appends `.{required_ext}` when the user omitted an extension altogether
///   (common in Linux `GTK` save dialogs).
/// - Rejects any explicit mismatched extension (`InvalidEnding` for `.hashed`,
///   `InvalidFileExtension` for exports).
/// - Verifies that the destination parent directory exists and is a directory.
fn validate_save_target_path(
    raw_path: PathBuf,
    required_ext: &str,
    is_snapshot: bool,
) -> Result<DialogSavePathResponse, BulkHashError> {
    let raw_display = path_buf_to_validated_string(&raw_path)?;

    let raw_exists = raw_path
        .try_exists()
        .map_err(|err| BulkHashError::from_io(err, raw_display.clone()))?;
    if raw_exists && raw_path.is_dir() {
        return Err(BulkHashError::NotAFile(raw_display));
    }

    let (resolved_path, extension_appended) = match raw_path.extension() {
        Some(ext) if ext.to_str().is_some_and(|e| e.eq_ignore_ascii_case(required_ext)) => {
            (raw_path, false)
        }
        Some(_) => {
            return if is_snapshot {
                Err(BulkHashError::InvalidEnding(raw_display))
            } else {
                Err(BulkHashError::InvalidFileExtension {
                    path: raw_display,
                    expected: vec![required_ext.to_owned()],
                })
            };
        }
        None => {
            let mut appended = OsString::from(raw_path.as_os_str());
            appended.push(".");
            appended.push(required_ext);
            (PathBuf::from(appended), true)
        }
    };

    let resolved_display = path_buf_to_validated_string(&resolved_path)?;
    let parent_dir = match resolved_path.parent() {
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

    let resolved_exists = resolved_path
        .try_exists()
        .map_err(|err| BulkHashError::from_io(err, resolved_display.clone()))?;
    if resolved_exists && resolved_path.is_dir() {
        return Err(BulkHashError::NotAFile(resolved_display));
    }

    Ok(DialogSavePathResponse {
        path: Some(resolved_display),
        cancelled: false,
        extension_appended,
        already_exists: resolved_exists,
    })
}

fn file_path_to_local_path(file_path: FilePath) -> Result<PathBuf, BulkHashError> {
    file_path.simplified().into_path().map_err(|err| {
        BulkHashError::DialogError(format!(
            "selected entry is not a local filesystem path: {err}"
        ))
    })
}

/// Executes a [`NativeDialogSpec`] either through the injected test [`DialogBackend`] (if
/// registered on [`AppState`]) or through `tauri_plugin_dialog`'s native OS explorer dialogs.
async fn execute_native_dialog<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    window: &tauri::WebviewWindow<R>,
    state: &AppState,
    spec: NativeDialogSpec,
) -> Result<RawDialogResult, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    if let Some(backend) = state.dialog_backend() {
        return run_blocking(move || backend.run(&spec)).await;
    }

    let mut builder = app.dialog().file().set_title(spec.title);

    #[cfg(any(windows, target_os = "macos"))]
    {
        builder = builder.set_parent(window);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = window;

    if let Some(dir) = spec.starting_directory {
        builder = builder.set_directory(dir);
    }
    if let Some(file_name) = spec.file_name {
        builder = builder.set_file_name(file_name);
    }
    if let Some(can_create) = spec.can_create_directories {
        builder = builder.set_can_create_directories(can_create);
    }
    for filter in &spec.filters {
        let exts: Vec<&str> = filter.extensions.iter().map(String::as_str).collect();
        builder = builder.add_filter(&filter.name, &exts);
    }

    match spec.mode {
        NativeDialogMode::PickFolder => {
            let (tx, rx) = dialog_oneshot::<Option<FilePath>>();
            builder.pick_folder(move |selected| tx.send(selected));
            match rx.await {
                Ok(Some(path)) => Ok(RawDialogResult::Single(file_path_to_local_path(path)?)),
                Ok(None) => Ok(RawDialogResult::Cancelled),
                Err(()) => Err(dialog_closed_error(state)),
            }
        }
        NativeDialogMode::PickFile => {
            let (tx, rx) = dialog_oneshot::<Option<FilePath>>();
            builder.pick_file(move |selected| tx.send(selected));
            match rx.await {
                Ok(Some(path)) => Ok(RawDialogResult::Single(file_path_to_local_path(path)?)),
                Ok(None) => Ok(RawDialogResult::Cancelled),
                Err(()) => Err(dialog_closed_error(state)),
            }
        }
        NativeDialogMode::PickFiles => {
            let (tx, rx) = dialog_oneshot::<Option<Vec<FilePath>>>();
            builder.pick_files(move |selected| tx.send(selected));
            match rx.await {
                Ok(Some(paths)) if !paths.is_empty() => {
                    let mut local_paths = Vec::with_capacity(paths.len());
                    for path in paths {
                        local_paths.push(file_path_to_local_path(path)?);
                    }
                    Ok(RawDialogResult::Multiple(local_paths))
                }
                Ok(_) => Ok(RawDialogResult::Cancelled),
                Err(()) => Err(dialog_closed_error(state)),
            }
        }
        NativeDialogMode::SaveFile => {
            let (tx, rx) = dialog_oneshot::<Option<FilePath>>();
            builder.save_file(move |selected| tx.send(selected));
            match rx.await {
                Ok(Some(path)) => Ok(RawDialogResult::Single(file_path_to_local_path(path)?)),
                Ok(None) => Ok(RawDialogResult::Cancelled),
                Err(()) => Err(dialog_closed_error(state)),
            }
        }
    }
}

fn dialog_closed_error(state: &AppState) -> BulkHashError {
    if state.is_shutting_down() {
        BulkHashError::AppShuttingDown
    } else {
        BulkHashError::DialogError(String::from(
            "native file dialog closed before returning a result",
        ))
    }
}

// ---------------------------------------------------------------------------
// Tauri IPC commands
// ---------------------------------------------------------------------------

/// Opens the native OS folder picker in strict single-directory mode.
///
/// Only a single existing directory can be selected — files cannot be picked in the OS dialog,
/// and the returned path is re-verified on disk (`is_dir()`) before returning to the frontend.
#[tauri::command]
pub async fn pick_folder<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: tauri::State<'_, AppState>,
    request: Option<PickFolderRequest>,
) -> Result<DialogPathResponse, BulkHashError> {
    let request = request.unwrap_or_default();
    let title = normalize_title(request.title.as_deref(), DEFAULT_PICK_FOLDER_TITLE)?;
    let default_dir_raw = validate_optional_default_directory(request.default_directory)?;
    let can_create_directories = request.can_create_directories;

    let starting_directory =
        run_blocking(move || Ok(resolve_starting_directory_fs(default_dir_raw))).await?;

    let spec = NativeDialogSpec {
        mode: NativeDialogMode::PickFolder,
        title,
        filters: Vec::new(),
        starting_directory,
        file_name: None,
        can_create_directories,
    };

    match execute_native_dialog(&app, &window, &state, spec).await? {
        RawDialogResult::Cancelled => Ok(DialogPathResponse::cancelled()),
        RawDialogResult::Single(path) => {
            let verified = run_blocking(move || validate_selected_folder(&path)).await?;
            Ok(DialogPathResponse::selected(verified))
        }
        RawDialogResult::Multiple(_) => Err(BulkHashError::DialogError(String::from(
            "folder picker unexpectedly returned multiple entries",
        ))),
    }
}

/// Opens the native OS file picker restricted strictly to a single `.hashed` snapshot archive.
///
/// Both the OS dialog filter (`*.hashed` only, without an `"All Files"` fallback) and Rust-side
/// post-selection validation enforce that only an existing regular `.hashed` file can be chosen.
#[tauri::command]
pub async fn pick_snapshot_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: tauri::State<'_, AppState>,
    request: Option<PickSnapshotFileRequest>,
) -> Result<DialogPathResponse, BulkHashError> {
    let request = request.unwrap_or_default();
    let title = normalize_title(request.title.as_deref(), DEFAULT_PICK_SNAPSHOT_TITLE)?;
    let default_dir_raw = validate_optional_default_directory(request.default_directory)?;

    let starting_directory =
        run_blocking(move || Ok(resolve_starting_directory_fs(default_dir_raw))).await?;

    let spec = NativeDialogSpec {
        mode: NativeDialogMode::PickFile,
        title,
        filters: snapshot_dialog_filters(),
        starting_directory,
        file_name: None,
        can_create_directories: None,
    };

    match execute_native_dialog(&app, &window, &state, spec).await? {
        RawDialogResult::Cancelled => Ok(DialogPathResponse::cancelled()),
        RawDialogResult::Single(path) => {
            let verified = run_blocking(move || validate_selected_snapshot_file(&path)).await?;
            Ok(DialogPathResponse::selected(verified))
        }
        RawDialogResult::Multiple(_) => Err(BulkHashError::DialogError(String::from(
            "single snapshot picker unexpectedly returned multiple entries",
        ))),
    }
}

/// Opens the native OS multi-file picker restricted strictly to `.hashed` snapshot archives.
///
/// Useful for loading multiple `.hashed` snapshots at once (for example, side-by-side comparison).
/// Every returned path is verified to exist, be a regular file, and have the `.hashed` extension.
#[tauri::command]
pub async fn pick_snapshot_files<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: tauri::State<'_, AppState>,
    request: Option<PickSnapshotFileRequest>,
) -> Result<DialogPathsResponse, BulkHashError> {
    let request = request.unwrap_or_default();
    let title = normalize_title(request.title.as_deref(), DEFAULT_PICK_SNAPSHOTS_TITLE)?;
    let default_dir_raw = validate_optional_default_directory(request.default_directory)?;

    let starting_directory =
        run_blocking(move || Ok(resolve_starting_directory_fs(default_dir_raw))).await?;

    let spec = NativeDialogSpec {
        mode: NativeDialogMode::PickFiles,
        title,
        filters: snapshot_dialog_filters(),
        starting_directory,
        file_name: None,
        can_create_directories: None,
    };

    match execute_native_dialog(&app, &window, &state, spec).await? {
        RawDialogResult::Cancelled => Ok(DialogPathsResponse::cancelled()),
        RawDialogResult::Multiple(paths) => {
            if paths.is_empty() {
                return Ok(DialogPathsResponse::cancelled());
            }
            let verified = run_blocking(move || validate_selected_snapshot_files(&paths)).await?;
            Ok(DialogPathsResponse::selected(verified))
        }
        RawDialogResult::Single(path) => {
            let verified = run_blocking(move || validate_selected_snapshot_file(&path)).await?;
            Ok(DialogPathsResponse::selected(vec![verified]))
        }
    }
}

/// Opens the native OS Save File dialog restricted strictly to `.hashed` snapshot destinations.
///
/// Ensures any suggested `default_file_name` ends with `.hashed`, applies the strict `.hashed` OS
/// filter, appends `.hashed` if the user omitted an extension entirely, and rejects mismatched
/// extensions (`BulkHashError::InvalidEnding`) or directories (`BulkHashError::NotAFile`).
#[tauri::command]
pub async fn pick_save_snapshot_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: tauri::State<'_, AppState>,
    request: Option<SaveSnapshotDialogRequest>,
) -> Result<DialogSavePathResponse, BulkHashError> {
    let request = request.unwrap_or_default();
    let title = normalize_title(request.title.as_deref(), DEFAULT_SAVE_SNAPSHOT_TITLE)?;
    let default_dir_raw = validate_optional_default_directory(request.default_directory)?;
    let file_name = normalize_default_file_name(
        request.default_file_name.as_deref(),
        SNAPSHOT_FILE_EXTENSION,
    )?;
    let can_create_directories = request.can_create_directories;

    let starting_directory =
        run_blocking(move || Ok(resolve_starting_directory_fs(default_dir_raw))).await?;

    let spec = NativeDialogSpec {
        mode: NativeDialogMode::SaveFile,
        title,
        filters: snapshot_dialog_filters(),
        starting_directory,
        file_name,
        can_create_directories,
    };

    match execute_native_dialog(&app, &window, &state, spec).await? {
        RawDialogResult::Cancelled => Ok(DialogSavePathResponse::cancelled()),
        RawDialogResult::Single(path) => {
            run_blocking(move || validate_save_target_path(path, SNAPSHOT_FILE_EXTENSION, true))
                .await
        }
        RawDialogResult::Multiple(_) => Err(BulkHashError::DialogError(String::from(
            "save snapshot dialog unexpectedly returned multiple entries",
        ))),
    }
}

/// Opens the native OS single-file picker for hashing an individual file or loading an ignore file.
///
/// Strictly rejects directories (`BulkHashError::NotAFile`). If optional `filters` are supplied,
/// both the OS filter list and post-selection validation enforce those exact extensions.
#[tauri::command]
pub async fn pick_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: tauri::State<'_, AppState>,
    request: Option<PickFileRequest>,
) -> Result<DialogPathResponse, BulkHashError> {
    let request = request.unwrap_or_default();
    let title = normalize_title(request.title.as_deref(), DEFAULT_PICK_FILE_TITLE)?;
    let default_dir_raw = validate_optional_default_directory(request.default_directory)?;
    let (filters, allowed_extensions) = normalize_custom_filters(request.filters)?;

    let starting_directory =
        run_blocking(move || Ok(resolve_starting_directory_fs(default_dir_raw))).await?;

    let spec = NativeDialogSpec {
        mode: NativeDialogMode::PickFile,
        title,
        filters,
        starting_directory,
        file_name: None,
        can_create_directories: None,
    };

    match execute_native_dialog(&app, &window, &state, spec).await? {
        RawDialogResult::Cancelled => Ok(DialogPathResponse::cancelled()),
        RawDialogResult::Single(path) => {
            let verified =
                run_blocking(move || validate_selected_regular_file(&path, &allowed_extensions))
                    .await?;
            Ok(DialogPathResponse::selected(verified))
        }
        RawDialogResult::Multiple(_) => Err(BulkHashError::DialogError(String::from(
            "single file picker unexpectedly returned multiple entries",
        ))),
    }
}

/// Opens the native OS Save File dialog strictly locked to a supported report export format
/// (`.md`, `.html`, `.csv`, or `.json`).
#[tauri::command]
pub async fn pick_save_export_file<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: tauri::State<'_, AppState>,
    request: SaveExportDialogRequest,
) -> Result<DialogSavePathResponse, BulkHashError> {
    let format = request.format;
    let required_ext = format.extension();
    let title = normalize_title(request.title.as_deref(), format.default_title())?;
    let default_dir_raw = validate_optional_default_directory(request.default_directory)?;
    let file_name =
        normalize_default_file_name(request.default_file_name.as_deref(), required_ext)?;
    let can_create_directories = request.can_create_directories;

    let starting_directory =
        run_blocking(move || Ok(resolve_starting_directory_fs(default_dir_raw))).await?;

    let spec = NativeDialogSpec {
        mode: NativeDialogMode::SaveFile,
        title,
        filters: export_dialog_filters(format),
        starting_directory,
        file_name,
        can_create_directories,
    };

    match execute_native_dialog(&app, &window, &state, spec).await? {
        RawDialogResult::Cancelled => Ok(DialogSavePathResponse::cancelled()),
        RawDialogResult::Single(path) => {
            run_blocking(move || validate_save_target_path(path, required_ext, false)).await
        }
        RawDialogResult::Multiple(_) => Err(BulkHashError::DialogError(String::from(
            "export save dialog unexpectedly returned multiple entries",
        ))),
    }
}

/// Resolves a file or directory target to reveal in the OS file manager.
///
/// When `relative_path` is provided, joins its validated segments onto `base_path` using native
/// path separators. If the joined target no longer exists (for example, a removed file in a diff)
/// while `base_path` still exists, falls back to the nearest existing ancestor directory up to
/// `base_path` and marks `fallback_to_parent = true`.
fn resolve_reveal_target(
    base_path: &str,
    relative_path: Option<&str>,
) -> Result<(PathBuf, bool), BulkHashError> {
    let base_validated = validate_non_empty_path(base_path, "path")?.to_owned();
    let base = PathBuf::from(&base_validated);

    let normalized_rel = match relative_path {
        Some(raw) if !raw.trim().is_empty() => {
            let norm = normalize_relative_path(raw, "relative_path")?;
            (!norm.is_empty()).then_some(norm)
        }
        _ => None,
    };

    if let Some(rel) = normalized_rel {
        let base_exists = base
            .try_exists()
            .map_err(|err| BulkHashError::from_io(err, base_validated.clone()))?;
        if !base_exists {
            return Err(BulkHashError::PathNotFound(base_validated));
        }
        let canon_base = std::fs::canonicalize(&base)
            .map_err(|err| BulkHashError::from_io(err, base_validated.clone()))?;

        let mut target = base.clone();
        for segment in rel.split('/') {
            if !segment.is_empty() {
                target.push(segment);
            }
        }
        let target_display = target.to_string_lossy().into_owned();
        if target
            .try_exists()
            .map_err(|err| BulkHashError::from_io(err, target_display.clone()))?
        {
            let canon_target = std::fs::canonicalize(&target)
                .map_err(|err| BulkHashError::from_io(err, target_display))?;
            if !canon_target.starts_with(&canon_base) {
                return Err(BulkHashError::InvalidArgument(String::from(
                    "relative_path resolves outside base path",
                )));
            }
            return Ok((canon_target, false));
        }

        // Fall back to the nearest existing parent directory within `base`.
        let mut cursor = target.parent();
        while let Some(parent) = cursor {
            if parent.try_exists().unwrap_or(false) && parent.is_dir() {
                let canon_parent = std::fs::canonicalize(parent).map_err(|err| {
                    BulkHashError::from_io(err, parent.to_string_lossy().into_owned())
                })?;
                if !canon_parent.starts_with(&canon_base) {
                    return Err(BulkHashError::InvalidArgument(String::from(
                        "relative_path resolves outside base path",
                    )));
                }
                return Ok((canon_parent, true));
            }
            if parent == base {
                break;
            }
            cursor = parent.parent();
        }

        if canon_base.is_dir() {
            return Ok((canon_base, true));
        }
        return Err(BulkHashError::PathNotFound(target_display));
    }

    let exists = base
        .try_exists()
        .map_err(|err| BulkHashError::from_io(err, base_validated.clone()))?;
    if !exists {
        return Err(BulkHashError::PathNotFound(base_validated));
    }
    let canon_base = std::fs::canonicalize(&base)
        .map_err(|err| BulkHashError::from_io(err, base_validated))?;
    Ok((canon_base, false))
}

/// Reveals a saved file or directory in the operating system's native file manager
/// (Windows Explorer, macOS Finder, or Linux file manager).
///
/// # Errors
///
/// Returns [`BulkHashError::AppShuttingDown`], [`BulkHashError::InvalidArgument`],
/// [`BulkHashError::PathNotFound`], or [`BulkHashError::DialogError`] if the OS file manager
/// fails to launch.
#[tauri::command]
pub async fn reveal_in_file_manager<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    request: RevealInFileManagerRequest,
) -> Result<RevealInFileManagerResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    let base_path = request.path;
    let relative_path = request.relative_path;
    let (resolved_path, fallback_to_parent) =
        run_blocking(move || resolve_reveal_target(&base_path, relative_path.as_deref())).await?;
    let revealed_display = resolved_path.to_string_lossy().into_owned();
    let is_dir = resolved_path.is_dir();

    if fallback_to_parent {
        app.opener()
            .open_path(revealed_display.clone(), None::<&str>)
            .map_err(|err| BulkHashError::DialogError(err.to_string()))?;
    } else if let Err(reveal_err) = app.opener().reveal_item_in_dir(&resolved_path) {
        if is_dir {
            app.opener()
                .open_path(revealed_display.clone(), None::<&str>)
                .map_err(|err| BulkHashError::DialogError(err.to_string()))?;
        } else {
            return Err(BulkHashError::DialogError(reveal_err.to_string()));
        }
    }

    Ok(RevealInFileManagerResponse {
        revealed_path: revealed_display,
        fallback_to_parent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestTempDir {
        path: PathBuf,
    }

    impl TestTempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "bulkhash_dialog_unit_{prefix}_{}_{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TestTempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn snapshot_filters_strictly_target_hashed_without_wildcards() {
        let filters = snapshot_dialog_filters();
        assert_eq!(filters.len(), 1);
        assert_eq!(filters[0].name, SNAPSHOT_DIALOG_FILTER_NAME);
        assert_eq!(filters[0].extensions.first().map(String::as_str), Some("hashed"));
        assert!(
            filters[0]
                .extensions
                .iter()
                .all(|ext| ext.eq_ignore_ascii_case("hashed") && !ext.contains('*'))
        );
    }

    #[test]
    fn normalize_default_file_name_enforces_extension_and_rejects_paths() {
        assert_eq!(
            normalize_default_file_name(None, "hashed").unwrap(),
            None
        );
        assert_eq!(
            normalize_default_file_name(Some("   "), "hashed").unwrap(),
            None
        );
        assert_eq!(
            normalize_default_file_name(Some("backup"), "hashed").unwrap(),
            Some(String::from("backup.hashed"))
        );
        assert_eq!(
            normalize_default_file_name(Some("project.v2"), "hashed").unwrap(),
            Some(String::from("project.v2.hashed"))
        );
        assert_eq!(
            normalize_default_file_name(Some("backup."), "hashed").unwrap(),
            Some(String::from("backup.hashed"))
        );
        assert_eq!(
            normalize_default_file_name(Some("backup.HASHED"), "hashed").unwrap(),
            Some(String::from("backup.HASHED"))
        );

        assert!(matches!(
            normalize_default_file_name(Some("sub/backup.hashed"), "hashed"),
            Err(BulkHashError::InvalidArgument(_))
        ));
        assert!(matches!(
            normalize_default_file_name(Some(r"sub\backup.hashed"), "hashed"),
            Err(BulkHashError::InvalidArgument(_))
        ));
        assert!(matches!(
            normalize_default_file_name(Some(".."), "hashed"),
            Err(BulkHashError::InvalidArgument(_))
        ));
        assert!(matches!(
            normalize_default_file_name(Some("..."), "hashed"),
            Err(BulkHashError::InvalidArgument(_))
        ));
        assert!(matches!(
            normalize_default_file_name(Some("bad\0name"), "hashed"),
            Err(BulkHashError::InvalidArgument(_))
        ));
        assert!(matches!(
            normalize_default_file_name(Some(".hashed"), "hashed"),
            Err(BulkHashError::InvalidArgument(_))
        ));
    }

    #[test]
    fn normalize_custom_filters_rejects_wildcards_and_empty_values() {
        let (filters, allowed) = normalize_custom_filters(vec![DialogFileFilter {
            name: String::from("Ignore Files"),
            extensions: vec![String::from(".txt"), String::from("IGNORE")],
        }])
        .expect("valid custom filters");

        assert_eq!(filters.len(), 1);
        assert_eq!(filters[0].name, "Ignore Files");
        assert_eq!(allowed, vec![String::from("txt"), String::from("ignore")]);

        assert!(matches!(
            normalize_custom_filters(vec![DialogFileFilter {
                name: String::from("All"),
                extensions: vec![String::from("*")],
            }]),
            Err(BulkHashError::InvalidArgument(_))
        ));
        assert!(matches!(
            normalize_custom_filters(vec![DialogFileFilter {
                name: String::from("   "),
                extensions: vec![String::from("txt")],
            }]),
            Err(BulkHashError::InvalidArgument(_))
        ));
        assert!(matches!(
            normalize_custom_filters(vec![DialogFileFilter {
                name: String::from("Empty"),
                extensions: Vec::new(),
            }]),
            Err(BulkHashError::InvalidArgument(_))
        ));
    }

    #[test]
    fn resolve_starting_directory_handles_dir_file_and_missing_gracefully() {
        let dir = TestTempDir::new("start_dir");
        let file = dir.path().join("sample.hashed");
        fs::write(&file, b"zip").expect("write file");

        assert_eq!(
            resolve_starting_directory_fs(Some(dir.path().to_string_lossy().into_owned())),
            Some(dir.path().to_path_buf())
        );
        assert_eq!(
            resolve_starting_directory_fs(Some(file.to_string_lossy().into_owned())),
            Some(dir.path().to_path_buf())
        );

        let missing_child = dir.path().join("deleted_subfolder");
        assert_eq!(
            resolve_starting_directory_fs(Some(missing_child.to_string_lossy().into_owned())),
            Some(dir.path().to_path_buf())
        );

        let missing_deep = dir.path().join("gone_parent").join("gone_child");
        assert_eq!(
            resolve_starting_directory_fs(Some(missing_deep.to_string_lossy().into_owned())),
            None
        );
    }

    #[test]
    fn validators_strictly_enforce_folder_and_hashed_rules() {
        let dir = TestTempDir::new("validators");
        let sub_dir = dir.path().join("folder");
        fs::create_dir_all(&sub_dir).expect("create subfolder");

        let hashed_file = dir.path().join("snap.hashed");
        let upper_hashed = dir.path().join("SNAP2.HASHED");
        let txt_file = dir.path().join("notes.txt");
        fs::write(&hashed_file, b"snap").expect("write hashed");
        fs::write(&upper_hashed, b"snap2").expect("write upper hashed");
        fs::write(&txt_file, b"notes").expect("write txt");

        // Folder validator accepts directories and rejects files / missing paths
        assert!(validate_selected_folder(&sub_dir).is_ok());
        assert!(matches!(
            validate_selected_folder(&hashed_file),
            Err(BulkHashError::NotADirectory(_))
        ));
        assert!(matches!(
            validate_selected_folder(&dir.path().join("nope")),
            Err(BulkHashError::PathNotFound(_))
        ));

        // Snapshot validator accepts .hashed/.HASHED files and rejects folders / .txt / missing
        assert!(validate_selected_snapshot_file(&hashed_file).is_ok());
        assert!(validate_selected_snapshot_file(&upper_hashed).is_ok());
        assert!(matches!(
            validate_selected_snapshot_file(&sub_dir),
            Err(BulkHashError::NotAFile(_))
        ));
        assert!(matches!(
            validate_selected_snapshot_file(&txt_file),
            Err(BulkHashError::InvalidEnding(_))
        ));
        assert!(matches!(
            validate_selected_snapshot_file(&dir.path().join("missing.hashed")),
            Err(BulkHashError::FileNotFound(_))
        ));

        // Save target validator appends .hashed when omitted, rejects wrong extensions & folders
        let appended = validate_save_target_path(dir.path().join("fresh"), "hashed", true)
            .expect("append .hashed");
        assert_eq!(
            appended.path.as_deref(),
            Some(dir.path().join("fresh.hashed").to_string_lossy().as_ref())
        );
        assert!(appended.extension_appended);
        assert!(!appended.already_exists);

        let appended_existing =
            validate_save_target_path(dir.path().join("snap"), "hashed", true)
                .expect("append existing .hashed");
        assert!(appended_existing.extension_appended);
        assert!(appended_existing.already_exists);

        assert!(matches!(
            validate_save_target_path(dir.path().join("wrong.txt"), "hashed", true),
            Err(BulkHashError::InvalidEnding(_))
        ));
        assert!(matches!(
            validate_save_target_path(sub_dir, "hashed", true),
            Err(BulkHashError::NotAFile(_))
        ));
    }

    #[test]
    fn dialog_oneshot_delivers_value_and_handles_dropped_sender() {
        let (tx, rx) = dialog_oneshot::<i32>();
        tx.send(42);
        assert_eq!(tauri::async_runtime::block_on(rx), Ok(42));

        let (tx_drop, rx_drop) = dialog_oneshot::<i32>();
        drop(tx_drop);
        assert_eq!(tauri::async_runtime::block_on(rx_drop), Err(()));
    }

    #[test]
    fn resolve_reveal_target_handles_direct_nested_and_deleted_paths() {
        let dir = TestTempDir::new("reveal_target");
        let sub_dir = dir.path().join("src").join("nested");
        fs::create_dir_all(&sub_dir).expect("create nested subdir");
        let file = sub_dir.join("engine.dll");
        fs::write(&file, b"binary").expect("write file");

        let root_str = dir.path().to_string_lossy().into_owned();
        let file_str = file.to_string_lossy().into_owned();

        let canon_file = fs::canonicalize(&file).expect("canonicalize file");
        let canon_sub_dir = fs::canonicalize(&sub_dir).expect("canonicalize sub_dir");

        // Direct existing file
        let (direct_path, direct_fallback) =
            resolve_reveal_target(&file_str, None).expect("resolve direct file");
        assert_eq!(direct_path, canon_file);
        assert!(!direct_fallback);

        // Existing nested relative path
        let (nested_path, nested_fallback) =
            resolve_reveal_target(&root_str, Some("src/nested/engine.dll"))
                .expect("resolve nested file");
        assert_eq!(nested_path, canon_file);
        assert!(!nested_fallback);

        // Missing file inside existing nested directory falls back to nearest parent dir
        let (fallback_path, used_fallback) =
            resolve_reveal_target(&root_str, Some("src/nested/deleted.dll"))
                .expect("fallback to existing parent");
        assert_eq!(fallback_path, canon_sub_dir);
        assert!(used_fallback);

        // Path traversal in relative_path is rejected
        assert!(matches!(
            resolve_reveal_target(&root_str, Some("../outside.txt")),
            Err(BulkHashError::InvalidArgument(_))
        ));

        // Direct missing file returns PathNotFound
        let missing_direct = dir.path().join("nope.hashed").to_string_lossy().into_owned();
        assert!(matches!(
            resolve_reveal_target(&missing_direct, None),
            Err(BulkHashError::PathNotFound(_))
        ));
    }
}
