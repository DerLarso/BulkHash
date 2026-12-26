pub mod commands;
pub mod elevated_scan;
pub mod events;
pub mod file_association;
pub mod info;
pub mod notifications;
pub mod settings;
pub mod state;

pub use crate::core::scan_control::{ScanProgressPhase, ScanProgressSnapshot};
pub use commands::dialog::{DialogBackend, NativeDialogMode, NativeDialogSpec, RawDialogResult};
pub use events::{
    DEFAULT_PROGRESS_EMIT_INTERVAL, MAX_PROGRESS_EMIT_INTERVAL, MIN_PROGRESS_EMIT_INTERVAL,
    ProgressCalculator, SCAN_PROGRESS_EVENT, ScanProgressEvent, ScanProgressSession,
    clamp_progress_emit_interval,
};
pub use file_association::{
    FILES_OPENED_EVENT, FileAssociationActionResult, FileAssociationBackend,
    FileAssociationRegistrationScope, FileAssociationStatus, FileOpenSource, FilesOpenedEvent,
    LinuxXdgPaths, OpenedFileEntry, OpenedPathKind, SNAPSHOT_MIME_TYPE, SNAPSHOT_TYPE_DESCRIPTION,
    SNAPSHOT_TYPE_NAME, SNAPSHOT_UTI_IDENTIFIER, SystemFileAssociationBackend,
    WINDOWS_SNAPSHOT_PROG_ID, classify_opened_path, collect_open_paths_from_args,
    ensure_file_association_on_startup, ensure_linux_xdg_registered, focus_main_window,
    handle_opened_paths, handle_os_open_urls, handle_single_instance_args, is_snapshot_path,
    parse_open_arg_to_path,
};
pub use info::{
    AlgorithmDescriptor, AppDirectories, AppIdentity, AppInfo, AppStatus,
    CompressionPresetDescriptor, DEFAULT_APP_IDENTIFIER, FormatCapabilities,
    GTK_USE_PORTAL_ENV_VAR, MAIN_WINDOW_LABEL, NV_DISABLE_EXPLICIT_SYNC_ENV_VAR, PlatformInfo,
    SNAPSHOT_FILE_EXTENSION,
};
pub use notifications::{
    DEFAULT_NOTIFICATION_MIN_DURATION_MS, MAX_NOTIFICATION_BODY_LEN,
    MAX_NOTIFICATION_MIN_DURATION_MS, MAX_NOTIFICATION_SOUND_LEN, MAX_NOTIFICATION_TITLE_LEN,
    NOTIFICATION_ACTION_EVENT, NotificationActionEvent, NotificationBackend, NotificationCategory,
    NotificationDispatchOutcome, NotificationLocale, NotificationPayload,
    NotificationPermissionState, NotificationSettings, ScanCompletionNotice,
    build_scan_notification_payload, build_test_notification_payload,
    clamp_notification_min_duration_ms, evaluate_auto_notification, format_duration_ms,
    is_app_in_background, notify_scan_outcome,
};
pub use settings::{
    AppLocale, AppSettings, CURRENT_SETTINGS_SCHEMA_VERSION, DEFAULT_DARK_THEME_ID,
    DEFAULT_FONT_FAMILY_ID, DEFAULT_LIGHT_THEME_ID, DEFAULT_MAX_RECENT_FILES, DiffViewMode,
    MAX_DEFAULT_IGNORE_PATTERNS, MAX_DEFAULT_THREAD_COUNT, MAX_IGNORE_PATTERN_LEN,
    MAX_RECENT_FILES_LIMIT, MAX_RECENT_LABEL_LEN, MAX_THEME_ID_LEN, RecentEntryKind,
    RecentFileEntry, SETTINGS_CHANGED_EVENT, SETTINGS_FILE_NAME, SettingsLoadOutcome, ThemeMode,
    clamp_max_recent_files, load_settings_from_path, normalize_thread_count, save_settings_to_path,
    validate_default_ignore_patterns, validate_font_family_id, validate_optional_settings_path,
    validate_theme_id,
};
pub use state::{
    ActiveScanGuard, ActiveScanSummary, AppState, LoadedDiffSummary, LoadedSnapshotSummary,
    ScanJobKind, SnapshotSubtreeIndex,
};

