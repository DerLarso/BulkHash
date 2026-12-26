use crate::app::settings::MAX_DEFAULT_THREAD_COUNT;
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

/// Internal CLI flag passed to the elevated read-only scan worker spawned via `pkexec` (Linux)
/// or `ShellExecuteExW("runas")` (Windows).
pub const ELEVATED_SCAN_WORKER_ARG: &str = "--internal-elevated-scan-worker";

const DEFAULT_PROGRESS_INTERVAL_MS: u64 = 100;
const CONTROL_POLL_INTERVAL: Duration = Duration::from_millis(30);
#[cfg(any(target_os = "linux", target_os = "windows", test))]
const CANCEL_GRACE_PERIOD: Duration = Duration::from_millis(500);
#[cfg(target_os = "linux")]
const MAX_STDERR_CAPTURE_BYTES: usize = 4096;
const MAX_WORKER_REQUEST_LINE_BYTES: usize = 8 * 1024 * 1024;
const MAX_CONTROL_LINE_BYTES: usize = 256;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
const MAX_WORKER_RESPONSE_LINE_BYTES: usize = 512 * 1024 * 1024;

#[cfg(any(target_os = "windows", test))]
const WINDOWS_PIPE_PREFIX: &str = r"\\.\pipe\BulkHash-elevated-";

/// Strictly read-only scan request sent to the elevated scan worker.
///
/// Intentionally omits all destination/save/encryption fields: the elevated worker never writes
/// any file to disk and only streams hash results back to the unprivileged GUI process.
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

/// Locates the `pkexec` binary in trusted absolute Linux system directories, returning `None` on
/// non-Linux hosts or if unavailable. Does not consult `PATH`.
#[must_use]
pub fn find_pkexec_path() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        for candidate in ["/usr/bin/pkexec", "/bin/pkexec", "/usr/local/bin/pkexec"] {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
        None
    }

    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Returns `true` if elevated read-only scanning is supported on this host.
///
/// - **Linux:** supported when `pkexec` is present in a trusted system directory.
/// - **Windows:** supported via UAC (`ShellExecuteExW` `"runas"`), restricted Named Pipes, and
///   `SeBackupPrivilege`.
/// - **macOS & other platforms:** not supported (`false`).
#[must_use]
pub fn is_elevated_scan_supported() -> bool {
    #[cfg(target_os = "linux")]
    {
        find_pkexec_path().is_some()
    }

    #[cfg(target_os = "windows")]
    {
        true
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        false
    }
}

#[cfg(any(target_os = "windows", test))]
fn generate_windows_pipe_id() -> Result<String, BulkHashError> {
    let mut random_bytes = [0u8; 16];
    getrandom::fill(&mut random_bytes).map_err(|err| BulkHashError::Io {
        path: None,
        source: io::Error::other(format!("failed to generate elevated IPC pipe token: {err}")),
    })?;
    Ok(format!("{}-{}", std::process::id(), hex::encode(random_bytes)))
}

#[cfg(any(target_os = "windows", test))]
fn is_valid_windows_pipe_id(pipe_id: &str) -> bool {
    let Some((pid_part, hex_part)) = pipe_id.split_once('-') else {
        return false;
    };
    !pid_part.is_empty()
        && pid_part.len() <= 10
        && pid_part.bytes().all(|b| b.is_ascii_digit())
        && hex_part.len() == 32
        && hex_part
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

#[cfg(any(target_os = "windows", test))]
fn windows_pipe_paths(pipe_id: &str) -> (String, String) {
    (
        format!("{WINDOWS_PIPE_PREFIX}{pipe_id}-req"),
        format!("{WINDOWS_PIPE_PREFIX}{pipe_id}-resp"),
    )
}

fn read_line_limited<R: BufRead>(
    reader: &mut R,
    buf: &mut String,
    max_bytes: usize,
) -> io::Result<usize> {
    buf.clear();
    let limit = u64::try_from(max_bytes)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let bytes_read = reader.by_ref().take(limit).read_line(buf)?;
    if bytes_read > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("elevated IPC line exceeded maximum length of {max_bytes} bytes"),
        ));
    }
    Ok(bytes_read)
}

fn write_worker_message<W: Write>(
    out: &Mutex<BufWriter<W>>,
    msg: &WorkerMessage,
) -> io::Result<()> {
    let mut guard = out.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    serde_json::to_writer(&mut *guard, msg).map_err(io::Error::other)?;
    guard.write_all(b"\n")?;
    guard.flush()
}

/// Writes a `Completed` header line followed immediately by the iteratively serialized
/// [`DirectoryNode`] JSON line under the same writer lock so trees deeper than
/// `MAX_SERDE_RECURSION_DEPTH` (up to `MAX_DIRECTORY_TREE_DEPTH`) are transmitted without stack
/// recursion or line interleaving.
fn write_worker_completed_with_tree<W: Write>(
    out: &Mutex<BufWriter<W>>,
    completed: &WorkerMessage,
    tree: &DirectoryNode,
) -> io::Result<()> {
    let mut guard = out.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    serde_json::to_writer(&mut *guard, completed).map_err(io::Error::other)?;
    guard.write_all(b"\n")?;
    tree.write_json_to(&mut *guard).map_err(io::Error::other)?;
    guard.write_all(b"\n")?;
    guard.flush()
}

/// Transport-agnostic implementation of the strictly read-only elevated scan worker.
///
/// Reads a single [`ElevatedScanWorkerRequest`] JSON line from `input`, executes [`ScanManager`]
/// strictly read-only, streams live progress snapshots and the final [`DirectoryNode`] tree as
/// JSON lines to `output`, and listens for `pause` / `resume` / `cancel` lines on `input`.
fn run_worker_on_streams<R, W>(input: R, output: W, use_backup_semantics: bool) -> ExitCode
where
    R: Read + Send + 'static,
    W: Write + Send + 'static,
{
    let out = Arc::new(Mutex::new(BufWriter::new(output)));
    let mut input_reader = BufReader::new(input);

    let mut request_line = String::new();
    match read_line_limited(&mut input_reader, &mut request_line, MAX_WORKER_REQUEST_LINE_BYTES) {
        Ok(0) => {
            let _ = write_worker_message(
                &out,
                &WorkerMessage::Error {
                    kind: String::from("InvalidArgument"),
                    message: String::from("elevated scan worker received empty request stream"),
                },
            );
            return ExitCode::FAILURE;
        }
        Ok(_) => {}
        Err(err) => {
            let _ = write_worker_message(
                &out,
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
                &out,
                &WorkerMessage::Error {
                    kind: String::from("InvalidArgument"),
                    message: format!("invalid elevated scan worker request: {err}"),
                },
            );
            return ExitCode::FAILURE;
        }
    };

    if request.path.is_empty() || request.path.contains('\0') {
        let _ = write_worker_message(
            &out,
            &WorkerMessage::Error {
                kind: String::from("InvalidArgument"),
                message: String::from("elevated scan worker received an invalid target path"),
            },
        );
        return ExitCode::FAILURE;
    }

    let control = ScanControl::new();
    let stop_flag = Arc::new(AtomicBool::new(false));

    // Forward pause/resume/cancel commands from parent; cancel automatically on EOF so an
    // elevated worker never remains orphaned if the GUI exits unexpectedly.
    let control_for_input = control.clone();
    let stop_for_input = Arc::clone(&stop_flag);
    std::thread::spawn(move || {
        let mut line = String::new();
        loop {
            match read_line_limited(&mut input_reader, &mut line, MAX_CONTROL_LINE_BYTES) {
                Ok(0) | Err(_) => {
                    if !stop_for_input.load(Ordering::Acquire) {
                        control_for_input.cancel();
                    }
                    break;
                }
                Ok(_) => match line.trim() {
                    "pause" => control_for_input.pause(),
                    "resume" => control_for_input.resume(),
                    "cancel" => {
                        control_for_input.cancel();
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
    let out_for_progress = Arc::clone(&out);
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
            if write_worker_message(&out_for_progress, &WorkerMessage::Progress { snapshot })
                .is_err()
            {
                control_for_progress.cancel();
                break;
            }
        }
    });

    let mut scanner = ScanManager::new(request.algorithm)
        .with_control(control.clone())
        .with_hidden_filter(request.hidden_filter)
        .with_backup_semantics(use_backup_semantics);
    if !request.ignore_list.is_empty() {
        scanner = scanner.with_ignore_list(request.ignore_list);
    }
    if let Some(threads) = request.thread_count.filter(|&n| n > 0) {
        scanner.set_thread_count(Some(threads.min(MAX_DEFAULT_THREAD_COUNT)));
    }

    let scan_result = scanner.start_hash(request.path);

    let outcome: Result<(WorkerMessage, DirectoryNode), BulkHashError> = match scan_result {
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

                Ok((
                    WorkerMessage::Completed {
                        total_size,
                        ignored_count,
                        hidden_skipped_count,
                        paused_ms,
                        files_counted,
                        hash_time_ms,
                    },
                    tree,
                ))
            }
            Err(err) => Err(err),
        },
        Err(err) => Err(err),
    };

    stop_flag.store(true, Ordering::Release);
    control.notify_progress();
    let _ = progress_thread.join();

    match outcome {
        Ok((completed, tree)) => {
            if write_worker_completed_with_tree(&out, &completed, &tree).is_err() {
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(BulkHashError::ScanCancelled) => {
            let _ = write_worker_message(&out, &WorkerMessage::Cancelled);
            ExitCode::SUCCESS
        }
        Err(err) => {
            let _ = write_worker_message(
                &out,
                &WorkerMessage::Error {
                    kind: err.kind().to_owned(),
                    message: err.to_string(),
                },
            );
            ExitCode::FAILURE
        }
    }
}

/// Entry point for the strictly read-only elevated scan worker (`--internal-elevated-scan-worker`).
#[must_use]
pub fn run_worker_main() -> ExitCode {
    #[cfg(target_os = "linux")]
    {
        run_worker_on_streams(io::stdin(), io::stdout(), false)
    }

    #[cfg(target_os = "windows")]
    {
        windows_impl::run_windows_worker_main()
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        ExitCode::FAILURE
    }
}

#[cfg(any(target_os = "linux", target_os = "windows", test))]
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
            source: io::Error::other(message),
        },
    }
}

