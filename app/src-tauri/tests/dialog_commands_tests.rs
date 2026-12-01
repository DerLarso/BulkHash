use bulk_hash_lib::{
    AppSetupOptions, AppState,
    app::{
        DialogBackend, NativeDialogMode, NativeDialogSpec, RawDialogResult, build_app_with_options,
        commands::{
            DEFAULT_PICK_FILE_TITLE, DEFAULT_PICK_FOLDER_TITLE, DEFAULT_PICK_SNAPSHOT_TITLE,
            DEFAULT_PICK_SNAPSHOTS_TITLE, DEFAULT_SAVE_SNAPSHOT_TITLE, SNAPSHOT_DIALOG_FILTER_NAME,
            dto::{DialogPathResponse, DialogPathsResponse, DialogSavePathResponse},
            export_dialog_filters, snapshot_dialog_filters,
        },
        handle_run_event,
    },
    core::io::bulk_hash_error::BulkHashError,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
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
            "bulkhash_dialog_ipc_{prefix}_{}_{nanos}",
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

#[derive(Debug, Default)]
struct ScriptedDialogBackend {
    responses: Mutex<VecDeque<Result<RawDialogResult, BulkHashError>>>,
    captured_specs: Mutex<Vec<NativeDialogSpec>>,
}

impl ScriptedDialogBackend {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn push_ok(&self, result: RawDialogResult) {
        self.responses
            .lock()
            .expect("lock responses")
            .push_back(Ok(result));
    }

    fn push_err(&self, err: BulkHashError) {
        self.responses
            .lock()
            .expect("lock responses")
            .push_back(Err(err));
    }

    fn take_specs(&self) -> Vec<NativeDialogSpec> {
        std::mem::take(&mut *self.captured_specs.lock().expect("lock specs"))
    }
}

impl DialogBackend for ScriptedDialogBackend {
    fn run(&self, spec: &NativeDialogSpec) -> Result<RawDialogResult, BulkHashError> {
        self.captured_specs
            .lock()
            .expect("lock specs")
            .push(spec.clone());
        self.responses
            .lock()
            .expect("lock responses")
            .pop_front()
            .unwrap_or(Ok(RawDialogResult::Cancelled))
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

fn ipc_request(url: tauri::Url, cmd: &str, payload: Value) -> tauri::webview::InvokeRequest {
    tauri::webview::InvokeRequest {
        cmd: cmd.into(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url,
        body: tauri::ipc::InvokeBody::Json(payload),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: tauri::test::INVOKE_KEY.to_string(),
    }
}

fn invoke_ok<T: DeserializeOwned>(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    origin: &tauri::Url,
    cmd: &str,
    payload: Value,
) -> T {
    let response = tauri::test::get_ipc_response(webview, ipc_request(origin.clone(), cmd, payload))
        .unwrap_or_else(|err| panic!("IPC command '{cmd}' unexpectedly failed: {err:?}"));
    response
        .deserialize()
        .unwrap_or_else(|err| panic!("failed to deserialize '{cmd}' response: {err}"))
}

fn invoke_err_json(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    origin: &tauri::Url,
    cmd: &str,
    payload: Value,
) -> Value {
    tauri::test::get_ipc_response(webview, ipc_request(origin.clone(), cmd, payload))
        .expect_err(&format!("IPC command '{cmd}' was expected to fail"))
}

fn run_mock_dialog_ipc<F>(backend: Arc<ScriptedDialogBackend>, test_body: F)
where
    F: FnOnce(
            &tauri::AppHandle<tauri::test::MockRuntime>,
            &tauri::WebviewWindow<tauri::test::MockRuntime>,
            &tauri::Url,
            &ScriptedDialogBackend,
        ) + 'static,
{
    let webview_data_dir = TempDir::new("webview");
    let mut context = tauri::generate_context!();
    for window in &mut context.config_mut().app.windows {
        window.create = false;
    }

    let backend_for_test = Arc::clone(&backend);
    let state = AppState::new().with_dialog_backend(backend);

    let app = build_app_with_options(
        tauri::test::mock_builder(),
        context,
        state,
        AppSetupOptions {
            ensure_base_directories: false,
        },
    )
    .expect("build mock BulkHash Tauri app");

    let ran = Arc::new(AtomicBool::new(false));
    let ran_cb = Arc::clone(&ran);
    let data_dir_path = webview_data_dir.path().to_path_buf();
    let mut test_body = Some(test_body);

    let exit_code = app.run_return(move |app_handle, event| {
        handle_run_event(app_handle, &event);
        if matches!(event, tauri::RunEvent::Ready) {
            ran_cb.store(true, Ordering::SeqCst);
            let main_cfg = &app_handle.config().app.windows[0];
            let main_window = tauri::WebviewWindowBuilder::from_config(app_handle, main_cfg)
                .expect("build webview from tauri.conf.json")
                .data_directory(data_dir_path.clone())
                .build()
                .expect("create main webview window");
            let origin = trusted_app_origin(app_handle.config());

            if let Some(body) = test_body.take() {
                body(app_handle, &main_window, &origin, &backend_for_test);
            }
            let _ = main_window.close();
        }
    });

    assert_eq!(exit_code, 0);
    assert!(ran.load(Ordering::SeqCst), "mock Tauri Ready event must run");
}

#[test]
fn ipc_pick_folder_enforces_strict_single_directory_mode_and_validation() {
    let fixture = TempDir::new("pick_folder");
    let target_dir = fixture.path().join("project");
    let regular_file = fixture.path().join("readme.txt");
    fs::create_dir_all(&target_dir).expect("create project dir");
    fs::write(&regular_file, b"hello").expect("write regular file");

    let backend = ScriptedDialogBackend::new();
    let target_dir_clone = target_dir.clone();
    let regular_file_clone = regular_file.clone();
    let fixture_path = fixture.path().to_path_buf();

    run_mock_dialog_ipc(backend, move |_app, webview, origin, mock| {
        // 1. Default request selects a single directory
        mock.push_ok(RawDialogResult::Single(target_dir_clone.clone()));
        let res: DialogPathResponse = invoke_ok(webview, origin, "pick_folder", json!({}));
        assert!(!res.cancelled);
        assert_eq!(
            res.path.as_deref(),
            Some(target_dir_clone.to_string_lossy().as_ref())
        );

        let specs = mock.take_specs();
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].mode, NativeDialogMode::PickFolder);
        assert_eq!(specs[0].title, DEFAULT_PICK_FOLDER_TITLE);
        assert!(specs[0].filters.is_empty());
        assert_eq!(specs[0].file_name, None);
        assert_eq!(specs[0].starting_directory, None);

        // 2. Custom title, starting directory (file -> falls back to parent), and cancellation
        mock.push_ok(RawDialogResult::Cancelled);
        let cancelled: DialogPathResponse = invoke_ok(
            webview,
            origin,
            "pick_folder",
            json!({
                "request": {
                    "title": "Ordner zum Scannen auswählen",
                    "default_directory": regular_file_clone.to_string_lossy(),
                    "can_create_directories": false
                }
            }),
        );
        assert!(cancelled.cancelled);
        assert_eq!(cancelled.path, None);

        let specs = mock.take_specs();
        assert_eq!(specs[0].mode, NativeDialogMode::PickFolder);
        assert_eq!(specs[0].title, "Ordner zum Scannen auswählen");
        assert_eq!(specs[0].starting_directory.as_deref(), Some(fixture_path.as_path()));
        assert_eq!(specs[0].can_create_directories, Some(false));

        // 3. Reject regular file returned by OS dialog
        mock.push_ok(RawDialogResult::Single(regular_file_clone.clone()));
        let err = invoke_err_json(webview, origin, "pick_folder", json!({}));
        assert_eq!(err["kind"], "NotADirectory");

        // 4. Reject missing directory
        mock.push_ok(RawDialogResult::Single(fixture_path.join("does_not_exist")));
        let err = invoke_err_json(webview, origin, "pick_folder", json!({}));
        assert_eq!(err["kind"], "PathNotFound");

        // 5. Reject multiple paths from a folder picker
        mock.push_ok(RawDialogResult::Multiple(vec![
            target_dir_clone.clone(),
            fixture_path.clone(),
        ]));
        let err = invoke_err_json(webview, origin, "pick_folder", json!({}));
        assert_eq!(err["kind"], "DialogError");

        // 6. Reject traversal in default_directory before even invoking the OS backend
        let _ = mock.take_specs();
        let err = invoke_err_json(
            webview,
            origin,
            "pick_folder",
            json!({ "request": { "default_directory": "/tmp/../etc" } }),
        );
        assert_eq!(err["kind"], "InvalidArgument");
        assert!(mock.take_specs().is_empty());
    });
}

#[cfg(unix)]
#[test]
fn ipc_pick_folder_accepts_dir_symlink_and_rejects_file_symlink() {
    use std::os::unix::fs::symlink;

    let fixture = TempDir::new("folder_symlinks");
    let real_dir = fixture.path().join("real_dir");
    let real_file = fixture.path().join("real_file.txt");
    fs::create_dir_all(&real_dir).expect("create real_dir");
    fs::write(&real_file, b"data").expect("write real_file");

    let link_to_dir = fixture.path().join("link_to_dir");
    let link_to_file = fixture.path().join("link_to_file");
    symlink(&real_dir, &link_to_dir).expect("symlink dir");
    symlink(&real_file, &link_to_file).expect("symlink file");

    let backend = ScriptedDialogBackend::new();
    run_mock_dialog_ipc(backend, move |_app, webview, origin, mock| {
        mock.push_ok(RawDialogResult::Single(link_to_dir.clone()));
        let ok: DialogPathResponse = invoke_ok(webview, origin, "pick_folder", json!({}));
        assert!(!ok.cancelled);
        assert_eq!(
            ok.path.as_deref(),
            Some(link_to_dir.to_string_lossy().as_ref())
        );

        mock.push_ok(RawDialogResult::Single(link_to_file));
        let err = invoke_err_json(webview, origin, "pick_folder", json!({}));
        assert_eq!(err["kind"], "NotADirectory");
    });
}

#[test]
fn ipc_pick_snapshot_file_and_files_strictly_enforce_hashed_extension_and_file_type() {
    let fixture = TempDir::new("pick_snapshots");
    let snap_a = fixture.path().join("before.hashed");
    let snap_b = fixture.path().join("AFTER.HASHED");
    let plain_txt = fixture.path().join("notes.txt");
    let no_ext = fixture.path().join("README");
    let dir_named_hashed = fixture.path().join("trap.hashed");
    fs::write(&snap_a, b"snapshot-a").expect("write snap_a");
    fs::write(&snap_b, b"snapshot-b").expect("write snap_b");
    fs::write(&plain_txt, b"plain").expect("write txt");
    fs::write(&no_ext, b"no-ext").expect("write no_ext");
    fs::create_dir_all(&dir_named_hashed).expect("create dir named trap.hashed");

    let backend = ScriptedDialogBackend::new();
    let fixture_dir = fixture.path().to_path_buf();

    run_mock_dialog_ipc(backend, move |_app, webview, origin, mock| {
        // 1. Single .hashed file passes and uses strict .hashed-only OS filter
        mock.push_ok(RawDialogResult::Single(snap_a.clone()));
        let single: DialogPathResponse = invoke_ok(
            webview,
            origin,
            "pick_snapshot_file",
            json!({ "request": { "default_directory": fixture_dir.to_string_lossy() } }),
        );
        assert!(!single.cancelled);
        assert_eq!(single.path.as_deref(), Some(snap_a.to_string_lossy().as_ref()));

        let specs = mock.take_specs();
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].mode, NativeDialogMode::PickFile);
        assert_eq!(specs[0].title, DEFAULT_PICK_SNAPSHOT_TITLE);
        assert_eq!(specs[0].filters, snapshot_dialog_filters());
        assert_eq!(specs[0].filters[0].name, SNAPSHOT_DIALOG_FILTER_NAME);
        assert_eq!(specs[0].starting_directory.as_deref(), Some(fixture_dir.as_path()));

        // 2. Uppercase .HASHED file passes
        mock.push_ok(RawDialogResult::Single(snap_b.clone()));
        let upper: DialogPathResponse = invoke_ok(webview, origin, "pick_snapshot_file", json!({}));
        assert!(!upper.cancelled);
        assert_eq!(upper.path.as_deref(), Some(snap_b.to_string_lossy().as_ref()));

        // 3. Reject non-.hashed file (.txt and no extension)
        mock.push_ok(RawDialogResult::Single(plain_txt.clone()));
        let err = invoke_err_json(webview, origin, "pick_snapshot_file", json!({}));
        assert_eq!(err["kind"], "InvalidEnding");

        mock.push_ok(RawDialogResult::Single(no_ext.clone()));
        let err = invoke_err_json(webview, origin, "pick_snapshot_file", json!({}));
        assert_eq!(err["kind"], "InvalidEnding");

        // 4. Reject directory even when named *.hashed
        mock.push_ok(RawDialogResult::Single(dir_named_hashed.clone()));
        let err = invoke_err_json(webview, origin, "pick_snapshot_file", json!({}));
        assert_eq!(err["kind"], "NotAFile");

        // 5. Reject missing .hashed file
        mock.push_ok(RawDialogResult::Single(fixture_dir.join("missing.hashed")));
        let err = invoke_err_json(webview, origin, "pick_snapshot_file", json!({}));
        assert_eq!(err["kind"], "FileNotFound");

        // 6. Multi-select .hashed files preserves order and deduplicates
        let _ = mock.take_specs();
        mock.push_ok(RawDialogResult::Multiple(vec![
            snap_a.clone(),
            snap_b.clone(),
            snap_a.clone(),
        ]));
        let multi: DialogPathsResponse =
            invoke_ok(webview, origin, "pick_snapshot_files", json!({}));
        assert!(!multi.cancelled);
        assert_eq!(
            multi.paths,
            vec![
                snap_a.to_string_lossy().into_owned(),
                snap_b.to_string_lossy().into_owned(),
            ]
        );
        let specs = mock.take_specs();
        assert_eq!(specs[0].mode, NativeDialogMode::PickFiles);
        assert_eq!(specs[0].title, DEFAULT_PICK_SNAPSHOTS_TITLE);
        assert_eq!(specs[0].filters, snapshot_dialog_filters());

        // 7. Multi-select cancellation / empty vector
        mock.push_ok(RawDialogResult::Cancelled);
        let multi_cancelled: DialogPathsResponse =
            invoke_ok(webview, origin, "pick_snapshot_files", json!({}));
        assert!(multi_cancelled.cancelled);
        assert!(multi_cancelled.paths.is_empty());

        // 8. Multi-select rejects entire batch if any item is non-.hashed or a directory
        mock.push_ok(RawDialogResult::Multiple(vec![snap_a.clone(), plain_txt]));
        let err = invoke_err_json(webview, origin, "pick_snapshot_files", json!({}));
        assert_eq!(err["kind"], "InvalidEnding");

        mock.push_ok(RawDialogResult::Multiple(vec![snap_a, dir_named_hashed]));
        let err = invoke_err_json(webview, origin, "pick_snapshot_files", json!({}));
        assert_eq!(err["kind"], "NotAFile");
    });
}

