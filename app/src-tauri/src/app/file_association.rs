use crate::app::{
    info::{DEFAULT_APP_IDENTIFIER, MAIN_WINDOW_LABEL, SNAPSHOT_FILE_EXTENSION},
    state::AppState,
};
use crate::core::io::bulk_hash_error::BulkHashError;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{Emitter, Manager};

/// Tauri event name emitted when files or directories are opened via OS file association,
/// single-instance forwarding, or macOS `RunEvent::Opened`.
pub const FILES_OPENED_EVENT: &str = "bulkhash:files-opened";

/// Registered MIME type for `.hashed` snapshot archives (matches `tauri.conf.json`).
pub const SNAPSHOT_MIME_TYPE: &str = "application/x-bulkhash-snapshot";

/// Display name for the `.hashed` file type (matches `tauri.conf.json`).
pub const SNAPSHOT_TYPE_NAME: &str = "BulkHash Snapshot";

/// Human-readable description for the `.hashed` file type (matches `tauri.conf.json`).
pub const SNAPSHOT_TYPE_DESCRIPTION: &str = "BulkHash Directory Snapshot Archive";

/// macOS exported UTI identifier for `.hashed` snapshot archives (matches `tauri.conf.json`).
pub const SNAPSHOT_UTI_IDENTIFIER: &str = "de.derlarso.BulkHash.hashed";

/// Windows HKCU `ProgID` used for per-user `.hashed` file association registration.
pub const WINDOWS_SNAPSHOT_PROG_ID: &str = "BulkHash.Snapshot";

/// Classification of an external path passed to `BulkHash` via OS file association or CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenedPathKind {
    /// A `.hashed` snapshot archive (matched case-insensitively by extension).
    Snapshot,
    /// An existing directory on disk (e.g. from OS context menu or CLI).
    Directory,
    /// Any other file path (or non-existent non-`.hashed` path).
    File,
}

/// Origin of an external file-open request delivered to `BulkHash`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileOpenSource {
    /// Passed on the command line during initial cold start of the process.
    StartupArgs,
    /// Forwarded from a secondary process launch via `tauri-plugin-single-instance`.
    SingleInstance,
    /// Delivered by the OS run loop (macOS/iOS `RunEvent::Opened`).
    OsOpenEvent,
}

/// Structured entry representing a file or directory opened via file association or startup args.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OpenedFileEntry {
    pub path: String,
    pub kind: OpenedPathKind,
    pub is_snapshot: bool,
    pub exists: bool,
    pub source: FileOpenSource,
}

/// Event payload emitted on [`FILES_OPENED_EVENT`] whenever new paths arrive at runtime.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FilesOpenedEvent {
    pub source: FileOpenSource,
    pub entries: Vec<OpenedFileEntry>,
    pub paths: Vec<String>,
}

/// Scope at which OS `.hashed` file association registration is managed on the current platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileAssociationRegistrationScope {
    /// User-local registration (Linux XDG `~/.local/share`, Windows `HKCU\Software\Classes`).
    User,
    /// Managed automatically by the OS from the installed application bundle (macOS `Info.plist`).
    BundleManaged,
    /// Platform does not support programmatic file-association registration.
    Unsupported,
}

/// Current OS `.hashed` file association status returned by `get_file_association_status`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileAssociationStatus {
    pub extension: String,
    pub mime_type: String,
    pub registered: bool,
    pub can_manage: bool,
    pub scope: FileAssociationRegistrationScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executable_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desktop_entry_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_package_path: Option<String>,
    pub detail: String,
}

/// Result returned by `register_file_association` and `unregister_file_association`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileAssociationActionResult {
    pub changed: bool,
    pub status: FileAssociationStatus,
    pub message: String,
}

/// Returns `true` when `path` carries the `.hashed` snapshot extension (case-insensitive).
#[must_use]
pub fn is_snapshot_path(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case(SNAPSHOT_FILE_EXTENSION))
}

/// Parses a single CLI / file-association argument into a filesystem [`PathBuf`].
///
/// Supports both native filesystem paths and percent-encoded `file://` URIs (commonly passed by
/// Linux `.desktop` launchers using `%U` and macOS `LaunchServices`). Relative paths are resolved
/// against `cwd` when `cwd` is provided and non-empty.
#[must_use]
pub fn parse_open_arg_to_path(raw: &OsStr, cwd: Option<&Path>) -> Option<PathBuf> {
    if raw.is_empty() {
        return None;
    }

    if let Some(as_str) = raw.to_str()
        && as_str
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("file://"))
    {
        if let Ok(url) = tauri::Url::parse(as_str)
            && let Ok(file_path) = url.to_file_path()
        {
            return Some(file_path);
        }
        return None;
    }

    let path = PathBuf::from(raw);
    if path.is_relative()
        && let Some(base_dir) = cwd
        && !base_dir.as_os_str().is_empty()
    {
        return Some(base_dir.join(path));
    }

    Some(path)
}

