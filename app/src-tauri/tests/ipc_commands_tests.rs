use bulk_hash_lib::{
    AppSetupOptions, AppState,
    app::{
        AppStatus, LoadedDiffSummary, LoadedSnapshotSummary, ScanJobKind, build_app_with_options,
        commands::dto::{
            CompareLiveFolderResponse, CompareSnapshotsResponse, DiffDirectoryView,
            DiffFileDetailResponse, DuplicateReportResponse, HashSingleFileResponse,
            IntegrityReportResponse, LiveIntegrityReportResponse, LoadSnapshotResponse,
            QueryDiffFilesResponse, ReclassifyDiffResponse, SaveSnapshotResponse,
            ScanDirectoryResponse, SearchSnapshotFilesResponse, SecretString,
            SnapshotDetailsResponse, SnapshotDirectoryView, SnapshotFileRow,
            SnapshotInspectionResponse,
        },
        handle_run_event,
    },
    core::{
        diff::{
            BitrotConfidence, DiffStatistics, FileStatus, FileStatusDetail, FolderStatus,
            FolderStorageStats, IntegrityFindingKind, IntegrityStatus, PrecheckReport, TreeDiff,
            WarningCode,
        },
        hash_manager::HashAlgorithm,
        io::{
            compression::CompressionLevel,
            directory_node::DirectoryNode,
            migration::{CURRENT_FORMAT_VERSION, FORMAT_VERSION_V1, MigrationReport},
        },
        scan_control::ScanControlState,
    },
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::Manager;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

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
            "bulkhash_ipc_test_{prefix}_{}_{nanos}",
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

fn fast_kdf_json() -> Value {
    json!({
        "memory_kib": 8192,
        "iterations": 1,
        "parallelism": 1
    })
}

fn create_legacy_v1_archive(dest: &Path, sample_hash: &str) {
    let meta = json!({
        "version": FORMAT_VERSION_V1,
        "files_hashed": 1,
        "hash_time": { "secs": 0, "nanos": 1000 },
        "date_utc": "2026-01-15T10:30:00Z",
        "local_time": "2026-01-15T11:30:00+01:00",
        "os": std::env::consts::OS,
        "algorithm": "Blake3"
    });
    let tree = json!({
        "name": "/legacy/project",
        "files": {
            "hello.txt": { "Ok": sample_hash }
        },
        "sub_directories": {}
    });

    let meta_bytes = serde_json::to_vec(&meta).expect("serialize v1 meta");
    let tree_bytes = serde_json::to_vec(&tree).expect("serialize v1 tree");
    let tree_sha256 = HashAlgorithm::Sha256.get_hash_from_bytes(&tree_bytes);

    let file = File::create(dest).expect("create v1 archive");
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("meta.json", opts).expect("start meta.json");
    zip.write_all(&meta_bytes).expect("write meta.json");
    zip.start_file("tree.json", opts).expect("start tree.json");
    zip.write_all(&tree_bytes).expect("write tree.json");
    zip.start_file("hash.sha256", opts)
        .expect("start hash.sha256");
    zip.write_all(tree_sha256.as_bytes())
        .expect("write hash.sha256");
    zip.finish().expect("finish v1 zip");
}

#[test]
fn ipc_bootstrap_take_startup_paths_and_scan_control_commands() {
    let preloaded = AppState::new();
    preloaded.push_startup_paths([
        PathBuf::from("/tmp/first.hashed"),
        PathBuf::from("/tmp/second.hashed"),
    ]);

    run_mock_ipc(preloaded, |app_handle, webview, origin| {
        let drained: Vec<String> = invoke_ok(webview, origin, "take_startup_paths", json!({}));
        assert_eq!(
            drained,
            vec![
                String::from("/tmp/first.hashed"),
                String::from("/tmp/second.hashed"),
            ]
        );
        let second_drain: Vec<String> = invoke_ok(webview, origin, "take_startup_paths", json!({}));
        assert!(second_drain.is_empty());

        let state = app_handle.state::<AppState>();
        let guard_a = state
            .register_scan(ScanJobKind::Directory, "/data/a", HashAlgorithm::Blake3)
            .expect("register scan A");
        let guard_b = state
            .register_scan(ScanJobKind::LiveCompare, "/data/b", HashAlgorithm::Sha256)
            .expect("register scan B");

        let active: Vec<bulk_hash_lib::app::ActiveScanSummary> =
            invoke_ok(webview, origin, "list_active_scans", json!({}));
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].job_id, guard_a.job_id());
        assert_eq!(active[1].job_id, guard_b.job_id());

        let paused: ScanControlState = invoke_ok(
            webview,
            origin,
            "pause_scan",
            json!({ "job_id": guard_a.job_id() }),
        );
        assert_eq!(paused, ScanControlState::Paused);

        let resumed: ScanControlState = invoke_ok(
            webview,
            origin,
            "resume_scan",
            json!({ "job_id": guard_a.job_id() }),
        );
        assert_eq!(resumed, ScanControlState::Running);

        let toggled: ScanControlState = invoke_ok(
            webview,
            origin,
            "toggle_pause_scan",
            json!({ "job_id": guard_a.job_id() }),
        );
        assert_eq!(toggled, ScanControlState::Paused);

        let cancelled: ScanControlState = invoke_ok(
            webview,
            origin,
            "cancel_scan",
            json!({ "job_id": guard_a.job_id() }),
        );
        assert_eq!(cancelled, ScanControlState::Cancelled);
        assert!(guard_a.is_cancelled());

        let missing_err = invoke_err_json(webview, origin, "pause_scan", json!({ "job_id": 9999 }));
        assert_eq!(missing_err["kind"], "ScanJobNotFound");

        let cancelled_all: usize = invoke_ok(webview, origin, "cancel_all_scans", json!({}));
        assert_eq!(cancelled_all, 2);
        assert!(guard_b.is_cancelled());

        guard_a.finish();
        guard_b.finish();
        let active_after: Vec<bulk_hash_lib::app::ActiveScanSummary> =
            invoke_ok(webview, origin, "list_active_scans", json!({}));
        assert!(active_after.is_empty());
    });
}