#[test]
fn ipc_pick_save_snapshot_file_enforces_hashed_extension_and_handles_omitted_suffix() {
    let fixture = TempDir::new("save_snapshot");
    let existing_snap = fixture.path().join("existing.hashed");
    let dir_trap = fixture.path().join("dir_trap.hashed");
    fs::write(&existing_snap, b"old").expect("write existing");
    fs::create_dir_all(&dir_trap).expect("create dir trap");

    let backend = ScriptedDialogBackend::new();
    let fixture_dir = fixture.path().to_path_buf();

    run_mock_dialog_ipc(backend, move |_app, webview, origin, mock| {
        // 1. Save with suggested name normalized to .hashed and explicit .hashed destination
        let target_new = fixture_dir.join("release.hashed");
        mock.push_ok(RawDialogResult::Single(target_new.clone()));
        let saved: DialogSavePathResponse = invoke_ok(
            webview,
            origin,
            "pick_save_snapshot_file",
            json!({
                "request": {
                    "default_directory": fixture_dir.to_string_lossy(),
                    "default_file_name": "release",
                    "can_create_directories": true
                }
            }),
        );
        assert!(!saved.cancelled);
        assert_eq!(saved.path.as_deref(), Some(target_new.to_string_lossy().as_ref()));
        assert!(!saved.extension_appended);
        assert!(!saved.already_exists);

        let specs = mock.take_specs();
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].mode, NativeDialogMode::SaveFile);
        assert_eq!(specs[0].title, DEFAULT_SAVE_SNAPSHOT_TITLE);
        assert_eq!(specs[0].filters, snapshot_dialog_filters());
        assert_eq!(specs[0].file_name.as_deref(), Some("release.hashed"));
        assert_eq!(specs[0].can_create_directories, Some(true));

        // 2. Omitted extension (common on Linux GTK save dialogs) auto-appends .hashed
        mock.push_ok(RawDialogResult::Single(fixture_dir.join("existing")));
        let appended_collision: DialogSavePathResponse =
            invoke_ok(webview, origin, "pick_save_snapshot_file", json!({}));
        assert!(!appended_collision.cancelled);
        assert_eq!(
            appended_collision.path.as_deref(),
            Some(existing_snap.to_string_lossy().as_ref())
        );
        assert!(appended_collision.extension_appended);
        assert!(appended_collision.already_exists);

        // 3. Cancellation returns clean cancelled response
        mock.push_ok(RawDialogResult::Cancelled);
        let cancelled: DialogSavePathResponse =
            invoke_ok(webview, origin, "pick_save_snapshot_file", json!({}));
        assert!(cancelled.cancelled);
        assert_eq!(cancelled.path, None);
        assert!(!cancelled.extension_appended);
        assert!(!cancelled.already_exists);

        // 4. Explicit wrong extension rejected with InvalidEnding
        mock.push_ok(RawDialogResult::Single(fixture_dir.join("backup.zip")));
        let err = invoke_err_json(webview, origin, "pick_save_snapshot_file", json!({}));
        assert_eq!(err["kind"], "InvalidEnding");

        mock.push_ok(RawDialogResult::Single(fixture_dir.join("trailing.")));
        let err = invoke_err_json(webview, origin, "pick_save_snapshot_file", json!({}));
        assert_eq!(err["kind"], "InvalidEnding");

        // 5. Existing directory rejected with NotAFile
        mock.push_ok(RawDialogResult::Single(dir_trap));
        let err = invoke_err_json(webview, origin, "pick_save_snapshot_file", json!({}));
        assert_eq!(err["kind"], "NotAFile");

        // 6. Missing parent directory rejected with PathNotFound
        mock.push_ok(RawDialogResult::Single(
            fixture_dir.join("no_such_parent").join("snap.hashed"),
        ));
        let err = invoke_err_json(webview, origin, "pick_save_snapshot_file", json!({}));
        assert_eq!(err["kind"], "PathNotFound");

        // 7. Invalid default_file_name containing path separators rejected before opening dialog
        let _ = mock.take_specs();
        let err = invoke_err_json(
            webview,
            origin,
            "pick_save_snapshot_file",
            json!({ "request": { "default_file_name": "../escape.hashed" } }),
        );
        assert_eq!(err["kind"], "InvalidArgument");
        assert!(mock.take_specs().is_empty());
    });
}

