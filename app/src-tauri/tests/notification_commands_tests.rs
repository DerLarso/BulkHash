use bulk_hash_lib::{
    AppSetupOptions, AppState,
    app::{
        DEFAULT_NOTIFICATION_MIN_DURATION_MS, MAX_NOTIFICATION_MIN_DURATION_MS,
        NotificationBackend, NotificationCategory, NotificationDispatchOutcome, NotificationLocale,
        NotificationPayload, NotificationPermissionState, NotificationSettings, ScanJobKind,
        build_app_with_options,
        commands::dto::{
            CompareLiveFolderResponse, HashSingleFileResponse, LiveIntegrityReportResponse,
            NotificationPermissionResponse, ScanDirectoryResponse, SendNotificationResponse,
        },
        handle_run_event,
    },
    core::io::bulk_hash_error::BulkHashError,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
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
            "bulkhash_notif_ipc_{prefix}_{}_{nanos}",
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
struct ScriptedNotificationBackend {
    permission: Mutex<NotificationPermissionState>,
    request_result: Mutex<NotificationPermissionState>,
    fail_send: Mutex<Option<String>>,
    sent: Mutex<Vec<NotificationPayload>>,
}

impl ScriptedNotificationBackend {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            permission: Mutex::new(NotificationPermissionState::Granted),
            request_result: Mutex::new(NotificationPermissionState::Granted),
            fail_send: Mutex::new(None),
            sent: Mutex::new(Vec::new()),
        })
    }

    fn set_permission(&self, state: NotificationPermissionState) {
        *self.permission.lock().expect("lock permission") = state;
    }

    fn set_request_result(&self, state: NotificationPermissionState) {
        *self.request_result.lock().expect("lock request_result") = state;
    }

    fn set_fail_send(&self, message: Option<&str>) {
        *self.fail_send.lock().expect("lock fail_send") = message.map(str::to_owned);
    }

    fn take_sent(&self) -> Vec<NotificationPayload> {
        std::mem::take(&mut *self.sent.lock().expect("lock sent"))
    }
}

impl NotificationBackend for ScriptedNotificationBackend {
    fn permission_state(&self) -> Result<NotificationPermissionState, BulkHashError> {
        Ok(*self.permission.lock().expect("lock permission"))
    }

    fn request_permission(&self) -> Result<NotificationPermissionState, BulkHashError> {
        let next = *self.request_result.lock().expect("lock request_result");
        *self.permission.lock().expect("lock permission") = next;
        Ok(next)
    }

    fn send(&self, payload: &NotificationPayload) -> Result<(), BulkHashError> {
        if let Some(reason) = self.fail_send.lock().expect("lock fail_send").clone() {
            return Err(BulkHashError::NotificationError(reason));
        }
        self.sent.lock().expect("lock sent").push(payload.clone());
        Ok(())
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
        invoke_key: tauri::test::INVOKE_KEY.to_owned(),
    }
}

fn invoke_ok<T: DeserializeOwned>(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    origin: &tauri::Url,
    cmd: &str,
    payload: Value,
) -> T {
    let raw = tauri::test::get_ipc_response(webview, ipc_request(origin.clone(), cmd, payload))
        .unwrap_or_else(|err| panic!("IPC command '{cmd}' failed unexpectedly: {err:?}"));
    raw.deserialize::<T>()
        .unwrap_or_else(|err| panic!("Failed to deserialize IPC response for '{cmd}': {err:?}"))
}

fn invoke_err_kind(
    webview: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    origin: &tauri::Url,
    cmd: &str,
    payload: Value,
) -> (String, String) {
    let val: Value =
        tauri::test::get_ipc_response(webview, ipc_request(origin.clone(), cmd, payload))
            .expect_err(&format!("IPC command '{cmd}' unexpectedly succeeded"));
    let kind = val
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let msg = val
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    (kind, msg)
}