#[test]
fn ipc_scan_directory_single_file_validation_and_shutdown_rejection() {
    let fixture = TempDir::new("scan_cmds");
    let src_dir = fixture.path().join("project");
    let out_dir = fixture.path().join("snapshots");
    fs::create_dir_all(src_dir.join("sub")).expect("create sub");
    fs::create_dir_all(src_dir.join("node_modules")).expect("create node_modules");
    fs::create_dir_all(&out_dir).expect("create out_dir");

    fs::write(src_dir.join("readme.md"), b"Hello BulkHash IPC!").expect("write readme");
    fs::write(src_dir.join("sub").join("data.bin"), b"binary payload 12345")
        .expect("write data.bin");
    fs::write(src_dir.join(".secret"), b"dotfile content").expect("write dotfile");
    fs::write(src_dir.join("node_modules").join("dep.js"), b"ignored").expect("write dep");
    fs::write(src_dir.join("debug.log"), b"ignored log").expect("write log");

    let src_str = src_dir.to_string_lossy().into_owned();
    let out_str = out_dir.to_string_lossy().into_owned();
    let exact_out_str = out_dir.join("custom.hashed").to_string_lossy().into_owned();
    let single_file_str = src_dir.join("readme.md").to_string_lossy().into_owned();
    let expected_sha256 = HashAlgorithm::Sha256.get_hash_from_bytes(b"Hello BulkHash IPC!");

    run_mock_ipc(AppState::new(), move |app_handle, webview, origin| {
        // 1. Scan directory with ignore patterns, hidden filter, and auto-save to folder.
        let scan_res: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": src_str,
                    "algorithm": "Sha256",
                    "thread_count": 2,
                    "ignore": {
                        "patterns": ["node_modules/", "*.log"]
                    },
                    "hidden_filter": {
                        "exclude_dotfiles": true,
                        "exclude_os_hidden": false,
                        "exclude_system_files": false
                    },
                    "store_in_session": true,
                    "include_tree": false,
                    "save_to_folder": out_str,
                    "compression_level": "fast"
                }
            }),
        );

        assert!(scan_res.job_id >= 1);
        let snap_id = scan_res.snapshot_id.expect("stored in session");
        assert!(scan_res.tree.is_none());
        assert_eq!(scan_res.file_count, 2);
        assert_eq!(scan_res.hashed_file_count, 2);
        assert_eq!(scan_res.error_count, 0);
        assert_eq!(scan_res.ignored_count, 2);
        assert_eq!(scan_res.hidden_skipped_count, 1);
        assert_eq!(scan_res.meta.get_algorithm(), Some(HashAlgorithm::Sha256));
        assert_eq!(scan_res.tree_hash.len(), 64);

        let saved_path = scan_res.saved_path.expect("auto-saved path");
        assert!(Path::new(&saved_path).is_file());
        assert_eq!(
            scan_res
                .summary
                .as_ref()
                .and_then(|s| s.source_path.as_deref()),
            Some(saved_path.as_str())
        );

        // 2. Scan with exact `save_to_path` and `include_tree: true`, without storing in session.
        let inline_res: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": src_str,
                    "algorithm": "Blake3",
                    "store_in_session": false,
                    "include_tree": true,
                    "save_to_path": exact_out_str
                }
            }),
        );
        assert!(inline_res.snapshot_id.is_none());
        assert_eq!(inline_res.saved_path.as_deref(), Some(exact_out_str.as_str()));
        let inline_tree = inline_res.tree.expect("inline tree included");
        assert_eq!(inline_tree.file_count(), 5);

        // 3. Hash single file with matching, mismatching, and omitted expected_hash.
        let match_res: HashSingleFileResponse = invoke_ok(
            webview,
            origin,
            "hash_single_file",
            json!({
                "request": {
                    "path": single_file_str,
                    "algorithm": "Sha256",
                    "expected_hash": expected_sha256.to_uppercase()
                }
            }),
        );
        assert_eq!(match_res.file.get_hash(), expected_sha256);
        assert_eq!(match_res.verified, Some(true));

        let mismatch_res: HashSingleFileResponse = invoke_ok(
            webview,
            origin,
            "hash_single_file",
            json!({
                "request": {
                    "path": single_file_str,
                    "algorithm": "Sha256",
                    "expected_hash": "0000000000000000"
                }
            }),
        );
        assert_eq!(mismatch_res.file.get_hash(), expected_sha256);
        assert_eq!(mismatch_res.verified, Some(false));

        let plain_res: HashSingleFileResponse = invoke_ok(
            webview,
            origin,
            "hash_single_file",
            json!({
                "request": {
                    "path": single_file_str
                }
            }),
        );
        assert_eq!(plain_res.file.get_algorithm(), HashAlgorithm::Blake3);
        assert_eq!(plain_res.verified, None);

        // 4. Input validation errors.
        let err_empty = invoke_err_json(
            webview,
            origin,
            "scan_directory",
            json!({ "request": { "path": "   " } }),
        );
        assert_eq!(err_empty["kind"], "InvalidArgument");

        let err_both_targets = invoke_err_json(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": src_str,
                    "save_to_folder": out_str,
                    "save_to_path": exact_out_str
                }
            }),
        );
        assert_eq!(err_both_targets["kind"], "InvalidArgument");

        let err_enc_no_save = invoke_err_json(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": src_str,
                    "encryption": { "password": "secret" }
                }
            }),
        );
        assert_eq!(err_enc_no_save["kind"], "InvalidArgument");

        let err_bad_ext = invoke_err_json(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": src_str,
                    "save_to_path": Path::new(&out_str).join("bad.zip").to_string_lossy()
                }
            }),
        );
        assert_eq!(err_bad_ext["kind"], "InvalidEnding");

        let err_blank_hash = invoke_err_json(
            webview,
            origin,
            "hash_single_file",
            json!({
                "request": {
                    "path": single_file_str,
                    "expected_hash": "  "
                }
            }),
        );
        assert_eq!(err_blank_hash["kind"], "InvalidArgument");

        // 5. Verify session state only holds the first scan (not the `store_in_session: false` one).
        let loaded: Vec<LoadedSnapshotSummary> =
            invoke_ok(webview, origin, "list_loaded_snapshots", json!({}));
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].snapshot_id, snap_id);

        // 6. Shutdown immediately rejects new scan jobs cleanly.
        let _ = app_handle.state::<AppState>().begin_shutdown();
        let err_shutdown = invoke_err_json(
            webview,
            origin,
            "scan_directory",
            json!({ "request": { "path": src_str } }),
        );
        assert_eq!(err_shutdown["kind"], "AppShuttingDown");
    });
}