/// Extracts positional file/directory paths from process CLI arguments (skipping `argv[0]`).
///
/// Arguments starting with `-` before a `--` separator are ignored as CLI flags; everything after
/// `--` is preserved verbatim as a path. Supports `file://` URIs, resolves relative paths against
/// `cwd` when provided, ignores empty arguments, and deduplicates while preserving FIFO order.
#[must_use]
pub fn collect_open_paths_from_args<I, S>(args: I, cwd: Option<&Path>) -> Vec<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    let mut after_double_dash = false;

    for raw in args.into_iter().skip(1) {
        let arg = raw.into();
        if arg.is_empty() {
            continue;
        }
        if !after_double_dash {
            if arg == "--" {
                after_double_dash = true;
                continue;
            }
            if arg.as_encoded_bytes().starts_with(b"-") {
                continue;
            }
        }
        if let Some(parsed) = parse_open_arg_to_path(&arg, cwd)
            && seen.insert(parsed.clone())
        {
            paths.push(parsed);
        }
    }

    paths
}

/// Classifies a filesystem path into an [`OpenedFileEntry`].
#[must_use]
pub fn classify_opened_path(path: &Path, source: FileOpenSource) -> OpenedFileEntry {
    let exists = path.try_exists().unwrap_or(false);
    let is_dir = exists && path.is_dir();
    let is_snapshot = !is_dir && is_snapshot_path(path);
    let kind = if is_dir {
        OpenedPathKind::Directory
    } else if is_snapshot {
        OpenedPathKind::Snapshot
    } else {
        OpenedPathKind::File
    };

    OpenedFileEntry {
        path: path.to_string_lossy().into_owned(),
        kind,
        is_snapshot,
        exists,
        source,
    }
}

/// Restores (unminimizes, shows) and focuses the primary `BulkHash` window.
pub fn focus_main_window<R: tauri::Runtime>(app_handle: &tauri::AppHandle<R>) {
    if let Some(window) = app_handle.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Queues externally opened paths into [`AppState`], emits [`FILES_OPENED_EVENT`] to the frontend,
/// and focuses the main window.
///
/// Returns the classified [`OpenedFileEntry`] list that was queued and emitted.
pub fn handle_opened_paths<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
    paths: Vec<PathBuf>,
    source: FileOpenSource,
) -> Vec<OpenedFileEntry> {
    if paths.is_empty() {
        return Vec::new();
    }

    let mut seen = HashSet::with_capacity(paths.len());
    let mut entries = Vec::with_capacity(paths.len());
    for path in paths {
        if seen.insert(path.clone()) {
            entries.push(classify_opened_path(&path, source));
        }
    }

    if entries.is_empty() {
        return Vec::new();
    }

    app_handle
        .state::<AppState>()
        .push_open_files(entries.clone());

    let event = FilesOpenedEvent {
        source,
        paths: entries.iter().map(|entry| entry.path.clone()).collect(),
        entries: entries.clone(),
    };
    let _ = app_handle.emit(FILES_OPENED_EVENT, &event);
    focus_main_window(app_handle);

    entries
}

/// Handles forwarded `(args, cwd)` from a secondary instance (`tauri-plugin-single-instance`).
///
/// Always brings the primary window to the foreground (even when no file arguments were passed),
/// and queues/emits any opened file or directory paths.
pub fn handle_single_instance_args<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
    args: &[String],
    cwd: &str,
) -> Vec<OpenedFileEntry> {
    let cwd_path = (!cwd.trim().is_empty()).then(|| Path::new(cwd));
    let paths = collect_open_paths_from_args(args.iter(), cwd_path);
    if paths.is_empty() {
        focus_main_window(app_handle);
        return Vec::new();
    }
    handle_opened_paths(app_handle, paths, FileOpenSource::SingleInstance)
}

/// Handles `RunEvent::Opened { urls }` delivered by macOS / iOS `LaunchServices`.
pub fn handle_os_open_urls<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
    urls: &[tauri::Url],
) -> Vec<OpenedFileEntry> {
    let mut paths = Vec::with_capacity(urls.len());
    for url in urls {
        if let Ok(file_path) = url.to_file_path() {
            paths.push(file_path);
        }
    }
    handle_opened_paths(app_handle, paths, FileOpenSource::OsOpenEvent)
}

// ---------------------------------------------------------------------------
// OS-level file association registration backend (injectable for tests)
// ---------------------------------------------------------------------------

/// Abstraction over OS-level `.hashed` file association status & automatic registration so startup
/// and IPC code can be tested without mutating the host user's desktop environment or registry.
pub trait FileAssociationBackend: Send + Sync + fmt::Debug {
    /// Inspects whether `.hashed` is currently associated with `BulkHash` for the current user/OS.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::FileAssociationError`] if the OS state cannot be queried.
    fn status(&self) -> Result<FileAssociationStatus, BulkHashError>;