use crate::core::io::bulk_hash_error::BulkHashError;
use std::ffi::OsString;
use std::path::PathBuf;
use tauri::Manager;

/// Startup behavior options for [`configure_builder_with_options`] and [`build_app_with_options`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppSetupOptions {
    /// Whether `.setup()` should proactively create `config_dir` and `data_dir` on disk.
    pub ensure_base_directories: bool,
}

impl Default for AppSetupOptions {
    fn default() -> Self {
        Self {
            ensure_base_directories: true,
        }
    }
}

/// Returns `true` only when `/proc` confirms the current Linux process has exactly one thread.
///
/// Fails closed (`false`) if `/proc` cannot be inspected so `std::env::set_var` is never invoked
/// without proof that the process is single-threaded.
#[cfg(target_os = "linux")]
fn is_single_threaded_process() -> bool {
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Threads:") {
                return rest.trim().parse::<usize>() == Ok(1);
            }
        }
    }

    if let Ok(entries) = std::fs::read_dir("/proc/self/task") {
        let mut count = 0usize;
        for entry in entries {
            if entry.is_err() {
                return false;
            }
            count += 1;
            if count > 1 {
                return false;
            }
        }
        return count == 1;
    }

    false
}

/// Applies platform-specific runtime environment safeguards prior to starting the Tauri webview.
///
/// Must be called from the main thread before spawning worker threads or initializing Tauri.
/// On Linux, verifies that the process is still single-threaded before mutating the environment.
pub fn prepare_runtime_environment() {
    #[cfg(target_os = "linux")]
    {
        if !is_single_threaded_process() {
            return;
        }
        // Route `GtkFileChooserNative` through XDG Desktop Portal so desktop environments such as
        // KDE Plasma (Dolphin/KFileWidget) and GNOME present their native file dialogs with
        // editable path bars and portal/KIO mounts, while GTK3 falls back automatically if no
        // portal daemon is active. Users can still opt out via `GTK_USE_PORTAL=0`.
        let portal_override = std::env::var_os(GTK_USE_PORTAL_ENV_VAR).is_some();
        if !portal_override {
            // SAFETY: Verified above via `/proc/self` that this process is still single-threaded.
            unsafe {
                std::env::set_var(GTK_USE_PORTAL_ENV_VAR, "1");
            }
        }
        #[cfg(target_env = "gnu")]
        if std::env::var_os("MALLOC_ARENA_MAX").is_none() {
            // Cap glibc malloc arenas so repeated Rayon / tokio-blocking scan-and-unload cycles
            // reuse memory instead of accumulating fragmented per-thread arenas in RSS.
            // SAFETY: `mallopt` with `M_ARENA_MAX` is a standard glibc tuning call invoked before
            // worker threads are spawned.
            unsafe {
                let _ = libc::mallopt(libc::M_ARENA_MAX, 4);
            }
        }
    }
}

/// Extracts positional startup file/directory paths from process CLI arguments (skipping `argv[0]`).
///
/// Arguments starting with `-` before a `--` separator are ignored as CLI flags; everything after
/// `--` is preserved verbatim as a path. Supports `file://` URIs and ignores empty arguments.
#[must_use]
pub fn collect_startup_paths_from_args<I, S>(args: I) -> Vec<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    file_association::collect_open_paths_from_args(args, None)
}

/// Configures a [`tauri::Builder`] with `BulkHash`'s plugins, managed [`AppState`], startup hook,
/// window lifecycle handler, and IPC command router.
#[must_use]
pub fn configure_builder<R: tauri::Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    configure_builder_with_state(builder, AppState::new())
}

/// Configures a [`tauri::Builder`] using a pre-constructed [`AppState`] instance and default
/// [`AppSetupOptions`].
///
/// Useful for tests and future CLI/startup-argument bootstrapping that pre-populate state prior
/// to building the Tauri application.
#[must_use]
pub fn configure_builder_with_state<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    state: AppState,
) -> tauri::Builder<R> {
    configure_builder_with_options(builder, state, AppSetupOptions::default())
}