#[cfg(any(target_os = "linux", target_os = "windows", test))]
enum ParentIpcOutcome {
    Completed(Result<ElevatedScanOutput, BulkHashError>),
    EofWithoutOutcome,
    CancelledTimedOut {
        bridge_handle: std::thread::JoinHandle<()>,
        reader_handle: std::thread::JoinHandle<()>,
    },
}

/// Drives the bidirectional JSON-lines IPC protocol between the unprivileged GUI process and an
/// already-connected elevated worker stream pair.
#[cfg(any(target_os = "linux", target_os = "windows", test))]
fn drive_parent_ipc<R, W>(
    request: &ElevatedScanWorkerRequest,
    parent_control: &ScanControl,
    worker_reader: R,
    mut worker_writer: W,
) -> Result<ParentIpcOutcome, BulkHashError>
where
    R: Read + Send + 'static,
    W: Write + Send + 'static,
{
    let mut req_payload = serde_json::to_string(request).map_err(BulkHashError::JsonError)?;
    req_payload.push('\n');

    // Write the initial request and forward parent pause/resume/cancel state changes from a
    // dedicated thread so large requests (> pipe buffer) cannot deadlock before responses are read.
    let bridge_stop = Arc::new(AtomicBool::new(false));
    let bridge_stop_clone = Arc::clone(&bridge_stop);
    let control_clone = parent_control.clone();
    let bridge_handle = std::thread::spawn(move || {
        if control_clone.is_cancelled() || bridge_stop_clone.load(Ordering::Acquire) {
            drop(worker_writer);
            return;
        }
        if worker_writer
            .write_all(req_payload.as_bytes())
            .and_then(|()| worker_writer.flush())
            .is_err()
        {
            drop(worker_writer);
            return;
        }

        let mut last_state = ScanControlState::Running;
        let mut last_gen = control_clone.progress_generation();
        while !bridge_stop_clone.load(Ordering::Acquire) {
            let current_state = control_clone.state();
            if current_state != last_state {
                let cmd = match current_state {
                    ScanControlState::Paused => b"pause\n".as_slice(),
                    ScanControlState::Running => b"resume\n".as_slice(),
                    ScanControlState::Cancelled => b"cancel\n".as_slice(),
                };
                if worker_writer.write_all(cmd).is_err() || worker_writer.flush().is_err() {
                    break;
                }
                last_state = current_state;
                if current_state == ScanControlState::Cancelled {
                    break;
                }
            }
            last_gen = control_clone.wait_for_progress_signal(
                last_gen,
                &bridge_stop_clone,
                Some(CONTROL_POLL_INTERVAL),
            );
        }
        // Explicitly close the request stream (EOF) so the worker cancels promptly on shutdown.
        drop(worker_writer);
    });

    // Read worker messages on a dedicated thread with bounded line lengths so cancellation never
    // blocks indefinitely on an unresponsive elevated process.
    let reader_done = Arc::new(AtomicBool::new(false));
    let reader_done_clone = Arc::clone(&reader_done);
    let reader_stop = Arc::new(AtomicBool::new(false));
    let reader_stop_clone = Arc::clone(&reader_stop);
    let control_for_reader = parent_control.clone();
    let (result_tx, result_rx) =
        std::sync::mpsc::sync_channel::<Option<Result<ElevatedScanOutput, BulkHashError>>>(1);
    let reader_handle = std::thread::spawn(move || {
        let mut reader = BufReader::new(worker_reader);
        let mut line = String::new();
        let mut outcome: Option<Result<ElevatedScanOutput, BulkHashError>> = None;

        loop {
            if reader_stop_clone.load(Ordering::Acquire) {
                break;
            }
            match read_line_limited(&mut reader, &mut line, MAX_WORKER_RESPONSE_LINE_BYTES) {
                Ok(0) => break,
                Ok(_) => {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let msg: WorkerMessage = match serde_json::from_str(trimmed) {
                        Ok(parsed) => parsed,
                        Err(err) => {
                            outcome = Some(Err(BulkHashError::JsonError(err)));
                            break;
                        }
                    };
                    match msg {
                        WorkerMessage::Progress { snapshot } => {
                            control_for_reader.apply_progress_snapshot(&snapshot);
                        }
                        WorkerMessage::Completed {
                            total_size,
                            ignored_count,
                            hidden_skipped_count,
                            paused_ms,
                            files_counted,
                            hash_time_ms,
                        } => {
                            let mut tree_line = String::new();
                            match read_line_limited(
                                &mut reader,
                                &mut tree_line,
                                MAX_WORKER_RESPONSE_LINE_BYTES,
                            ) {
                                Ok(0) => {
                                    outcome = Some(Err(BulkHashError::Io {
                                        path: None,
                                        source: io::Error::new(
                                            io::ErrorKind::UnexpectedEof,
                                            "elevated scan worker closed stream before sending tree payload",
                                        ),
                                    }));
                                }
                                Ok(_) => match DirectoryNode::from_json_slice(
                                    tree_line.trim().as_bytes(),
                                ) {
                                    Ok(tree) => {
                                        outcome = Some(Ok(ElevatedScanOutput {
                                            tree,
                                            total_size,
                                            ignored_count,
                                            hidden_skipped_count,
                                            paused_time: Duration::from_millis(paused_ms),
                                            files_counted,
                                            hash_time: Duration::from_millis(hash_time_ms),
                                        }));
                                    }
                                    Err(err) => {
                                        outcome = Some(Err(BulkHashError::JsonError(err)));
                                    }
                                },
                                Err(err) => {
                                    outcome = Some(Err(BulkHashError::Io {
                                        path: None,
                                        source: err,
                                    }));
                                }
                            }
                            break;
                        }
                        WorkerMessage::Cancelled => {
                            outcome = Some(Err(BulkHashError::ScanCancelled));
                            break;
                        }
                        WorkerMessage::Error { kind, message } => {
                            outcome = Some(Err(reconstruct_worker_error(&kind, message)));
                            break;
                        }
                    }
                }
                Err(source) => {
                    outcome = Some(Err(BulkHashError::Io { path: None, source }));
                    break;
                }
            }
        }

        let _ = result_tx.send(outcome);
        reader_done_clone.store(true, Ordering::Release);
        control_for_reader.notify_progress();
    });

    let mut wait_gen = parent_control.progress_generation();
    while !reader_done.load(Ordering::Acquire) && !parent_control.is_cancelled() {
        wait_gen = parent_control.wait_for_progress_signal(
            wait_gen,
            &reader_done,
            Some(CONTROL_POLL_INTERVAL),
        );
    }

    if !reader_done.load(Ordering::Acquire) && parent_control.is_cancelled() {
        // Wake the bridge so it sends `cancel\n` and closes the request stream, then give the
        // worker a short grace period to exit cleanly.
        parent_control.notify_progress();
        if let Ok(outcome) = result_rx.recv_timeout(CANCEL_GRACE_PERIOD) {
            bridge_stop.store(true, Ordering::Release);
            parent_control.notify_progress();
            let _ = bridge_handle.join();
            let _ = reader_handle.join();
            return Ok(ParentIpcOutcome::Completed(
                outcome.unwrap_or(Err(BulkHashError::ScanCancelled)),
            ));
        }

        bridge_stop.store(true, Ordering::Release);
        reader_stop.store(true, Ordering::Release);
        parent_control.notify_progress();
        return Ok(ParentIpcOutcome::CancelledTimedOut {
            bridge_handle,
            reader_handle,
        });
    }

    bridge_stop.store(true, Ordering::Release);
    parent_control.notify_progress();
    let _ = bridge_handle.join();
    let result = result_rx.try_recv().ok().flatten();
    let _ = reader_handle.join();

    Ok(match result {
        Some(outcome) => ParentIpcOutcome::Completed(outcome),
        None => ParentIpcOutcome::EofWithoutOutcome,
    })
}