    /// Ensures `.hashed` is registered with `BulkHash` at user scope (idempotent no-op when
    /// already up-to-date, e.g. via OS installer or a previous launch).
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::FileAssociationError`] if registration fails.
    fn ensure_registered(&self) -> Result<FileAssociationActionResult, BulkHashError>;
}

/// Default production [`FileAssociationBackend`] that interacts with the host OS.
#[derive(Debug, Default)]
pub struct SystemFileAssociationBackend;

impl FileAssociationBackend for SystemFileAssociationBackend {
    fn status(&self) -> Result<FileAssociationStatus, BulkHashError> {
        system_file_association_status()
    }

    fn ensure_registered(&self) -> Result<FileAssociationActionResult, BulkHashError> {
        system_ensure_file_association_registered()
    }
}

/// Ensures `.hashed` is registered with the host OS in the background during desktop startup.
///
/// No-op when already registered and up-to-date (for example, via a Windows/macOS/Linux installer
/// or a previous launch). Errors are logged as non-fatal warnings so startup is never blocked.
pub fn ensure_file_association_on_startup<R: tauri::Runtime>(app: &tauri::App<R>) {
    let backend: std::sync::Arc<dyn FileAssociationBackend> = app
        .state::<AppState>()
        .file_association_backend()
        .unwrap_or_else(|| std::sync::Arc::new(SystemFileAssociationBackend));

    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = backend.ensure_registered() {
            eprintln!("Warning: could not register .hashed file association: {err}");
        }
    });
}

// ---------------------------------------------------------------------------
// Linux XDG implementation (pure path-injectable helpers + OS hook wrappers)
// ---------------------------------------------------------------------------

/// Resolved XDG user-scope paths used for Linux `.hashed` MIME and `.desktop` registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinuxXdgPaths {
    pub desktop_id: String,
    pub data_home: PathBuf,
    pub config_home: PathBuf,
    pub desktop_file: PathBuf,
    pub mime_package_file: PathBuf,
    pub mimeapps_file: PathBuf,
    pub executable: PathBuf,
}

impl LinuxXdgPaths {
    /// Builds [`LinuxXdgPaths`] from explicit XDG base directories and executable path.
    #[must_use]
    pub fn from_dirs(data_home: PathBuf, config_home: PathBuf, executable: PathBuf) -> Self {
        let desktop_id = format!("{DEFAULT_APP_IDENTIFIER}.desktop");
        let desktop_file = data_home.join("applications").join(&desktop_id);
        let mime_package_file = data_home
            .join("mime")
            .join("packages")
            .join(format!("{DEFAULT_APP_IDENTIFIER}.xml"));
        let mimeapps_file = config_home.join("mimeapps.list");

        Self {
            desktop_id,
            data_home,
            config_home,
            desktop_file,
            mime_package_file,
            mimeapps_file,
            executable,
        }
    }

    /// Resolves XDG base directories from standard environment variables (`XDG_DATA_HOME`,
    /// `XDG_CONFIG_HOME`, `HOME`) and the running executable path.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::FileAssociationError`] if `HOME` or the current executable path
    /// cannot be determined.
    pub fn resolve_current() -> Result<Self, BulkHashError> {
        let home = std::env::var_os("HOME")
            .filter(|val| !val.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| {
                BulkHashError::FileAssociationError(String::from(
                    "HOME environment variable is not set",
                ))
            })?;

        let data_home = std::env::var_os("XDG_DATA_HOME")
            .filter(|val| !val.is_empty())
            .map_or_else(|| home.join(".local/share"), PathBuf::from);
        let config_home = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|val| !val.is_empty())
            .map_or_else(|| home.join(".config"), PathBuf::from);
        let executable = std::env::current_exe().map_err(|err| {
            BulkHashError::FileAssociationError(format!(
                "failed to resolve current executable path: {err}"
            ))
        })?;

        Ok(Self::from_dirs(data_home, config_home, executable))
    }
}

/// Escapes an executable path for a `FreeDesktop` `.desktop` `Exec=` field per the Desktop Entry
/// specification.
#[must_use]
pub fn format_desktop_exec(executable: &Path) -> String {
    let raw = executable.to_string_lossy();
    let needs_quotes = raw.chars().any(|ch| {
        ch.is_whitespace()
            || matches!(
                ch,
                '"' | '`'
                    | '$'
                    | '\\'
                    | '\''
                    | '>'
                    | '<'
                    | '~'
                    | '|'
                    | '&'
                    | ';'
                    | '*'
                    | '?'
                    | '#'
                    | '('
                    | ')'
            )
    });
    if !needs_quotes {
        return format!("{raw} %U");
    }

    let mut escaped = String::with_capacity(raw.len() + 8);
    escaped.push('"');
    for ch in raw.chars() {
        if matches!(ch, '"' | '`' | '$' | '\\') {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped.push_str("\" %U");
    escaped
}

/// Renders the `FreeDesktop` shared-mime-info XML package registering `*.hashed`.
#[must_use]
pub fn render_linux_mime_xml() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n\
  <mime-type type=\"{SNAPSHOT_MIME_TYPE}\">\n\
    <comment>{SNAPSHOT_TYPE_DESCRIPTION}</comment>\n\
    <sub-class-of type=\"application/zip\"/>\n\
    <glob pattern=\"*.{SNAPSHOT_FILE_EXTENSION}\"/>\n\
  </mime-type>\n\
</mime-info>\n"
    )
}

/// Renders the `FreeDesktop` `.desktop` entry pointing `application/x-bulkhash-snapshot` to
/// `executable`.
#[must_use]
pub fn render_linux_desktop_entry(executable: &Path) -> String {
    let exec_line = format_desktop_exec(executable);
    format!(
        "[Desktop Entry]\n\
Type=Application\n\
Name=BulkHash\n\
Comment={SNAPSHOT_TYPE_DESCRIPTION}\n\
Exec={exec_line}\n\
Terminal=false\n\
Categories=Utility;FileTools;\n\
MimeType={SNAPSHOT_MIME_TYPE};\n\
StartupWMClass=BulkHash\n"
    )
}

