use crate::core::{
    hash_manager::HashAlgorithm,
    hidden_filter::HiddenFileFilter,
    ignore_list::IgnoreList,
    io::{bulk_hash_error::BulkHashError, directory_node::DirectoryNode},
    scan_control::{ScanControl, ScanControlState, ScanProgressPhase, ScanProgressSnapshot},
    scan_manager::ScanManager,
};
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Internal CLI flag passed to the elevated read-only scan worker spawned via `pkexec`.
pub const ELEVATED_SCAN_WORKER_ARG: &str = "--internal-elevated-scan-worker";

const DEFAULT_PROGRESS_INTERVAL_MS: u64 = 100;
const CONTROL_POLL_INTERVAL: Duration = Duration::from_millis(30);
const MAX_STDERR_CAPTURE_BYTES: usize = 4096;

/// Strictly read-only scan request sent over `stdin` to the elevated scan worker.
///
/// Intentionally omits all destination/save/encryption fields: the elevated worker never writes
/// any file to disk and only streams hash results back to the unprivileged GUI process over
/// `stdout`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ElevatedScanWorkerRequest {
    pub path: String,
    pub algorithm: HashAlgorithm,
    #[serde(default)]
    pub thread_count: Option<usize>,
    #[serde(default)]
    pub ignore_list: IgnoreList,
    #[serde(default)]
    pub hidden_filter: HiddenFileFilter,
    #[serde(default = "default_progress_interval_ms")]
    pub progress_interval_ms: u64,
}

const fn default_progress_interval_ms() -> u64 {
    DEFAULT_PROGRESS_INTERVAL_MS
}

/// Completed read-only scan output returned from the elevated worker to the parent process.
#[derive(Debug)]
pub struct ElevatedScanOutput {
    pub tree: DirectoryNode,
    pub total_size: u64,
    pub ignored_count: usize,
    pub hidden_skipped_count: usize,
    pub paused_time: Duration,
    pub files_counted: usize,
    pub hash_time: Duration,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WorkerMessage {
    Progress {
        snapshot: ScanProgressSnapshot,
    },
    Completed {
        tree: DirectoryNode,
        total_size: u64,
        ignored_count: usize,
        hidden_skipped_count: usize,
        paused_ms: u64,
        files_counted: usize,
        hash_time_ms: u64,
    },
    Cancelled,
    Error {
        kind: String,
        message: String,
    },
}

/// Returns `true` when the current process was launched as the internal elevated scan worker.
#[must_use]
pub fn is_elevated_worker_invocation() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg.as_os_str() == OsStr::new(ELEVATED_SCAN_WORKER_ARG))
}

/// Locates the `pkexec` binary on Linux, returning `None` on non-Linux hosts or if unavailable.
#[must_use]
pub fn find_pkexec_path() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let standard = PathBuf::from("/usr/bin/pkexec");
        if standard.is_file() {
            return Some(standard);
        }
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let candidate = dir.join("pkexec");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }

    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Returns `true` if elevated read-only scanning via `pkexec` is supported on this host.
#[must_use]
pub fn is_elevated_scan_supported() -> bool {
    find_pkexec_path().is_some()
}

fn write_worker_message(
    out: &Mutex<BufWriter<io::Stdout>>,
    msg: &WorkerMessage,
) -> io::Result<()> {
    let mut guard = out.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    serde_json::to_writer(&mut *guard, msg)
        .map_err(|err| io::Error::new(io::ErrorKind::Other, err))?;
    guard.write_all(b"\n")?;
    guard.flush()
}

