pub mod app;
pub mod core;

pub use app::{
    AppSetupOptions, AppState, build_app, build_app_with_options, build_app_with_state,
    configure_builder, configure_builder_with_options, configure_builder_with_state,
    prepare_runtime_environment, run_app,
};

/// Desktop and mobile Tauri application entry point.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() -> std::process::ExitCode {
    if app::elevated_scan::is_elevated_worker_invocation() {
        return app::elevated_scan::run_worker_main();
    }

    prepare_runtime_environment();

    if let Err(err) = run_app() {
        eprintln!("BulkHash failed to start: {err}");
        let log_path = std::env::temp_dir().join("bulkhash-startup-error.log");
        let _ = std::fs::write(&log_path, format!("BulkHash failed to start: {err}\n"));
        return std::process::ExitCode::FAILURE;
    }

    std::process::ExitCode::SUCCESS
}