/// Updates a `mimeapps.list` document so `mime_type` maps to `desktop_id` under
/// `[Default Applications]`.
#[must_use]
pub fn upsert_mimeapps_default(existing: &str, mime_type: &str, desktop_id: &str) -> String {
    const SECTION: &str = "[Default Applications]";
    let key_prefix = format!("{mime_type}=");
    let desired_line = format!("{mime_type}={desktop_id};");

    let mut lines: Vec<String> = existing.lines().map(ToOwned::to_owned).collect();
    let mut in_default_section = false;
    let mut section_found = false;
    let mut replaced = false;
    let mut insert_at = None;

    for (idx, line) in lines.iter_mut().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_default_section && !replaced && insert_at.is_none() {
                insert_at = Some(idx);
            }
            in_default_section = trimmed == SECTION;
            if in_default_section {
                section_found = true;
            }
            continue;
        }
        if in_default_section && trimmed.starts_with(&key_prefix) {
            line.clone_from(&desired_line);
            replaced = true;
        }
    }

    if !section_found {
        if !lines.is_empty() && !lines.last().is_some_and(String::is_empty) {
            lines.push(String::new());
        }
        lines.push(String::from(SECTION));
        lines.push(desired_line);
    } else if !replaced {
        let pos = insert_at.unwrap_or(lines.len());
        lines.insert(pos, desired_line);
    }

    let mut output = lines.join("\n");
    output.push('\n');
    output
}

/// Removes `desktop_id` from `mime_type=` entries inside a `mimeapps.list` document.
#[must_use]
pub fn remove_mimeapps_entry(existing: &str, mime_type: &str, desktop_id: &str) -> String {
    let key_prefix = format!("{mime_type}=");
    let mut out_lines = Vec::new();

    for line in existing.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&key_prefix) {
            let remaining: Vec<&str> = rest
                .split(';')
                .filter(|item| !item.is_empty() && *item != desktop_id)
                .collect();
            if !remaining.is_empty() {
                out_lines.push(format!("{mime_type}={};", remaining.join(";")));
            }
        } else {
            out_lines.push(line.to_owned());
        }
    }

    if out_lines.is_empty() {
        String::new()
    } else {
        let mut output = out_lines.join("\n");
        output.push('\n');
        output
    }
}

/// Inspects whether `mimeapps.list` assigns `mime_type` to `desktop_id` in `[Default Applications]`.
#[must_use]
pub fn mimeapps_has_default(contents: &str, mime_type: &str, desktop_id: &str) -> bool {
    let key_prefix = format!("{mime_type}=");
    let mut in_default_section = false;
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_default_section = trimmed == "[Default Applications]";
            continue;
        }
        if in_default_section
            && let Some(rest) = trimmed.strip_prefix(&key_prefix)
        {
            return rest.split(';').any(|item| item == desktop_id);
        }
    }
    false
}

/// Checks Linux XDG `.hashed` file association status for the given [`LinuxXdgPaths`].
///
/// Verifies that the `.desktop` entry points to the current executable path (so moving an
/// `AppImage` or upgrading from a dev build automatically triggers a refresh on next launch),
/// that the MIME package XML defines `*.hashed`, and that `mimeapps.list` sets `BulkHash` as
/// the default handler.
#[must_use]
pub fn status_linux_xdg(paths: &LinuxXdgPaths) -> FileAssociationStatus {
    let expected_exec = format!("Exec={}", format_desktop_exec(&paths.executable));
    let desktop_ok = fs::read_to_string(&paths.desktop_file).is_ok_and(|content| {
        content.contains(SNAPSHOT_MIME_TYPE)
            && content.lines().any(|line| line.trim() == expected_exec)
    });
    let mime_ok = fs::read_to_string(&paths.mime_package_file).is_ok_and(|content| {
        content.contains(SNAPSHOT_MIME_TYPE) && content.contains(SNAPSHOT_FILE_EXTENSION)
    });
    let mimeapps_ok = fs::read_to_string(&paths.mimeapps_file)
        .is_ok_and(|content| mimeapps_has_default(&content, SNAPSHOT_MIME_TYPE, &paths.desktop_id));

    let registered = desktop_ok && mime_ok && mimeapps_ok;
    let detail = if registered {
        format!(
            "Registered for current user via XDG ({})",
            paths.desktop_file.display()
        )
    } else if desktop_ok || mime_ok || mimeapps_ok {
        String::from("Partially registered or outdated in XDG user directories; will refresh on startup")
    } else {
        String::from("Not yet registered in XDG user directories; will register automatically on startup")
    };

    FileAssociationStatus {
        extension: String::from(SNAPSHOT_FILE_EXTENSION),
        mime_type: String::from(SNAPSHOT_MIME_TYPE),
        registered,
        can_manage: false,
        scope: FileAssociationRegistrationScope::User,
        executable_path: Some(paths.executable.to_string_lossy().into_owned()),
        desktop_entry_path: Some(paths.desktop_file.to_string_lossy().into_owned()),
        mime_package_path: Some(paths.mime_package_file.to_string_lossy().into_owned()),
        detail,
    }
}

