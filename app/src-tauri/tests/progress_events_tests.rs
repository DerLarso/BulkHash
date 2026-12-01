use bulk_hash_lib::{
    AppSetupOptions, AppState,
    app::{
        SCAN_PROGRESS_EVENT, ScanJobKind, ScanProgressEvent, ScanProgressPhase,
        ScanProgressSession, build_app_with_options,
        commands::dto::{
            CompareLiveFolderResponse, HashSingleFileResponse, LiveIntegrityReportResponse,
            ScanDirectoryResponse,
        },
        handle_run_event,
    },
    core::{
        hash_manager::HashAlgorithm,
        io::bulk_hash_error::BulkHashError,
        scan_control::{ScanControl, ScanControlState},
        scan_manager::ScanManager,
    },
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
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
            "bulkhash_progress_test_{prefix}_{}_{nanos}",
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

fn run_mock_ipc<F>(state: AppState, test_body: F)
where
    F: FnOnce(
            &tauri::AppHandle<tauri::test::MockRuntime>,
            &tauri::WebviewWindow<tauri::test::MockRuntime>,
            &tauri::Url,
        ) + 'static,
{
    let webview_data_dir = TempDir::new("mock_ipc_webview");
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
                body(app_handle, &main_window, &origin);
            }
            let _ = main_window.close();
        }
    });

    assert_eq!(exit_code, 0);
    assert!(ran.load(Ordering::SeqCst), "mock Tauri Ready event must run");
}

fn write_pattern_file(path: &Path, size_bytes: usize, seed: u8) {
    let mut data = vec![0u8; size_bytes];
    for (idx, byte) in data.iter_mut().enumerate() {
        *byte = seed.wrapping_add(u8::try_from(idx % 251).unwrap_or(0));
    }
    fs::write(path, data).expect("write test payload");
}

fn assert_common_event_invariants(events: &[ScanProgressEvent], expected_job_id: u64) {
    assert!(
        events.len() >= 2,
        "expected at least initial + terminal event, got {}",
        events.len()
    );

    for (expected_seq, ev) in events.iter().enumerate() {
        assert_eq!(ev.job_id, expected_job_id);
        assert_eq!(ev.seq, expected_seq as u64, "seq must be strictly contiguous");
        assert!(ev.percent.is_finite() && (0.0..=100.0).contains(&ev.percent));
        assert!(ev.bytes_per_second.is_finite() && ev.bytes_per_second >= 0.0);
        assert!(ev.megabytes_per_second.is_finite() && ev.megabytes_per_second >= 0.0);
        assert!(
            ((ev.bytes_per_second / 1_000_000.0) - ev.megabytes_per_second).abs() < 1e-6,
            "megabytes_per_second must equal bytes_per_second / 1_000_000.0"
        );
        if let Some(eta) = ev.eta_seconds {
            assert!(eta.is_finite() && eta >= 0.0);
        }
        if ev.state == ScanControlState::Paused {
            assert!(ev.bytes_per_second <= f64::EPSILON);
            assert!(ev.megabytes_per_second <= f64::EPSILON);
            assert_eq!(ev.eta_seconds, None);
        }
    }

    assert!(
        !events[0].is_terminal(),
        "initial seq 0 event must be non-terminal"
    );
    let terminal_count = events.iter().filter(|ev| ev.is_terminal()).count();
    assert_eq!(terminal_count, 1, "must emit exactly one terminal event");
    assert!(
        events.last().expect("non-empty").is_terminal(),
        "terminal event must be the last event"
    );
}

