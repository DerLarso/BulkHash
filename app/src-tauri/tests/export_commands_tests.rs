use bulk_hash_lib::{
    AppSetupOptions, AppState,
    app::{
        build_app_with_options,
        commands::dto::{
            ExportDiffCsvResponse, ExportDiffHtmlResponse, ExportDiffJsonResponse,
            ExportDiffMarkdownResponse, PreviewDiffCsvResponse, PreviewDiffHtmlResponse,
            PreviewDiffJsonResponse, PreviewDiffMarkdownResponse,
        },
        handle_run_event,
    },
    core::{
        diff::TreeComparer,
        io::directory_node::{DirectoryNode, FileEntry},
    },
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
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
            "bulkhash_export_test_{prefix}_{}_{nanos}",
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
    let webview_data_dir = TempDir::new("webview");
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

fn insert_sample_diff(state: &AppState) -> u64 {
    let mut left = DirectoryNode::new("app-v1".to_owned());
    left.files.insert(
        "core.dll".to_owned(),
        FileEntry::from_hash("1111111111111111".to_owned(), Some(1000), None),
    );
    left.files.insert(
        "old.txt".to_owned(),
        FileEntry::from_hash("2222222222222222".to_owned(), Some(250), None),
    );
    left.files.insert(
        "same.cfg".to_owned(),
        FileEntry::from_hash("3333333333333333".to_owned(), Some(50), None),
    );

    let mut right = DirectoryNode::new("app-v2".to_owned());
    right.files.insert(
        "core.dll".to_owned(),
        FileEntry::from_hash("4444444444444444".to_owned(), Some(1500), None),
    );
    right.files.insert(
        "new_feature.wasm".to_owned(),
        FileEntry::from_hash("5555555555555555".to_owned(), Some(2048), None),
    );
    right.files.insert(
        "same.cfg".to_owned(),
        FileEntry::from_hash("3333333333333333".to_owned(), Some(50), None),
    );

    let diff = TreeComparer::new().compare_trees(&left, &right);
    let (diff_id, _) = state.insert_diff_with_summary(
        Some("/snapshots/app-v1.hashed".to_owned()),
        Some("/snapshots/app-v2.hashed".to_owned()),
        false,
        diff,
    );
    diff_id
}

#[test]
fn preview_and_export_diff_markdown_ipc_end_to_end() {
    let state = AppState::new();
    let diff_id = insert_sample_diff(&state);
    let out_dir = TempDir::new("output");
    let dest_path = out_dir.path().join("update-changelog.md");
    let dest_str = dest_path.to_string_lossy().into_owned();
    let bad_ext_str = out_dir.path().join("wrong.txt").to_string_lossy().into_owned();

    run_mock_ipc(state, move |app, webview, origin| {
        // Preview in German with custom title
        let preview: PreviewDiffMarkdownResponse = invoke_ok(
            webview,
            origin,
            "preview_diff_markdown",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "options": {
                        "title": "Release 2.0 Changelog",
                        "locale": "de",
                        "include_unchanged": false,
                        "group_by_folder": false
                    }
                }
            }),
        );
        assert_eq!(preview.diff_id, diff_id);
        assert!(!preview.preview_truncated);
        assert_eq!(preview.stats.added_written, 1);
        assert_eq!(preview.stats.modified_written, 1);
        assert_eq!(preview.stats.removed_written, 1);
        assert_eq!(preview.stats.unchanged_written, 0);
        assert!(preview.markdown.starts_with("# Release 2.0 Changelog\n"));
        assert!(preview.markdown.contains("## Hinzugefügt (1)"));
        assert!(preview.markdown.contains("`new_feature.wasm`"));

        // Export full changelog to `.md` file on disk
        let exported: ExportDiffMarkdownResponse = invoke_ok(
            webview,
            origin,
            "export_diff_markdown",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "destination_path": dest_str,
                    "options": {
                        "locale": "en",
                        "include_unchanged": true,
                        "full_hashes": true
                    }
                }
            }),
        );
        assert_eq!(exported.diff_id, diff_id);
        assert_eq!(exported.stats.total_entries_written, 4);
        assert_eq!(exported.stats.unchanged_written, 1);

        let on_disk = fs::read_to_string(&exported.saved_path).expect("read exported markdown");
        assert_eq!(exported.stats.bytes_written, on_disk.len() as u64);
        assert!(on_disk.contains("# Changelog: app-v1.hashed → app-v2.hashed"));
        assert!(on_disk.contains("## Unchanged (1)"));
        assert!(on_disk.contains("`1111111111111111` → `4444444444444444`"));

        // Non-`.md` destination must fail with InvalidFileExtension
        let ext_err = invoke_err_json(
            webview,
            origin,
            "export_diff_markdown",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "destination_path": bad_ext_str
                }
            }),
        );
        assert_eq!(ext_err["kind"], "InvalidFileExtension");

        // Unknown diff_id must fail with DiffNotFound
        let missing_err = invoke_err_json(
            webview,
            origin,
            "export_diff_markdown",
            json!({
                "request": {
                    "diff_id": 999_999,
                    "destination_path": exported.saved_path
                }
            }),
        );
        assert_eq!(missing_err["kind"], "DiffNotFound");

        // Ensure state stayed clean
        assert_eq!(app.state::<AppState>().list_diffs().len(), 1);
    });
}