fn build_mock_app(
    backend: Arc<ScriptedNotificationBackend>,
) -> (
    tauri::App<tauri::test::MockRuntime>,
    tauri::WebviewWindow<tauri::test::MockRuntime>,
    tauri::Url,
) {
    let state = AppState::new().with_notification_backend(backend);
    let app = build_app_with_options(
        tauri::test::mock_builder(),
        tauri::test::mock_context(tauri::test::noop_assets()),
        state,
        AppSetupOptions {
            ensure_base_directories: false,
        },
    )
    .expect("build mock tauri app");
    let origin = trusted_app_origin(app.config());
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
        .expect("build mock main webview window");
    (app, webview, origin)
}

#[test]
fn notification_settings_get_update_clamp_and_validate() {
    let backend = ScriptedNotificationBackend::new();
    let (_app, webview, origin) = build_mock_app(backend);

    let initial: NotificationSettings =
        invoke_ok(&webview, &origin, "get_notification_settings", json!({}));
    assert!(initial.enabled);
    assert!(initial.only_when_unfocused);
    assert_eq!(
        initial.min_duration_ms,
        DEFAULT_NOTIFICATION_MIN_DURATION_MS
    );
    assert!(initial.notify_on_error);
    assert_eq!(initial.locale, NotificationLocale::En);
    assert_eq!(initial.sound, None);

    let updated: NotificationSettings = invoke_ok(
        &webview,
        &origin,
        "update_notification_settings",
        json!({
            "request": {
                "only_when_unfocused": false,
                "min_duration_ms": MAX_NOTIFICATION_MIN_DURATION_MS + 50_000,
                "locale": "de",
                "sound": "default"
            }
        }),
    );
    assert!(updated.enabled);
    assert!(!updated.only_when_unfocused);
    assert_eq!(updated.min_duration_ms, MAX_NOTIFICATION_MIN_DURATION_MS);
    assert!(updated.notify_on_error);
    assert_eq!(updated.locale, NotificationLocale::De);
    assert_eq!(updated.sound.as_deref(), Some("default"));

    // Explicit `null` clears the configured sound while preserving other settings.
    let cleared: NotificationSettings = invoke_ok(
        &webview,
        &origin,
        "update_notification_settings",
        json!({
            "request": {
                "sound": null
            }
        }),
    );
    assert_eq!(cleared.sound, None);
    assert_eq!(cleared.locale, NotificationLocale::De);
    assert!(!cleared.only_when_unfocused);

    // Control characters in sound name must be rejected.
    let (kind, _msg) = invoke_err_kind(
        &webview,
        &origin,
        "update_notification_settings",
        json!({
            "request": {
                "sound": "bad\nsound"
            }
        }),
    );
    assert_eq!(kind, "InvalidArgument");
}