#[test]
fn mock_tauri_scan_directory_emits_live_progress_events_with_file_percent_speed_and_eta() {
    let fixture = TempDir::new("dir_progress");
    let src_dir = fixture.path().join("dataset");
    let nested_dir = src_dir.join("nested");
    fs::create_dir_all(&nested_dir).expect("create nested");

    // ~16 MiB across 16 files hashed with SHA-512 on 1 thread ensures reliable multi-tick hashing.
    let mut expected_total_bytes = 0u64;
    for idx in 0..16u8 {
        let dir = if idx % 2 == 0 { &src_dir } else { &nested_dir };
        let file_path = dir.join(format!("blob_{idx:02}.bin"));
        write_pattern_file(&file_path, 1024 * 1024, idx);
        expected_total_bytes += 1024 * 1024;
    }

    let src_str = src_dir.to_string_lossy().into_owned();
    let state = AppState::new().with_progress_emit_interval(Duration::from_millis(10));

    run_mock_ipc(state, move |app_handle, webview, origin| {
        let collected = Arc::new(Mutex::new(Vec::<ScanProgressEvent>::new()));
        let completed_sees_snapshot = Arc::new(AtomicBool::new(false));
        let completed_sees_inactive = Arc::new(AtomicBool::new(false));

        let collected_cb = Arc::clone(&collected);
        let snap_cb = Arc::clone(&completed_sees_snapshot);
        let inactive_cb = Arc::clone(&completed_sees_inactive);
        let handle_cb = app_handle.clone();

        let listener_id = app_handle.listen(SCAN_PROGRESS_EVENT, move |raw| {
            let ev: ScanProgressEvent =
                serde_json::from_str(raw.payload()).expect("deserialize ScanProgressEvent");
            if ev.phase == ScanProgressPhase::Completed {
                let st = handle_cb.state::<AppState>();
                let still_active = st
                    .list_active_scans()
                    .iter()
                    .any(|scan| scan.job_id == ev.job_id);
                inactive_cb.store(!still_active, Ordering::SeqCst);
                snap_cb.store(!st.list_snapshots().is_empty(), Ordering::SeqCst);
            }
            collected_cb.lock().expect("lock events").push(ev);
        });

        let response: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": src_str,
                    "algorithm": "Sha512",
                    "thread_count": 1,
                    "store_in_session": true,
                    "include_tree": false
                }
            }),
        );
        app_handle.unlisten(listener_id);

        let events = collected.lock().expect("lock collected").clone();
        assert_common_event_invariants(&events, response.job_id);

        assert!(
            events.iter().all(|ev| ev.kind == ScanJobKind::Directory),
            "all events must report ScanJobKind::Directory"
        );
        assert!(
            events.iter().all(|ev| ev.algorithm == HashAlgorithm::Sha512),
            "all events must report Sha512"
        );

        let hashing_events: Vec<&ScanProgressEvent> = events
            .iter()
            .filter(|ev| ev.phase == ScanProgressPhase::Hashing)
            .collect();
        assert!(
            !hashing_events.is_empty(),
            "expected at least one intermediate Hashing event, got phases: {:?}",
            events.iter().map(|e| e.phase).collect::<Vec<_>>()
        );
        assert!(
            events
                .iter()
                .any(|ev| ev.current_file.as_deref().is_some_and(|f| f.contains("blob_"))),
            "expected at least one event reporting an active current_file"
        );

        let last = events.last().expect("terminal event");
        assert_eq!(last.phase, ScanProgressPhase::Completed);
        assert!(!last.indeterminate);
        assert!((last.percent - 100.0).abs() < f64::EPSILON);
        assert_eq!(last.current_file, None);
        assert_eq!(last.files_discovered, 16);
        assert_eq!(last.files_completed, 16);
        assert_eq!(last.files_failed, 0);
        assert_eq!(last.bytes_total, expected_total_bytes);
        assert_eq!(last.bytes_hashed, expected_total_bytes);
        assert!(last.bytes_per_second > 0.0);
        assert!(last.megabytes_per_second > 0.0);
        assert!(last.eta_seconds.is_some_and(|eta| eta.abs() < f64::EPSILON));

        assert!(
            completed_sees_inactive.load(Ordering::SeqCst),
            "job must already be unregistered when Completed event fires"
        );
        assert!(
            completed_sees_snapshot.load(Ordering::SeqCst),
            "snapshot must already be stored in AppState when Completed event fires"
        );
    });
}