#[test]
fn ipc_snapshot_inspect_load_save_browse_search_and_maintenance() {
    let fixture = TempDir::new("snapshot_cmds");
    let src_dir = fixture.path().join("workspace");
    let archives_dir = fixture.path().join("archives");
    fs::create_dir_all(src_dir.join("docs")).expect("create docs");
    fs::create_dir_all(src_dir.join("src")).expect("create src");
    fs::create_dir_all(&archives_dir).expect("create archives");

    fs::write(src_dir.join("root.txt"), b"root file").expect("write root.txt");
    fs::write(src_dir.join("docs").join("Guide.MD"), b"# BulkHash Guide")
        .expect("write Guide.MD");
    fs::write(src_dir.join("src").join("main.rs"), b"fn main() {}").expect("write main.rs");
    fs::write(src_dir.join("src").join("lib.rs"), b"pub fn lib() {}").expect("write lib.rs");

    let src_str = src_dir.to_string_lossy().into_owned();
    let plain_path = archives_dir
        .join("plain.hashed")
        .to_string_lossy()
        .into_owned();
    let enc_path = archives_dir
        .join("secret.hashed")
        .to_string_lossy()
        .into_owned();
    let reenc_path = archives_dir
        .join("rotated.hashed")
        .to_string_lossy()
        .into_owned();
    let recomp_path = archives_dir
        .join("stored.hashed")
        .to_string_lossy()
        .into_owned();
    let dec_path = archives_dir
        .join("decrypted.hashed")
        .to_string_lossy()
        .into_owned();
    let v1_path = archives_dir.join("legacy_v1.hashed");
    let v1_dest_path = archives_dir
        .join("migrated_copy.hashed")
        .to_string_lossy()
        .into_owned();
    create_legacy_v1_archive(
        &v1_path,
        &HashAlgorithm::Blake3.get_hash_from_bytes(b"legacy hello"),
    );
    let v1_str = v1_path.to_string_lossy().into_owned();

    run_mock_ipc(AppState::new(), move |_app_handle, webview, origin| {
        // Scan into session without saving yet.
        let scanned: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({ "request": { "path": src_str } }),
        );
        let mem_id = scanned.snapshot_id.expect("in-memory snapshot id");

        // Save in-memory snapshot as plain + encrypted archives.
        let saved_plain: SaveSnapshotResponse = invoke_ok(
            webview,
            origin,
            "save_snapshot",
            json!({
                "request": {
                    "snapshot_id": mem_id,
                    "destination_path": plain_path,
                    "compression_level": "best",
                    "update_source_path": true
                }
            }),
        );
        assert!(!saved_plain.encrypted);
        assert_eq!(saved_plain.compression_level, CompressionLevel::BEST);
        assert!(saved_plain.archive_file_size.unwrap_or(0) > 0);
        assert_eq!(
            saved_plain.summary.source_path.as_deref(),
            Some(plain_path.as_str())
        );

        let saved_enc: SaveSnapshotResponse = invoke_ok(
            webview,
            origin,
            "save_snapshot",
            json!({
                "request": {
                    "snapshot_id": mem_id,
                    "destination_path": enc_path,
                    "compression_level": "balanced",
                    "encryption": {
                        "password": "  pass with spaces  ",
                        "kdf_params": fast_kdf_json()
                    },
                    "update_source_path": false
                }
            }),
        );
        assert!(saved_enc.encrypted);
        assert_eq!(
            saved_enc.summary.source_path.as_deref(),
            Some(plain_path.as_str())
        );

        // Passwordless inspection works on both plain and encrypted archives.
        let enc_inspect: SnapshotInspectionResponse =
            invoke_ok(webview, origin, "inspect_snapshot", json!({ "path": enc_path }));
        assert!(enc_inspect.version_info.encrypted);
        assert_eq!(enc_inspect.version_info.version, CURRENT_FORMAT_VERSION);
        assert!(enc_inspect.metadata.as_ref().is_some_and(|m| m.encrypted));

        // Loading encrypted archive without password / with wrong password / with verbatim password.
        let err_pwd = invoke_err_json(
            webview,
            origin,
            "load_snapshot",
            json!({ "request": { "path": enc_path } }),
        );
        assert_eq!(err_pwd["kind"], "PasswordRequired");

        let err_wrong = invoke_err_json(
            webview,
            origin,
            "load_snapshot",
            json!({ "request": { "path": enc_path, "password": "pass with spaces" } }),
        );
        assert_eq!(err_wrong["kind"], "DecryptionFailed");

        let loaded_enc: LoadSnapshotResponse = invoke_ok(
            webview,
            origin,
            "load_snapshot",
            json!({
                "request": {
                    "path": enc_path,
                    "password": "  pass with spaces  ",
                    "include_tree": false
                }
            }),
        );
        assert!(loaded_enc.summary.encrypted);
        assert_eq!(loaded_enc.file_count, 4);
        assert!(loaded_enc.tree.is_none());

        // Details, full tree, lazy directory browse, single file lookup, and paginated search.
        let details: SnapshotDetailsResponse = invoke_ok(
            webview,
            origin,
            "get_snapshot_details",
            json!({ "snapshot_id": loaded_enc.snapshot_id }),
        );
        assert_eq!(details.file_count, 4);
        assert_eq!(details.hashed_file_count, 4);

        let full_tree: DirectoryNode = invoke_ok(
            webview,
            origin,
            "get_snapshot_tree",
            json!({ "snapshot_id": loaded_enc.snapshot_id }),
        );
        assert_eq!(full_tree.file_count(), 4);

        let root_view: SnapshotDirectoryView = invoke_ok(
            webview,
            origin,
            "get_snapshot_directory",
            json!({ "request": { "snapshot_id": loaded_enc.snapshot_id, "relative_path": "" } }),
        );
        assert_eq!(root_view.files.len(), 1);
        assert_eq!(root_view.files[0].name, "root.txt");
        assert_eq!(root_view.sub_directories.len(), 2);

        let src_view: SnapshotDirectoryView = invoke_ok(
            webview,
            origin,
            "get_snapshot_directory",
            json!({ "request": { "snapshot_id": loaded_enc.snapshot_id, "relative_path": "src" } }),
        );
        assert_eq!(src_view.files.len(), 2);

        let file_row: SnapshotFileRow = invoke_ok(
            webview,
            origin,
            "get_snapshot_file",
            json!({
                "request": {
                    "snapshot_id": loaded_enc.snapshot_id,
                    "relative_path": "docs/Guide.MD"
                }
            }),
        );
        assert_eq!(file_row.name, "Guide.MD");
        assert_eq!(file_row.parent_path, "docs");
        assert!(file_row.entry.hash().is_some());

        let search_rs: SearchSnapshotFilesResponse = invoke_ok(
            webview,
            origin,
            "search_snapshot_files",
            json!({
                "request": {
                    "snapshot_id": loaded_enc.snapshot_id,
                    "extension": ".RS",
                    "offset": 0,
                    "limit": 1
                }
            }),
        );
        assert_eq!(search_rs.total_matched, 2);
        assert_eq!(search_rs.items.len(), 1);
        assert!(search_rs.has_more);
        assert_eq!(search_rs.items[0].relative_path, "src/lib.rs");

        let search_query: SearchSnapshotFilesResponse = invoke_ok(
            webview,
            origin,
            "search_snapshot_files",
            json!({
                "request": {
                    "snapshot_id": loaded_enc.snapshot_id,
                    "query": "guide"
                }
            }),
        );
        assert_eq!(search_query.total_matched, 1);
        assert!(!search_query.has_more);

        // Archive maintenance: encrypt -> reencrypt -> recompress -> decrypt.
        let _: MigrationReport = invoke_ok(
            webview,
            origin,
            "encrypt_snapshot_file",
            json!({
                "request": {
                    "source_path": plain_path,
                    "destination_path": reenc_path,
                    "encryption": {
                        "password": "initial-pwd",
                        "kdf_params": fast_kdf_json()
                    }
                }
            }),
        );

        let _: MigrationReport = invoke_ok(
            webview,
            origin,
            "reencrypt_snapshot_file",
            json!({
                "request": {
                    "source_path": reenc_path,
                    "destination_path": reenc_path,
                    "current_password": "initial-pwd",
                    "new_encryption": {
                        "password": "rotated-pwd",
                        "kdf_params": fast_kdf_json()
                    }
                }
            }),
        );

        let _: MigrationReport = invoke_ok(
            webview,
            origin,
            "recompress_snapshot_file",
            json!({
                "request": {
                    "source_path": reenc_path,
                    "destination_path": recomp_path,
                    "compression_level": "none",
                    "password": "rotated-pwd"
                }
            }),
        );
        let recomp_inspect: SnapshotInspectionResponse = invoke_ok(
            webview,
            origin,
            "inspect_snapshot",
            json!({ "path": recomp_path }),
        );
        assert!(recomp_inspect.version_info.encrypted);
        assert_eq!(
            recomp_inspect
                .compression_stats
                .declared
                .map(|c| c.level),
            Some(CompressionLevel::NONE)
        );

        let _: MigrationReport = invoke_ok(
            webview,
            origin,
            "decrypt_snapshot_file",
            json!({
                "request": {
                    "source_path": recomp_path,
                    "destination_path": dec_path,
                    "password": "rotated-pwd"
                }
            }),
        );
        let dec_inspect: SnapshotInspectionResponse =
            invoke_ok(webview, origin, "inspect_snapshot", json!({ "path": dec_path }));
        assert!(!dec_inspect.version_info.encrypted);

        // Legacy v1 archive inspection + copy migration + in-place migration with backup.
        let v1_inspect: SnapshotInspectionResponse =
            invoke_ok(webview, origin, "inspect_snapshot", json!({ "path": v1_str }));
        assert!(v1_inspect.version_info.needs_migration());

        let copy_report: MigrationReport = invoke_ok(
            webview,
            origin,
            "migrate_snapshot_file",
            json!({
                "request": {
                    "source_path": v1_str,
                    "destination_path": v1_dest_path,
                    "in_place": false
                }
            }),
        );
        assert!(copy_report.was_migrated());
        assert_eq!(copy_report.original_version(), FORMAT_VERSION_V1);
        assert_eq!(copy_report.target_version(), CURRENT_FORMAT_VERSION);

        let inplace_report: MigrationReport = invoke_ok(
            webview,
            origin,
            "migrate_snapshot_file",
            json!({
                "request": {
                    "source_path": v1_str,
                    "in_place": true,
                    "create_backup": true
                }
            }),
        );
        assert!(inplace_report.was_migrated());
        assert!(
            inplace_report
                .backup_path()
                .is_some_and(Path::is_file)
        );

        // Close & clear snapshots.
        let (): () = invoke_ok(
            webview,
            origin,
            "close_snapshot",
            json!({ "snapshot_id": loaded_enc.snapshot_id }),
        );
        let err_closed = invoke_err_json(
            webview,
            origin,
            "get_snapshot_details",
            json!({ "snapshot_id": loaded_enc.snapshot_id }),
        );
        assert_eq!(err_closed["kind"], "SnapshotNotFound");

        let cleared: usize = invoke_ok(webview, origin, "clear_snapshots", json!({}));
        assert_eq!(cleared, 1);
    });
}