/// Configures a [`tauri::Builder`] with explicit [`AppState`] and [`AppSetupOptions`].
#[must_use]
pub fn configure_builder_with_options<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    state: AppState,
    options: AppSetupOptions,
) -> tauri::Builder<R> {
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(state)
        .setup(move |app| setup_app(app, options))
        .on_window_event(handle_window_event)
        .invoke_handler(tauri::generate_handler![
            // App & runtime
            commands::ping,
            commands::get_app_info,
            commands::get_app_status,
            commands::take_startup_paths,
            // File type association & external open-file queue
            commands::file_association::take_pending_open_files,
            commands::file_association::get_file_association_status,
            commands::file_association::classify_paths,
            // Native file & folder dialogs
            commands::dialog::pick_folder,
            commands::dialog::pick_snapshot_file,
            commands::dialog::pick_snapshot_files,
            commands::dialog::pick_save_snapshot_file,
            commands::dialog::pick_file,
            commands::dialog::pick_save_export_file,
            commands::dialog::reveal_in_file_manager,
            // OS desktop notifications
            commands::notification::get_notification_settings,
            commands::notification::update_notification_settings,
            commands::notification::get_notification_permission,
            commands::notification::request_notification_permission,
            commands::notification::send_notification,
            commands::notification::send_test_notification,
            // Local settings & recent files
            commands::settings::get_settings,
            commands::settings::get_settings_info,
            commands::settings::update_settings,
            commands::settings::reset_settings,
            commands::settings::reload_settings,
            commands::settings::list_recent_files,
            commands::settings::add_recent_file,
            commands::settings::remove_recent_file,
            commands::settings::toggle_pin_recent_file,
            commands::settings::clear_recent_files,
            commands::settings::prune_missing_recent_files,
            // Scan & scan control
            commands::scan::scan_directory,
            commands::scan::hash_single_file,
            commands::scan::list_active_scans,
            commands::scan::pause_scan,
            commands::scan::resume_scan,
            commands::scan::toggle_pause_scan,
            commands::scan::cancel_scan,
            commands::scan::cancel_all_scans,
            // Snapshot I/O, browsing, session management & archive maintenance
            commands::snapshot::inspect_snapshot,
            commands::snapshot::load_snapshot,
            commands::snapshot::save_snapshot,
            commands::snapshot::list_loaded_snapshots,
            commands::snapshot::get_snapshot_details,
            commands::snapshot::get_snapshot_tree,
            commands::snapshot::get_snapshot_directory,
            commands::snapshot::get_snapshot_file,
            commands::snapshot::search_snapshot_files,
            commands::snapshot::close_snapshot,
            commands::snapshot::clear_snapshots,
            commands::snapshot::encrypt_snapshot_file,
            commands::snapshot::decrypt_snapshot_file,
            commands::snapshot::reencrypt_snapshot_file,
            commands::snapshot::recompress_snapshot_file,
            commands::snapshot::migrate_snapshot_file,
            // Diff engine, live compare, duplicates & integrity verification
            commands::diff::precheck_diff,
            commands::diff::compare_snapshots,
            commands::diff::precheck_live_compare,
            commands::diff::compare_live_folder,
            commands::diff::save_live_diff_snapshot,
            commands::diff::list_loaded_diffs,
            commands::diff::get_diff_summary,
            commands::diff::get_diff_tree,
            commands::diff::get_diff_directory,
            commands::diff::get_diff_file_detail,
            commands::diff::query_diff_files,
            commands::diff::get_diff_statistics,
            commands::diff::get_diff_folder_storage_stats,
            commands::diff::reclassify_diff,
            commands::diff::close_diff,
            commands::diff::clear_diffs,
            commands::diff::find_duplicates,
            commands::diff::check_integrity,
            commands::diff::check_live_integrity,
            // Export & reporting
            commands::export::export_diff_markdown,
            commands::export::preview_diff_markdown,
            commands::export::export_diff_html,
            commands::export::preview_diff_html,
            commands::export::export_diff_csv,
            commands::export::preview_diff_csv,
            commands::export::export_diff_json,
            commands::export::preview_diff_json,
        ])
}

/// Builds a configured `BulkHash` Tauri [`tauri::App`] without entering the blocking event loop.
///
/// # Errors
///
/// Returns [`BulkHashError::TauriError`] if Tauri fails to initialize plugins, setup hooks, or
/// runtime resources.
pub fn build_app<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    context: tauri::Context<R>,
) -> Result<tauri::App<R>, BulkHashError> {
    build_app_with_options(
        builder,
        context,
        AppState::new(),
        AppSetupOptions::default(),
    )
}

