use bulk_hash_lib::{
    AppSetupOptions, AppState,
    app::{
        AppLocale, AppSettings, DiffViewMode, NotificationLocale, RecentEntryKind, RecentFileEntry,
        SETTINGS_FILE_NAME, ThemeMode, build_app_with_options,
        commands::dto::{
            HashSingleFileResponse, LoadSnapshotResponse, PruneRecentFilesResponse,
            SaveSnapshotResponse, ScanDirectoryResponse, SettingsInfoResponse,
        },
    },
    core::{
        hash_manager::HashAlgorithm, hidden_filter::HiddenFileFilter,
        io::compression::CompressionLevel,
    },
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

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
            "bulkhash_settings_ipc_{prefix}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");
        Self { path: dir }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn trusted_app_origin(config: &tauri::Config) -> tauri::Url {
    if cfg!(dev)
        && let Some(dev_url) = &config.build.dev_url
    {
        return dev_url.clone();
    }
    let origin = if cfg!(any(windows, target_os = "android")) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    origin.parse().expect("valid tauri origin url")
}

fn build_test_app_with_settings_path(
    settings_path: PathBuf,
) -> tauri::App<tauri::test::MockRuntime> {
    let state = AppState::new().with_settings_path(settings_path);
    let context = tauri::test::mock_context(tauri::test::noop_assets());
    let app = build_app_with_options(
        tauri::test::mock_builder(),
        context,
        state,
        AppSetupOptions {
            ensure_base_directories: false,
        },
    )
    .expect("build test app");

    let origin = trusted_app_origin(app.config());
    tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::External(origin))
        .build()
        .expect("build main mock webview window");

    app
}