#[test]
fn mock_tauri_hash_single_file_emits_byte_level_progress_and_speed() {
    let fixture = TempDir::new("single_file_progress");
    let big_file = fixture.path().join("payload.bin");
    let file_size = 12 * 1024 * 1024;
    write_pattern_file(&big_file, file_size, 0x3A);
    let file_str = big_file.to_string_lossy().into_owned();

    let state = AppState::new().with_progress_emit_interval(Duration::from_millis(10));
    run_mock_ipc(state, move |app_handle, webview, origin| {
        let collected = Arc::new(Mutex::new(Vec::<ScanProgressEvent>::new()));
        let collected_cb = Arc::clone(&collected);
        let listener_id = app_handle.listen(SCAN_PROGRESS_EVENT, move |raw| {
            let ev: ScanProgressEvent =
                serde_json::from_str(raw.payload()).expect("deserialize ScanProgressEvent");
            collected_cb.lock().expect("lock events").push(ev);
        });

        let response: HashSingleFileResponse = invoke_ok(
            webview,
            origin,
            "hash_single_file",
            json!({
                "request": {
                    "path": file_str,
                    "algorithm": "Sha512"
                }
            }),
        );
        app_handle.unlisten(listener_id);

        let events = collected.lock().expect("lock collected").clone();
        assert_common_event_invariants(&events, response.job_id);
        assert!(events.iter().all(|ev| ev.kind == ScanJobKind::SingleFile));

        let saw_single_file_path = events
            .iter()
            .any(|ev| ev.current_file.as_deref() == Some(file_str.as_str()));
        assert!(
            saw_single_file_path,
            "expected current_file to report the single file path during hashing"
        );

        let last = events.last().expect("terminal event");
        assert_eq!(last.phase, ScanProgressPhase::Completed);
        assert_eq!(last.files_discovered, 1);
        assert_eq!(last.files_completed, 1);
        assert_eq!(last.bytes_total, file_size as u64);
        assert_eq!(last.bytes_hashed, file_size as u64);
        assert!((last.percent - 100.0).abs() < f64::EPSILON);
        assert!(last.megabytes_per_second > 0.0);
        assert!(last.eta_seconds.is_some_and(|eta| eta.abs() < f64::EPSILON));
    });
}

#[test]
fn mock_tauri_live_compare_and_live_integrity_emit_progress_with_inherited_algorithm() {
    let fixture = TempDir::new("live_compare_progress");
    let target_dir = fixture.path().join("live_data");
    let archive_path = fixture.path().join("baseline.hashed");
    fs::create_dir_all(&target_dir).expect("create target_dir");

    for idx in 0..4u8 {
        write_pattern_file(&target_dir.join(format!("item_{idx}.bin")), 512 * 1024, idx);
    }

    let target_str = target_dir.to_string_lossy().into_owned();
    let archive_str = archive_path.to_string_lossy().into_owned();
    let state = AppState::new().with_progress_emit_interval(Duration::from_millis(10));

    run_mock_ipc(state, move |app_handle, webview, origin| {
        // Save a baseline Sha256 archive first.
        let _: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": target_str,
                    "algorithm": "Sha256",
                    "store_in_session": false,
                    "save_to_path": archive_str
                }
            }),
        );

        let collected = Arc::new(Mutex::new(Vec::<ScanProgressEvent>::new()));
        let collected_cb = Arc::clone(&collected);
        let listener_id = app_handle.listen(SCAN_PROGRESS_EVENT, move |raw| {
            let ev: ScanProgressEvent =
                serde_json::from_str(raw.payload()).expect("deserialize ScanProgressEvent");
            collected_cb.lock().expect("lock events").push(ev);
        });

        // 1. `compare_live_folder` using the on-disk archive without algorithm_override
        //    must inherit Sha256 and report Sha256 in completed progress events.
        let cmp_res: CompareLiveFolderResponse = invoke_ok(
            webview,
            origin,
            "compare_live_folder",
            json!({
                "request": {
                    "baseline": { "kind": "file", "path": archive_str },
                    "target_path": target_str,
                    "store_in_session": true
                }
            }),
        );

        // 2. `check_live_integrity` using the on-disk archive.
        let int_res: LiveIntegrityReportResponse = invoke_ok(
            webview,
            origin,
            "check_live_integrity",
            json!({
                "request": {
                    "baseline": { "kind": "file", "path": archive_str },
                    "target_path": target_str,
                    "store_diff_in_session": false
                }
            }),
        );

        app_handle.unlisten(listener_id);

        let all_events = collected.lock().expect("lock collected").clone();
        let cmp_events: Vec<ScanProgressEvent> = all_events
            .iter()
            .filter(|ev| ev.job_id == cmp_res.job_id)
            .cloned()
            .collect();
        assert_common_event_invariants(&cmp_events, cmp_res.job_id);
        assert!(cmp_events.iter().all(|ev| ev.kind == ScanJobKind::LiveCompare));
        let cmp_last = cmp_events.last().expect("cmp terminal");
        assert_eq!(cmp_last.phase, ScanProgressPhase::Completed);
        assert_eq!(cmp_last.algorithm, HashAlgorithm::Sha256);
        assert_eq!(cmp_last.files_completed, 4);

        let int_events: Vec<ScanProgressEvent> = all_events
            .iter()
            .filter(|ev| ev.job_id == int_res.job_id)
            .cloned()
            .collect();
        assert_common_event_invariants(&int_events, int_res.job_id);
        assert!(
            int_events
                .iter()
                .all(|ev| ev.kind == ScanJobKind::IntegrityCheck)
        );
        let int_last = int_events.last().expect("integrity terminal");
        assert_eq!(int_last.phase, ScanProgressPhase::Completed);
        assert_eq!(int_last.algorithm, HashAlgorithm::Sha256);
        assert_eq!(int_last.files_completed, 4);
    });
}