/// Spawns the read-only elevated scan worker via `pkexec` on Linux, bridges live progress and
/// pause/resume/cancel commands with `parent_control`, and returns the completed scan output.
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] if `pkexec` is unavailable,
/// [`BulkHashError::ScanCancelled`] if the user cancels the Polkit dialog or the scan,
/// [`BulkHashError::PermissionDenied`] if Polkit rejects authorization, or I/O / scan errors
/// reported by the worker.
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

    let child_stdin = child.stdin.take().ok_or_else(|| {
        BulkHashError::InvalidArgument(String::from("failed to open stdin pipe to elevated worker"))
    })?;
    let child_stdout = child.stdout.take().ok_or_else(|| {
        BulkHashError::InvalidArgument(String::from(
            "failed to open stdout pipe from elevated worker",
        ))
    })?;
    let mut child_stderr = child.stderr.take();

    // Drain stderr in a background thread so pkexec/worker diagnostics never deadlock the pipe.
    let stderr_handle = std::thread::spawn(move || -> String {
        let mut buf = Vec::new();
        if let Some(ref mut stderr) = child_stderr {
            let mut limited = stderr.take(MAX_STDERR_CAPTURE_BYTES as u64);
            let _ = limited.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).trim().to_owned()
    });

    match drive_parent_ipc(request, parent_control, child_stdout, child_stdin)? {
        ParentIpcOutcome::Completed(outcome) => {
            if parent_control.is_cancelled() {
                let _ = child.kill();
            }
            let _ = child.wait();
            let _ = stderr_handle.join();
            outcome
        }
        ParentIpcOutcome::CancelledTimedOut {
            bridge_handle,
            reader_handle,
        } => {
            let _ = child.kill();
            // Detach final reaping so an unkillable setuid `pkexec` dialog never blocks
            // cancellation and still never leaves a zombie process once dismissed.
            std::thread::spawn(move || {
                let _ = child.wait();
                let _ = reader_handle.join();
                let _ = bridge_handle.join();
                let _ = stderr_handle.join();
            });
            Err(BulkHashError::ScanCancelled)
        }
        ParentIpcOutcome::EofWithoutOutcome => {
            if parent_control.is_cancelled() {
                let _ = child.kill();
            }
            let status = child.wait().ok();
            let stderr_text = stderr_handle.join().unwrap_or_default();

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
                    source: io::Error::other(if stderr_text.is_empty() {
                        format!("elevated scan worker exited unexpectedly (status: {code:?})")
                    } else {
                        format!("elevated scan worker failed ({code:?}): {stderr_text}")
                    }),
                }),
            }
        }
    }
}

/// Spawns the read-only elevated scan worker via UAC (`ShellExecuteExW` `"runas"`) on Windows,
/// connects over restricted local Named Pipes, enables `SeBackupPrivilege` inside the worker,
/// bridges live progress and pause/resume/cancel commands with `parent_control`, and returns the
/// completed scan output.
///
/// # Errors
///
/// Returns [`BulkHashError::ScanCancelled`] if the user cancels the UAC prompt or the scan,
/// [`BulkHashError::PermissionDenied`] if elevation is denied or an unexpected client connects to
/// the pipe, or I/O / scan errors reported by the worker.
#[cfg(target_os = "windows")]
pub fn run_elevated_directory_scan(
    request: &ElevatedScanWorkerRequest,
    parent_control: &ScanControl,
) -> Result<ElevatedScanOutput, BulkHashError> {
    windows_impl::run_windows_elevated_directory_scan(request, parent_control)
}

