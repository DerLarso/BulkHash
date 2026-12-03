use bulk_hash_lib::{
    AppSetupOptions, AppState,
    app::{
        FILES_OPENED_EVENT, FileAssociationActionResult, FileAssociationBackend,
        FileAssociationRegistrationScope, FileAssociationStatus, FileOpenSource, FilesOpenedEvent,
        MAIN_WINDOW_LABEL, OpenedFileEntry, OpenedPathKind, SNAPSHOT_FILE_EXTENSION,
        SNAPSHOT_MIME_TYPE, build_app_with_options, handle_os_open_urls, handle_run_event,
        handle_single_instance_args,
    },
    core::io::bulk_hash_error::BulkHashError,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{Listener, Manager};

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
            "bulkhash_fa_ipc_{prefix}_{}_{nanos}",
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

#[derive(Debug)]
struct ScriptedFileAssociationBackend {
    registered: Mutex<bool>,
    fail_with: Mutex<Option<String>>,
}

impl ScriptedFileAssociationBackend {
    fn new(initially_registered: bool) -> Arc<Self> {
        Arc::new(Self {
            registered: Mutex::new(initially_registered),
            fail_with: Mutex::new(None),
        })
    }

    fn set_failure(&self, message: Option<&str>) {
        *self.fail_with.lock().expect("lock fail_with") = message.map(str::to_owned);
    }

    fn build_status(&self) -> FileAssociationStatus {
        let registered = *self.registered.lock().expect("lock registered");
        FileAssociationStatus {
            extension: String::from(SNAPSHOT_FILE_EXTENSION),
            mime_type: String::from(SNAPSHOT_MIME_TYPE),
            registered,
            can_manage: true,
            scope: FileAssociationRegistrationScope::User,
            executable_path: Some(String::from("/opt/bulkhash/BulkHash")),
            desktop_entry_path: Some(String::from("/tmp/de.derlarso.BulkHash.desktop")),
            mime_package_path: Some(String::from("/tmp/de.derlarso.BulkHash.xml")),
            detail: if registered {
                String::from("Registered in scripted backend")
            } else {
                String::from("Not registered in scripted backend")
            },
        }
    }
}

impl FileAssociationBackend for ScriptedFileAssociationBackend {
    fn status(&self) -> Result<FileAssociationStatus, BulkHashError> {
        if let Some(reason) = self.fail_with.lock().expect("lock fail_with").clone() {
            return Err(BulkHashError::FileAssociationError(reason));
        }
        Ok(self.build_status())
    }

    fn register(&self) -> Result<FileAssociationActionResult, BulkHashError> {
        if let Some(reason) = self.fail_with.lock().expect("lock fail_with").clone() {
            return Err(BulkHashError::FileAssociationError(reason));
        }
        let mut guard = self.registered.lock().expect("lock registered");
        let changed = !*guard;
        *guard = true;
        drop(guard);
        Ok(FileAssociationActionResult {
            changed,
            status: self.build_status(),
            message: String::from("Registered .hashed file association"),
        })
    }

    fn unregister(&self) -> Result<FileAssociationActionResult, BulkHashError> {
        if let Some(reason) = self.fail_with.lock().expect("lock fail_with").clone() {
            return Err(BulkHashError::FileAssociationError(reason));
        }
        let mut guard = self.registered.lock().expect("lock registered");
        let changed = *guard;
        *guard = false;
        drop(guard);
        Ok(FileAssociationActionResult {
            changed,
            status: self.build_status(),
            message: String::from("Unregistered .hashed file association"),
        })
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

fn invoke_json(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    origin: &tauri::Url,
    cmd: &str,
    payload: Value,
) -> Result<tauri::ipc::InvokeResponseBody, Value> {
    let req = tauri::webview::InvokeRequest {
        cmd: cmd.into(),
        callback: tauri::ipc::CallbackFn(0),
        error: tauri::ipc::CallbackFn(1),
        url: origin.clone(),
        body: tauri::ipc::InvokeBody::Json(payload),
        headers: tauri::http::HeaderMap::default(),
        invoke_key: tauri::test::INVOKE_KEY.to_string(),
    };
    tauri::test::get_ipc_response(webview, req)
}

fn invoke_ok<T: DeserializeOwned>(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    origin: &tauri::Url,
    cmd: &str,
    payload: Value,
) -> T {
    invoke_json(webview, origin, cmd, payload)
        .unwrap_or_else(|err| panic!("IPC command '{cmd}' unexpectedly failed: {err}"))
        .deserialize()
        .unwrap_or_else(|err| panic!("failed to deserialize '{cmd}' response: {err}"))
}

fn invoke_err(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    origin: &tauri::Url,
    cmd: &str,
    payload: Value,
) -> Value {
    invoke_json(webview, origin, cmd, payload)
        .expect_err(&format!("IPC command '{cmd}' should have failed"))
}

fn with_mock_app<F>(state: AppState, check: F)
where
    F: FnOnce(
            &tauri::AppHandle<tauri::test::MockRuntime>,
            &tauri::WebviewWindow<tauri::test::MockRuntime>,
            &tauri::Url,
        ) + 'static,
{
    let webview_data_dir = TempDir::new("webview_data");
    let mut context = tauri::generate_context!();
    for window in &mut context.config_mut().app.windows {
        window.create = false;
    }

    let app = build_app_with_options(
        tauri::test::mock_builder(),
        context,
        state,
        AppSetupOptions {
            ensure_base_directories: false,
        },
    )
    .expect("build mock BulkHash app");

    let data_dir_path = webview_data_dir.path().to_path_buf();
    let mut check = Some(check);

    let exit_code = app.run_return(move |app_handle, event| {
        handle_run_event(app_handle, &event);
        if matches!(event, tauri::RunEvent::Ready) {
            let main_cfg = &app_handle.config().app.windows[0];
            let main_window = tauri::WebviewWindowBuilder::from_config(app_handle, main_cfg)
                .expect("build webview builder from real tauri.conf.json")
                .data_directory(data_dir_path.clone())
                .build()
                .expect("create main webview window");
            let origin = trusted_app_origin(app_handle.config());

            if let Some(run_check) = check.take() {
                run_check(app_handle, &main_window, &origin);
            }
            let _ = main_window.close();
        }
    });

    assert_eq!(exit_code, 0);
}

#[test]
fn ipc_take_pending_open_files_drains_classified_startup_entries_and_is_idempotent() {
    let temp = TempDir::new("startup_drain");
    let snap = temp.path().join("release.hashed");
    let folder = temp.path().join("scan_target");
    fs::write(&snap, b"stub").expect("write stub snapshot");
    fs::create_dir(&folder).expect("create target dir");

    let state = AppState::new();
    state.push_startup_paths([snap.clone(), folder.clone()]);

    with_mock_app(state, move |_app_handle, webview, origin| {
        let entries: Vec<OpenedFileEntry> =
            invoke_ok(webview, origin, "take_pending_open_files", json!({}));
        assert_eq!(entries.len(), 2);

        assert_eq!(entries[0].path, snap.to_string_lossy());
        assert_eq!(entries[0].kind, OpenedPathKind::Snapshot);
        assert!(entries[0].is_snapshot);
        assert!(entries[0].exists);
        assert_eq!(entries[0].source, FileOpenSource::StartupArgs);

        assert_eq!(entries[1].path, folder.to_string_lossy());
        assert_eq!(entries[1].kind, OpenedPathKind::Directory);
        assert!(!entries[1].is_snapshot);
        assert!(entries[1].exists);
        assert_eq!(entries[1].source, FileOpenSource::StartupArgs);

        let second_drain: Vec<OpenedFileEntry> =
            invoke_ok(webview, origin, "take_pending_open_files", json!({}));
        assert!(second_drain.is_empty());
    });
}

#[test]
fn ipc_file_association_status_register_and_unregister_roundtrip_with_injected_backend() {
    let backend = ScriptedFileAssociationBackend::new(false);
    let state = AppState::new().with_file_association_backend(Arc::clone(&backend) as _);

    with_mock_app(state, move |_app_handle, webview, origin| {
        let initial: FileAssociationStatus =
            invoke_ok(webview, origin, "get_file_association_status", json!({}));
        assert_eq!(initial.extension, SNAPSHOT_FILE_EXTENSION);
        assert_eq!(initial.mime_type, SNAPSHOT_MIME_TYPE);
        assert!(!initial.registered);
        assert!(initial.can_manage);

        let registered: FileAssociationActionResult =
            invoke_ok(webview, origin, "register_file_association", json!({}));
        assert!(registered.changed);
        assert!(registered.status.registered);

        let after_reg: FileAssociationStatus =
            invoke_ok(webview, origin, "get_file_association_status", json!({}));
        assert!(after_reg.registered);

        let unregistered: FileAssociationActionResult =
            invoke_ok(webview, origin, "unregister_file_association", json!({}));
        assert!(unregistered.changed);
        assert!(!unregistered.status.registered);

        let unreg_again: FileAssociationActionResult =
            invoke_ok(webview, origin, "unregister_file_association", json!({}));
        assert!(!unreg_again.changed);
        assert!(!unreg_again.status.registered);
    });
}

#[test]
fn ipc_file_association_errors_serialize_as_file_association_error() {
    let backend = ScriptedFileAssociationBackend::new(false);
    backend.set_failure(Some("simulated xdg write failure"));
    let state = AppState::new().with_file_association_backend(Arc::clone(&backend) as _);

    with_mock_app(state, move |_app_handle, webview, origin| {
        let err = invoke_err(webview, origin, "register_file_association", json!({}));
        assert_eq!(err["kind"], "FileAssociationError");
        assert!(
            err["message"]
                .as_str()
                .is_some_and(|msg| msg.contains("simulated xdg write failure"))
        );
    });
}

#[test]
fn single_instance_args_forward_relative_and_file_uri_paths_emit_event_and_queue_entries() {
    let temp = TempDir::new("single_instance");
    let snap_a = temp.path().join("first.hashed");
    let snap_b = temp.path().join("with space.hashed");
    fs::write(&snap_a, b"stub").expect("write snap a");
    fs::write(&snap_b, b"stub").expect("write snap b");

    let snap_b_url = tauri::Url::from_file_path(&snap_b)
        .expect("file url for snap b")
        .to_string();
    let cwd = temp.path().to_string_lossy().into_owned();

    with_mock_app(AppState::new(), move |app_handle, webview, origin| {
        let received = Arc::new(Mutex::new(Vec::<FilesOpenedEvent>::new()));
        let received_cb = Arc::clone(&received);
        app_handle.listen(FILES_OPENED_EVENT, move |event| {
            let parsed: FilesOpenedEvent =
                serde_json::from_str(event.payload()).expect("parse FilesOpenedEvent");
            received_cb.lock().expect("lock received").push(parsed);
        });

        let args = vec![
            String::from("BulkHash"),
            String::from("--flag-ignored"),
            String::from("first.hashed"),
            snap_b_url.clone(),
        ];
        let forwarded = handle_single_instance_args(app_handle, &args, &cwd);
        assert_eq!(forwarded.len(), 2);
        assert_eq!(forwarded[0].path, snap_a.to_string_lossy());
        assert_eq!(forwarded[0].kind, OpenedPathKind::Snapshot);
        assert_eq!(forwarded[0].source, FileOpenSource::SingleInstance);
        assert_eq!(forwarded[1].path, snap_b.to_string_lossy());
        assert_eq!(forwarded[1].kind, OpenedPathKind::Snapshot);

        let events = received.lock().expect("lock received");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].source, FileOpenSource::SingleInstance);
        assert_eq!(events[0].paths.len(), 2);
        drop(events);

        let drained: Vec<OpenedFileEntry> =
            invoke_ok(webview, origin, "take_pending_open_files", json!({}));
        assert_eq!(drained, forwarded);

        assert!(app_handle.get_webview_window(MAIN_WINDOW_LABEL).is_some());
    });
}

#[test]
fn os_open_urls_decode_file_urls_emit_event_and_queue_entries() {
    let temp = TempDir::new("os_open_urls");
    let snap = temp.path().join("macos open.hashed");
    fs::write(&snap, b"stub").expect("write snap");
    let snap_url = tauri::Url::from_file_path(&snap).expect("file url");
    let ignored_http_url: tauri::Url = "https://example.com/ignored.hashed"
        .parse()
        .expect("parse http url");

    with_mock_app(AppState::new(), move |app_handle, webview, origin| {
        let received = Arc::new(Mutex::new(Vec::<FilesOpenedEvent>::new()));
        let received_cb = Arc::clone(&received);
        app_handle.listen(FILES_OPENED_EVENT, move |event| {
            let parsed: FilesOpenedEvent =
                serde_json::from_str(event.payload()).expect("parse FilesOpenedEvent");
            received_cb.lock().expect("lock received").push(parsed);
        });

        let opened = handle_os_open_urls(app_handle, &[ignored_http_url, snap_url]);
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].path, snap.to_string_lossy());
        assert_eq!(opened[0].kind, OpenedPathKind::Snapshot);
        assert_eq!(opened[0].source, FileOpenSource::OsOpenEvent);

        let events = received.lock().expect("lock received");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].source, FileOpenSource::OsOpenEvent);
        assert_eq!(events[0].paths, vec![snap.to_string_lossy().into_owned()]);
        drop(events);

        let drained: Vec<OpenedFileEntry> =
            invoke_ok(webview, origin, "take_pending_open_files", json!({}));
        assert_eq!(drained, opened);
    });
}