#[test]
fn ipc_diff_precheck_compare_query_storage_and_reclassify() {
    let fixture = TempDir::new("diff_cmds");
    let v1_dir = fixture.path().join("v1");
    let v2_dir = fixture.path().join("v2");
    let out_dir = fixture.path().join("out");
    fs::create_dir_all(v1_dir.join("assets")).expect("create v1 assets");
    fs::create_dir_all(v2_dir.join("assets")).expect("create v2 assets");
    fs::create_dir_all(&out_dir).expect("create out");

    fs::write(v1_dir.join("same.txt"), b"unchanged content").expect("v1 same");
    fs::write(v1_dir.join("touched.txt"), b"identical bytes").expect("v1 touched");
    fs::write(v1_dir.join("removed.dll"), b"old binary").expect("v1 removed");
    fs::write(v1_dir.join("assets").join("logo.png"), b"1234").expect("v1 logo");

    fs::write(v2_dir.join("same.txt"), b"unchanged content").expect("v2 same");
    // Preserve exact same mtime on `same.txt` so it stays strictly unchanged.
    let same_mtime = fs::metadata(v1_dir.join("same.txt"))
        .expect("v1 same meta")
        .modified()
        .expect("v1 same mtime");
    File::options()
        .write(true)
        .open(v2_dir.join("same.txt"))
        .expect("open v2 same")
        .set_modified(same_mtime)
        .expect("sync same mtime");

    fs::write(v2_dir.join("touched.txt"), b"identical bytes").expect("v2 touched");
    // Shift mtime forward by 10 seconds to create a deterministic metadata-only modification.
    let touched_v1_mtime = fs::metadata(v1_dir.join("touched.txt"))
        .expect("v1 touched meta")
        .modified()
        .expect("v1 touched mtime");
    File::options()
        .write(true)
        .open(v2_dir.join("touched.txt"))
        .expect("open v2 touched")
        .set_modified(touched_v1_mtime + Duration::from_secs(10))
        .expect("shift touched mtime");

    fs::write(v2_dir.join("added.dll"), b"brand new dll payload!").expect("v2 added");
    fs::write(
        v2_dir.join("assets").join("logo.png"),
        b"12345678901234567890",
    )
    .expect("v2 logo modified");

    let v1_str = v1_dir.to_string_lossy().into_owned();
    let v2_str = v2_dir.to_string_lossy().into_owned();
    let snap1_path = out_dir.join("v1.hashed").to_string_lossy().into_owned();
    let snap2_sha_path = out_dir
        .join("v2_sha256.hashed")
        .to_string_lossy()
        .into_owned();

    run_mock_ipc(AppState::new(), move |_app_handle, webview, origin| {
        let s1: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": v1_str,
                    "algorithm": "Blake3",
                    "save_to_path": snap1_path
                }
            }),
        );
        let s2: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": v2_str,
                    "algorithm": "Blake3"
                }
            }),
        );
        // Save a SHA-256 snapshot to test critical precheck mismatch warning across mixed inputs.
        let _: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": v2_str,
                    "algorithm": "Sha256",
                    "store_in_session": false,
                    "save_to_path": snap2_sha_path
                }
            }),
        );

        let left_id = s1.snapshot_id.expect("s1 id");
        let right_id = s2.snapshot_id.expect("s2 id");

        // Precheck identical (Loaded vs same File on disk) and incompatible (Loaded vs SHA-256 File).
        let precheck_same: PrecheckReport = invoke_ok(
            webview,
            origin,
            "precheck_diff",
            json!({
                "request": {
                    "left": { "kind": "loaded", "snapshot_id": left_id },
                    "right": { "kind": "file", "path": snap1_path }
                }
            }),
        );
        assert!(precheck_same.has_warning(WarningCode::IdenticalSnapshot));

        let precheck_algo_mismatch: PrecheckReport = invoke_ok(
            webview,
            origin,
            "precheck_diff",
            json!({
                "request": {
                    "left": { "kind": "loaded", "snapshot_id": left_id },
                    "right": { "kind": "file", "path": snap2_sha_path }
                }
            }),
        );
        assert!(precheck_algo_mismatch.has_critical_warnings());
        assert!(precheck_algo_mismatch.has_warning(WarningCode::DifferentHashAlgorithm));

        // Compare the two BLAKE3 snapshots.
        let compared: CompareSnapshotsResponse = invoke_ok(
            webview,
            origin,
            "compare_snapshots",
            json!({
                "request": {
                    "left": { "kind": "loaded", "snapshot_id": left_id },
                    "right": { "kind": "loaded", "snapshot_id": right_id },
                    "store_in_session": true,
                    "include_tree": false
                }
            }),
        );

        let diff_id = compared.diff_id.expect("stored diff id");
        assert!(compared.root.is_none());
        assert!(!compared.is_identical);
        assert_eq!(compared.statistics.files.unchanged, 1);
        assert_eq!(compared.statistics.files.modified, 2); // logo.png (content) + touched.txt (metadata)
        assert_eq!(compared.statistics.files.added, 1);
        assert_eq!(compared.statistics.files.removed, 1);
        assert_eq!(compared.statistics.content_modified_files, 1);
        assert_eq!(compared.statistics.metadata_only_modified_files, 1);

        // AppStatus & diff session listing reflect the stored diff.
        let status: AppStatus = invoke_ok(webview, origin, "get_app_status", json!({}));
        assert_eq!(status.loaded_diff_count, 1);

        let diffs: Vec<LoadedDiffSummary> =
            invoke_ok(webview, origin, "list_loaded_diffs", json!({}));
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].diff_id, diff_id);

        let summary: LoadedDiffSummary = invoke_ok(
            webview,
            origin,
            "get_diff_summary",
            json!({ "diff_id": diff_id }),
        );
        assert_eq!(summary.root_status, FolderStatus::Modified);

        let full_diff: TreeDiff = invoke_ok(
            webview,
            origin,
            "get_diff_tree",
            json!({ "diff_id": diff_id }),
        );
        assert_eq!(full_diff.status_counts().total(), 5);

        // Lazy directory view with `changes_only: true` hides `same.txt`.
        let root_changes: DiffDirectoryView = invoke_ok(
            webview,
            origin,
            "get_diff_directory",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "relative_path": "",
                    "changes_only": true
                }
            }),
        );
        assert!(root_changes.files.iter().all(|f| f.name != "same.txt"));
        assert_eq!(root_changes.files.len(), 3); // added.dll, removed.dll, touched.txt
        assert_eq!(root_changes.sub_directories.len(), 1);
        assert_eq!(root_changes.sub_directories[0].name, "assets");
        assert_eq!(root_changes.sub_directories[0].status, FolderStatus::Modified);

        // File detail inspector.
        let detail: DiffFileDetailResponse = invoke_ok(
            webview,
            origin,
            "get_diff_file_detail",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "relative_path": "assets/logo.png"
                }
            }),
        );
        assert_eq!(detail.entry.status, FileStatus::Modified);
        assert_eq!(detail.hashes_equal, Some(false));
        assert_eq!(detail.size_delta, Some(16)); // 20 - 4

        // Flat query with extension + status filter + pagination.
        let dll_query: QueryDiffFilesResponse = invoke_ok(
            webview,
            origin,
            "query_diff_files",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "extension": "dll",
                    "changes_only": true,
                    "offset": 0,
                    "limit": 1
                }
            }),
        );
        assert_eq!(dll_query.total_matched, 2);
        assert_eq!(dll_query.items.len(), 1);
        assert!(dll_query.has_more);

        // Subtree statistics and folder storage stats (`all`, `children`, `top_changes`).
        let assets_stats: DiffStatistics = invoke_ok(
            webview,
            origin,
            "get_diff_statistics",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "relative_path": "assets"
                }
            }),
        );
        assert_eq!(assets_stats.files.modified, 1);
        assert_eq!(assets_stats.storage.net_delta_bytes, 16);

        let top_changes: Vec<FolderStorageStats> = invoke_ok(
            webview,
            origin,
            "get_diff_folder_storage_stats",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "mode": "top_changes",
                    "limit": 2
                }
            }),
        );
        assert!(!top_changes.is_empty());

        let child_stats: Vec<FolderStorageStats> = invoke_ok(
            webview,
            origin,
            "get_diff_folder_storage_stats",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "mode": "children",
                    "parent_relative_path": ""
                }
            }),
        );
        assert_eq!(child_stats.len(), 1);
        assert_eq!(child_stats[0].relative_path, "assets");

        // Reclassify diff to content-only policy -> `touched.txt` becomes `unchanged`.
        let reclassified: ReclassifyDiffResponse = invoke_ok(
            webview,
            origin,
            "reclassify_diff",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "policy": {
                        "treat_metadata_only_as_modified": false,
                        "classify_single_side_errors_as_error": true
                    }
                }
            }),
        );
        assert_eq!(reclassified.statistics.files.unchanged, 2);
        assert_eq!(reclassified.statistics.files.modified, 1);
        assert_eq!(reclassified.summary.file_counts.unchanged, 2);

        // Close & verify DiffNotFound.
        let (): () = invoke_ok(webview, origin, "close_diff", json!({ "diff_id": diff_id }));
        let err_missing = invoke_err_json(
            webview,
            origin,
            "get_diff_summary",
            json!({ "diff_id": diff_id }),
        );
        assert_eq!(err_missing["kind"], "DiffNotFound");
    });
}