#[test]
fn preview_and_export_diff_html_unencrypted_and_encrypted_ipc_end_to_end() {
    let state = AppState::new();
    let diff_id = insert_sample_diff(&state);
    let out_dir = TempDir::new("html_output");
    let plain_dest = out_dir.path().join("diff-report.html");
    let plain_str = plain_dest.to_string_lossy().into_owned();
    let enc_dest = out_dir.path().join("diff-report-encrypted.html");
    let enc_str = enc_dest.to_string_lossy().into_owned();
    let bad_ext_str = out_dir.path().join("wrong.md").to_string_lossy().into_owned();

    run_mock_ipc(state, move |app, webview, origin| {
        // 1. Live preview (unencrypted, German, dark theme)
        let preview: PreviewDiffHtmlResponse = invoke_ok(
            webview,
            origin,
            "preview_diff_html",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "options": {
                        "title": "Release 2.0 HTML Report",
                        "locale": "de",
                        "theme": "dark",
                        "include_unchanged": false
                    }
                }
            }),
        );
        assert_eq!(preview.diff_id, diff_id);
        assert!(!preview.preview_truncated);
        assert!(!preview.stats.encrypted);
        assert_eq!(preview.stats.added_written, 1);
        assert_eq!(preview.stats.modified_written, 1);
        assert_eq!(preview.stats.removed_written, 1);
        assert_eq!(preview.stats.total_entries_written, 3);
        assert!(preview.html.contains("data-theme=\"dark\""));
        assert!(preview.html.contains("Release 2.0 HTML Report"));
        assert!(preview.html.contains("new_feature.wasm"));

        // 2. Export unencrypted standalone `.html` file
        let plain_exported: ExportDiffHtmlResponse = invoke_ok(
            webview,
            origin,
            "export_diff_html",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "destination_path": plain_str,
                    "options": {
                        "locale": "en",
                        "theme": "light",
                        "include_unchanged": true,
                        "full_hashes": true
                    }
                }
            }),
        );
        assert_eq!(plain_exported.diff_id, diff_id);
        assert!(!plain_exported.stats.encrypted);
        assert_eq!(plain_exported.stats.total_entries_written, 4);
        assert_eq!(plain_exported.stats.unchanged_written, 1);
        let plain_disk = fs::read_to_string(&plain_exported.saved_path).expect("read plain html");
        assert_eq!(plain_exported.stats.bytes_written, plain_disk.len() as u64);
        assert!(plain_disk.contains("data-theme=\"light\""));
        assert!(plain_disk.contains("same.cfg"));

        // 3. Export password-encrypted standalone `.html` file (AES-256-GCM + PBKDF2-HMAC-SHA256)
        let enc_exported: ExportDiffHtmlResponse = invoke_ok(
            webview,
            origin,
            "export_diff_html",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "destination_path": enc_str,
                    "options": {
                        "title": "Confidential-Audit-Title",
                        "locale": "de",
                        "theme": "system",
                        "password": "UltraSecret!Password42",
                        "password_hint": "Audit Vault"
                    }
                }
            }),
        );
        assert_eq!(enc_exported.diff_id, diff_id);
        assert!(enc_exported.stats.encrypted);
        assert_eq!(enc_exported.stats.total_entries_written, 3);

        let enc_disk = fs::read_to_string(&enc_exported.saved_path).expect("read encrypted html");
        assert_eq!(enc_exported.stats.bytes_written, enc_disk.len() as u64);
        // Zero cleartext leakage in encrypted HTML file
        assert!(!enc_disk.contains("Confidential-Audit-Title"));
        assert!(!enc_disk.contains("new_feature.wasm"));
        assert!(!enc_disk.contains("core.dll"));
        assert!(!enc_disk.contains("1111111111111111"));
        assert!(enc_disk.contains("Audit Vault"));
        assert!(enc_disk.contains("bh-report-encrypted"));

        // Verify Rust decryption roundtrip of the on-disk envelope
        let marker = "<script id=\"bh-report-encrypted\" type=\"application/json\">";
        let start = enc_disk.find(marker).expect("envelope marker") + marker.len();
        let end = enc_disk[start..].find("</script>").expect("envelope closing tag");
        let envelope: bulk_hash_lib::core::export::HtmlEncryptedEnvelope =
            serde_json::from_str(&enc_disk[start..start + end]).expect("parse envelope json");
        assert_eq!(
            envelope.iter,
            bulk_hash_lib::core::export::HTML_REPORT_DEFAULT_PBKDF2_ITERATIONS
        );
        let decrypted = bulk_hash_lib::core::export::decrypt_html_payload(
            &envelope,
            "UltraSecret!Password42",
        )
        .expect("decrypt on-disk HTML report");
        let decrypted_text = String::from_utf8(decrypted).expect("utf8 decrypted report");
        assert!(decrypted_text.contains("Confidential-Audit-Title"));
        assert!(decrypted_text.contains("new_feature.wasm"));

        // 4. Empty password string must be rejected with EmptyPassword
        let empty_pw_err = invoke_err_json(
            webview,
            origin,
            "export_diff_html",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "destination_path": enc_exported.saved_path,
                    "options": {
                        "password": ""
                    }
                }
            }),
        );
        assert_eq!(empty_pw_err["kind"], "EmptyPassword");

        // 5. Non-`.html` destination must fail with InvalidFileExtension
        let ext_err = invoke_err_json(
            webview,
            origin,
            "export_diff_html",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "destination_path": bad_ext_str
                }
            }),
        );
        assert_eq!(ext_err["kind"], "InvalidFileExtension");

        // 6. Unknown diff_id must fail with DiffNotFound
        let missing_err = invoke_err_json(
            webview,
            origin,
            "export_diff_html",
            json!({
                "request": {
                    "diff_id": 999_999,
                    "destination_path": plain_exported.saved_path
                }
            }),
        );
        assert_eq!(missing_err["kind"], "DiffNotFound");

        assert_eq!(app.state::<AppState>().list_diffs().len(), 1);
    });
}