/// Ensures `.hashed` is registered in Linux XDG user directories (`~/.local/share` +
/// `~/.config/mimeapps.list`), performing no writes or OS hooks when already up-to-date.
///
/// # Errors
///
/// Returns [`BulkHashError::FileAssociationError`] if creating directories or writing XDG files fails.
pub fn ensure_linux_xdg_registered(
    paths: &LinuxXdgPaths,
    run_os_hooks: bool,
) -> Result<FileAssociationActionResult, BulkHashError> {
    let current = status_linux_xdg(paths);
    if current.registered {
        return Ok(FileAssociationActionResult {
            changed: false,
            status: current,
            message: String::from(".hashed file association is already up to date"),
        });
    }
    register_linux_xdg(paths, run_os_hooks)
}

/// Registers `.hashed` in Linux XDG user directories (`~/.local/share` + `~/.config/mimeapps.list`).
///
/// When `run_os_hooks` is `true`, invokes `update-mime-database`, `update-desktop-database`, and
/// `xdg-mime default` best-effort so desktop file managers (Dolphin, Nautilus, Thunar, etc.)
/// pick up the association immediately.
///
/// # Errors
///
/// Returns [`BulkHashError::FileAssociationError`] if creating directories or writing XDG files fails.
pub fn register_linux_xdg(
    paths: &LinuxXdgPaths,
    run_os_hooks: bool,
) -> Result<FileAssociationActionResult, BulkHashError> {
    let was_registered = status_linux_xdg(paths).registered;

    if let Some(parent) = paths.mime_package_file.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            BulkHashError::FileAssociationError(format!(
                "failed to create MIME packages directory '{}': {err}",
                parent.display()
            ))
        })?;
    }
    if let Some(parent) = paths.desktop_file.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            BulkHashError::FileAssociationError(format!(
                "failed to create applications directory '{}': {err}",
                parent.display()
            ))
        })?;
    }
    if let Some(parent) = paths.mimeapps_file.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            BulkHashError::FileAssociationError(format!(
                "failed to create config directory '{}': {err}",
                parent.display()
            ))
        })?;
    }

    fs::write(&paths.mime_package_file, render_linux_mime_xml()).map_err(|err| {
        BulkHashError::FileAssociationError(format!(
            "failed to write MIME definition '{}': {err}",
            paths.mime_package_file.display()
        ))
    })?;

    fs::write(
        &paths.desktop_file,
        render_linux_desktop_entry(&paths.executable),
    )
    .map_err(|err| {
        BulkHashError::FileAssociationError(format!(
            "failed to write desktop entry '{}': {err}",
            paths.desktop_file.display()
        ))
    })?;

    let existing_mimeapps = fs::read_to_string(&paths.mimeapps_file).unwrap_or_default();
    let updated_mimeapps =
        upsert_mimeapps_default(&existing_mimeapps, SNAPSHOT_MIME_TYPE, &paths.desktop_id);
    fs::write(&paths.mimeapps_file, updated_mimeapps).map_err(|err| {
        BulkHashError::FileAssociationError(format!(
            "failed to update '{}': {err}",
            paths.mimeapps_file.display()
        ))
    })?;

    if run_os_hooks {
        run_linux_xdg_refresh_hooks(paths, true);
    }

    let status = status_linux_xdg(paths);
    let message = if was_registered {
        String::from("Updated .hashed file association for the current user")
    } else {
        String::from("Registered .hashed file association for the current user")
    };

    Ok(FileAssociationActionResult {
        changed: true,
        status,
        message,
    })
}

/// Removes `BulkHash`'s Linux XDG user-scope `.hashed` file association.
///
/// # Errors
///
/// Returns [`BulkHashError::FileAssociationError`] if deleting files or updating `mimeapps.list` fails.
pub fn unregister_linux_xdg(
    paths: &LinuxXdgPaths,
    run_os_hooks: bool,
) -> Result<FileAssociationActionResult, BulkHashError> {
    let mut changed = false;

    for target in [&paths.desktop_file, &paths.mime_package_file] {
        if target.try_exists().unwrap_or(false) {
            fs::remove_file(target).map_err(|err| {
                BulkHashError::FileAssociationError(format!(
                    "failed to remove '{}': {err}",
                    target.display()
                ))
            })?;
            changed = true;
        }
    }

    if paths.mimeapps_file.try_exists().unwrap_or(false) {
        let existing = fs::read_to_string(&paths.mimeapps_file).map_err(|err| {
            BulkHashError::FileAssociationError(format!(
                "failed to read '{}': {err}",
                paths.mimeapps_file.display()
            ))
        })?;
        let cleaned = remove_mimeapps_entry(&existing, SNAPSHOT_MIME_TYPE, &paths.desktop_id);
        if cleaned != existing {
            fs::write(&paths.mimeapps_file, cleaned).map_err(|err| {
                BulkHashError::FileAssociationError(format!(
                    "failed to update '{}': {err}",
                    paths.mimeapps_file.display()
                ))
            })?;
            changed = true;
        }
    }

    if run_os_hooks {
        run_linux_xdg_refresh_hooks(paths, false);
    }

    let status = status_linux_xdg(paths);
    let message = if changed {
        String::from("Removed .hashed file association for the current user")
    } else {
        String::from(".hashed file association was not registered")
    };

    Ok(FileAssociationActionResult {
        changed,
        status,
        message,
    })
}