#[test]
fn mock_tauri_cancel_during_live_scan_emits_single_terminal_cancelled_event() {
    let fixture = TempDir::new("cancel_progress");
    let src_dir = fixture.path().join("large_cancel");
    fs::create_dir_all(&src_dir).expect("create dir");
    for idx in 0..24u8 {
        write_pattern_file(&src_dir.join(format!("chunk_{idx:02}.bin")), 2 * 1024 * 1024, idx);
    }

    let src_str = src_dir.to_string_lossy().into_owned();
    let state = AppState::new().with_progress_emit_interval(Duration::from_millis(10));

    run_mock_ipc(state, move |app_handle, webview, origin| {
        let collected = Arc::new(Mutex::new(Vec::<ScanProgressEvent>::new()));
        let cancel_sent = Arc::new(AtomicBool::new(false));
        let collected_cb = Arc::clone(&collected);
        let cancel_cb = Arc::clone(&cancel_sent);
        let handle_cb = app_handle.clone();

        let listener_id = app_handle.listen(SCAN_PROGRESS_EVENT, move |raw| {
            let ev: ScanProgressEvent =
                serde_json::from_str(raw.payload()).expect("deserialize ScanProgressEvent");
            let should_cancel = ev.phase == ScanProgressPhase::Hashing
                && !cancel_cb.swap(true, Ordering::SeqCst);
            let job_id = ev.job_id;
            collected_cb.lock().expect("lock events").push(ev);
            if should_cancel {
                let _ = handle_cb.state::<AppState>().cancel_scan(job_id);
            }
        });

        let err_json = invoke_err_json(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": src_str,
                    "algorithm": "Sha512",
                    "thread_count": 1
                }
            }),
        );
        app_handle.unlisten(listener_id);

        assert_eq!(err_json["kind"], "ScanCancelled");

        let events = collected.lock().expect("lock collected").clone();
        let job_id = events.first().expect("initial event").job_id;
        assert_common_event_invariants(&events, job_id);

        let last = events.last().expect("terminal event");
        assert_eq!(last.phase, ScanProgressPhase::Cancelled);
        assert_eq!(last.state, ScanControlState::Cancelled);
        assert!(last.bytes_per_second <= f64::EPSILON);
        assert_eq!(last.eta_seconds, None);
        assert_eq!(last.error_kind, None);
        assert!(app_handle.state::<AppState>().list_active_scans().is_empty());
    });
}

#[test]
fn mock_tauri_scan_failure_emits_terminal_failed_event_with_error_details() {
    let fixture = TempDir::new("fail_progress");
    let missing_path = fixture.path().join("does_not_exist");
    let dir_path = fixture.path().join("a_folder");
    fs::create_dir_all(&dir_path).expect("create folder");

    let missing_str = missing_path.to_string_lossy().into_owned();
    let dir_str = dir_path.to_string_lossy().into_owned();

    run_mock_ipc(AppState::new(), move |app_handle, webview, origin| {
        let collected = Arc::new(Mutex::new(Vec::<ScanProgressEvent>::new()));
        let collected_cb = Arc::clone(&collected);
        let listener_id = app_handle.listen(SCAN_PROGRESS_EVENT, move |raw| {
            let ev: ScanProgressEvent =
                serde_json::from_str(raw.payload()).expect("deserialize ScanProgressEvent");
            collected_cb.lock().expect("lock events").push(ev);
        });

        let dir_err = invoke_err_json(
            webview,
            origin,
            "scan_directory",
            json!({ "request": { "path": missing_str } }),
        );
        assert_eq!(dir_err["kind"], "PathNotFound");

        let single_err = invoke_err_json(
            webview,
            origin,
            "hash_single_file",
            json!({ "request": { "path": dir_str } }),
        );
        assert_eq!(single_err["kind"], "NotAFile");

        app_handle.unlisten(listener_id);

        let events = collected.lock().expect("lock collected").clone();
        let dir_events: Vec<ScanProgressEvent> = events
            .iter()
            .filter(|ev| ev.kind == ScanJobKind::Directory)
            .cloned()
            .collect();
        assert_common_event_invariants(&dir_events, dir_events[0].job_id);
        let dir_last = dir_events.last().expect("dir terminal");
        assert_eq!(dir_last.phase, ScanProgressPhase::Failed);
        assert_eq!(dir_last.error_kind.as_deref(), Some("PathNotFound"));
        assert!(dir_last.error_message.is_some());
        assert!(dir_last.bytes_per_second <= f64::EPSILON);

        let single_events: Vec<ScanProgressEvent> = events
            .iter()
            .filter(|ev| ev.kind == ScanJobKind::SingleFile)
            .cloned()
            .collect();
        assert_common_event_invariants(&single_events, single_events[0].job_id);
        let single_last = single_events.last().expect("single terminal");
        assert_eq!(single_last.phase, ScanProgressPhase::Failed);
        assert_eq!(single_last.error_kind.as_deref(), Some("NotAFile"));
        assert!(single_last.error_message.is_some());
        assert!(app_handle.state::<AppState>().list_active_scans().is_empty());
    });
}