#[test]
fn notification_permission_manual_send_and_shutdown_enforcement() {
    let backend = ScriptedNotificationBackend::new();
    let (app, webview, origin) = build_mock_app(Arc::clone(&backend));
    app.state::<AppState>().set_main_window_focused(Some(true));

    let perm: NotificationPermissionResponse =
        invoke_ok(&webview, &origin, "get_notification_permission", json!({}));
    assert_eq!(perm.permission, NotificationPermissionState::Granted);
    assert!(perm.granted);
    assert!(perm.supported);

    // Empty title is rejected.
    let (kind, _) = invoke_err_kind(
        &webview,
        &origin,
        "send_notification",
        json!({
            "request": {
                "title": "   ",
                "body": "Valid body"
            }
        }),
    );
    assert_eq!(kind, "InvalidArgument");

    // Manual notification with `only_when_unfocused: true` is suppressed while focused.
    let suppressed: SendNotificationResponse = invoke_ok(
        &webview,
        &origin,
        "send_notification",
        json!({
            "request": {
                "title": "Background check",
                "body": "Should wait until unfocused",
                "only_when_unfocused": true
            }
        }),
    );
    assert!(!suppressed.delivered);
    assert_eq!(
        suppressed.outcome,
        NotificationDispatchOutcome::SuppressedWindowFocused
    );
    assert!(backend.take_sent().is_empty());

    // Once unfocused, it delivers cleanly with positive id.
    app.state::<AppState>().set_main_window_focused(Some(false));
    let sent: SendNotificationResponse = invoke_ok(
        &webview,
        &origin,
        "send_notification",
        json!({
            "request": {
                "title": "  Custom Title  ",
                "body": "Custom Body",
                "only_when_unfocused": true
            }
        }),
    );
    assert!(sent.delivered);
    assert_eq!(sent.outcome, NotificationDispatchOutcome::Sent);
    assert!(sent.notification_id.is_some_and(|id| id >= 1));
    let delivered = backend.take_sent();
    assert_eq!(delivered.len(), 1);
    assert_eq!(delivered[0].title, "Custom Title");
    assert_eq!(delivered[0].body, "Custom Body");
    assert_eq!(delivered[0].category, Some(NotificationCategory::Custom));

    // Test notification delivers even when focused and automatic notifications are disabled.
    app.state::<AppState>().set_main_window_focused(Some(true));
    let _: NotificationSettings = invoke_ok(
        &webview,
        &origin,
        "update_notification_settings",
        json!({ "request": { "enabled": false, "locale": "de" } }),
    );
    let test_resp: SendNotificationResponse =
        invoke_ok(&webview, &origin, "send_test_notification", json!({}));
    assert!(test_resp.delivered);
    assert_eq!(test_resp.outcome, NotificationDispatchOutcome::Sent);
    let test_sent = backend.take_sent();
    assert_eq!(test_sent.len(), 1);
    assert_eq!(test_sent[0].category, Some(NotificationCategory::Test));
    assert!(test_sent[0].title.contains("Test-Benachrichtigung"));

    // Permission denied suppresses delivery cleanly without crashing.
    backend.set_permission(NotificationPermissionState::Denied);
    backend.set_request_result(NotificationPermissionState::Denied);
    let req_perm: NotificationPermissionResponse = invoke_ok(
        &webview,
        &origin,
        "request_notification_permission",
        json!({}),
    );
    assert_eq!(req_perm.permission, NotificationPermissionState::Denied);
    assert!(!req_perm.granted);

    let denied_resp: SendNotificationResponse =
        invoke_ok(&webview, &origin, "send_test_notification", json!({}));
    assert!(!denied_resp.delivered);
    assert_eq!(
        denied_resp.outcome,
        NotificationDispatchOutcome::SuppressedPermissionDenied
    );
    assert!(backend.take_sent().is_empty());

    // Shutdown rejects permission requests and notification dispatches.
    handle_run_event(app.handle(), &tauri::RunEvent::Exit);
    let (shutdown_kind, _) =
        invoke_err_kind(&webview, &origin, "send_test_notification", json!({}));
    assert_eq!(shutdown_kind, "AppShuttingDown");
}