fn resolve_linux_system_tool(program: &str) -> Option<PathBuf> {
    const SYSTEM_BIN_DIRS: [&str; 3] = ["/usr/bin", "/bin", "/usr/local/bin"];
    SYSTEM_BIN_DIRS
        .iter()
        .map(|dir| Path::new(dir).join(program))
        .find(|candidate| candidate.is_file())
}

fn run_silent_hook(program: &str, args: &[&OsStr]) {
    let Some(resolved) = resolve_linux_system_tool(program) else {
        return;
    };
    let _ = std::process::Command::new(resolved)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

fn run_linux_xdg_refresh_hooks(paths: &LinuxXdgPaths, set_default: bool) {
    let mime_dir = paths.data_home.join("mime");
    let apps_dir = paths.data_home.join("applications");

    // Suppress stderr/stdout on best-effort desktop cache refreshers (e.g. `xdg-mime` on KDE
    // Plasma 6 prints a harmless `qtpaths: command not found` warning to stderr even on success,
    // and we already update `mimeapps.list` directly above).
    run_silent_hook("update-mime-database", &[mime_dir.as_os_str()]);
    run_silent_hook("update-desktop-database", &[apps_dir.as_os_str()]);
    run_silent_hook("kbuildsycoca6", &[]);
    if set_default {
        run_silent_hook(
            "xdg-mime",
            &[
                OsStr::new("default"),
                OsStr::new(&paths.desktop_id),
                OsStr::new(SNAPSHOT_MIME_TYPE),
            ],
        );
    }
}

// ---------------------------------------------------------------------------
// Platform dispatch for SystemFileAssociationBackend
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
fn system_file_association_status() -> Result<FileAssociationStatus, BulkHashError> {
    let paths = LinuxXdgPaths::resolve_current()?;
    Ok(status_linux_xdg(&paths))
}

#[cfg(target_os = "linux")]
fn system_ensure_file_association_registered() -> Result<FileAssociationActionResult, BulkHashError> {
    let paths = LinuxXdgPaths::resolve_current()?;
    ensure_linux_xdg_registered(&paths, true)
}

#[cfg(target_os = "windows")]
fn resolve_windows_reg_exe() -> PathBuf {
    let system_root = std::env::var_os("SystemRoot")
        .filter(|val| !val.is_empty())
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    system_root.join("System32").join("reg.exe")
}

#[cfg(target_os = "windows")]
fn system_file_association_status() -> Result<FileAssociationStatus, BulkHashError> {
    let reg_exe = resolve_windows_reg_exe();
    let exe = std::env::current_exe()
        .ok()
        .map(|path| path.to_string_lossy().into_owned());
    let hkcr_ext_key = format!(r"HKCR\.{SNAPSHOT_FILE_EXTENSION}");
    let hkcu_ext_key = format!(r"HKCU\Software\Classes\.{SNAPSHOT_FILE_EXTENSION}");
    let prog_cmd_key =
        format!(r"HKCU\Software\Classes\{WINDOWS_SNAPSHOT_PROG_ID}\shell\open\command");

    // Installer-created machine-wide or per-user associations are both visible under `HKCR`.
    let hkcr_ok = std::process::Command::new(&reg_exe)
        .args(["query", &hkcr_ext_key, "/ve"])
        .output()
        .is_ok_and(|out| out.status.success());
    let hkcu_ok = std::process::Command::new(&reg_exe)
        .args(["query", &hkcu_ext_key, "/ve"])
        .output()
        .is_ok_and(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout).contains(WINDOWS_SNAPSHOT_PROG_ID)
        })
        && std::process::Command::new(&reg_exe)
            .args(["query", &prog_cmd_key, "/ve"])
            .output()
            .is_ok_and(|out| out.status.success());

    let registered = hkcr_ok || hkcu_ok;
    let detail = if hkcu_ok {
        format!("Registered in HKCU\\Software\\Classes\\.{SNAPSHOT_FILE_EXTENSION}")
    } else if hkcr_ok {
        format!("Registered via Windows installer (HKCR\\.{SNAPSHOT_FILE_EXTENSION})")
    } else {
        String::from("Not yet registered; will register automatically on startup")
    };

    Ok(FileAssociationStatus {
        extension: String::from(SNAPSHOT_FILE_EXTENSION),
        mime_type: String::from(SNAPSHOT_MIME_TYPE),
        registered,
        can_manage: false,
        scope: FileAssociationRegistrationScope::User,
        executable_path: exe,
        desktop_entry_path: None,
        mime_package_path: None,
        detail,
    })
}