#[test]
fn ipc_live_compare_duplicates_and_bitrot_integrity_end_to_end() {
    let fixture = TempDir::new("live_dup_bitrot");
    let live_dir = fixture.path().join("live_data");
    let archive_dir = fixture.path().join("archives");
    fs::create_dir_all(live_dir.join("sub")).expect("create sub");
    fs::create_dir_all(&archive_dir).expect("create archive_dir");

    let important_file = live_dir.join("sub").join("important.bin");
    fs::write(&important_file, b"ORIGINAL_DATA_BLOCK_123456").expect("write important");
    fs::write(live_dir.join("dup_a.txt"), b"duplicate payload 42").expect("write dup_a");
    fs::write(live_dir.join("sub").join("dup_b.txt"), b"duplicate payload 42")
        .expect("write dup_b");

    let original_mtime = fs::metadata(&important_file)
        .expect("important meta")
        .modified()
        .expect("important mtime");

    let live_str = live_dir.to_string_lossy().into_owned();
    let enc_archive_str = archive_dir
        .join("baseline.hashed")
        .to_string_lossy()
        .into_owned();

    run_mock_ipc(AppState::new(), move |_app_handle, webview, origin| {
        // 1. Scan live folder and save an encrypted baseline archive.
        let baseline_scan: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": live_str,
                    "algorithm": "Blake3",
                    "save_to_path": enc_archive_str,
                    "encryption": {
                        "password": "vault-password",
                        "kdf_params": fast_kdf_json()
                    }
                }
            }),
        );
        let baseline_id = baseline_scan.snapshot_id.expect("baseline id");

        // 2. Duplicate detection on loaded snapshot & encrypted archive with folder summaries.
        let dup_snap: DuplicateReportResponse = invoke_ok(
            webview,
            origin,
            "find_duplicates",
            json!({
                "request": {
                    "target": { "kind": "snapshot", "snapshot_id": baseline_id },
                    "include_folder_summaries": true
                }
            }),
        );
        assert_eq!(dup_snap.report.summary.duplicate_group_count, 1);
        assert_eq!(dup_snap.report.summary.duplicate_file_count, 2);
        assert!(dup_snap.folder_summaries.is_some());

        let dup_archive: DuplicateReportResponse = invoke_ok(
            webview,
            origin,
            "find_duplicates",
            json!({
                "request": {
                    "target": {
                        "kind": "archive",
                        "path": enc_archive_str,
                        "password": "vault-password"
                    }
                }
            }),
        );
        assert_eq!(dup_archive.report.summary.duplicate_group_count, 1);

        // 3. Passwordless live precheck against encrypted archive.
        let precheck_live: PrecheckReport = invoke_ok(
            webview,
            origin,
            "precheck_live_compare",
            json!({
                "request": {
                    "baseline": { "kind": "file", "path": enc_archive_str },
                    "target_path": live_str
                }
            }),
        );
        assert!(precheck_live.can_compare_reliably());
        assert!(precheck_live.left.encrypted);

        // 4. Introduce silent bitrot: alter bytes while preserving exact length and original mtime!
        fs::write(&important_file, b"CORRUPTD_DATA_BLOCK_123456").expect("corrupt file");
        File::options()
            .write(true)
            .open(&important_file)
            .expect("open corrupted")
            .set_modified(original_mtime)
            .expect("restore mtime for bitrot simulation");
        fs::write(live_dir.join("extra.txt"), b"added later").expect("write extra");

        // 5. Run live comparison from loaded baseline.
        let live_cmp: CompareLiveFolderResponse = invoke_ok(
            webview,
            origin,
            "compare_live_folder",
            json!({
                "request": {
                    "baseline": { "kind": "loaded", "snapshot_id": baseline_id },
                    "target_path": live_str,
                    "store_in_session": true,
                    "include_tree": false
                }
            }),
        );
        assert!(live_cmp.live_scan.inherited_algorithm);
        assert_eq!(live_cmp.live_scan.effective_algorithm, HashAlgorithm::Blake3);
        assert_eq!(live_cmp.comparison.statistics.files.modified, 1);
        assert_eq!(live_cmp.comparison.statistics.files.added, 1);
        assert_eq!(live_cmp.comparison.statistics.files.unchanged, 2);
        let live_diff_id = live_cmp.comparison.diff_id.expect("live diff id");

        // 6. Duplicate detection on the resulting diff session.
        let dup_diff: DuplicateReportResponse = invoke_ok(
            webview,
            origin,
            "find_duplicates",
            json!({
                "request": {
                    "target": {
                        "kind": "diff",
                        "diff_id": live_diff_id,
                        "scope": "right"
                    }
                }
            }),
        );
        assert_eq!(dup_diff.report.summary.duplicate_group_count, 1);

        // 7. Integrity check on the stored diff catches silent corruption.
        let integrity_from_diff: IntegrityReportResponse = invoke_ok(
            webview,
            origin,
            "check_integrity",
            json!({
                "request": {
                    "target": { "kind": "diff", "diff_id": live_diff_id },
                    "include_folder_summaries": true
                }
            }),
        );
        assert_eq!(
            integrity_from_diff.report.status,
            IntegrityStatus::IssuesDetected
        );
        assert_eq!(integrity_from_diff.report.findings.len(), 1);
        assert_eq!(
            integrity_from_diff.report.findings[0].kind,
            IntegrityFindingKind::SilentCorruption
        );
        assert_eq!(
            integrity_from_diff.report.findings[0].confidence,
            BitrotConfidence::High
        );
        assert!(integrity_from_diff.folder_summaries.is_some());

        // 8. Live integrity check directly from encrypted archive on disk.
        let live_integrity: LiveIntegrityReportResponse = invoke_ok(
            webview,
            origin,
            "check_live_integrity",
            json!({
                "request": {
                    "baseline": {
                        "kind": "file",
                        "path": enc_archive_str,
                        "password": "vault-password"
                    },
                    "target_path": live_str,
                    "store_diff_in_session": true,
                    "include_folder_summaries": true
                }
            }),
        );
        assert_eq!(
            live_integrity.integrity.status,
            IntegrityStatus::IssuesDetected
        );
        assert_eq!(
            live_integrity.integrity.summary.silent_corruption_files,
            1
        );
        assert!(live_integrity.comparison.diff_id.is_some());
        assert!(
            live_integrity
                .folder_summaries
                .as_ref()
                .is_some_and(|map| map.contains_key("sub"))
        );

        let cleared_diffs: usize = invoke_ok(webview, origin, "clear_diffs", json!({}));
        assert_eq!(cleared_diffs, 2);
    });
}

