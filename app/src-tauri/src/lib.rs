pub mod app;
pub mod core;

pub use app::{
    AppSetupOptions, AppState, build_app, build_app_with_options, build_app_with_state,
    configure_builder, configure_builder_with_options, configure_builder_with_state,
    prepare_runtime_environment, run_app,
};

fn write_startup_error_log(message: &str) {
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let log_path = std::env::temp_dir().join(format!("bulkhash-startup-error-{pid}-{nanos}.log"));

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    if let Ok(mut file) = options.open(&log_path) {
        let _ = file.write_all(message.as_bytes());
    }
}

/// Desktop and mobile Tauri application entry point.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() -> std::process::ExitCode {
    if app::elevated_scan::is_elevated_worker_invocation() {
        return app::elevated_scan::run_worker_main();
    }

    prepare_runtime_environment();

    if let Err(err) = run_app() {
        let message = format!("BulkHash failed to start: {err}\n");
        eprint!("{message}");
        write_startup_error_log(&message);
        return std::process::ExitCode::FAILURE;
    }

    std::process::ExitCode::SUCCESS
}