#[test]
fn mock_tauri_empty_directory_and_zero_byte_files_emit_clean_finite_progress() {
    let fixture = TempDir::new("empty_progress");
    let empty_dir = fixture.path().join("empty");
    let zero_dir = fixture.path().join("zeros");
    fs::create_dir_all(&empty_dir).expect("create empty");
    fs::create_dir_all(&zero_dir).expect("create zeros");
    for idx in 0..10 {
        fs::write(zero_dir.join(format!("zero_{idx}.txt")), b"").expect("write zero file");
    }

    let empty_str = empty_dir.to_string_lossy().into_owned();
    let zero_str = zero_dir.to_string_lossy().into_owned();

    run_mock_ipc(AppState::new(), move |app_handle, webview, origin| {
        let collected = Arc::new(Mutex::new(Vec::<ScanProgressEvent>::new()));
        let collected_cb = Arc::clone(&collected);
        let listener_id = app_handle.listen(SCAN_PROGRESS_EVENT, move |raw| {
            let ev: ScanProgressEvent =
                serde_json::from_str(raw.payload()).expect("deserialize ScanProgressEvent");
            collected_cb.lock().expect("lock events").push(ev);
        });

        let empty_res: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({ "request": { "path": empty_str, "store_in_session": false } }),
        );
        let zero_res: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({ "request": { "path": zero_str, "store_in_session": false } }),
        );
        app_handle.unlisten(listener_id);

        let all = collected.lock().expect("lock collected").clone();
        let empty_events: Vec<ScanProgressEvent> = all
            .iter()
            .filter(|ev| ev.job_id == empty_res.job_id)
            .cloned()
            .collect();
        assert_common_event_invariants(&empty_events, empty_res.job_id);
        let empty_last = empty_events.last().expect("empty terminal");
        assert_eq!(empty_last.phase, ScanProgressPhase::Completed);
        assert!((empty_last.percent - 100.0).abs() < f64::EPSILON);
        assert_eq!(empty_last.files_discovered, 0);
        assert_eq!(empty_last.bytes_total, 0);

        let zero_events: Vec<ScanProgressEvent> = all
            .iter()
            .filter(|ev| ev.job_id == zero_res.job_id)
            .cloned()
            .collect();
        assert_common_event_invariants(&zero_events, zero_res.job_id);
        let zero_last = zero_events.last().expect("zero terminal");
        assert_eq!(zero_last.phase, ScanProgressPhase::Completed);
        assert!((zero_last.percent - 100.0).abs() < f64::EPSILON);
        assert_eq!(zero_last.files_discovered, 10);
        assert_eq!(zero_last.files_completed, 10);
        assert_eq!(zero_last.bytes_total, 0);
        assert_eq!(zero_last.bytes_hashed, 0);
    });
}