/// Builds a configured `BulkHash` Tauri [`tauri::App`] with a custom initial [`AppState`].
///
/// # Errors
///
/// Returns [`BulkHashError::TauriError`] if Tauri fails to initialize plugins, setup hooks, or
/// runtime resources.
pub fn build_app_with_state<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    context: tauri::Context<R>,
    state: AppState,
) -> Result<tauri::App<R>, BulkHashError> {
    build_app_with_options(builder, context, state, AppSetupOptions::default())
}

/// Builds a configured `BulkHash` Tauri [`tauri::App`] with explicit [`AppState`] and
/// [`AppSetupOptions`].
///
/// # Errors
///
/// Returns [`BulkHashError::TauriError`] if Tauri fails to initialize plugins, setup hooks, or
/// runtime resources.
pub fn build_app_with_options<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    context: tauri::Context<R>,
    state: AppState,
    options: AppSetupOptions,
) -> Result<tauri::App<R>, BulkHashError> {
    Ok(configure_builder_with_options(builder, state, options).build(context)?)
}

/// Builds and runs the `BulkHash` desktop application event loop until exit.
///
/// Registers any positional CLI paths (such as `.hashed` snapshots or directories opened via
/// file association or OS context menu) into [`AppState`] before starting the event loop.
///
/// # Errors
///
/// Returns [`BulkHashError::TauriError`] if the Tauri desktop runtime cannot be built.
pub fn run_app() -> Result<(), BulkHashError> {
    let state = AppState::new();
    let cwd = std::env::current_dir().ok();
    state.push_startup_paths(file_association::collect_open_paths_from_args(
        std::env::args_os(),
        cwd.as_deref(),
    ));

    let builder = tauri::Builder::default();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
        let _ = file_association::handle_single_instance_args(app, &args, &cwd);
    }));

    let app = build_app_with_state(builder, tauri::generate_context!(), state)?;
    app.run(|app_handle, event| handle_run_event(app_handle, &event));
    Ok(())
}

/// Creates the primary `main` webview window from `tauri.conf.json` with the startup decoration
/// mode baked in before GTK/OS window realization.
///
/// Setting `decorations` at builder time (with `"create": false` in `tauri.conf.json`) avoids
/// calling `set_decorations(...)` on an already-realized GTK3 window, which otherwise triggers
/// `gtk_window_set_titlebar() called on a realized window` and breaks native titlebars on Linux.
fn startup_canvas_color(theme_id: &str, dark_fallback: bool) -> tauri::window::Color {
    match theme_id {
        "default-light" => tauri::window::Color(0xf6, 0xf7, 0xf9, 0xff),
        "catppuccin-latte" => tauri::window::Color(0xe6, 0xe9, 0xef, 0xff),
        "nord-light" => tauri::window::Color(0xe5, 0xe9, 0xf0, 0xff),
        "rose-pine-dawn" => tauri::window::Color(0xfa, 0xf4, 0xed, 0xff),
        "catppuccin-mocha" => tauri::window::Color(0x18, 0x18, 0x25, 0xff),
        "catppuccin-macchiato" => tauri::window::Color(0x1e, 0x20, 0x30, 0xff),
        "midnight-slate" => tauri::window::Color(0x0f, 0x12, 0x17, 0xff),
        "nord-dark" => tauri::window::Color(0x24, 0x29, 0x33, 0xff),
        _ if dark_fallback => tauri::window::Color(0x18, 0x18, 0x25, 0xff),
        _ => tauri::window::Color(0xf6, 0xf7, 0xf9, 0xff),
    }
}

fn startup_window_background(settings: &AppSettings) -> tauri::window::Color {
    match settings.theme {
        ThemeMode::Light => startup_canvas_color(&settings.light_theme, false),
        ThemeMode::Dark | ThemeMode::System => startup_canvas_color(&settings.dark_theme, true),
    }
}