/// Unsupported-platform stub (including macOS) returning [`BulkHashError::InvalidArgument`].
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn run_elevated_directory_scan(
    _request: &ElevatedScanWorkerRequest,
    _parent_control: &ScanControl,
) -> Result<ElevatedScanOutput, BulkHashError> {
    Err(BulkHashError::InvalidArgument(String::from(
        "elevated read-only scanning is only supported on Linux (pkexec) and Windows (UAC)",
    )))
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use super::{
        CONTROL_POLL_INTERVAL, ELEVATED_SCAN_WORKER_ARG, ElevatedScanOutput,
        ElevatedScanWorkerRequest, ParentIpcOutcome, drive_parent_ipc, generate_windows_pipe_id,
        is_valid_windows_pipe_id, run_worker_on_streams, windows_pipe_paths,
    };
    use crate::core::io::bulk_hash_error::BulkHashError;
    use crate::core::scan_control::ScanControl;
    use std::ffi::{OsStr, c_void};
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::FromRawHandle;
    use std::process::ExitCode;
    use std::ptr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_CANCELLED, ERROR_IO_PENDING,
        ERROR_OPERATION_ABORTED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_SUCCESS,
        GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LUID, LocalFree,
        S_FALSE, S_OK, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, GetTokenInformation, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW,
        PSECURITY_DESCRIPTOR, SE_BACKUP_NAME, SE_PRIVILEGE_ENABLED, SECURITY_ATTRIBUTES,
        TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED,
        OPEN_EXISTING, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND, ReadFile,
        SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, WriteFile,
    };
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, GetCurrentProcess, GetExitCodeProcess, GetProcessId, INFINITE,
        OpenProcessToken, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::Shell::{
        SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
        ShellExecuteExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    const WORKER_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
    const WORKER_PIPE_OPEN_RETRIES: usize = 20;
    const WORKER_PIPE_OPEN_RETRY_DELAY: Duration = Duration::from_millis(25);
    const PIPE_REQ_BUFFER_BYTES: u32 = 64 * 1024;
    const PIPE_RESP_BUFFER_BYTES: u32 = 256 * 1024;
    const MAX_OVERLAPPED_CHUNK_BYTES: usize = 1024 * 1024;
    const WORKER_EXIT_WAIT_MS: u32 = 1000;

    fn encode_wide_null(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn last_win32_error_code() -> u32 {
        // SAFETY: Reading the thread-local Win32 error code immediately after a failed API call.
        unsafe { GetLastError() }
    }

    fn win32_io_error(code: u32) -> io::Error {
        io::Error::from_raw_os_error(code.cast_signed())
    }

    fn last_win32_io_error() -> io::Error {
        win32_io_error(last_win32_error_code())
    }

    struct OwnedWinHandle(HANDLE);

    // SAFETY: Win32 kernel handles (pipes, events, processes, tokens) are process-wide kernel
    // object references safe to send across threads and share for thread-safe APIs (`CancelIoEx`,
    // `WaitForSingleObject`).
    unsafe impl Send for OwnedWinHandle {}
    unsafe impl Sync for OwnedWinHandle {}

    impl OwnedWinHandle {
        fn new(raw: HANDLE) -> Option<Self> {
            if raw.is_null() || raw == INVALID_HANDLE_VALUE {
                None
            } else {
                Some(Self(raw))
            }
        }

        const fn raw(&self) -> HANDLE {
            self.0
        }
    }

    impl Drop for OwnedWinHandle {
        fn drop(&mut self) {
            // SAFETY: `self.0` is a valid non-null, non-INVALID_HANDLE_VALUE handle owned by `Self`.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    struct LocalAllocGuard(*mut c_void);

    impl Drop for LocalAllocGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` was allocated by a Win32 API using `LocalAlloc`.
                unsafe {
                    let _ = LocalFree(self.0);
                }
            }
        }
    }

    struct ComGuard {
        should_uninit: bool,
    }

    impl ComGuard {
        fn init_sta() -> Self {
            // SAFETY: Per-thread STA COM initialization recommended by Win32 docs before
            // `ShellExecuteExW`.
            let hr = unsafe {
                CoInitializeEx(
                    ptr::null(),
                    (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).cast_unsigned(),
                )
            };
            Self {
                should_uninit: hr == S_OK || hr == S_FALSE,
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                // SAFETY: Balances a successful `CoInitializeEx` on the same thread.
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    fn create_manual_reset_event() -> io::Result<OwnedWinHandle> {
        // SAFETY: Creating an unnamed manual-reset Win32 event initially nonsignaled.
        let raw = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        OwnedWinHandle::new(raw).ok_or_else(last_win32_io_error)
    }

    fn current_user_sid_string() -> io::Result<String> {
        let mut token_raw: HANDLE = ptr::null_mut();
        // SAFETY: Opening the current process token with `TOKEN_QUERY`.
        let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token_raw) };
        if ok == 0 {
            return Err(last_win32_io_error());
        }
        let token = OwnedWinHandle::new(token_raw).ok_or_else(last_win32_io_error)?;

        let mut required_len: u32 = 0;
        // SAFETY: Querying required byte length for `TokenUser`.
        let _ = unsafe {
            GetTokenInformation(
                token.raw(),
                TokenUser,
                ptr::null_mut(),
                0,
                &raw mut required_len,
            )
        };
        if required_len == 0 {
            return Err(last_win32_io_error());
        }

        let word_count = usize::try_from(required_len)
            .unwrap_or(0)
            .div_ceil(std::mem::size_of::<usize>())
            .max(1);
        let mut buf = vec![0usize; word_count];
        let buf_len_u32 =
            u32::try_from(buf.len() * std::mem::size_of::<usize>()).unwrap_or(u32::MAX);

        // SAFETY: `buf` is pointer-aligned and at least `required_len` bytes long.
        let ok = unsafe {
            GetTokenInformation(
                token.raw(),
                TokenUser,
                buf.as_mut_ptr().cast(),
                buf_len_u32,
                &raw mut required_len,
            )
        };
        if ok == 0 {
            return Err(last_win32_io_error());
        }

        // SAFETY: `GetTokenInformation(TokenUser)` initialized `TOKEN_USER` at `buf`'s start.
        let token_user = unsafe { &*buf.as_ptr().cast::<TOKEN_USER>() };
        let mut sid_str_ptr: *mut u16 = ptr::null_mut();
        // SAFETY: `token_user.User.Sid` points to the valid SID inside `buf`.
        let ok = unsafe { ConvertSidToStringSidW(token_user.User.Sid, &raw mut sid_str_ptr) };
        if ok == 0 || sid_str_ptr.is_null() {
            return Err(last_win32_io_error());
        }
        let _sid_guard = LocalAllocGuard(sid_str_ptr.cast());

        // SAFETY: `ConvertSidToStringSidW` allocates a NUL-terminated UTF-16 string.
        let mut len = 0usize;
        unsafe {
            while *sid_str_ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(sid_str_ptr, len);
            String::from_utf16(slice).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
        }
    }

    struct PipeSecurityDescriptor {
        _guard: LocalAllocGuard,
        sd: PSECURITY_DESCRIPTOR,
    }

    impl PipeSecurityDescriptor {
        /// Builds a protected DACL granting access exclusively to `LocalSystem` (`SY`), Built-in
        /// Administrators (`BA`, covering both split-token and over-the-shoulder UAC), and the
        /// current user SID.
        fn build_restricted() -> io::Result<Self> {
            let user_sid = current_user_sid_string()?;
            let sddl = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{user_sid})");
            let sddl_w = encode_wide_null(OsStr::new(&sddl));
            let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
            // SAFETY: `sddl_w` is a valid NUL-terminated UTF-16 SDDL string.
            let ok = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    sddl_w.as_ptr(),
                    SDDL_REVISION_1,
                    &raw mut sd,
                    ptr::null_mut(),
                )
            };
            if ok == 0 || sd.is_null() {
                return Err(last_win32_io_error());
            }
            Ok(Self {
                _guard: LocalAllocGuard(sd),
                sd,
            })
        }

        fn as_security_attributes(&self) -> SECURITY_ATTRIBUTES {
            SECURITY_ATTRIBUTES {
                nLength: u32::try_from(std::mem::size_of::<SECURITY_ATTRIBUTES>())
                    .expect("SECURITY_ATTRIBUTES size fits in u32"),
                lpSecurityDescriptor: self.sd,
                bInheritHandle: 0,
            }
        }
    }

    fn create_restricted_named_pipe(
        pipe_path: &str,
        open_mode: u32,
        out_buf_size: u32,
        in_buf_size: u32,
        sa: &SECURITY_ATTRIBUTES,
    ) -> io::Result<OwnedWinHandle> {
        let pipe_w = encode_wide_null(OsStr::new(pipe_path));
        // SAFETY: `pipe_w` is NUL-terminated and `sa` points to a valid security descriptor for
        // the duration of this call.
        let raw = unsafe {
            CreateNamedPipeW(
                pipe_w.as_ptr(),
                open_mode | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                out_buf_size,
                in_buf_size,
                0,
                sa,
            )
        };
        OwnedWinHandle::new(raw).ok_or_else(last_win32_io_error)
    }

    struct PendingPipeConnect<'a> {
        pipe: &'a OwnedWinHandle,
        event: OwnedWinHandle,
        overlapped: Box<OVERLAPPED>,
        pending: bool,
    }

    impl<'a> PendingPipeConnect<'a> {
        fn start(pipe: &'a OwnedWinHandle) -> io::Result<Self> {
            let event = create_manual_reset_event()?;
            let mut overlapped = Box::new(OVERLAPPED {
                hEvent: event.raw(),
                ..Default::default()
            });

            // SAFETY: `pipe` is an overlapped Named Pipe handle and `overlapped` is heap-pinned
            // for the entire pending operation (cancelled and awaited in `Drop` if still pending).
            let ok = unsafe { ConnectNamedPipe(pipe.raw(), &raw mut *overlapped) };
            let pending = if ok != 0 {
                false
            } else {
                let code = last_win32_error_code();
                if code == ERROR_PIPE_CONNECTED {
                    false
                } else if code == ERROR_IO_PENDING {
                    true
                } else {
                    return Err(win32_io_error(code));
                }
            };

            Ok(Self {
                pipe,
                event,
                overlapped,
                pending,
            })
        }

        fn wait_until_connected(
            &mut self,
            worker_process: &OwnedWinHandle,
            parent_control: &ScanControl,
            deadline: Instant,
        ) -> Result<(), BulkHashError> {
            if !self.pending {
                return Ok(());
            }

            let handles = [self.event.raw(), worker_process.raw()];
            let poll_ms =
                u32::try_from(CONTROL_POLL_INTERVAL.as_millis()).unwrap_or(30).max(1);

            loop {
                if parent_control.is_cancelled() {
                    return Err(BulkHashError::ScanCancelled);
                }

                let now = Instant::now();
                if now >= deadline {
                    return Err(BulkHashError::Io {
                        path: None,
                        source: io::Error::new(
                            io::ErrorKind::TimedOut,
                            "timed out waiting for elevated Windows scan worker to connect",
                        ),
                    });
                }

                let remaining_ms = u32::try_from(deadline.saturating_duration_since(now).as_millis())
                    .unwrap_or(u32::MAX)
                    .min(poll_ms);

                // SAFETY: Both handles in `handles` remain valid for the duration of the wait.
                let wait_rc = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, remaining_ms) };
                if wait_rc == WAIT_OBJECT_0 {
                    let mut transferred: u32 = 0;
                    // SAFETY: Event signaled for `self.overlapped`; retrieving final status.
                    let ok = unsafe {
                        GetOverlappedResult(
                            self.pipe.raw(),
                            &raw const *self.overlapped,
                            &raw mut transferred,
                            1,
                        )
                    };
                    self.pending = false;
                    if ok == 0 {
                        return Err(BulkHashError::Io {
                            path: None,
                            source: last_win32_io_error(),
                        });
                    }
                    return Ok(());
                } else if wait_rc == WAIT_OBJECT_0 + 1 {
                    // Check if the pipe connection raced right before process exit.
                    // SAFETY: Non-blocking poll on valid event handle.
                    if unsafe { WaitForSingleObject(self.event.raw(), 0) } == WAIT_OBJECT_0 {
                        let mut transferred: u32 = 0;
                        // SAFETY: Event signaled for `self.overlapped`.
                        let ok = unsafe {
                            GetOverlappedResult(
                                self.pipe.raw(),
                                &raw const *self.overlapped,
                                &raw mut transferred,
                                1,
                            )
                        };
                        self.pending = false;
                        if ok != 0 {
                            return Ok(());
                        }
                    }

                    let mut exit_code: u32 = 0;
                    // SAFETY: Valid process handle with `PROCESS_QUERY_LIMITED_INFORMATION`.
                    let has_exit =
                        unsafe { GetExitCodeProcess(worker_process.raw(), &raw mut exit_code) } != 0;
                    return Err(BulkHashError::Io {
                        path: None,
                        source: io::Error::other(if has_exit {
                            format!(
                                "elevated Windows scan worker exited before connecting (exit code: {exit_code})"
                            )
                        } else {
                            String::from(
                                "elevated Windows scan worker exited before connecting",
                            )
                        }),
                    });
                } else if wait_rc != WAIT_TIMEOUT {
                    return Err(BulkHashError::Io {
                        path: None,
                        source: last_win32_io_error(),
                    });
                }
            }
        }
    }

    impl Drop for PendingPipeConnect<'_> {
        fn drop(&mut self) {
            if self.pending {
                // SAFETY: Cancel the pending `ConnectNamedPipe` and wait for kernel completion
                // BEFORE dropping `self.overlapped` and `self.event` so the kernel never writes
                // into freed memory.
                unsafe {
                    let _ = CancelIoEx(self.pipe.raw(), &raw const *self.overlapped);
                    let mut transferred: u32 = 0;
                    let _ = GetOverlappedResult(
                        self.pipe.raw(),
                        &raw const *self.overlapped,
                        &raw mut transferred,
                        1,
                    );
                }
                self.pending = false;
            }
        }
    }

    fn verify_pipe_client_pid(
        pipe: &OwnedWinHandle,
        expected_pid: u32,
    ) -> Result<(), BulkHashError> {
        if expected_pid == 0 {
            // SAFETY: Disconnect any connected client when we cannot verify the expected PID.
            unsafe {
                let _ = DisconnectNamedPipe(pipe.raw());
            }
            return Err(BulkHashError::PermissionDenied(String::from(
                "cannot verify elevated scan pipe client without a valid worker process ID",
            )));
        }
        let mut client_pid: u32 = 0;
        // SAFETY: `pipe` is a valid connected Named Pipe server handle.
        let ok = unsafe { GetNamedPipeClientProcessId(pipe.raw(), &raw mut client_pid) };
        if ok == 0 {
            return Err(BulkHashError::Io {
                path: None,
                source: last_win32_io_error(),
            });
        }
        if client_pid != expected_pid {
            // SAFETY: Disconnect unauthorized client immediately.
            unsafe {
                let _ = DisconnectNamedPipe(pipe.raw());
            }
            return Err(BulkHashError::PermissionDenied(format!(
                "unexpected process (PID {client_pid}) attempted to connect to elevated scan pipe (expected PID {expected_pid})"
            )));
        }
        Ok(())
    }

    struct PipeCancelInner {
        cancelled: AtomicBool,
        event: OwnedWinHandle,
    }

    /// Manual-reset Win32 event + atomic flag used to wake and race-freely cancel overlapped pipe
    /// I/O threads without retaining duplicate `Arc` clones of the pipe kernel handles.
    #[derive(Clone)]
    struct PipeCancelSignal(Arc<PipeCancelInner>);

    impl PipeCancelSignal {
        fn new() -> io::Result<Self> {
            Ok(Self(Arc::new(PipeCancelInner {
                cancelled: AtomicBool::new(false),
                event: create_manual_reset_event()?,
            })))
        }

        fn trigger(&self) {
            self.0.cancelled.store(true, Ordering::Release);
            // SAFETY: `event` is a valid manual-reset Win32 event handle owned by `PipeCancelInner`.
            unsafe {
                let _ = SetEvent(self.0.event.raw());
            }
        }

        fn is_cancelled(&self) -> bool {
            self.0.cancelled.load(Ordering::Acquire)
        }

        fn event_raw(&self) -> HANDLE {
            self.0.event.raw()
        }
    }

    struct OverlappedPipeReader {
        pipe: OwnedWinHandle,
        event: OwnedWinHandle,
        cancel: PipeCancelSignal,
    }

    impl OverlappedPipeReader {
        fn new(pipe: OwnedWinHandle, cancel: PipeCancelSignal) -> io::Result<Self> {
            Ok(Self {
                pipe,
                event: create_manual_reset_event()?,
                cancel,
            })
        }
    }

    impl Read for OverlappedPipeReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() || self.cancel.is_cancelled() {
                return Ok(0);
            }
            let chunk_len =
                u32::try_from(buf.len().min(MAX_OVERLAPPED_CHUNK_BYTES)).unwrap_or(u32::MAX);
            // SAFETY: Resetting our owned manual-reset event before issuing overlapped `ReadFile`.
            unsafe {
                let _ = ResetEvent(self.event.raw());
            }
            let mut ov = OVERLAPPED {
                hEvent: self.event.raw(),
                ..Default::default()
            };
            let mut bytes_read: u32 = 0;
            // SAFETY: `buf` and `ov` stay pinned on the stack until either `ReadFile` completes
            // synchronously or `GetOverlappedResult(..., TRUE)` awaits completion/cancellation.
            let ok = unsafe {
                ReadFile(
                    self.pipe.raw(),
                    buf.as_mut_ptr(),
                    chunk_len,
                    &raw mut bytes_read,
                    &raw mut ov,
                )
            };
            if ok != 0 {
                return Ok(usize::try_from(bytes_read).unwrap_or(0));
            }
            let code = last_win32_error_code();
            if code == ERROR_IO_PENDING {
                // Place the manual-reset cancel event first so cancellation takes priority even if
                // data arrives simultaneously or cancel was triggered right before `ReadFile`.
                let handles = [self.cancel.event_raw(), self.event.raw()];
                // SAFETY: Both event handles stay valid for the duration of the wait.
                let wait_rc = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                if wait_rc == WAIT_OBJECT_0 + 1 {
                    // SAFETY: `self.event` is signaled for `ov`, so completion is immediate.
                    let wait_ok = unsafe {
                        GetOverlappedResult(self.pipe.raw(), &raw const ov, &raw mut bytes_read, 1)
                    };
                    if wait_ok != 0 {
                        return Ok(usize::try_from(bytes_read).unwrap_or(0));
                    }
                    let final_code = last_win32_error_code();
                    if matches!(final_code, ERROR_BROKEN_PIPE | ERROR_OPERATION_ABORTED) {
                        return Ok(0);
                    }
                    return Err(win32_io_error(final_code));
                }

                let wait_err = (wait_rc != WAIT_OBJECT_0).then(last_win32_io_error);
                // SAFETY: Cancel this exact pending `OVERLAPPED` and wait until the kernel
                // releases `ov` and `buf` before returning from this stack frame.
                unsafe {
                    let _ = CancelIoEx(self.pipe.raw(), &raw const ov);
                    let mut cancelled_bytes: u32 = 0;
                    let _ = GetOverlappedResult(
                        self.pipe.raw(),
                        &raw const ov,
                        &raw mut cancelled_bytes,
                        1,
                    );
                }
                if let Some(err) = wait_err {
                    return Err(err);
                }
                return Ok(0);
            }
            if matches!(code, ERROR_BROKEN_PIPE | ERROR_OPERATION_ABORTED) {
                return Ok(0);
            }
            Err(win32_io_error(code))
        }
    }

    struct OverlappedPipeWriter {
        pipe: OwnedWinHandle,
        event: OwnedWinHandle,
        cancel: PipeCancelSignal,
    }

    impl OverlappedPipeWriter {
        fn new(pipe: OwnedWinHandle, cancel: PipeCancelSignal) -> io::Result<Self> {
            Ok(Self {
                pipe,
                event: create_manual_reset_event()?,
                cancel,
            })
        }
    }

    impl Write for OverlappedPipeWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            if self.cancel.is_cancelled() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "elevated scan pipe write cancelled",
                ));
            }
            let chunk_len =
                u32::try_from(buf.len().min(MAX_OVERLAPPED_CHUNK_BYTES)).unwrap_or(u32::MAX);
            // SAFETY: Resetting our owned manual-reset event before issuing overlapped `WriteFile`.
            unsafe {
                let _ = ResetEvent(self.event.raw());
            }
            let mut ov = OVERLAPPED {
                hEvent: self.event.raw(),
                ..Default::default()
            };
            let mut bytes_written: u32 = 0;
            // SAFETY: `buf` and `ov` stay alive until either `WriteFile` finishes synchronously
            // or `GetOverlappedResult(..., TRUE)` completes.
            let ok = unsafe {
                WriteFile(
                    self.pipe.raw(),
                    buf.as_ptr(),
                    chunk_len,
                    &raw mut bytes_written,
                    &raw mut ov,
                )
            };
            if ok != 0 {
                return Ok(usize::try_from(bytes_written).unwrap_or(0));
            }
            let code = last_win32_error_code();
            if code == ERROR_IO_PENDING {
                let handles = [self.cancel.event_raw(), self.event.raw()];
                // SAFETY: Both event handles stay valid for the duration of the wait.
                let wait_rc = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                if wait_rc == WAIT_OBJECT_0 + 1 {
                    // SAFETY: `self.event` is signaled for `ov`, so completion is immediate.
                    let wait_ok = unsafe {
                        GetOverlappedResult(
                            self.pipe.raw(),
                            &raw const ov,
                            &raw mut bytes_written,
                            1,
                        )
                    };
                    if wait_ok != 0 {
                        return Ok(usize::try_from(bytes_written).unwrap_or(0));
                    }
                    return Err(last_win32_io_error());
                }

                let wait_err = (wait_rc != WAIT_OBJECT_0).then(last_win32_io_error);
                // SAFETY: Cancel this exact pending `OVERLAPPED` and wait until the kernel
                // releases `ov` and `buf` before returning from this stack frame.
                unsafe {
                    let _ = CancelIoEx(self.pipe.raw(), &raw const ov);
                    let mut cancelled_bytes: u32 = 0;
                    let _ = GetOverlappedResult(
                        self.pipe.raw(),
                        &raw const ov,
                        &raw mut cancelled_bytes,
                        1,
                    );
                }
                return Err(wait_err.unwrap_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::Interrupted,
                        "elevated scan pipe write cancelled",
                    )
                }));
            }
            Err(win32_io_error(code))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn spawn_elevated_windows_worker(
        exe_path: &OsStr,
        pipe_id: &str,
    ) -> Result<OwnedWinHandle, BulkHashError> {
        let _com = ComGuard::init_sta();
        let verb_w = encode_wide_null(OsStr::new("runas"));
        let file_w = encode_wide_null(exe_path);
        let params = format!("{ELEVATED_SCAN_WORKER_ARG} {pipe_id}");
        let params_w = encode_wide_null(OsStr::new(&params));

        let mut sei = SHELLEXECUTEINFOW {
            cbSize: u32::try_from(std::mem::size_of::<SHELLEXECUTEINFOW>())
                .expect("SHELLEXECUTEINFOW size fits in u32"),
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: verb_w.as_ptr(),
            lpFile: file_w.as_ptr(),
            lpParameters: params_w.as_ptr(),
            nShow: SW_HIDE,
            ..Default::default()
        };

        // SAFETY: All wide-string pointers in `sei` remain valid for the duration of
        // `ShellExecuteExW`, and `cbSize` is initialized to the exact struct size.
        let ok = unsafe { ShellExecuteExW(&raw mut sei) };
        if ok == 0 {
            let code = last_win32_error_code();
            return match code {
                ERROR_CANCELLED => Err(BulkHashError::ScanCancelled),
                ERROR_ACCESS_DENIED => Err(BulkHashError::PermissionDenied(String::from(
                    "Windows User Account Control (UAC) elevation was denied",
                ))),
                _ => Err(BulkHashError::Io {
                    path: None,
                    source: win32_io_error(code),
                }),
            };
        }

        OwnedWinHandle::new(sei.hProcess).ok_or_else(|| BulkHashError::Io {
            path: None,
            source: io::Error::other(
                "ShellExecuteExW succeeded without returning an elevated worker process handle",
            ),
        })
    }

    /// Best-effort enables `SeBackupPrivilege` on the current elevated worker process token so
    /// `FILE_FLAG_BACKUP_SEMANTICS` can read NTFS-protected directories and files.
    fn enable_windows_backup_privilege() -> bool {
        let mut token_raw: HANDLE = ptr::null_mut();
        // SAFETY: Opening the current process token to adjust privileges.
        let ok = unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &raw mut token_raw,
            )
        };
        if ok == 0 {
            return false;
        }
        let Some(token) = OwnedWinHandle::new(token_raw) else {
            return false;
        };

        let mut luid = LUID::default();
        // SAFETY: `SE_BACKUP_NAME` is a valid static NUL-terminated UTF-16 privilege name.
        let ok = unsafe { LookupPrivilegeValueW(ptr::null(), SE_BACKUP_NAME, &raw mut luid) };
        if ok == 0 {
            return false;
        }

        let tp = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };

        // SAFETY: `token` is valid and `tp` contains a single valid `LUID_AND_ATTRIBUTES`.
        let ok = unsafe {
            AdjustTokenPrivileges(token.raw(), 0, &raw const tp, 0, ptr::null_mut(), ptr::null_mut())
        };
        // `AdjustTokenPrivileges` returns non-zero even on partial failure (`ERROR_NOT_ALL_ASSIGNED`);
        // `GetLastError() == ERROR_SUCCESS` confirms `SeBackupPrivilege` is actually active.
        ok != 0 && last_win32_error_code() == ERROR_SUCCESS
    }

    fn open_windows_worker_pipe(pipe_path: &str, desired_access: u32) -> io::Result<File> {
        let pipe_w = encode_wide_null(OsStr::new(pipe_path));
        for attempt in 0..WORKER_PIPE_OPEN_RETRIES {
            // Pass `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` so the unprivileged pipe
            // server can never impersonate this elevated Administrator worker token.
            // SAFETY: `pipe_w` is NUL-terminated.
            let raw = unsafe {
                CreateFileW(
                    pipe_w.as_ptr(),
                    desired_access,
                    0,
                    ptr::null(),
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    ptr::null_mut(),
                )
            };
            if raw != INVALID_HANDLE_VALUE && !raw.is_null() {
                // SAFETY: `raw` is a freshly opened, valid Windows pipe handle owned exclusively
                // by the returned `File`.
                return Ok(unsafe { File::from_raw_handle(raw) });
            }

            let code = last_win32_error_code();
            if code == ERROR_PIPE_BUSY && attempt + 1 < WORKER_PIPE_OPEN_RETRIES {
                std::thread::sleep(WORKER_PIPE_OPEN_RETRY_DELAY);
                continue;
            }
            return Err(win32_io_error(code));
        }

        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "elevated scan pipe remained busy",
        ))
    }

    pub(super) fn run_windows_worker_main() -> ExitCode {
        let Some(pipe_id) = std::env::args_os()
            .nth(2)
            .and_then(|arg| arg.into_string().ok())
        else {
            return ExitCode::FAILURE;
        };
        if !is_valid_windows_pipe_id(&pipe_id) {
            return ExitCode::FAILURE;
        }

        let (req_pipe_path, resp_pipe_path) = windows_pipe_paths(&pipe_id);
        let Ok(req_file) = open_windows_worker_pipe(&req_pipe_path, GENERIC_READ) else {
            return ExitCode::FAILURE;
        };
        let Ok(resp_file) = open_windows_worker_pipe(&resp_pipe_path, GENERIC_WRITE) else {
            return ExitCode::FAILURE;
        };

        let backup_priv_enabled = enable_windows_backup_privilege();
        run_worker_on_streams(req_file, resp_file, backup_priv_enabled)
    }

    pub(super) fn run_windows_elevated_directory_scan(
        request: &ElevatedScanWorkerRequest,
        parent_control: &ScanControl,
    ) -> Result<ElevatedScanOutput, BulkHashError> {
        parent_control.checkpoint()?;

        let current_exe = std::env::current_exe().map_err(|source| BulkHashError::Io {
            path: None,
            source,
        })?;
        let pipe_id = generate_windows_pipe_id()?;
        let (req_pipe_path, resp_pipe_path) = windows_pipe_paths(&pipe_id);

        let sd = PipeSecurityDescriptor::build_restricted().map_err(|source| BulkHashError::Io {
            path: None,
            source,
        })?;
        let sa = sd.as_security_attributes();

        let req_pipe = create_restricted_named_pipe(
            &req_pipe_path,
            PIPE_ACCESS_OUTBOUND,
            PIPE_REQ_BUFFER_BYTES,
            0,
            &sa,
        )
        .map_err(|source| BulkHashError::Io {
            path: None,
            source,
        })?;
        let resp_pipe = create_restricted_named_pipe(
            &resp_pipe_path,
            PIPE_ACCESS_INBOUND,
            0,
            PIPE_RESP_BUFFER_BYTES,
            &sa,
        )
        .map_err(|source| BulkHashError::Io {
            path: None,
            source,
        })?;

        // Arm both overlapped listeners BEFORE launching the elevated worker so the worker can
        // connect immediately once the user approves UAC.
        let worker_process = {
            let mut req_connect =
                PendingPipeConnect::start(&req_pipe).map_err(|source| BulkHashError::Io {
                    path: None,
                    source,
                })?;
            let mut resp_connect =
                PendingPipeConnect::start(&resp_pipe).map_err(|source| BulkHashError::Io {
                    path: None,
                    source,
                })?;

            let worker_process = spawn_elevated_windows_worker(current_exe.as_os_str(), &pipe_id)?;
            // SAFETY: `worker_process` is a valid process handle from `ShellExecuteExW` with
            // `PROCESS_QUERY_LIMITED_INFORMATION`.
            let expected_worker_pid = unsafe { GetProcessId(worker_process.raw()) };
            if expected_worker_pid == 0 {
                let code = last_win32_error_code();
                let source = if code == 0 {
                    io::Error::other(
                        "failed to determine process ID of elevated Windows scan worker",
                    )
                } else {
                    win32_io_error(code)
                };
                return Err(BulkHashError::Io { path: None, source });
            }

            let connect_deadline = Instant::now() + WORKER_CONNECT_TIMEOUT;
            req_connect.wait_until_connected(&worker_process, parent_control, connect_deadline)?;
            verify_pipe_client_pid(&req_pipe, expected_worker_pid)?;

            resp_connect.wait_until_connected(&worker_process, parent_control, connect_deadline)?;
            verify_pipe_client_pid(&resp_pipe, expected_worker_pid)?;
            worker_process
        };

        // Move exclusive pipe handle ownership into the reader and writer so `drop(worker_writer)`
        // immediately closes the kernel request pipe (delivering EOF to the worker) and
        // `pipe_cancel.trigger()` unblocks both threads race-freely without retaining handles here.
        let pipe_cancel = PipeCancelSignal::new().map_err(|source| BulkHashError::Io {
            path: None,
            source,
        })?;
        let reader =
            OverlappedPipeReader::new(resp_pipe, pipe_cancel.clone()).map_err(|source| {
                BulkHashError::Io {
                    path: None,
                    source,
                }
            })?;
        let writer =
            OverlappedPipeWriter::new(req_pipe, pipe_cancel.clone()).map_err(|source| {
                BulkHashError::Io {
                    path: None,
                    source,
                }
            })?;

        match drive_parent_ipc(request, parent_control, reader, writer)? {
            ParentIpcOutcome::Completed(outcome) => {
                // Wait briefly for orderly worker teardown without blocking the UI.
                // SAFETY: Valid process handle with `SYNCHRONIZE`.
                unsafe {
                    let _ = WaitForSingleObject(worker_process.raw(), WORKER_EXIT_WAIT_MS);
                }
                outcome
            }
            ParentIpcOutcome::CancelledTimedOut {
                bridge_handle,
                reader_handle,
            } => {
                // Signal the manual-reset cancel event so both overlapped IPC threads wake
                // immediately, cancel any pending `OVERLAPPED` I/O on-thread, exit, and drop their
                // exclusive pipe handles (delivering EOF to the elevated worker).
                pipe_cancel.trigger();
                std::thread::spawn(move || {
                    let _ = reader_handle.join();
                    let _ = bridge_handle.join();
                    drop(worker_process);
                });
                Err(BulkHashError::ScanCancelled)
            }
            ParentIpcOutcome::EofWithoutOutcome => {
                if parent_control.is_cancelled() {
                    return Err(BulkHashError::ScanCancelled);
                }
                // SAFETY: Valid process handle with `SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION`.
                let exit_code = unsafe {
                    let _ = WaitForSingleObject(worker_process.raw(), WORKER_EXIT_WAIT_MS);
                    let mut code: u32 = 0;
                    (GetExitCodeProcess(worker_process.raw(), &raw mut code) != 0).then_some(code)
                };
                Err(BulkHashError::Io {
                    path: None,
                    source: io::Error::other(format!(
                        "elevated Windows scan worker exited unexpectedly (status: {exit_code:?})"
                    )),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ElevatedScanWorkerRequest, ParentIpcOutcome, drive_parent_ipc, generate_windows_pipe_id,
        is_valid_windows_pipe_id, read_line_limited, reconstruct_worker_error,
        run_worker_on_streams, windows_pipe_paths,
    };
    use crate::core::{
        hash_manager::HashAlgorithm,
        hidden_filter::HiddenFileFilter,
        ignore_list::IgnoreList,
        io::bulk_hash_error::BulkHashError,
        scan_control::ScanControl,
    };
    use std::collections::VecDeque;
    use std::io::{self, Cursor, Read, Write};
    use std::process::ExitCode;
    use std::sync::{Arc, Condvar, Mutex};

    struct ChannelPipeInner {
        buf: VecDeque<u8>,
        closed: bool,
    }

    struct InMemoryPipeReader(Arc<(Mutex<ChannelPipeInner>, Condvar)>);
    struct InMemoryPipeWriter(Arc<(Mutex<ChannelPipeInner>, Condvar)>);

    fn in_memory_pipe() -> (InMemoryPipeWriter, InMemoryPipeReader) {
        let shared = Arc::new((
            Mutex::new(ChannelPipeInner {
                buf: VecDeque::new(),
                closed: false,
            }),
            Condvar::new(),
        ));
        (InMemoryPipeWriter(Arc::clone(&shared)), InMemoryPipeReader(shared))
    }

    impl Read for InMemoryPipeReader {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let (lock, cvar) = &*self.0;
            let mut guard = lock.lock().expect("pipe lock");
            while guard.buf.is_empty() && !guard.closed {
                guard = cvar.wait(guard).expect("pipe wait");
            }
            let mut count = 0;
            while count < out.len() {
                if let Some(byte) = guard.buf.pop_front() {
                    out[count] = byte;
                    count += 1;
                } else {
                    break;
                }
            }
            Ok(count)
        }
    }

    impl Write for InMemoryPipeWriter {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            let (lock, cvar) = &*self.0;
            let mut guard = lock.lock().expect("pipe lock");
            if guard.closed {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "pipe closed"));
            }
            guard.buf.extend(data);
            cvar.notify_all();
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for InMemoryPipeWriter {
        fn drop(&mut self) {
            let (lock, cvar) = &*self.0;
            let mut guard = lock.lock().expect("pipe lock");
            guard.closed = true;
            cvar.notify_all();
        }
    }

    #[test]
    fn read_line_limited_accepts_lines_up_to_limit_and_rejects_oversized() {
        let mut cursor = Cursor::new(b"hello\n1234567890\n".as_slice());
        let mut buf = String::new();

        let n1 = read_line_limited(&mut cursor, &mut buf, 6).expect("line within limit");
        assert_eq!(n1, 6);
        assert_eq!(buf, "hello\n");

        let err = read_line_limited(&mut cursor, &mut buf, 8)
            .expect_err("oversized line must fail");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn read_line_limited_returns_zero_on_eof() {
        let mut cursor = Cursor::new(b"".as_slice());
        let mut buf = String::from("stale");

        let n = read_line_limited(&mut cursor, &mut buf, 16).expect("eof");
        assert_eq!(n, 0);
        assert!(buf.is_empty());
    }

    #[test]
    fn windows_pipe_id_generation_and_validation() {
        let generated = generate_windows_pipe_id().expect("pipe id");
        assert!(is_valid_windows_pipe_id(&generated));

        let (req_path, resp_path) = windows_pipe_paths(&generated);
        assert!(req_path.starts_with(r"\\.\pipe\BulkHash-elevated-"));
        assert!(req_path.ends_with("-req"));
        assert!(resp_path.ends_with("-resp"));

        // Reject malformed / injection inputs
        assert!(!is_valid_windows_pipe_id(""));
        assert!(!is_valid_windows_pipe_id("1234-nothex"));
        assert!(!is_valid_windows_pipe_id(
            "1234-0123456789abcdef0123456789ABCDEF"
        ));
        assert!(!is_valid_windows_pipe_id(
            r"1234-0123456789abcdef0123456789abcde\"
        ));
        assert!(!is_valid_windows_pipe_id(
            "../0123456789abcdef0123456789abcdef"
        ));
    }

    #[test]
    fn reconstruct_worker_error_preserves_variants() {
        assert!(matches!(
            reconstruct_worker_error("ScanCancelled", String::new()),
            BulkHashError::ScanCancelled
        ));
        assert!(matches!(
            reconstruct_worker_error("PermissionDenied", String::from("denied")),
            BulkHashError::PermissionDenied(_)
        ));
        assert!(matches!(
            reconstruct_worker_error("PathNotFound", String::from("missing")),
            BulkHashError::PathNotFound(_)
        ));
    }

    #[test]
    fn transport_agnostic_worker_and_parent_ipc_roundtrip() {
        let unique = format!(
            "bulkhash-elevated-ipc-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        std::fs::write(dir.join("alpha.txt"), b"hello elevated worker").expect("write test file");

        let (parent_to_worker_w, parent_to_worker_r) = in_memory_pipe();
        let (worker_to_parent_w, worker_to_parent_r) = in_memory_pipe();

        let worker_thread = std::thread::spawn(move || {
            run_worker_on_streams(parent_to_worker_r, worker_to_parent_w, false)
        });

        let request = ElevatedScanWorkerRequest {
            path: dir.to_string_lossy().into_owned(),
            algorithm: HashAlgorithm::Blake3,
            thread_count: Some(1),
            ignore_list: IgnoreList::new(),
            hidden_filter: HiddenFileFilter::include_all(),
            progress_interval_ms: 25,
        };
        let control = ScanControl::new();

        let outcome = drive_parent_ipc(&request, &control, worker_to_parent_r, parent_to_worker_w)
            .expect("drive ipc");
        let exit_code = worker_thread.join().expect("worker join");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(exit_code, ExitCode::SUCCESS);
        match outcome {
            ParentIpcOutcome::Completed(Ok(output)) => {
                assert_eq!(output.files_counted, 1);
                assert_eq!(output.total_size, 21);
            }
            ParentIpcOutcome::Completed(Err(err)) => panic!("unexpected scan error: {err}"),
            ParentIpcOutcome::EofWithoutOutcome => panic!("unexpected EOF"),
            ParentIpcOutcome::CancelledTimedOut { .. } => panic!("unexpected cancel timeout"),
        }
    }

    #[test]
    fn early_cancel_drops_request_writer_and_unblocks_worker_eof() {
        let (parent_to_worker_w, parent_to_worker_r) = in_memory_pipe();
        let (worker_to_parent_w, worker_to_parent_r) = in_memory_pipe();

        let worker_thread = std::thread::spawn(move || {
            run_worker_on_streams(parent_to_worker_r, worker_to_parent_w, false)
        });

        let request = ElevatedScanWorkerRequest {
            path: String::from("/nonexistent"),
            algorithm: HashAlgorithm::Blake3,
            thread_count: Some(1),
            ignore_list: IgnoreList::new(),
            hidden_filter: HiddenFileFilter::include_all(),
            progress_interval_ms: 25,
        };
        let control = ScanControl::new();
        control.cancel();

        let outcome = drive_parent_ipc(&request, &control, worker_to_parent_r, parent_to_worker_w)
            .expect("drive ipc");
        let exit_code = worker_thread.join().expect("worker join");

        assert_eq!(exit_code, ExitCode::FAILURE);
        assert!(matches!(
            outcome,
            ParentIpcOutcome::Completed(Err(
                BulkHashError::InvalidArgument(_) | BulkHashError::ScanCancelled
            ))
        ));
    }
}