#[test]
fn ipc_error_paths_ignore_files_archive_diff_and_secret_redaction() {
    // SecretString must redact its value in Debug output.
    let secret = SecretString::new("super-secret-passphrase");
    let dbg_out = format!("{secret:?}");
    assert_eq!(dbg_out, "[REDACTED]");
    assert!(!dbg_out.contains("super-secret"));

    // Verify JSON serialization of newly added BulkHashError variants.
    for (err, expected_kind) in [
        (
            bulk_hash_lib::core::io::bulk_hash_error::BulkHashError::DiffNotFound(11),
            "DiffNotFound",
        ),
        (
            bulk_hash_lib::core::io::bulk_hash_error::BulkHashError::InvalidArgument(String::from(
                "bad input",
            )),
            "InvalidArgument",
        ),
    ] {
        let serialized = serde_json::to_value(&err).expect("serialize BulkHashError");
        assert_eq!(serialized["kind"], expected_kind);
        assert!(!serialized["message"].as_str().unwrap_or_default().is_empty());
    }

    let fixture = TempDir::new("ipc_edge_cases");
    let dir_a = fixture.path().join("a");
    let dir_b = fixture.path().join("b");
    let out_dir = fixture.path().join("out");
    fs::create_dir_all(&dir_a).expect("create a");
    fs::create_dir_all(&dir_b).expect("create b");
    fs::create_dir_all(&out_dir).expect("create out");

    fs::write(dir_a.join("keep.txt"), b"hello world").expect("write keep a");
    fs::write(dir_a.join("SKIP.TMP"), b"ignored by case-insensitive rule").expect("write skip");
    fs::write(dir_b.join("keep.txt"), b"hello world").expect("write keep b");
    fs::write(dir_b.join("new.txt"), b"added file").expect("write new b");

    let ignore_file = fixture.path().join(".bulkhashignore");
    fs::write(&ignore_file, "# comment\n*.tmp\n").expect("write ignore file");

    let left_dir_path = dir_a.to_string_lossy().into_owned();
    let right_dir_path = dir_b.to_string_lossy().into_owned();
    let ignore_file_str = ignore_file.to_string_lossy().into_owned();
    let arch_a = out_dir.join("a.hashed").to_string_lossy().into_owned();
    let arch_b_enc = out_dir.join("b_enc.hashed").to_string_lossy().into_owned();

    run_mock_ipc(AppState::new(), move |_app_handle, webview, origin| {
        // Scan with `ignore_files` + `case_insensitive: true`.
        let scan_a: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": left_dir_path,
                    "ignore": {
                        "ignore_files": [ignore_file_str],
                        "case_insensitive": true
                    },
                    "save_to_path": arch_a
                }
            }),
        );
        assert_eq!(scan_a.file_count, 1);
        assert_eq!(scan_a.ignored_count, 1);
        let snap_a_id = scan_a.snapshot_id.expect("snap a id");

        let _: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": right_dir_path,
                    "store_in_session": false,
                    "save_to_path": arch_b_enc,
                    "encryption": {
                        "password": "pw-b",
                        "kdf_params": fast_kdf_json()
                    }
                }
            }),
        );

        // Comparing archive files where one is encrypted without password -> PasswordRequired.
        let err_missing_pw = invoke_err_json(
            webview,
            origin,
            "compare_snapshots",
            json!({
                "request": {
                    "left": { "kind": "file", "path": arch_a },
                    "right": { "kind": "file", "path": arch_b_enc }
                }
            }),
        );
        assert_eq!(err_missing_pw["kind"], "PasswordRequired");

        // Comparing archive files with password + `include_tree: true`.
        let cmp_files: CompareSnapshotsResponse = invoke_ok(
            webview,
            origin,
            "compare_snapshots",
            json!({
                "request": {
                    "left": { "kind": "file", "path": arch_a },
                    "right": { "kind": "file", "path": arch_b_enc, "password": "pw-b" },
                    "include_tree": true
                }
            }),
        );
        let diff_id = cmp_files.diff_id.expect("diff id");
        assert!(cmp_files.root.is_some());
        assert_eq!(cmp_files.statistics.files.added, 1);

        // `check_integrity` directly on a snapshot/archive pair without pre-building a diff.
        let direct_integrity: IntegrityReportResponse = invoke_ok(
            webview,
            origin,
            "check_integrity",
            json!({
                "request": {
                    "target": {
                        "kind": "snapshots",
                        "left": { "kind": "loaded", "snapshot_id": snap_a_id },
                        "right": { "kind": "file", "path": arch_b_enc, "password": "pw-b" }
                    }
                }
            }),
        );
        assert_eq!(direct_integrity.report.status, IntegrityStatus::Healthy);

        // `get_diff_folder_storage_stats` in `all` mode & missing child path error.
        let all_storage: Vec<FolderStorageStats> = invoke_ok(
            webview,
            origin,
            "get_diff_folder_storage_stats",
            json!({ "request": { "diff_id": diff_id, "mode": "all" } }),
        );
        assert_eq!(all_storage.len(), 1);

        let err_bad_parent = invoke_err_json(
            webview,
            origin,
            "get_diff_folder_storage_stats",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "mode": "children",
                    "parent_relative_path": "does/not/exist"
                }
            }),
        );
        assert_eq!(err_bad_parent["kind"], "PathNotFound");

        // Missing file/directory lookup errors & invalid argument checks.
        let err_snap_dir = invoke_err_json(
            webview,
            origin,
            "get_snapshot_directory",
            json!({ "request": { "snapshot_id": snap_a_id, "relative_path": "missing_dir" } }),
        );
        assert_eq!(err_snap_dir["kind"], "PathNotFound");

        let err_snap_file = invoke_err_json(
            webview,
            origin,
            "get_snapshot_file",
            json!({ "request": { "snapshot_id": snap_a_id, "relative_path": "missing.txt" } }),
        );
        assert_eq!(err_snap_file["kind"], "FileNotFound");

        let err_diff_file_empty = invoke_err_json(
            webview,
            origin,
            "get_diff_file_detail",
            json!({ "request": { "diff_id": diff_id, "relative_path": "   " } }),
        );
        assert_eq!(err_diff_file_empty["kind"], "InvalidArgument");

        let err_save_neither = invoke_err_json(
            webview,
            origin,
            "save_snapshot",
            json!({ "request": { "snapshot_id": snap_a_id } }),
        );
        assert_eq!(err_save_neither["kind"], "InvalidArgument");

        let err_migrate_conflict = invoke_err_json(
            webview,
            origin,
            "migrate_snapshot_file",
            json!({
                "request": {
                    "source_path": arch_a,
                    "destination_path": arch_b_enc,
                    "in_place": true
                }
            }),
        );
        assert_eq!(err_migrate_conflict["kind"], "InvalidArgument");
    });
}