#[test]
fn scan_directory_automatic_notifications_follow_focus_duration_and_enabled_rules() {
    let backend = ScriptedNotificationBackend::new();
    let (app, webview, origin) = build_mock_app(Arc::clone(&backend));

    let temp = TempDir::new("scan_rules");
    fs::write(temp.path().join("alpha.txt"), b"hello world").expect("write alpha");
    fs::write(temp.path().join("beta.bin"), b"0123456789").expect("write beta");

    // 1. Default settings (min_duration_ms = 5000): quick background scan is suppressed.
    app.state::<AppState>().set_main_window_focused(Some(false));
    let _: ScanDirectoryResponse = invoke_ok(
        &webview,
        &origin,
        "scan_directory",
        json!({
            "request": {
                "path": temp.path().to_string_lossy()
            }
        }),
    );
    assert!(backend.take_sent().is_empty());

    // 2. Lower min_duration_ms to 0, keep focused + only_when_unfocused=true -> suppressed.
    let _: NotificationSettings = invoke_ok(
        &webview,
        &origin,
        "update_notification_settings",
        json!({
            "request": {
                "min_duration_ms": 0,
                "only_when_unfocused": true,
                "locale": "de"
            }
        }),
    );
    app.state::<AppState>().set_main_window_focused(Some(true));
    let _: ScanDirectoryResponse = invoke_ok(
        &webview,
        &origin,
        "scan_directory",
        json!({
            "request": {
                "path": temp.path().to_string_lossy()
            }
        }),
    );
    assert!(backend.take_sent().is_empty());

    // 3. Move window to background -> notification fires with snapshot metadata!
    app.state::<AppState>().set_main_window_focused(Some(false));
    let scan_resp: ScanDirectoryResponse = invoke_ok(
        &webview,
        &origin,
        "scan_directory",
        json!({
            "request": {
                "path": temp.path().to_string_lossy()
            }
        }),
    );
    let sent = backend.take_sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].category, Some(NotificationCategory::ScanCompleted));
    assert_eq!(sent[0].job_id, Some(scan_resp.job_id));
    assert_eq!(sent[0].job_kind, Some(ScanJobKind::Directory));
    assert_eq!(sent[0].snapshot_id, scan_resp.snapshot_id);
    assert_eq!(sent[0].title, "BulkHash: Scan abgeschlossen");
    assert!(sent[0].body.contains("2 Dateien"));

    // 4. Focused + only_when_unfocused=false -> fires even in foreground.
    app.state::<AppState>().set_main_window_focused(Some(true));
    let _: NotificationSettings = invoke_ok(
        &webview,
        &origin,
        "update_notification_settings",
        json!({ "request": { "only_when_unfocused": false } }),
    );
    let _: ScanDirectoryResponse = invoke_ok(
        &webview,
        &origin,
        "scan_directory",
        json!({
            "request": {
                "path": temp.path().to_string_lossy()
            }
        }),
    );
    assert_eq!(backend.take_sent().len(), 1);

    // 5. Disabled master switch -> suppressed.
    let _: NotificationSettings = invoke_ok(
        &webview,
        &origin,
        "update_notification_settings",
        json!({ "request": { "enabled": false } }),
    );
    let _: ScanDirectoryResponse = invoke_ok(
        &webview,
        &origin,
        "scan_directory",
        json!({
            "request": {
                "path": temp.path().to_string_lossy()
            }
        }),
    );
    assert!(backend.take_sent().is_empty());
}