fn invoke_ipc<T: DeserializeOwned>(
    app: &tauri::App<tauri::test::MockRuntime>,
    cmd: &str,
    payload: Value,
) -> Result<T, Value> {
    let window = app.get_webview_window("main").expect("main window exists");
    let request = tauri::webview::InvokeRequest {
        cmd: cmd.to_owned(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url: trusted_app_origin(app.config()),
        body: tauri::ipc::InvokeBody::Json(payload),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: tauri::test::INVOKE_KEY.to_owned(),
    };
    let response = tauri::test::get_ipc_response(&window, request);
    match response {
        Ok(body) => Ok(body.deserialize::<T>().expect("deserialize ipc response")),
        Err(err) => Err(err),
    }
}

#[test]
fn settings_update_persists_and_reloads_across_restarts() {
    let tmp = TempDir::new("persist_reload");
    let settings_file = tmp.path().join(SETTINGS_FILE_NAME);

    {
        let app = build_test_app_with_settings_path(settings_file.clone());
        let info: SettingsInfoResponse =
            invoke_ipc(&app, "get_settings_info", json!({})).expect("get_settings_info");
        assert!(info.persisted);
        assert_eq!(
            info.settings_path.as_deref(),
            Some(settings_file.to_string_lossy().as_ref())
        );
        assert_eq!(info.settings.default_algorithm, HashAlgorithm::Blake3);
        assert_eq!(info.settings.light_theme, "default-light");
        assert_eq!(info.settings.dark_theme, "catppuccin-mocha");
        assert_eq!(info.settings.font_family, "inter");

        let updated: AppSettings = invoke_ipc(
            &app,
            "update_settings",
            json!({
                "request": {
                    "default_algorithm": "Sha512",
                    "default_compression_level": "best",
                    "default_thread_count": 4,
                    "default_hidden_filter": {
                        "exclude_dotfiles": true,
                        "exclude_os_hidden": true,
                        "exclude_system_files": false
                    },
                    "default_ignore_patterns": ["node_modules/", "*.tmp"],
                    "default_ignore_case_insensitive": true,
                    "default_save_directory": tmp.path().to_string_lossy(),
                    "theme": "dark",
                    "light_theme": "catppuccin-latte",
                    "dark_theme": "nord-dark",
                    "font_family": "ibm-plex-sans",
                    "locale": "de",
                    "custom_titlebar_enabled": false,
                    "sound_effects_enabled": true,
                    "diff_view_mode": "side_by_side",
                    "diff_hide_unchanged": true,
                    "max_recent_files": 25,
                    "notifications": {
                        "enabled": false,
                        "locale": "de",
                        "min_duration_ms": 15000
                    }
                }
            }),
        )
        .expect("update_settings");

        assert_eq!(updated.default_algorithm, HashAlgorithm::Sha512);
        assert_eq!(
            updated.default_compression_level,
            CompressionLevel::new(9).expect("level 9")
        );
        assert_eq!(updated.default_thread_count, Some(4));
        assert_eq!(updated.theme, ThemeMode::Dark);
        assert_eq!(updated.light_theme, "catppuccin-latte");
        assert_eq!(updated.dark_theme, "nord-dark");
        assert_eq!(updated.font_family, "ibm-plex-sans");
        assert_eq!(updated.locale, AppLocale::De);
        assert!(!updated.custom_titlebar_enabled);
        assert!(updated.sound_effects_enabled);
        assert_eq!(updated.diff_view_mode, DiffViewMode::SideBySide);
        assert!(updated.diff_hide_unchanged);
        assert_eq!(updated.max_recent_files, 25);
        assert!(!updated.notifications.enabled);
        assert_eq!(updated.notifications.locale, NotificationLocale::De);
        assert_eq!(updated.notifications.min_duration_ms, 15_000);
        assert!(settings_file.exists(), "settings.json must exist on disk");

        // Clearing nullable fields with `null`
        let cleared: AppSettings = invoke_ipc(
            &app,
            "update_settings",
            json!({
                "request": {
                    "default_thread_count": null,
                    "default_save_directory": null
                }
            }),
        )
        .expect("clear nullable fields");
        assert_eq!(cleared.default_thread_count, None);
        assert_eq!(cleared.default_save_directory, None);
        assert_eq!(cleared.default_algorithm, HashAlgorithm::Sha512);
    }

    // Fresh app startup runs `setup_app` via `run_return` and loads persisted `settings.json`
    let state2 = AppState::new().with_settings_path(settings_file);
    let context2 = tauri::test::mock_context(tauri::test::noop_assets());
    let app2 = build_app_with_options(
        tauri::test::mock_builder(),
        context2,
        state2,
        AppSetupOptions {
            ensure_base_directories: false,
        },
    )
    .expect("build second test app");

    let ready_checked = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ready_checked_cb = std::sync::Arc::clone(&ready_checked);
    let _ = app2.run_return(move |app_handle, event| {
        if matches!(event, tauri::RunEvent::Ready) {
            let origin = trusted_app_origin(app_handle.config());
            let main_window = tauri::WebviewWindowBuilder::new(
                app_handle,
                "main",
                tauri::WebviewUrl::External(origin),
            )
            .build()
            .expect("create mock window");

            let state = app_handle.state::<AppState>();
            assert!(
                state.is_initialized(),
                "setup_app should have initialized AppState"
            );
            let reloaded = state.settings();
            assert_eq!(reloaded.default_algorithm, HashAlgorithm::Sha512);
            assert_eq!(
                reloaded.default_compression_level,
                CompressionLevel::new(9).expect("level 9")
            );
            assert_eq!(reloaded.default_thread_count, None);
            assert_eq!(reloaded.theme, ThemeMode::Dark);
            assert_eq!(reloaded.light_theme, "catppuccin-latte");
            assert_eq!(reloaded.dark_theme, "nord-dark");
            assert_eq!(reloaded.font_family, "ibm-plex-sans");
            assert_eq!(reloaded.locale, AppLocale::De);
            assert_eq!(
                reloaded.default_ignore_patterns,
                vec!["node_modules/", "*.tmp"]
            );
            assert!(!reloaded.notifications.enabled);
            ready_checked_cb.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = main_window.close();
        }
    });
    assert!(
        ready_checked.load(std::sync::atomic::Ordering::SeqCst),
        "RunEvent::Ready should have executed"
    );
}

#[test]
fn settings_validation_rejects_invalid_paths_and_ignore_patterns() {
    let tmp = TempDir::new("validation");
    let app = build_test_app_with_settings_path(tmp.path().join(SETTINGS_FILE_NAME));

    let traversal_err = invoke_ipc::<AppSettings>(
        &app,
        "update_settings",
        json!({
            "request": {
                "default_save_directory": "../escape"
            }
        }),
    )
    .expect_err("path traversal must fail");
    assert_eq!(traversal_err["kind"], "InvalidArgument");

    let pattern_err = invoke_ipc::<AppSettings>(
        &app,
        "update_settings",
        json!({
            "request": {
                "default_ignore_patterns": ["[unclosed-glob"]
            }
        }),
    )
    .expect_err("invalid ignore pattern must fail");
    assert_eq!(pattern_err["kind"], "InvalidIgnorePattern");

    let theme_err = invoke_ipc::<AppSettings>(
        &app,
        "update_settings",
        json!({
            "request": {
                "dark_theme": "../invalid theme!"
            }
        }),
    )
    .expect_err("invalid theme id must fail");
    assert_eq!(theme_err["kind"], "InvalidArgument");

    let font_err = invoke_ipc::<AppSettings>(
        &app,
        "update_settings",
        json!({
            "request": {
                "font_family": "bad font/name"
            }
        }),
    )
    .expect_err("invalid font id must fail");
    assert_eq!(font_err["kind"], "InvalidArgument");
}

#[test]
fn reset_and_reload_settings_commands_work() {
    let tmp = TempDir::new("reset_reload");
    let settings_file = tmp.path().join(SETTINGS_FILE_NAME);
    let app = build_test_app_with_settings_path(settings_file.clone());

    let _: AppSettings = invoke_ipc(
        &app,
        "update_settings",
        json!({
            "request": {
                "default_algorithm": "Md5",
                "theme": "light",
                "light_theme": "rose-pine-dawn",
                "dark_theme": "midnight-slate",
                "font_family": "space-grotesk"
            }
        }),
    )
    .expect("update_settings");

    let _: Vec<RecentFileEntry> = invoke_ipc(
        &app,
        "add_recent_file",
        json!({
            "request": {
                "path": "/tmp/keep-me.hashed",
                "kind": "snapshot"
            }
        }),
    )
    .expect("add_recent_file");

    let reset_keep: AppSettings = invoke_ipc(
        &app,
        "reset_settings",
        json!({
            "request": {
                "preserve_recent_files": true
            }
        }),
    )
    .expect("reset_settings preserve_recent_files");
    assert_eq!(reset_keep.default_algorithm, HashAlgorithm::Blake3);
    assert_eq!(reset_keep.theme, ThemeMode::System);
    assert_eq!(reset_keep.light_theme, "default-light");
    assert_eq!(reset_keep.dark_theme, "catppuccin-mocha");
    assert_eq!(reset_keep.font_family, "inter");
    assert_eq!(reset_keep.recent_files.len(), 1);

    // Edit settings.json externally and reload
    let mut external = reset_keep;
    external.default_algorithm = HashAlgorithm::XxHash3;
    fs::write(
        &settings_file,
        serde_json::to_string_pretty(&external).expect("serialize"),
    )
    .expect("write external settings");

    let reloaded: AppSettings =
        invoke_ipc(&app, "reload_settings", json!({})).expect("reload_settings");
    assert_eq!(reloaded.default_algorithm, HashAlgorithm::XxHash3);
}

#[test]
fn recent_files_crud_pin_and_prune_work() {
    let tmp = TempDir::new("recent_files");
    let existing_file = tmp.path().join("exists.hashed");
    let missing_file = tmp.path().join("missing.hashed");
    fs::write(&existing_file, b"placeholder").expect("write existing file");

    let app = build_test_app_with_settings_path(tmp.path().join(SETTINGS_FILE_NAME));

    let _: Vec<RecentFileEntry> = invoke_ipc(
        &app,
        "add_recent_file",
        json!({
            "request": {
                "path": existing_file.to_string_lossy(),
                "kind": "snapshot",
                "algorithm": "Sha256",
                "file_count": 12
            }
        }),
    )
    .expect("add existing");

    let _: Vec<RecentFileEntry> = invoke_ipc(
        &app,
        "add_recent_file",
        json!({
            "request": {
                "path": missing_file.to_string_lossy(),
                "kind": "snapshot"
            }
        }),
    )
    .expect("add missing");

    let _: Vec<RecentFileEntry> = invoke_ipc(
        &app,
        "add_recent_file",
        json!({
            "request": {
                "path": tmp.path().to_string_lossy(),
                "kind": "directory"
            }
        }),
    )
    .expect("add dir");

    let snapshots_only: Vec<RecentFileEntry> = invoke_ipc(
        &app,
        "list_recent_files",
        json!({
            "request": {
                "kind": "snapshot"
            }
        }),
    )
    .expect("list snapshots");
    assert_eq!(snapshots_only.len(), 2);

    // Pin existing_file
    let pinned: Vec<RecentFileEntry> = invoke_ipc(
        &app,
        "toggle_pin_recent_file",
        json!({
            "request": {
                "path": existing_file.to_string_lossy(),
                "kind": "snapshot",
                "pinned": true
            }
        }),
    )
    .expect("pin existing");
    assert!(pinned[0].pinned);
    assert_eq!(pinned[0].path, existing_file.to_string_lossy());

    // Prune removes missing_file while keeping existing_file and tmp dir
    let pruned: PruneRecentFilesResponse = invoke_ipc(
        &app,
        "prune_missing_recent_files",
        json!({
            "request": {
                "keep_pinned": false
            }
        }),
    )
    .expect("prune missing");
    assert_eq!(pruned.removed_count, 1);
    assert_eq!(pruned.recent_files.len(), 2);

    // Clear with keep_pinned keeps only existing_file
    let after_clear: Vec<RecentFileEntry> = invoke_ipc(
        &app,
        "clear_recent_files",
        json!({
            "request": {
                "keep_pinned": true
            }
        }),
    )
    .expect("clear keep_pinned");
    assert_eq!(after_clear.len(), 1);
    assert_eq!(after_clear[0].path, existing_file.to_string_lossy());

    // Remove explicitly
    let empty: Vec<RecentFileEntry> = invoke_ipc(
        &app,
        "remove_recent_file",
        json!({
            "request": {
                "path": existing_file.to_string_lossy()
            }
        }),
    )
    .expect("remove_recent_file");
    assert!(empty.is_empty());
}

#[test]
fn configured_defaults_apply_to_scan_single_file_save_and_record_recents() {
    let tmp = TempDir::new("defaults_integration");
    let scan_dir = tmp.path().join("project");
    let out_dir = tmp.path().join("out");
    fs::create_dir_all(&scan_dir).expect("create scan dir");
    fs::create_dir_all(&out_dir).expect("create out dir");

    let normal_file = scan_dir.join("hello.txt");
    let dot_file = scan_dir.join(".secret");
    let ignored_file = scan_dir.join("skip.tmp");
    fs::write(&normal_file, b"hello bulkhash").expect("write normal");
    fs::write(&dot_file, b"hidden").expect("write dotfile");
    fs::write(&ignored_file, b"temporary").expect("write ignored");

    let app = build_test_app_with_settings_path(tmp.path().join(SETTINGS_FILE_NAME));

    // Configure SHA-256, compression level 1, exclude dotfiles, and ignore *.tmp
    let _: AppSettings = invoke_ipc(
        &app,
        "update_settings",
        json!({
            "request": {
                "default_algorithm": "Sha256",
                "default_compression_level": 1,
                "default_hidden_filter": HiddenFileFilter::exclude_dotfiles(),
                "default_ignore_patterns": ["*.tmp"]
            }
        }),
    )
    .expect("update_settings");

    // 1. hash_single_file without explicit algorithm uses Sha256
    let single: HashSingleFileResponse = invoke_ipc(
        &app,
        "hash_single_file",
        json!({
            "request": {
                "path": normal_file.to_string_lossy()
            }
        }),
    )
    .expect("hash_single_file");
    assert_eq!(single.file.get_algorithm(), HashAlgorithm::Sha256);

    // 2. scan_directory without explicit algorithm/filter/ignore/compression uses settings
    let saved_file = out_dir.join("scan.hashed");
    let scan_res: ScanDirectoryResponse = invoke_ipc(
        &app,
        "scan_directory",
        json!({
            "request": {
                "path": scan_dir.to_string_lossy(),
                "save_to_path": saved_file.to_string_lossy()
            }
        }),
    )
    .expect("scan_directory");
    assert_eq!(scan_res.meta.get_algorithm(), Some(HashAlgorithm::Sha256));
    assert_eq!(scan_res.file_count, 1, "only hello.txt should be scanned");
    assert_eq!(scan_res.hidden_skipped_count, 1);
    assert_eq!(scan_res.ignored_count, 1);
    let snap_id = scan_res.snapshot_id.expect("snapshot stored in session");

    // 3. save_snapshot without explicit compression_level uses level 1 from settings
    let saved_file_2 = out_dir.join("scan2.hashed");
    let save_res: SaveSnapshotResponse = invoke_ipc(
        &app,
        "save_snapshot",
        json!({
            "request": {
                "snapshot_id": snap_id,
                "destination_path": saved_file_2.to_string_lossy()
            }
        }),
    )
    .expect("save_snapshot");
    assert_eq!(
        save_res.compression_level,
        CompressionLevel::new(1).expect("level 1")
    );

    // 4. load_snapshot records in recent_files
    let _: LoadSnapshotResponse = invoke_ipc(
        &app,
        "load_snapshot",
        json!({
            "request": {
                "path": saved_file.to_string_lossy()
            }
        }),
    )
    .expect("load_snapshot");

    let recents: Vec<RecentFileEntry> =
        invoke_ipc(&app, "list_recent_files", json!({})).expect("list_recent_files");
    assert!(
        recents
            .iter()
            .any(|e| e.kind == RecentEntryKind::Directory && e.path == scan_dir.to_string_lossy())
    );
    assert!(
        recents
            .iter()
            .any(|e| e.kind == RecentEntryKind::Snapshot && e.path == saved_file.to_string_lossy())
    );
    assert!(
        recents.iter().any(
            |e| e.kind == RecentEntryKind::Snapshot && e.path == saved_file_2.to_string_lossy()
        )
    );
}