fn create_main_window<R: tauri::Runtime>(
    app: &tauri::App<R>,
    custom_titlebar_active: bool,
    settings: &AppSettings,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(mut window_config) = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW_LABEL)
        .cloned()
    else {
        return Ok(());
    };

    // Disable Windows WebView2 browser accelerator keys (F5, Ctrl+R/P/F, etc.) programmatically
    // rather than in `tauri.conf.json`, because `tauri-cli`'s JSON schema rejects the key.
    window_config.browser_accelerator_keys = false;

    let builder = tauri::WebviewWindowBuilder::from_config(app, &window_config)?
        .background_color(startup_window_background(settings));
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = builder.decorations(!custom_titlebar_active).visible(false);
    let window = builder.build()?;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let fallback_window = window.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            if !fallback_window.is_visible().unwrap_or(true) {
                let _ = fallback_window.show();
            }
        });
    }
    Ok(())
}

fn setup_app<R: tauri::Runtime>(
    app: &mut tauri::App<R>,
    options: AppSetupOptions,
) -> Result<(), Box<dyn std::error::Error>> {
    let identity = AppIdentity::from_tauri(app.package_info(), app.config());
    let directories = AppDirectories::resolve_from_path_resolver(app.path());

    if options.ensure_base_directories {
        for (dir_name, err) in directories.ensure_base_directories() {
            eprintln!("Warning: could not initialize BulkHash {dir_name}: {err}");
        }
        file_association::ensure_file_association_on_startup(app);
    }

    let state = app.state::<AppState>();
    if state.settings_path().is_none()
        && options.ensure_base_directories
        && let Some(config_dir) = directories.config_path()
    {
        state.set_settings_path(Some(config_dir.join(SETTINGS_FILE_NAME)));
    }
    if state.settings_path().is_some() {
        match state.load_settings_from_disk() {
            Ok(SettingsLoadOutcome::RecoveredFromCorruption {
                backup_path,
                reason,
                ..
            }) => {
                eprintln!(
                    "Warning: corrupted settings.json recovered with defaults ({reason}); backup: {backup_path:?}"
                );
            }
            Ok(SettingsLoadOutcome::Loaded(_) | SettingsLoadOutcome::NotFound(_)) => {}
            Err(err) => {
                eprintln!("Warning: could not load BulkHash settings.json: {err}");
            }
        }
    }

    let loaded_settings = state.settings();
    let custom_titlebar_active =
        PlatformInfo::is_custom_titlebar_supported() && loaded_settings.custom_titlebar_enabled;
    state.set_custom_titlebar_active(custom_titlebar_active);
    state.mark_initialized(identity, directories);
    if options.ensure_base_directories && app.get_webview_window(MAIN_WINDOW_LABEL).is_none() {
        create_main_window(app, custom_titlebar_active, &loaded_settings)?;
    }
    notifications::register_notification_action_handler(app);

    Ok(())
}

fn handle_window_event<R: tauri::Runtime>(window: &tauri::Window<R>, event: &tauri::WindowEvent) {
    if window.label() != MAIN_WINDOW_LABEL {
        return;
    }

    // Track focus changes so background scan notifications know whether the user is currently
    // looking at BulkHash or working in another application.
    if let tauri::WindowEvent::Focused(focused) = event {
        window
            .app_handle()
            .state::<AppState>()
            .set_main_window_focused(Some(*focused));
    }

    // Intentionally ignore `WindowEvent::CloseRequested`: other handlers or frontend confirmation
    // dialogs may call `api.prevent_close()`, and marking `shutting_down` there would permanently
    // wedge `AppState` and cancel active scans even when the close is cancelled. Trigger graceful
    // shutdown only once the window is irreversibly destroyed (or on `RunEvent::Exit`).
    if matches!(event, tauri::WindowEvent::Destroyed) {
        let _ = window.app_handle().state::<AppState>().begin_shutdown();
    }
}

/// Handles Tauri application run-loop lifecycle events (`Opened`, `ExitRequested`, `Exit`) to
/// route macOS/iOS file-association launches and ensure graceful shutdown of all active scans.
pub fn handle_run_event<R: tauri::Runtime>(
    app_handle: &tauri::AppHandle<R>,
    event: &tauri::RunEvent,
) {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    if let tauri::RunEvent::Opened { urls } = event {
        let _ = file_association::handle_os_open_urls(app_handle, urls);
    }

    if matches!(
        event,
        tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
    ) {
        let _ = app_handle.state::<AppState>().begin_shutdown();
    }
}