#[test]
fn single_file_live_compare_and_live_integrity_dispatch_notifications() {
    let backend = ScriptedNotificationBackend::new();
    let (app, webview, origin) = build_mock_app(Arc::clone(&backend));
    app.state::<AppState>().set_main_window_focused(Some(false));

    let _: NotificationSettings = invoke_ok(
        &webview,
        &origin,
        "update_notification_settings",
        json!({
            "request": {
                "min_duration_ms": 0,
                "locale": "en"
            }
        }),
    );

    let temp = TempDir::new("all_jobs");
    let file_path = temp.path().join("sample.txt");
    fs::write(&file_path, b"baseline content").expect("write sample");

    // 1. Single-file hash notification (verified mismatch)
    let single_resp: HashSingleFileResponse = invoke_ok(
        &webview,
        &origin,
        "hash_single_file",
        json!({
            "request": {
                "path": file_path.to_string_lossy(),
                "expected_hash": "0000000000000000000000000000000000000000000000000000000000000000"
            }
        }),
    );
    assert_eq!(single_resp.verified, Some(false));
    let sent = backend.take_sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].category,
        Some(NotificationCategory::SingleFileCompleted)
    );
    assert_eq!(sent[0].job_kind, Some(ScanJobKind::SingleFile));
    assert!(sent[0].title.contains("mismatch"));

    // 2. Create baseline snapshot, modify folder, run live compare
    let baseline: ScanDirectoryResponse = invoke_ok(
        &webview,
        &origin,
        "scan_directory",
        json!({
            "request": {
                "path": temp.path().to_string_lossy()
            }
        }),
    );
    let baseline_id = baseline.snapshot_id.expect("stored snapshot id");
    let _ = backend.take_sent();

    fs::write(temp.path().join("added.txt"), b"brand new file").expect("write added");

    let compare_resp: CompareLiveFolderResponse = invoke_ok(
        &webview,
        &origin,
        "compare_live_folder",
        json!({
            "request": {
                "baseline": { "kind": "loaded", "snapshot_id": baseline_id },
                "target_path": temp.path().to_string_lossy()
            }
        }),
    );
    let sent = backend.take_sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].category,
        Some(NotificationCategory::LiveCompareCompleted)
    );
    assert_eq!(sent[0].diff_id, compare_resp.comparison.diff_id);
    assert!(sent[0].body.contains("+1 new"));

    // 3. Run live integrity check
    let integrity_resp: LiveIntegrityReportResponse = invoke_ok(
        &webview,
        &origin,
        "check_live_integrity",
        json!({
            "request": {
                "baseline": { "kind": "loaded", "snapshot_id": baseline_id },
                "target_path": temp.path().to_string_lossy()
            }
        }),
    );
    let sent = backend.take_sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].category,
        Some(NotificationCategory::IntegrityCheckCompleted)
    );
    assert_eq!(sent[0].diff_id, integrity_resp.comparison.diff_id);
    assert!(sent[0].title.contains("Integrity check passed"));
}

#[test]
fn scan_failures_and_notification_daemon_errors_are_handled_safely() {
    let backend = ScriptedNotificationBackend::new();
    let (app, webview, origin) = build_mock_app(Arc::clone(&backend));
    app.state::<AppState>().set_main_window_focused(Some(false));

    let _: NotificationSettings = invoke_ok(
        &webview,
        &origin,
        "update_notification_settings",
        json!({
            "request": {
                "min_duration_ms": 0,
                "notify_on_error": true,
                "locale": "en"
            }
        }),
    );

    let temp = TempDir::new("error_handling");
    let missing_path = temp.path().join("does_not_exist");

    // 1. Failing scan triggers ScanFailed notification when notify_on_error=true.
    let (err_kind, _) = invoke_err_kind(
        &webview,
        &origin,
        "scan_directory",
        json!({
            "request": {
                "path": missing_path.to_string_lossy()
            }
        }),
    );
    assert_eq!(err_kind, "PathNotFound");
    let sent = backend.take_sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].category, Some(NotificationCategory::ScanFailed));
    assert_eq!(sent[0].job_kind, Some(ScanJobKind::Directory));
    assert!(sent[0].title.contains("failed"));

    // 2. When notify_on_error=false, failing scan does not notify.
    let _: NotificationSettings = invoke_ok(
        &webview,
        &origin,
        "update_notification_settings",
        json!({ "request": { "notify_on_error": false } }),
    );
    let _ = invoke_err_kind(
        &webview,
        &origin,
        "scan_directory",
        json!({
            "request": {
                "path": missing_path.to_string_lossy()
            }
        }),
    );
    assert!(backend.take_sent().is_empty());

    // 3. OS notification backend failure NEVER fails a successful scan!
    fs::write(temp.path().join("ok.txt"), b"data").expect("write ok");
    backend.set_fail_send(Some("notification daemon unavailable"));
    let scan_resp: ScanDirectoryResponse = invoke_ok(
        &webview,
        &origin,
        "scan_directory",
        json!({
            "request": {
                "path": temp.path().to_string_lossy()
            }
        }),
    );
    assert_eq!(scan_resp.file_count, 1);

    // Manual send_notification DOES surface the backend error to the caller.
    let (manual_err, _) = invoke_err_kind(&webview, &origin, "send_test_notification", json!({}));
    assert_eq!(manual_err, "NotificationError");
}