#[test]
fn ipc_pick_file_and_pick_save_export_file_enforce_regular_files_and_export_formats() {
    let fixture = TempDir::new("file_and_export");
    let sub_dir = fixture.path().join("folder");
    let bin_file = fixture.path().join("firmware.bin");
    let ignore_file = fixture.path().join(".bulkhashignore");
    let txt_file = fixture.path().join("rules.TXT");
    fs::create_dir_all(&sub_dir).expect("create sub_dir");
    fs::write(&bin_file, b"\x00\x01\x02").expect("write bin");
    fs::write(&ignore_file, b"node_modules/\n").expect("write ignore");
    fs::write(&txt_file, b"*.tmp\n").expect("write txt");

    let backend = ScriptedDialogBackend::new();
    let fixture_dir = fixture.path().to_path_buf();

    run_mock_dialog_ipc(backend, move |_app, webview, origin, mock| {
        // 1. pick_file accepts any regular file (including dotfiles) and rejects folders
        mock.push_ok(RawDialogResult::Single(bin_file.clone()));
        let picked_bin: DialogPathResponse = invoke_ok(webview, origin, "pick_file", json!({}));
        assert!(!picked_bin.cancelled);
        assert_eq!(picked_bin.path.as_deref(), Some(bin_file.to_string_lossy().as_ref()));
        let specs = mock.take_specs();
        assert_eq!(specs[0].mode, NativeDialogMode::PickFile);
        assert_eq!(specs[0].title, DEFAULT_PICK_FILE_TITLE);
        assert!(specs[0].filters.is_empty());

        mock.push_ok(RawDialogResult::Single(ignore_file.clone()));
        let picked_dotfile: DialogPathResponse = invoke_ok(webview, origin, "pick_file", json!({}));
        assert_eq!(
            picked_dotfile.path.as_deref(),
            Some(ignore_file.to_string_lossy().as_ref())
        );

        mock.push_ok(RawDialogResult::Single(sub_dir));
        let err = invoke_err_json(webview, origin, "pick_file", json!({}));
        assert_eq!(err["kind"], "NotAFile");

        // 2. pick_file with explicit custom filters validates returned extension
        mock.push_ok(RawDialogResult::Single(txt_file.clone()));
        let picked_txt: DialogPathResponse = invoke_ok(
            webview,
            origin,
            "pick_file",
            json!({
                "request": {
                    "filters": [{ "name": "Text Files", "extensions": [".txt"] }]
                }
            }),
        );
        assert_eq!(picked_txt.path.as_deref(), Some(txt_file.to_string_lossy().as_ref()));

        mock.push_ok(RawDialogResult::Single(bin_file));
        let err = invoke_err_json(
            webview,
            origin,
            "pick_file",
            json!({
                "request": {
                    "filters": [{ "name": "Text Files", "extensions": ["txt"] }]
                }
            }),
        );
        assert_eq!(err["kind"], "InvalidFileExtension");

        // 3. pick_save_export_file for markdown, html, csv, json
        let _ = mock.take_specs();
        for (format_str, expected_ext, enum_variant) in [
            ("markdown", "md", bulk_hash_lib::app::commands::dto::ExportDialogFormat::Markdown),
            ("html", "html", bulk_hash_lib::app::commands::dto::ExportDialogFormat::Html),
            ("csv", "csv", bulk_hash_lib::app::commands::dto::ExportDialogFormat::Csv),
            ("json", "json", bulk_hash_lib::app::commands::dto::ExportDialogFormat::Json),
        ] {
            mock.push_ok(RawDialogResult::Single(fixture_dir.join("diff_report")));
            let resp: DialogSavePathResponse = invoke_ok(
                webview,
                origin,
                "pick_save_export_file",
                json!({
                    "request": {
                        "format": format_str,
                        "default_file_name": "diff_report"
                    }
                }),
            );
            assert!(!resp.cancelled);
            assert!(resp.extension_appended);
            assert_eq!(
                resp.path.as_deref(),
                Some(
                    fixture_dir
                        .join(format!("diff_report.{expected_ext}"))
                        .to_string_lossy()
                        .as_ref()
                )
            );

            let specs = mock.take_specs();
            assert_eq!(specs[0].mode, NativeDialogMode::SaveFile);
            assert_eq!(specs[0].filters, export_dialog_filters(enum_variant));
            assert_eq!(
                specs[0].file_name.as_deref(),
                Some(format!("diff_report.{expected_ext}").as_str())
            );
        }

        // 4. pick_save_export_file rejects mismatched extension
        mock.push_ok(RawDialogResult::Single(fixture_dir.join("report.txt")));
        let err = invoke_err_json(
            webview,
            origin,
            "pick_save_export_file",
            json!({ "request": { "format": "html" } }),
        );
        assert_eq!(err["kind"], "InvalidFileExtension");
    });
}