/// Entry point for the strictly read-only elevated scan worker (`--internal-elevated-scan-worker`).
///
/// Reads a single [`ElevatedScanWorkerRequest`] JSON line from `stdin`, executes [`ScanManager`]
/// strictly read-only, streams live progress snapshots and the final [`DirectoryNode`] tree as
/// JSON lines on `stdout`, and listens for `pause` / `resume` / `cancel` lines on `stdin`.
#[must_use]
pub fn run_worker_main() -> ExitCode {
    let stdout = Arc::new(Mutex::new(BufWriter::new(io::stdout())));
    let mut stdin_reader = BufReader::new(io::stdin());

    let mut request_line = String::new();
    match stdin_reader.read_line(&mut request_line) {
        Ok(0) => {
            let _ = write_worker_message(
                &stdout,
                &WorkerMessage::Error {
                    kind: String::from("InvalidArgument"),
                    message: String::from("elevated scan worker received empty stdin"),
                },
            );
            return ExitCode::FAILURE;
        }
        Ok(_) => {}
        Err(err) => {
            let _ = write_worker_message(
                &stdout,
                &WorkerMessage::Error {
                    kind: String::from("Io"),
                    message: format!("failed to read worker request: {err}"),
                },
            );
            return ExitCode::FAILURE;
        }
    }

    let request: ElevatedScanWorkerRequest = match serde_json::from_str(request_line.trim()) {
        Ok(req) => req,
        Err(err) => {
            let _ = write_worker_message(
                &stdout,
                &WorkerMessage::Error {
                    kind: String::from("InvalidArgument"),
                    message: format!("invalid elevated scan worker request: {err}"),
                },
            );
            return ExitCode::FAILURE;
        }
    };

    let control = ScanControl::new();
    let stop_flag = Arc::new(AtomicBool::new(false));

    // Forward pause/resume/cancel commands from parent stdin; cancel automatically on EOF so
    // an elevated worker never remains orphaned if the GUI exits unexpectedly.
    let control_for_stdin = control.clone();
    let stop_for_stdin = Arc::clone(&stop_flag);
    std::thread::spawn(move || {
        let mut line = String::new();
        loop {
            line.clear();
            match stdin_reader.read_line(&mut line) {
                Ok(0) | Err(_) => {
                    if !stop_for_stdin.load(Ordering::Acquire) {
                        control_for_stdin.cancel();
                    }
                    break;
                }
                Ok(_) => match line.trim() {
                    "pause" => control_for_stdin.pause(),
                    "resume" => control_for_stdin.resume(),
                    "cancel" => {
                        control_for_stdin.cancel();
                        break;
                    }
                    _ => {}
                },
            }
        }
    });

    // Periodically stream `ScanProgressSnapshot` updates back to the parent process.
    let progress_interval = Duration::from_millis(request.progress_interval_ms.clamp(25, 1000));
    let control_for_progress = control.clone();
    let stop_for_progress = Arc::clone(&stop_flag);
    let stdout_for_progress = Arc::clone(&stdout);
    let progress_thread = std::thread::spawn(move || {
        let mut last_gen = control_for_progress.progress_generation();
        while !stop_for_progress.load(Ordering::Acquire) {
            last_gen = control_for_progress.wait_for_progress_signal(
                last_gen,
                &stop_for_progress,
                Some(progress_interval),
            );
            if stop_for_progress.load(Ordering::Acquire) {
                break;
            }
            let snapshot = control_for_progress.progress_snapshot();
            if write_worker_message(&stdout_for_progress, &WorkerMessage::Progress { snapshot })
                .is_err()
            {
                control_for_progress.cancel();
                break;
            }
        }
    });

    let mut scanner = ScanManager::new(request.algorithm)
        .with_control(control.clone())
        .with_hidden_filter(request.hidden_filter);
    if !request.ignore_list.is_empty() {
        scanner = scanner.with_ignore_list(request.ignore_list);
    }
    if let Some(threads) = request.thread_count.filter(|&n| n > 0) {
        scanner.set_thread_count(Some(threads));
    }

    let scan_result = scanner.start_hash(request.path);

    let outcome: Result<WorkerMessage, BulkHashError> = match scan_result {
        Ok(()) => match control.checkpoint() {
            Ok(()) => {
                control.set_phase(ScanProgressPhase::Finalizing);
                let tree = DirectoryNode::build_tree(scanner.get_path(), scanner.get_list());
                let total_size = scanner.get_total_size();
                let ignored_count = scanner.get_ignored_count();
                let hidden_skipped_count = scanner.get_hidden_skipped_count();
                let paused_ms = u64::try_from(scanner.get_paused_time().as_millis())
                    .unwrap_or(u64::MAX);
                let files_counted = scanner.get_hash_manager().get_files_counted();
                let hash_time_ms =
                    u64::try_from(scanner.get_hash_time().as_millis()).unwrap_or(u64::MAX);
                drop(scanner);

                Ok(WorkerMessage::Completed {
                    tree,
                    total_size,
                    ignored_count,
                    hidden_skipped_count,
                    paused_ms,
                    files_counted,
                    hash_time_ms,
                })
            }
            Err(err) => Err(err),
        },
        Err(err) => Err(err),
    };

    stop_flag.store(true, Ordering::Release);
    control.notify_progress();
    let _ = progress_thread.join();

    match outcome {
        Ok(completed) => {
            if write_worker_message(&stdout, &completed).is_err() {
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(BulkHashError::ScanCancelled) => {
            let _ = write_worker_message(&stdout, &WorkerMessage::Cancelled);
            ExitCode::SUCCESS
        }
        Err(err) => {
            let _ = write_worker_message(
                &stdout,
                &WorkerMessage::Error {
                    kind: err.kind().to_owned(),
                    message: err.to_string(),
                },
            );
            ExitCode::FAILURE
        }
    }
}

fn reconstruct_worker_error(kind: &str, message: String) -> BulkHashError {
    match kind {
        "ScanCancelled" => BulkHashError::ScanCancelled,
        "PermissionDenied" => BulkHashError::PermissionDenied(message),
        "PathNotFound" => BulkHashError::PathNotFound(message),
        "FileNotFound" => BulkHashError::FileNotFound(message),
        "NotADirectory" => BulkHashError::NotADirectory(message),
        "NotAFile" => BulkHashError::NotAFile(message),
        "InvalidArgument" => BulkHashError::InvalidArgument(message),
        _ => BulkHashError::Io {
            path: None,
            source: io::Error::new(io::ErrorKind::Other, message),
        },
    }
}

/// Spawns the read-only elevated scan worker via `pkexec` on Linux, bridges live progress and
/// pause/resume/cancel commands with `parent_control`, and returns the completed scan output.
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] on unsupported platforms, [`BulkHashError::ScanCancelled`]
/// if the user cancels the Polkit dialog or the scan, [`BulkHashError::PermissionDenied`] if Polkit
/// rejects authorization, or I/O / scan errors reported by the worker.
#[cfg(target_os = "linux")]
pub fn run_elevated_directory_scan(
    request: &ElevatedScanWorkerRequest,
    parent_control: &ScanControl,
) -> Result<ElevatedScanOutput, BulkHashError> {
    use std::process::{Command, Stdio};

    parent_control.checkpoint()?;

    let pkexec_path = find_pkexec_path().ok_or_else(|| {
        BulkHashError::InvalidArgument(String::from(
            "pkexec is not available on this system; cannot start elevated read-only scan",
        ))
    })?;

    let current_exe = std::env::current_exe().map_err(|source| BulkHashError::Io {
        path: None,
        source,
    })?;

    let mut child = Command::new(&pkexec_path)
        .arg(&current_exe)
        .arg(ELEVATED_SCAN_WORKER_ARG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| BulkHashError::Io {
            path: Some(pkexec_path.to_string_lossy().into_owned()),
            source,
        })?;

    let mut child_stdin = child.stdin.take().ok_or_else(|| {
        BulkHashError::InvalidArgument(String::from("failed to open stdin pipe to elevated worker"))
    })?;
    let child_stdout = child.stdout.take().ok_or_else(|| {
        BulkHashError::InvalidArgument(String::from(
            "failed to open stdout pipe from elevated worker",
        ))
    })?;
    let mut child_stderr = child.stderr.take();

    // Send the strictly read-only scan request as the first JSON line.
    let mut req_payload = serde_json::to_string(request).map_err(BulkHashError::JsonError)?;
    req_payload.push('\n');
    child_stdin
        .write_all(req_payload.as_bytes())
        .and_then(|()| child_stdin.flush())
        .map_err(|source| BulkHashError::Io { path: None, source })?;

    // Drain stderr in a background thread so pkexec/worker diagnostics never deadlock the pipe.
    let stderr_handle = std::thread::spawn(move || -> String {
        let mut buf = Vec::new();
        if let Some(ref mut stderr) = child_stderr {
            let mut limited = stderr.take(MAX_STDERR_CAPTURE_BYTES as u64);
            let _ = limited.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).trim().to_owned()
    });

    // Forward parent pause/resume/cancel state changes into the worker's stdin.
    let bridge_stop = Arc::new(AtomicBool::new(false));
    let bridge_stop_clone = Arc::clone(&bridge_stop);
    let control_clone = parent_control.clone();
    let bridge_handle = std::thread::spawn(move || {
        let mut last_state = ScanControlState::Running;
        while !bridge_stop_clone.load(Ordering::Acquire) {
            let current_state = control_clone.state();
            if current_state != last_state {
                let cmd = match current_state {
                    ScanControlState::Paused => b"pause\n".as_slice(),
                    ScanControlState::Running => b"resume\n".as_slice(),
                    ScanControlState::Cancelled => b"cancel\n".as_slice(),
                };
                if child_stdin.write_all(cmd).is_err() || child_stdin.flush().is_err() {
                    break;
                }
                last_state = current_state;
                if current_state == ScanControlState::Cancelled {
                    break;
                }
            }
            std::thread::sleep(CONTROL_POLL_INTERVAL);
        }
    });

    let mut reader = BufReader::new(child_stdout);
    let mut line = String::new();
    let mut result: Option<Result<ElevatedScanOutput, BulkHashError>> = None;

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let msg: WorkerMessage = match serde_json::from_str(trimmed) {
                    Ok(parsed) => parsed,
                    Err(err) => {
                        result = Some(Err(BulkHashError::JsonError(err)));
                        break;
                    }
                };
                match msg {
                    WorkerMessage::Progress { snapshot } => {
                        parent_control.apply_progress_snapshot(&snapshot);
                    }
                    WorkerMessage::Completed {
                        tree,
                        total_size,
                        ignored_count,
                        hidden_skipped_count,
                        paused_ms,
                        files_counted,
                        hash_time_ms,
                    } => {
                        result = Some(Ok(ElevatedScanOutput {
                            tree,
                            total_size,
                            ignored_count,
                            hidden_skipped_count,
                            paused_time: Duration::from_millis(paused_ms),
                            files_counted,
                            hash_time: Duration::from_millis(hash_time_ms),
                        }));
                        break;
                    }
                    WorkerMessage::Cancelled => {
                        result = Some(Err(BulkHashError::ScanCancelled));
                        break;
                    }
                    WorkerMessage::Error { kind, message } => {
                        result = Some(Err(reconstruct_worker_error(&kind, message)));
                        break;
                    }
                }
            }
            Err(source) => {
                result = Some(Err(BulkHashError::Io { path: None, source }));
                break;
            }
        }
    }

    bridge_stop.store(true, Ordering::Release);
    let _ = bridge_handle.join();

    if parent_control.is_cancelled() && result.is_none() {
        let _ = child.kill();
    }

    let status = child.wait().ok();
    let stderr_text = stderr_handle.join().unwrap_or_default();

    if let Some(outcome) = result {
        return outcome;
    }

    if parent_control.is_cancelled() {
        return Err(BulkHashError::ScanCancelled);
    }

    match status.and_then(|exit| exit.code()) {
        // Polkit returns 126 when the user dismisses the authentication dialog.
        Some(126) => Err(BulkHashError::ScanCancelled),
        // Polkit returns 127 when authentication fails or authorization is denied.
        Some(127) => Err(BulkHashError::PermissionDenied(if stderr_text.is_empty() {
            String::from("Polkit authorization was denied or failed")
        } else {
            stderr_text
        })),
        code => Err(BulkHashError::Io {
            path: None,
            source: io::Error::new(
                io::ErrorKind::Other,
                if stderr_text.is_empty() {
                    format!("elevated scan worker exited unexpectedly (status: {code:?})")
                } else {
                    format!("elevated scan worker failed ({code:?}): {stderr_text}")
                },
            ),
        }),
    }
}

/// Non-Linux stub returning [`BulkHashError::InvalidArgument`].
#[cfg(not(target_os = "linux"))]
pub fn run_elevated_directory_scan(
    _request: &ElevatedScanWorkerRequest,
    _parent_control: &ScanControl,
) -> Result<ElevatedScanOutput, BulkHashError> {
    Err(BulkHashError::InvalidArgument(String::from(
        "elevated read-only scanning via pkexec is only supported on Linux",
    )))
}