#[test]
fn preview_and_export_diff_csv_and_json_ipc_end_to_end() {
    let state = AppState::new();
    let diff_id = insert_sample_diff(&state);

    let out_dir = TempDir::new("csv_json_out");
    let csv_dest = out_dir.path().join("diff-export.csv");
    let json_dest = out_dir.path().join("diff-export.json");
    let bad_csv_dest = out_dir.path().join("wrong.txt");
    let bad_json_dest = out_dir.path().join("wrong.csv");

    let csv_dest_str = csv_dest.to_string_lossy().into_owned();
    let json_dest_str = json_dest.to_string_lossy().into_owned();
    let bad_csv_str = bad_csv_dest.to_string_lossy().into_owned();
    let bad_json_str = bad_json_dest.to_string_lossy().into_owned();

    run_mock_ipc(state, move |app, webview, origin| {
        // 1. Preview CSV with semicolon delimiter and row cap
        let csv_preview: PreviewDiffCsvResponse = invoke_ok(
            webview,
            origin,
            "preview_diff_csv",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "options": {
                        "delimiter": "semicolon",
                        "include_bom": false,
                        "max_entries": 2
                    }
                }
            }),
        );
        assert_eq!(csv_preview.diff_id, diff_id);
        assert_eq!(csv_preview.stats.total_entries_written, 2);
        assert_eq!(csv_preview.stats.truncated_entries, 1);
        assert!(csv_preview.preview_truncated);
        assert!(csv_preview.csv.starts_with("status;change_detail;presence;"));

        // 2. Export full CSV to disk
        let csv_exported: ExportDiffCsvResponse = invoke_ok(
            webview,
            origin,
            "export_diff_csv",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "destination_path": csv_dest_str,
                    "options": {
                        "delimiter": "comma",
                        "include_bom": true,
                        "include_unchanged": true
                    }
                }
            }),
        );
        assert_eq!(csv_exported.stats.total_entries_written, 4);
        assert_eq!(csv_exported.stats.unchanged_written, 1);
        let csv_disk = fs::read_to_string(&csv_exported.saved_path).expect("read exported csv");
        assert!(csv_disk.starts_with('\u{FEFF}'));
        assert_eq!(csv_disk.len() as u64, csv_exported.stats.bytes_written);
        assert!(csv_disk.contains("core.dll"));
        assert!(csv_disk.contains("new_feature.wasm"));

        // 3. Preview compact JSON with entry cap
        let json_preview: PreviewDiffJsonResponse = invoke_ok(
            webview,
            origin,
            "preview_diff_json",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "options": {
                        "pretty": false,
                        "max_entries": 1
                    }
                }
            }),
        );
        assert_eq!(json_preview.stats.total_entries_written, 1);
        assert_eq!(json_preview.stats.truncated_entries, 2);
        assert!(json_preview.preview_truncated);
        let preview_parsed: Value =
            serde_json::from_str(&json_preview.json).expect("valid preview json");
        assert_eq!(preview_parsed["schema_version"], 1);
        assert_eq!(preview_parsed["entries"].as_array().map(Vec::len), Some(1));

        // 4. Export full pretty JSON to disk
        let json_exported: ExportDiffJsonResponse = invoke_ok(
            webview,
            origin,
            "export_diff_json",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "destination_path": json_dest_str,
                    "options": {
                        "pretty": true,
                        "include_metadata": true,
                        "include_summary": true,
                        "include_warnings": true
                    }
                }
            }),
        );
        assert_eq!(json_exported.stats.total_entries_written, 3);
        let json_disk = fs::read_to_string(&json_exported.saved_path).expect("read exported json");
        assert_eq!(json_disk.len() as u64, json_exported.stats.bytes_written);
        let disk_parsed: Value = serde_json::from_str(&json_disk).expect("valid disk json");
        assert_eq!(disk_parsed["metadata"]["left"]["label"], "/snapshots/app-v1.hashed");
        assert_eq!(disk_parsed["metadata"]["right"]["label"], "/snapshots/app-v2.hashed");
        assert_eq!(disk_parsed["summary"]["files"]["total_changes"], 3);
        assert_eq!(disk_parsed["entries"].as_array().map(Vec::len), Some(3));

        // 5. Validation errors
        let csv_ext_err = invoke_err_json(
            webview,
            origin,
            "export_diff_csv",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "destination_path": bad_csv_str
                }
            }),
        );
        assert_eq!(csv_ext_err["kind"], "InvalidFileExtension");

        let json_ext_err = invoke_err_json(
            webview,
            origin,
            "export_diff_json",
            json!({
                "request": {
                    "diff_id": diff_id,
                    "destination_path": bad_json_str
                }
            }),
        );
        assert_eq!(json_ext_err["kind"], "InvalidFileExtension");

        let missing_err = invoke_err_json(
            webview,
            origin,
            "export_diff_json",
            json!({
                "request": {
                    "diff_id": 999_999,
                    "destination_path": json_exported.saved_path
                }
            }),
        );
        assert_eq!(missing_err["kind"], "DiffNotFound");

        assert_eq!(app.state::<AppState>().list_diffs().len(), 1);
    });
}