#[test]
fn ipc_regression_path_traversal_policy_detail_save_meta_cas_and_unicode_search() {
    let fixture = TempDir::new("ipc_regressions");
    let left_dir = fixture.path().join("left");
    let right_dir = fixture.path().join("right");
    let out_dir = fixture.path().join("out");
    fs::create_dir_all(left_dir.join("Unter")).expect("create left Unter");
    fs::create_dir_all(right_dir.join("Unter")).expect("create right Unter");
    fs::create_dir_all(&out_dir).expect("create out");

    let t1 = UNIX_EPOCH + Duration::from_secs(1_730_000_000);
    let t2 = UNIX_EPOCH + Duration::from_secs(1_730_003_600);

    let left_meta_file = left_dir.join("meta_only.txt");
    let right_meta_file = right_dir.join("meta_only.txt");
    fs::write(&left_meta_file, b"identical payload").expect("write left meta_only");
    fs::write(&right_meta_file, b"identical payload").expect("write right meta_only");
    File::options()
        .write(true)
        .open(&left_meta_file)
        .expect("open left")
        .set_modified(t1)
        .expect("set t1");
    File::options()
        .write(true)
        .open(&right_meta_file)
        .expect("open right")
        .set_modified(t2)
        .expect("set t2");

    fs::write(left_dir.join("Unter").join("Äpfel.TXT"), b"unicode file").expect("write left unicode");
    fs::write(left_dir.join("Unter").join("birne.log"), b"parent match").expect("write left birne");
    fs::write(right_dir.join("Unter").join("Äpfel.TXT"), b"unicode file")
        .expect("write right unicode");
    fs::write(right_dir.join("Unter").join("birne.log"), b"parent match")
        .expect("write right birne");

    let left_path_str = left_dir.to_string_lossy().into_owned();
    let right_path_str = right_dir.to_string_lossy().into_owned();
    let enc_save_path = out_dir
        .join("saved_encrypted.hashed")
        .to_string_lossy()
        .into_owned();
    let scan_enc_path = out_dir
        .join("scanned_encrypted.hashed")
        .to_string_lossy()
        .into_owned();

    run_mock_ipc(AppState::new(), move |app_handle, webview, origin| {
        // 1. Scan left unencrypted, then save encrypted with `update_source_path: true` and verify
        //    the in-memory session snapshot summary & details immediately reflect encryption + level.
        let left_scan: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": left_path_str,
                    "algorithm": "Blake3"
                }
            }),
        );
        let left_snap_id = left_scan.snapshot_id.expect("left snap id");
        assert!(!left_scan.summary.expect("left summary").encrypted);

        let saved_resp: SaveSnapshotResponse = invoke_ok(
            webview,
            origin,
            "save_snapshot",
            json!({
                "request": {
                    "snapshot_id": left_snap_id,
                    "destination_path": enc_save_path,
                    "compression_level": 9,
                    "update_source_path": true,
                    "encryption": {
                        "password": "save-meta-secret",
                        "kdf_params": fast_kdf_json()
                    }
                }
            }),
        );
        assert!(saved_resp.encrypted);
        assert!(saved_resp.summary.encrypted);
        assert_eq!(saved_resp.summary.compression_level, Some(CompressionLevel::BEST));
        assert_eq!(saved_resp.summary.source_path.as_deref(), Some(enc_save_path.as_str()));

        let details: SnapshotDetailsResponse = invoke_ok(
            webview,
            origin,
            "get_snapshot_details",
            json!({ "snapshot_id": left_snap_id }),
        );
        assert!(details.summary.encrypted);
        assert_eq!(details.summary.compression_level, Some(CompressionLevel::BEST));
        assert!(details.meta.is_encrypted());

        // Scan right directly to an encrypted archive with `store_in_session: true`.
        let right_scan: ScanDirectoryResponse = invoke_ok(
            webview,
            origin,
            "scan_directory",
            json!({
                "request": {
                    "path": right_path_str,
                    "algorithm": "Blake3",
                    "save_to_path": scan_enc_path,
                    "compression_level": 1,
                    "encryption": {
                        "password": "scan-meta-secret",
                        "kdf_params": fast_kdf_json()
                    }
                }
            }),
        );
        let right_snap_id = right_scan.snapshot_id.expect("right snap id");
        let right_summary = right_scan.summary.expect("right summary");
        assert!(right_summary.encrypted);
        assert_eq!(right_summary.compression_level, Some(CompressionLevel::FAST));

        // 2. `search_snapshot_files` iterative DFS: slash queries, parent-directory matching, and
        //    Unicode case-insensitive matching.
        let slash_unicode: SearchSnapshotFilesResponse = invoke_ok(
            webview,
            origin,
            "search_snapshot_files",
            json!({
                "request": {
                    "snapshot_id": left_snap_id,
                    "query": "unter/äpfel"
                }
            }),
        );
        assert_eq!(slash_unicode.total_matched, 1);
        assert_eq!(slash_unicode.items[0].relative_path, "Unter/Äpfel.TXT");

        let parent_match: SearchSnapshotFilesResponse = invoke_ok(
            webview,
            origin,
            "search_snapshot_files",
            json!({
                "request": {
                    "snapshot_id": left_snap_id,
                    "query": "UNTER"
                }
            }),
        );
        assert_eq!(parent_match.total_matched, 2);
        let parent_names: Vec<&str> = parent_match
            .items
            .iter()
            .map(|row| row.name.as_str())
            .collect();
        assert_eq!(parent_names, vec!["birne.log", "Äpfel.TXT"]);

        // 3. `get_diff_file_detail` respects active `FileStatusPolicy` after `reclassify_diff`,
        //    idempotent `reclassify_diff` fast path works, and `replace_diff_if_revision` rejects
        //    stale revisions.
        let cmp: CompareSnapshotsResponse = invoke_ok(
            webview,
            origin,
            "compare_snapshots",
            json!({
                "request": {
                    "left": { "kind": "loaded", "snapshot_id": left_snap_id },
                    "right": { "kind": "loaded", "snapshot_id": right_snap_id }
                }
            }),
        );
        let diff_id = cmp.diff_id.expect("diff id");

        let detail_before: DiffFileDetailResponse = invoke_ok(
            webview,
            origin,
            "get_diff_file_detail",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "relative_path": "meta_only.txt"
                }
            }),
        );
        assert_eq!(detail_before.entry.status(), FileStatus::Modified);
        assert!(matches!(
            detail_before.status_detail,
            FileStatusDetail::Modified {
                content_changed: false,
                modified_changed: Some(true),
                ..
            }
        ));

        let reclass: ReclassifyDiffResponse = invoke_ok(
            webview,
            origin,
            "reclassify_diff",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "policy": {
                        "treat_metadata_only_as_modified": false,
                        "treat_single_side_errors_as_error": true
                    }
                }
            }),
        );
        assert_eq!(reclass.statistics.files.modified, 0);
        assert_eq!(reclass.statistics.files.unchanged, 3);

        let detail_after: DiffFileDetailResponse = invoke_ok(
            webview,
            origin,
            "get_diff_file_detail",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "relative_path": "meta_only.txt"
                }
            }),
        );
        assert_eq!(detail_after.entry.status(), FileStatus::Unchanged);
        assert!(matches!(
            detail_after.status_detail,
            FileStatusDetail::Unchanged {
                metadata_differs: true,
                ..
            }
        ));

        // Second identical `reclassify_diff` hits the idempotent fast path.
        let reclass_same: ReclassifyDiffResponse = invoke_ok(
            webview,
            origin,
            "reclassify_diff",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "policy": {
                        "treat_metadata_only_as_modified": false,
                        "treat_single_side_errors_as_error": true
                    }
                }
            }),
        );
        assert_eq!(reclass_same.statistics, reclass.statistics);
        assert_eq!(reclass_same.options, reclass.options);

        // Verify `AppState::replace_diff_if_revision` optimistic CAS directly.
        let state = app_handle.state::<AppState>();
        let (diff_arc, rev0) = state
            .get_diff_with_revision(diff_id)
            .expect("get diff with revision");
        let swapped = state
            .replace_diff_if_revision(diff_id, rev0, (*diff_arc).clone())
            .expect("cas swap");
        assert!(swapped.is_some());
        let stale_swap = state
            .replace_diff_if_revision(diff_id, rev0, (*diff_arc).clone())
            .expect("stale cas check");
        assert!(stale_swap.is_none());

        // 4. Path traversal (`..`) and NUL-byte (`\0`) rejection across IPC commands.
        for bad_rel in ["Unter/../secret", r"Unter\..\secret", "Unter/a\0b.txt"] {
            let snap_dir_err = invoke_err_json(
                webview,
                origin,
                "get_snapshot_directory",
                json!({ "request": { "snapshot_id": left_snap_id, "relative_path": bad_rel } }),
            );
            assert_eq!(snap_dir_err["kind"], "InvalidArgument", "snapshot_dir: {bad_rel}");

            let snap_file_err = invoke_err_json(
                webview,
                origin,
                "get_snapshot_file",
                json!({ "request": { "snapshot_id": left_snap_id, "relative_path": bad_rel } }),
            );
            assert_eq!(snap_file_err["kind"], "InvalidArgument", "snapshot_file: {bad_rel}");

            let diff_dir_err = invoke_err_json(
                webview,
                origin,
                "get_diff_directory",
                json!({ "request": { "diff_id": diff_id, "relative_path": bad_rel } }),
            );
            assert_eq!(diff_dir_err["kind"], "InvalidArgument", "diff_dir: {bad_rel}");

            let diff_file_err = invoke_err_json(
                webview,
                origin,
                "get_diff_file_detail",
                json!({ "request": { "diff_id": diff_id, "relative_path": bad_rel } }),
            );
            assert_eq!(diff_file_err["kind"], "InvalidArgument", "diff_file: {bad_rel}");

            let diff_stats_err = invoke_err_json(
                webview,
                origin,
                "get_diff_statistics",
                json!({ "request": { "diff_id": diff_id, "relative_path": bad_rel } }),
            );
            assert_eq!(diff_stats_err["kind"], "InvalidArgument", "diff_stats: {bad_rel}");

            let storage_err = invoke_err_json(
                webview,
                origin,
                "get_diff_folder_storage_stats",
                json!({
                    "request": {
                        "diff_id": diff_id,
                        "mode": "children",
                        "parent_relative_path": bad_rel
                    }
                }),
            );
            assert_eq!(storage_err["kind"], "InvalidArgument", "folder_storage: {bad_rel}");
        }

        for bad_fs in ["/tmp/../etc/passwd.hashed", "dir\0bad.hashed"] {
            let err_insp = invoke_err_json(
                webview,
                origin,
                "inspect_snapshot",
                json!({ "path": bad_fs }),
            );
            assert_eq!(err_insp["kind"], "InvalidArgument", "inspect: {bad_fs}");

            let err_load = invoke_err_json(
                webview,
                origin,
                "load_snapshot",
                json!({ "request": { "path": bad_fs } }),
            );
            assert_eq!(err_load["kind"], "InvalidArgument", "load: {bad_fs}");

            let err_scan_ign = invoke_err_json(
                webview,
                origin,
                "scan_directory",
                json!({
                    "request": {
                        "path": left_path_str,
                        "ignore": { "ignore_files": [bad_fs] }
                    }
                }),
            );
            assert_eq!(err_scan_ign["kind"], "InvalidArgument", "scan ignore_files: {bad_fs}");

            let err_save_dest = invoke_err_json(
                webview,
                origin,
                "save_snapshot",
                json!({
                    "request": {
                        "snapshot_id": left_snap_id,
                        "destination_path": bad_fs
                    }
                }),
            );
            assert_eq!(err_save_dest["kind"], "InvalidArgument", "save dest: {bad_fs}");

            let err_live_ign = invoke_err_json(
                webview,
                origin,
                "precheck_live_compare",
                json!({
                    "request": {
                        "baseline": { "kind": "loaded", "snapshot_id": left_snap_id },
                        "target_path": right_path_str,
                        "options": {
                            "ignore_override": { "ignore_files": [bad_fs] }
                        }
                    }
                }),
            );
            assert_eq!(err_live_ign["kind"], "InvalidArgument", "live ignore_files: {bad_fs}");
        }
    });
}