#[test]
fn ipc_dialog_commands_reject_during_app_shutdown_and_propagate_backend_errors() {
    let backend = ScriptedDialogBackend::new();

    run_mock_dialog_ipc(backend, move |app_handle, webview, origin, mock| {
        // Propagate backend DialogError cleanly
        mock.push_err(BulkHashError::DialogError(String::from("portal unavailable")));
        let err = invoke_err_json(webview, origin, "pick_folder", json!({}));
        assert_eq!(err["kind"], "DialogError");
        assert!(
            err["message"]
                .as_str()
                .is_some_and(|msg| msg.contains("portal unavailable"))
        );

        // Once shutdown starts, dialog commands immediately return AppShuttingDown without invoking OS dialogs
        let _ = mock.take_specs();
        let _ = app_handle.state::<AppState>().begin_shutdown();

        for (cmd, payload) in [
            ("pick_folder", json!({})),
            ("pick_snapshot_file", json!({})),
            ("pick_snapshot_files", json!({})),
            ("pick_save_snapshot_file", json!({})),
            ("pick_file", json!({})),
            ("pick_save_export_file", json!({ "request": { "format": "json" } })),
        ] {
            let err = invoke_err_json(webview, origin, cmd, payload);
            assert_eq!(err["kind"], "AppShuttingDown", "command '{cmd}' must fail during shutdown");
        }
        assert!(
            mock.take_specs().is_empty(),
            "OS dialog backend must never be called after shutdown starts"
        );
    });
}