#[cfg(target_os = "windows")]
fn system_ensure_file_association_registered() -> Result<FileAssociationActionResult, BulkHashError> {
    let current = system_file_association_status()?;
    if current.registered {
        return Ok(FileAssociationActionResult {
            changed: false,
            status: current,
            message: String::from(".hashed file association is already registered"),
        });
    }

    let exe = std::env::current_exe().map_err(|err| {
        BulkHashError::FileAssociationError(format!(
            "failed to resolve current executable path: {err}"
        ))
    })?;
    let exe_str = exe.to_string_lossy();
    let ext_key = format!(r"HKCU\Software\Classes\.{SNAPSHOT_FILE_EXTENSION}");
    let prog_key = format!(r"HKCU\Software\Classes\{WINDOWS_SNAPSHOT_PROG_ID}");
    let icon_key = format!(r"{prog_key}\DefaultIcon");
    let cmd_key = format!(r"{prog_key}\shell\open\command");
    let open_cmd = format!("\"{exe_str}\" \"%1\"");
    let icon_val = format!("\"{exe_str}\",0");

    let operations = [
        vec!["add", &ext_key, "/ve", "/t", "REG_SZ", "/d", WINDOWS_SNAPSHOT_PROG_ID, "/f"],
        vec!["add", &ext_key, "/v", "Content Type", "/t", "REG_SZ", "/d", SNAPSHOT_MIME_TYPE, "/f"],
        vec!["add", &prog_key, "/ve", "/t", "REG_SZ", "/d", SNAPSHOT_TYPE_NAME, "/f"],
        vec!["add", &icon_key, "/ve", "/t", "REG_SZ", "/d", &icon_val, "/f"],
        vec!["add", &cmd_key, "/ve", "/t", "REG_SZ", "/d", &open_cmd, "/f"],
    ];

    let reg_exe = resolve_windows_reg_exe();
    for args in operations {
        let output = std::process::Command::new(&reg_exe)
            .args(&args)
            .output()
            .map_err(|err| {
                BulkHashError::FileAssociationError(format!("failed to invoke reg.exe: {err}"))
            })?;
        if !output.status.success() {
            return Err(BulkHashError::FileAssociationError(format!(
                "reg.exe failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
    }

    let status = system_file_association_status()?;
    Ok(FileAssociationActionResult {
        changed: true,
        status,
        message: String::from("Registered .hashed file association in HKCU\\Software\\Classes"),
    })
}

#[cfg(target_os = "macos")]
fn system_file_association_status() -> Result<FileAssociationStatus, BulkHashError> {
    let exe = std::env::current_exe().ok();
    let in_app_bundle = exe
        .as_deref()
        .is_some_and(|path| path.to_string_lossy().contains(".app/Contents/MacOS/"));
    let detail = if in_app_bundle {
        String::from("Managed automatically by macOS LaunchServices via BulkHash.app Info.plist")
    } else {
        String::from(
            "LaunchServices registers .hashed automatically when running from a bundled BulkHash.app",
        )
    };

    Ok(FileAssociationStatus {
        extension: String::from(SNAPSHOT_FILE_EXTENSION),
        mime_type: String::from(SNAPSHOT_MIME_TYPE),
        registered: in_app_bundle,
        can_manage: false,
        scope: FileAssociationRegistrationScope::BundleManaged,
        executable_path: exe.map(|path| path.to_string_lossy().into_owned()),
        desktop_entry_path: None,
        mime_package_path: None,
        detail,
    })
}

#[cfg(target_os = "macos")]
fn system_ensure_file_association_registered() -> Result<FileAssociationActionResult, BulkHashError> {
    let status = system_file_association_status()?;
    Ok(FileAssociationActionResult {
        changed: false,
        status,
        message: String::from(
            "On macOS, .hashed file association is managed automatically by the .app bundle Info.plist",
        ),
    })
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn system_file_association_status() -> Result<FileAssociationStatus, BulkHashError> {
    Ok(FileAssociationStatus {
        extension: String::from(SNAPSHOT_FILE_EXTENSION),
        mime_type: String::from(SNAPSHOT_MIME_TYPE),
        registered: false,
        can_manage: false,
        scope: FileAssociationRegistrationScope::Unsupported,
        executable_path: None,
        desktop_entry_path: None,
        mime_package_path: None,
        detail: String::from("File association management is not supported on this platform"),
    })
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn system_ensure_file_association_registered() -> Result<FileAssociationActionResult, BulkHashError> {
    let status = system_file_association_status()?;
    Ok(FileAssociationActionResult {
        changed: false,
        status,
        message: String::from("File association registration is not supported on this platform"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "bulkhash_fa_test_{prefix}_{}_{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).expect("create temp test dir");
            Self { path: dir }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn collect_open_paths_handles_file_uris_relative_paths_flags_and_dedup() {
        let cwd = PathBuf::from("/workspace/project");
        let parsed = collect_open_paths_from_args(
            [
                "BulkHash",
                "--verbose",
                "file:///tmp/my%20snapshot.hashed",
                "relative/sub.hashed",
                "relative/sub.hashed",
                "",
                "--",
                "-dash-file.hashed",
            ],
            Some(&cwd),
        );

        assert_eq!(
            parsed,
            vec![
                PathBuf::from("/tmp/my snapshot.hashed"),
                PathBuf::from("/workspace/project/relative/sub.hashed"),
                PathBuf::from("/workspace/project/-dash-file.hashed"),
            ]
        );
    }

    #[test]
    fn classify_opened_path_distinguishes_snapshots_directories_and_other_files() {
        let temp = TempDir::new("classify");
        let snap = temp.path.join("backup.HASHED");
        let plain = temp.path.join("notes.txt");
        let dir = temp.path.join("folder.hashed");
        fs::write(&snap, b"stub").expect("write stub snapshot");
        fs::write(&plain, b"hello").expect("write stub file");
        fs::create_dir(&dir).expect("create dir");

        let snap_entry = classify_opened_path(&snap, FileOpenSource::StartupArgs);
        assert_eq!(snap_entry.kind, OpenedPathKind::Snapshot);
        assert!(snap_entry.is_snapshot);
        assert!(snap_entry.exists);

        let dir_entry = classify_opened_path(&dir, FileOpenSource::SingleInstance);
        assert_eq!(dir_entry.kind, OpenedPathKind::Directory);
        assert!(!dir_entry.is_snapshot);
        assert!(dir_entry.exists);

        let plain_entry = classify_opened_path(&plain, FileOpenSource::OsOpenEvent);
        assert_eq!(plain_entry.kind, OpenedPathKind::File);
        assert!(!plain_entry.is_snapshot);
        assert!(plain_entry.exists);

        let missing_snap = temp.path.join("missing.hashed");
        let missing_entry = classify_opened_path(&missing_snap, FileOpenSource::StartupArgs);
        assert_eq!(missing_entry.kind, OpenedPathKind::Snapshot);
        assert!(missing_entry.is_snapshot);
        assert!(!missing_entry.exists);
    }

    #[test]
    fn format_desktop_exec_quotes_paths_with_spaces_and_special_chars() {
        assert_eq!(
            format_desktop_exec(Path::new("/usr/bin/BulkHash")),
            "/usr/bin/BulkHash %U"
        );
        assert_eq!(
            format_desktop_exec(Path::new("/opt/My Apps/BulkHash$1")),
            "\"/opt/My Apps/BulkHash\\$1\" %U"
        );
    }

    #[test]
    fn mimeapps_upsert_and_remove_preserve_unrelated_sections_and_entries() {
        let initial = "\
[Default Applications]
text/plain=org.kde.kate.desktop;

[Added Associations]
image/png=gwenview.desktop;
";
        let updated = upsert_mimeapps_default(
            initial,
            SNAPSHOT_MIME_TYPE,
            "de.derlarso.BulkHash.desktop",
        );
        assert!(mimeapps_has_default(
            &updated,
            SNAPSHOT_MIME_TYPE,
            "de.derlarso.BulkHash.desktop"
        ));
        assert!(updated.contains("text/plain=org.kde.kate.desktop;"));
        assert!(updated.contains("image/png=gwenview.desktop;"));

        let cleaned = remove_mimeapps_entry(
            &updated,
            SNAPSHOT_MIME_TYPE,
            "de.derlarso.BulkHash.desktop",
        );
        assert!(!mimeapps_has_default(
            &cleaned,
            SNAPSHOT_MIME_TYPE,
            "de.derlarso.BulkHash.desktop"
        ));
        assert!(cleaned.contains("text/plain=org.kde.kate.desktop;"));
        assert!(cleaned.contains("image/png=gwenview.desktop;"));
    }

    #[test]
    fn linux_xdg_ensure_registered_is_idempotent_and_refreshes_moved_executable() {
        let temp = TempDir::new("xdg_ensure");
        let xdg_v1 = LinuxXdgPaths::from_dirs(
            temp.path.join("data"),
            temp.path.join("config"),
            PathBuf::from("/opt/bulkhash/v1/BulkHash"),
        );

        let before = status_linux_xdg(&xdg_v1);
        assert!(!before.registered);
        assert!(!before.can_manage);
        assert_eq!(before.scope, FileAssociationRegistrationScope::User);

        let first = ensure_linux_xdg_registered(&xdg_v1, false).expect("initial register");
        assert!(first.changed);
        assert!(first.status.registered);
        assert!(xdg_v1.desktop_file.exists());
        assert!(xdg_v1.mime_package_file.exists());
        assert!(xdg_v1.mimeapps_file.exists());

        // Second launch with the same binary is a no-op.
        let second = ensure_linux_xdg_registered(&xdg_v1, false).expect("idempotent ensure");
        assert!(!second.changed);
        assert!(second.status.registered);

        // Moving the binary (e.g. relocated AppImage) triggers an automatic refresh.
        let xdg_v2 = LinuxXdgPaths::from_dirs(
            temp.path.join("data"),
            temp.path.join("config"),
            PathBuf::from("/opt/bulkhash/v2/BulkHash"),
        );
        assert!(!status_linux_xdg(&xdg_v2).registered);
        let refreshed = ensure_linux_xdg_registered(&xdg_v2, false).expect("refresh moved exe");
        assert!(refreshed.changed);
        assert!(refreshed.status.registered);
        let desktop_text = fs::read_to_string(&xdg_v2.desktop_file).expect("read desktop file");
        assert!(desktop_text.contains("Exec=/opt/bulkhash/v2/BulkHash %U"));
        assert!(desktop_text.contains(&format!("MimeType={SNAPSHOT_MIME_TYPE};")));

        let xml_text = fs::read_to_string(&xdg_v2.mime_package_file).expect("read mime xml");
        assert!(xml_text.contains("pattern=\"*.hashed\""));
    }
}