#[test]
fn live_progress_session_pause_resume_settles_without_spam_and_tracks_paused_time() {
    let fixture = TempDir::new("pause_resume_session");
    let src_dir = fixture.path().join("data");
    fs::create_dir_all(&src_dir).expect("create dir");
    for idx in 0..8u8 {
        write_pattern_file(&src_dir.join(format!("part_{idx}.bin")), 512 * 1024, idx);
    }

    let control = ScanControl::new();
    // Pre-pause so the scan blocks cleanly at the very first checkpoint.
    control.pause();

    let events = Arc::new(Mutex::new(Vec::<ScanProgressEvent>::new()));
    let events_sink = Arc::clone(&events);
    let session = ScanProgressSession::start_with_sink(
        42,
        ScanJobKind::Directory,
        src_dir.to_string_lossy(),
        HashAlgorithm::Sha256,
        control.clone(),
        Duration::from_millis(10),
        move |ev| {
            events_sink.lock().expect("lock sink").push(ev);
        },
    );

    let worker_control = control.clone();
    let worker_dir = src_dir.to_string_lossy().into_owned();
    let worker = thread::spawn(move || {
        let mut scanner = ScanManager::new(HashAlgorithm::Sha256)
            .with_control(worker_control)
            .with_thread_count(1);
        scanner.start_hash(worker_dir)
    });

    assert!(
        control.wait_for_paused_threads(1, Duration::from_secs(2)),
        "worker thread must block while paused"
    );

    // Stay paused across ~100ms (10x the 10ms interval) and verify paused events settle instead of spamming.
    thread::sleep(Duration::from_millis(100));
    let paused_count_during_wait = events
        .lock()
        .expect("lock events")
        .iter()
        .filter(|ev| ev.state == ScanControlState::Paused)
        .count();
    assert!(
        (1..=3).contains(&paused_count_during_wait),
        "expected paused monitor to settle without spamming, got {paused_count_during_wait} paused events"
    );

    control.resume();
    let scan_res: Result<(), BulkHashError> = worker.join().expect("worker join");
    assert!(scan_res.is_ok(), "resumed scan must succeed: {scan_res:?}");

    session.finish_completed();

    let collected = events.lock().expect("lock final events").clone();
    assert_common_event_invariants(&collected, 42);
    assert!(
        collected.iter().any(|ev| ev.state == ScanControlState::Paused),
        "must have observed Paused state"
    );

    let last = collected.last().expect("terminal event");
    assert_eq!(last.phase, ScanProgressPhase::Completed);
    assert!(
        last.paused_ms >= 50,
        "expected paused_ms >= 50, got {}",
        last.paused_ms
    );
    assert!(last.megabytes_per_second > 0.0);
    assert_eq!(last.files_completed, 8);
}

#[cfg(unix)]
#[test]
fn mock_tauri_unreadable_file_tracks_files_failed_and_completes_at_100_percent() {
    use std::os::unix::fs::PermissionsExt;

    // Root ignores chmod 000 read restrictions; skip safely when running as UID 0.
    // SAFETY: `geteuid` is a thread-safe POSIX syscall with no memory invariants.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }

    let fixture = TempDir::new("unreadable_progress");
    let src_dir = fixture.path().join("mixed_perms");
    fs::create_dir_all(&src_dir).expect("create dir");

    let readable = src_dir.join("ok.bin");
    let unreadable = src_dir.join("blocked.bin");
    write_pattern_file(&readable, 128 * 1024, 1);
    write_pattern_file(&unreadable, 256 * 1024, 2);
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000))
        .expect("chmod 000 unreadable file");

    let src_str = src_dir.to_string_lossy().into_owned();
    run_mock_ipc(AppState::new(), move |app_handle, webview, origin| {
        let collected = Arc::new(Mutex::new(Vec::<ScanProgressEvent>::new()));
        let collected_cb = Arc::clone(&collected);
        let listener_id = app_handle.listen(SCAN_PROGRESS_EVENT, move |raw| {
            let ev: ScanProgressEvent =
                serde_json::from_str(raw.payload()).expect("deserialize ScanProgressEvent");
            collected_cb.lock().expect("lock events").push(ev);
        });

        let response: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": src_str,
                    "algorithm": "Blake3",
                    "store_in_session": false
                }
            }),
        );
        app_handle.unlisten(listener_id);

        let events = collected.lock().expect("lock collected").clone();
        assert_common_event_invariants(&events, response.job_id);
        let last = events.last().expect("terminal");
        assert_eq!(last.phase, ScanProgressPhase::Completed);
        assert!((last.percent - 100.0).abs() < f64::EPSILON);
        assert_eq!(last.files_discovered, 2);
        assert_eq!(last.files_completed, 2);
        assert_eq!(last.files_failed, 1);
        assert_eq!(last.bytes_hashed, 128 * 1024);
        assert_eq!(last.bytes_total, (128 + 256) * 1024);
    });

    // Restore permissions so TempDir cleanup removes the file cleanly.
    let _ = fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o644));
}
