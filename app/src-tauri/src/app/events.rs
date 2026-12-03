use crate::app::state::ScanJobKind;
use crate::core::{
    hash_manager::HashAlgorithm,
    io::bulk_hash_error::BulkHashError,
    scan_control::{
        ScanControl, ScanControlState, ScanProgressPhase, ScanProgressSnapshot, ScanTimer,
    },
};
use chrono::{DateTime, Utc};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;
use tauri::Emitter;

/// Tauri event name emitted for live scan, single-file hashing, live-folder comparison, and
/// live-integrity progress updates.
pub const SCAN_PROGRESS_EVENT: &str = "bulkhash:scan-progress";

/// Default interval between periodic live progress events while a scan is actively running.
pub const DEFAULT_PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(100);

/// Lower bound for configurable live progress emit intervals to prevent IPC event flooding.
pub const MIN_PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(10);

/// Upper bound for configurable live progress emit intervals to keep UI telemetry responsive.
pub const MAX_PROGRESS_EMIT_INTERVAL: Duration = Duration::from_secs(5);

const BYTES_PER_MEGABYTE: f64 = 1_000_000.0;
const EMA_TIME_CONSTANT_SECS: f64 = 0.5;
const MIN_SPEED_SAMPLE_SECS: f64 = 0.001;
const INCOMPLETE_HASHING_PERCENT_CAP: f64 = 99.9;

/// Clamps a requested progress emission interval into the supported safe range
/// (`MIN_PROGRESS_EMIT_INTERVAL..=MAX_PROGRESS_EMIT_INTERVAL`).
#[must_use]
pub fn clamp_progress_emit_interval(interval: Duration) -> Duration {
    interval.clamp(MIN_PROGRESS_EMIT_INTERVAL, MAX_PROGRESS_EMIT_INTERVAL)
}

/// Live progress snapshot emitted over Tauri's event bus ([`SCAN_PROGRESS_EVENT`]) for active
/// directory scans, single-file hashes, live-folder comparisons, and live-integrity checks.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ScanProgressEvent {
    /// Unique scan job identifier assigned by [`crate::app::AppState`].
    pub job_id: u64,
    /// Strictly increasing per-job sequence number (`0, 1, 2, ...`).
    pub seq: u64,
    /// Category of operation (`directory`, `single_file`, `live_compare`, `integrity_check`).
    pub kind: ScanJobKind,
    /// Target directory or file path on disk being scanned.
    pub target_path: String,
    /// Effective [`HashAlgorithm`] used for hashing files in this job.
    pub algorithm: HashAlgorithm,
    /// Current lifecycle phase (`preparing`, `discovering`, `hashing`, `finalizing`,
    /// `completed`, `cancelled`, `failed`).
    pub phase: ScanProgressPhase,
    /// Current execution control state (`Running`, `Paused`, `Cancelled`).
    pub state: ScanControlState,
    /// UTC timestamp when this progress event was sampled.
    pub timestamp_utc: DateTime<Utc>,
    /// File path (or discovered entry path) currently being processed, if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_file: Option<String>,
    /// Total regular files discovered so far (final once `phase` reaches `hashing`).
    pub files_discovered: usize,
    /// Number of discovered files finished so far (including files that errored during hashing).
    pub files_completed: usize,
    /// Number of file/directory I/O errors encountered so far.
    pub files_failed: usize,
    /// Total known byte size across discovered files (`0` if empty or unknown).
    pub bytes_total: u64,
    /// Actual bytes read and fed into the hash algorithm so far.
    pub bytes_hashed: u64,
    /// Completion percentage in `0.0..=100.0` (byte-weighted when `bytes_total > 0`, falling back
    /// to file-count ratio otherwise; `0.0` while `preparing`/`discovering`, `100.0` on
    /// `finalizing`/`completed`).
    pub percent: f64,
    /// `true` while totals are not yet known (`preparing` or `discovering`), indicating the
    /// frontend should render an indeterminate progress indicator.
    pub indeterminate: bool,
    /// Current smoothed hashing throughput in bytes per second (`0.0` while paused, preparing,
    /// discovering, cancelled, or failed; overall average hashing speed on `completed`).
    pub bytes_per_second: f64,
    /// Current smoothed hashing throughput in decimal megabytes per second
    /// (`bytes_per_second / 1_000_000.0`).
    pub megabytes_per_second: f64,
    /// Active elapsed time excluding paused durations, in milliseconds.
    pub elapsed_ms: u64,
    /// Cumulative time spent paused, in milliseconds.
    pub paused_ms: u64,
    /// Estimated remaining hashing duration in seconds when estimable (`Some(0.0)` on
    /// `completed`, `None` while `preparing`, `discovering`, `paused`, `finalizing`, `cancelled`,
    /// or `failed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eta_seconds: Option<f64>,
    /// Machine-readable [`BulkHashError::kind`] when `phase == ScanProgressPhase::Failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<String>,
    /// Human-readable error message when `phase == ScanProgressPhase::Failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

impl ScanProgressEvent {
    /// Returns `true` if this event represents a terminal job outcome (`completed`, `cancelled`,
    /// or `failed`).
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        self.phase.is_terminal()
    }
}

/// Deterministic, Tauri-independent calculator transforming raw [`ScanProgressSnapshot`] readings
/// and pause-adjusted durations into smoothed [`ScanProgressEvent`] payloads.
#[derive(Debug, Clone)]
pub struct ProgressCalculator {
    job_id: u64,
    kind: ScanJobKind,
    target_path: String,
    default_algorithm: HashAlgorithm,
    next_seq: u64,
    last_hashing_active: Duration,
    last_sample_bytes: u64,
    smoothed_bps: f64,
}

impl ProgressCalculator {
    /// Creates a new [`ProgressCalculator`] for a scan job.
    #[must_use]
    pub fn new(
        job_id: u64,
        kind: ScanJobKind,
        target_path: impl Into<String>,
        default_algorithm: HashAlgorithm,
    ) -> Self {
        Self {
            job_id,
            kind,
            target_path: target_path.into(),
            default_algorithm,
            next_seq: 0,
            last_hashing_active: Duration::ZERO,
            last_sample_bytes: 0,
            smoothed_bps: 0.0,
        }
    }

    /// Produces the next non-terminal [`ScanProgressEvent`] from a point-in-time
    /// [`ScanProgressSnapshot`] and pause-adjusted elapsed durations.
    #[must_use]
    pub fn sample(
        &mut self,
        snapshot: &ScanProgressSnapshot,
        active_elapsed: Duration,
        paused_elapsed: Duration,
        hashing_active_elapsed: Duration,
    ) -> ScanProgressEvent {
        let phase = if snapshot.phase.is_terminal() {
            ScanProgressPhase::Finalizing
        } else {
            snapshot.phase
        };

        let (percent, indeterminate) = compute_percent(phase, snapshot);
        let bytes_per_second = self.compute_live_bps(phase, snapshot, hashing_active_elapsed);
        let eta_seconds = compute_eta(phase, snapshot, bytes_per_second, hashing_active_elapsed);

        self.build_event(
            phase,
            snapshot.state,
            snapshot,
            percent,
            indeterminate,
            bytes_per_second,
            active_elapsed,
            paused_elapsed,
            eta_seconds,
            None,
            None,
        )
    }

    /// Produces the final terminal [`ScanProgressPhase::Completed`] event (`percent = 100.0`,
    /// `eta_seconds = Some(0.0)`, overall average hashing throughput).
    #[must_use]
    pub fn finish_completed(
        &mut self,
        snapshot: &ScanProgressSnapshot,
        active_elapsed: Duration,
        paused_elapsed: Duration,
        hashing_active_elapsed: Duration,
    ) -> ScanProgressEvent {
        let speed_window = if hashing_active_elapsed.is_zero() {
            active_elapsed
        } else {
            hashing_active_elapsed
        };
        let bytes_per_second = average_bps(snapshot.bytes_hashed, speed_window);

        let mut clean_snapshot = snapshot.clone();
        clean_snapshot.current_file = None;

        self.build_event(
            ScanProgressPhase::Completed,
            ScanControlState::Running,
            &clean_snapshot,
            100.0,
            false,
            bytes_per_second,
            active_elapsed,
            paused_elapsed,
            Some(0.0),
            None,
            None,
        )
    }

    /// Produces the final terminal [`ScanProgressPhase::Cancelled`] event preserving the progress
    /// percentage reached prior to cancellation.
    #[must_use]
    pub fn finish_cancelled(
        &mut self,
        pre_terminal_snapshot: &ScanProgressSnapshot,
        active_elapsed: Duration,
        paused_elapsed: Duration,
    ) -> ScanProgressEvent {
        let (percent, indeterminate) =
            compute_percent(pre_terminal_snapshot.phase, pre_terminal_snapshot);

        self.build_event(
            ScanProgressPhase::Cancelled,
            ScanControlState::Cancelled,
            pre_terminal_snapshot,
            percent,
            indeterminate,
            0.0,
            active_elapsed,
            paused_elapsed,
            None,
            None,
            None,
        )
    }

    /// Produces the final terminal [`ScanProgressPhase::Failed`] event carrying machine-readable
    /// `error_kind` and human-readable `error_message` metadata.
    #[must_use]
    pub fn finish_failed(
        &mut self,
        pre_terminal_snapshot: &ScanProgressSnapshot,
        active_elapsed: Duration,
        paused_elapsed: Duration,
        error_kind: impl Into<String>,
        error_message: impl Into<String>,
    ) -> ScanProgressEvent {
        let (percent, indeterminate) =
            compute_percent(pre_terminal_snapshot.phase, pre_terminal_snapshot);

        self.build_event(
            ScanProgressPhase::Failed,
            pre_terminal_snapshot.state,
            pre_terminal_snapshot,
            percent,
            indeterminate,
            0.0,
            active_elapsed,
            paused_elapsed,
            None,
            Some(error_kind.into()),
            Some(error_message.into()),
        )
    }

    #[allow(clippy::cast_precision_loss)]
    fn compute_live_bps(
        &mut self,
        phase: ScanProgressPhase,
        snapshot: &ScanProgressSnapshot,
        hashing_active_elapsed: Duration,
    ) -> f64 {
        if snapshot.state != ScanControlState::Running {
            return 0.0;
        }

        match phase {
            ScanProgressPhase::Preparing
            | ScanProgressPhase::Discovering
            | ScanProgressPhase::Cancelled
            | ScanProgressPhase::Failed => 0.0,
            ScanProgressPhase::Hashing => {
                // Reset baseline if `ScanControl::reset_progress` restarted counters.
                if snapshot.bytes_hashed < self.last_sample_bytes
                    || hashing_active_elapsed < self.last_hashing_active
                {
                    self.last_hashing_active = Duration::ZERO;
                    self.last_sample_bytes = 0;
                    self.smoothed_bps = 0.0;
                }

                let dt = hashing_active_elapsed
                    .saturating_sub(self.last_hashing_active)
                    .as_secs_f64();
                let db = snapshot.bytes_hashed.saturating_sub(self.last_sample_bytes);

                if dt >= MIN_SPEED_SAMPLE_SECS {
                    let instant_bps = sanitize_non_negative(db as f64 / dt);
                    if self.smoothed_bps <= 0.0 {
                        self.smoothed_bps = instant_bps;
                    } else {
                        let alpha = 1.0 - (-dt / EMA_TIME_CONSTANT_SECS).exp();
                        self.smoothed_bps = sanitize_non_negative(
                            alpha * instant_bps + (1.0 - alpha) * self.smoothed_bps,
                        );
                    }
                    self.last_hashing_active = hashing_active_elapsed;
                    self.last_sample_bytes = snapshot.bytes_hashed;
                }

                if self.smoothed_bps > 0.0 {
                    self.smoothed_bps
                } else if snapshot.bytes_hashed > 0
                    && hashing_active_elapsed.as_secs_f64() >= MIN_SPEED_SAMPLE_SECS
                {
                    average_bps(snapshot.bytes_hashed, hashing_active_elapsed)
                } else {
                    0.0
                }
            }
            ScanProgressPhase::Finalizing | ScanProgressPhase::Completed => {
                average_bps(snapshot.bytes_hashed, hashing_active_elapsed)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_event(
        &mut self,
        phase: ScanProgressPhase,
        state: ScanControlState,
        snapshot: &ScanProgressSnapshot,
        percent: f64,
        indeterminate: bool,
        bytes_per_second: f64,
        active_elapsed: Duration,
        paused_elapsed: Duration,
        eta_seconds: Option<f64>,
        error_kind: Option<String>,
        error_message: Option<String>,
    ) -> ScanProgressEvent {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);

        let clean_bps = sanitize_non_negative(bytes_per_second);
        let megabytes_per_second = sanitize_non_negative(clean_bps / BYTES_PER_MEGABYTE);
        let clean_percent = sanitize_non_negative(percent).clamp(0.0, 100.0);
        let clean_eta = eta_seconds.filter(|&secs| secs.is_finite() && secs >= 0.0);

        ScanProgressEvent {
            job_id: self.job_id,
            seq,
            kind: self.kind,
            target_path: self.target_path.clone(),
            algorithm: snapshot
                .effective_algorithm
                .unwrap_or(self.default_algorithm),
            phase,
            state,
            timestamp_utc: Utc::now(),
            current_file: snapshot.current_file.clone(),
            files_discovered: snapshot.files_discovered,
            files_completed: snapshot.files_completed,
            files_failed: snapshot.files_failed,
            bytes_total: snapshot.bytes_total,
            bytes_hashed: snapshot.bytes_hashed,
            percent: clean_percent,
            indeterminate,
            bytes_per_second: clean_bps,
            megabytes_per_second,
            elapsed_ms: duration_to_millis_u64(active_elapsed),
            paused_ms: duration_to_millis_u64(paused_elapsed),
            eta_seconds: clean_eta,
            error_kind,
            error_message,
        }
    }
}

/// RAII progress monitoring session that streams throttled live [`ScanProgressEvent`] updates on a
/// background condvar-driven thread and guarantees an ordered, exactly-once terminal event on
/// completion, cancellation, error, or drop.
pub struct ScanProgressSession {
    stop_flag: Arc<AtomicBool>,
    control: ScanControl,
    timer: ScanTimer,
    calculator: Arc<Mutex<ProgressCalculator>>,
    emit_fn: Arc<dyn Fn(ScanProgressEvent) + Send + Sync>,
    monitor_handle: Option<thread::JoinHandle<()>>,
    finished: bool,
}

impl std::fmt::Debug for ScanProgressSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScanProgressSession")
            .field("finished", &self.finished)
            .field("has_monitor_thread", &self.monitor_handle.is_some())
            .finish_non_exhaustive()
    }
}

impl ScanProgressSession {
    /// Starts a live progress session emitting [`ScanProgressEvent`]s to Tauri's global event bus
    /// under [`SCAN_PROGRESS_EVENT`].
    #[must_use]
    pub fn start_tauri<R: tauri::Runtime>(
        app: tauri::AppHandle<R>,
        job_id: u64,
        kind: ScanJobKind,
        target_path: impl Into<String>,
        default_algorithm: HashAlgorithm,
        control: ScanControl,
        emit_interval: Duration,
    ) -> Self {
        Self::start_with_sink(
            job_id,
            kind,
            target_path,
            default_algorithm,
            control,
            emit_interval,
            move |event| {
                let _ = app.emit(SCAN_PROGRESS_EVENT, event);
            },
        )
    }

    /// Starts a live progress session forwarding every [`ScanProgressEvent`] into a caller-supplied
    /// sink closure (useful for headless CLI progress bars and unit tests).
    #[must_use]
    pub fn start_with_sink<F>(
        job_id: u64,
        kind: ScanJobKind,
        target_path: impl Into<String>,
        default_algorithm: HashAlgorithm,
        control: ScanControl,
        emit_interval: Duration,
        sink: F,
    ) -> Self
    where
        F: Fn(ScanProgressEvent) + Send + Sync + 'static,
    {
        let emit_interval = clamp_progress_emit_interval(emit_interval);
        let target_path = target_path.into();
        let timer = control.start_timer();
        let initial_gen = control.progress_generation();
        let calculator = Arc::new(Mutex::new(ProgressCalculator::new(
            job_id,
            kind,
            target_path,
            default_algorithm,
        )));
        let emit_fn: Arc<dyn Fn(ScanProgressEvent) + Send + Sync> = Arc::new(sink);
        let stop_flag = Arc::new(AtomicBool::new(false));

        // Emit sequence 0 immediately so the frontend receives `job_id` before blocking work runs.
        {
            let initial_snapshot = control.progress_snapshot();
            let (active, paused) = timer.elapsed(&control);
            let hashing_active = control.hashing_active_elapsed();
            let initial_event = calculator
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .sample(&initial_snapshot, active, paused, hashing_active);
            (emit_fn)(initial_event);
        }

        let monitor_handle = spawn_monitor_thread(
            job_id,
            control.clone(),
            timer,
            Arc::clone(&calculator),
            Arc::clone(&emit_fn),
            Arc::clone(&stop_flag),
            initial_gen,
            emit_interval,
        );

        Self {
            stop_flag,
            control,
            timer,
            calculator,
            emit_fn,
            monitor_handle,
            finished: false,
        }
    }

    /// Stops periodic monitoring, marks the job as [`ScanProgressPhase::Completed`], emits the
    /// final `completed` progress event synchronously, and returns the emitted terminal event.
    pub fn finish_completed(mut self) -> Option<ScanProgressEvent> {
        self.emit_completed()
    }

    /// Stops periodic monitoring, emits a single terminal [`ScanProgressPhase::Cancelled`] (when
    /// `err.is_cancelled()` or the control was cancelled) or [`ScanProgressPhase::Failed`] event,
    /// and returns the emitted terminal event.
    pub fn finish_error(mut self, err: &BulkHashError) -> Option<ScanProgressEvent> {
        self.emit_error(err)
    }

    fn stop_monitor(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.control.notify_progress();
        if let Some(handle) = self.monitor_handle.take() {
            let _ = handle.join();
        }
    }

    fn emit_completed(&mut self) -> Option<ScanProgressEvent> {
        if self.finished {
            return None;
        }
        self.finished = true;
        self.stop_monitor();

        self.control.set_phase(ScanProgressPhase::Completed);
        let snapshot = self.control.progress_snapshot();
        let (active, paused) = self.timer.elapsed(&self.control);
        let hashing_active = self.control.hashing_active_elapsed();

        let event = self
            .calculator
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .finish_completed(&snapshot, active, paused, hashing_active);
        (self.emit_fn)(event.clone());
        Some(event)
    }

    fn emit_error(&mut self, err: &BulkHashError) -> Option<ScanProgressEvent> {
        if self.finished {
            return None;
        }
        self.finished = true;
        self.stop_monitor();

        let pre_terminal = self.control.progress_snapshot();
        let is_cancelled = err.is_cancelled() || self.control.is_cancelled();
        if is_cancelled {
            self.control.set_phase(ScanProgressPhase::Cancelled);
        } else {
            self.control.set_phase(ScanProgressPhase::Failed);
        }
        let (active, paused) = self.timer.elapsed(&self.control);

        let event = {
            let mut calc = self
                .calculator
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if is_cancelled {
                calc.finish_cancelled(&pre_terminal, active, paused)
            } else {
                calc.finish_failed(&pre_terminal, active, paused, err.kind(), err.to_string())
            }
        };
        (self.emit_fn)(event.clone());
        Some(event)
    }
}

impl Drop for ScanProgressSession {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.stop_monitor();

        let pre_terminal = self.control.progress_snapshot();
        let is_cancelled = self.control.is_cancelled();
        if is_cancelled {
            self.control.set_phase(ScanProgressPhase::Cancelled);
        } else {
            self.control.set_phase(ScanProgressPhase::Failed);
        }
        let (active, paused) = self.timer.elapsed(&self.control);

        let event = {
            let mut calc = self
                .calculator
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if is_cancelled {
                calc.finish_cancelled(&pre_terminal, active, paused)
            } else {
                calc.finish_failed(
                    &pre_terminal,
                    active,
                    paused,
                    "Interrupted",
                    "Scan session terminated unexpectedly",
                )
            }
        };
        (self.emit_fn)(event);
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_monitor_thread(
    job_id: u64,
    control: ScanControl,
    timer: ScanTimer,
    calculator: Arc<Mutex<ProgressCalculator>>,
    emit_fn: Arc<dyn Fn(ScanProgressEvent) + Send + Sync>,
    stop_flag: Arc<AtomicBool>,
    mut last_gen: u64,
    emit_interval: Duration,
) -> Option<thread::JoinHandle<()>> {
    thread::Builder::new()
        .name(format!("bulkhash-progress-{job_id}"))
        .spawn(move || {
            let mut last_paused_counters: Option<(usize, usize, usize, u64, u64)> = None;
            let mut paused_settled = false;
            let mut emitted_cancelled_notice = false;

            while !stop_flag.load(Ordering::Acquire) {
                let wait_timeout = if paused_settled || emitted_cancelled_notice {
                    None
                } else {
                    Some(emit_interval)
                };

                let next_gen = control.wait_for_progress_signal(last_gen, &stop_flag, wait_timeout);
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                last_gen = next_gen;

                let snapshot = control.progress_snapshot();
                if snapshot.phase.is_terminal() {
                    break;
                }

                // Arm sampling for the next tick so a worker updates `current_file` lock-free.
                control.request_current_file_sample();

                if snapshot.state == ScanControlState::Cancelled {
                    last_paused_counters = None;
                    paused_settled = false;
                    if emitted_cancelled_notice {
                        continue;
                    }
                    emitted_cancelled_notice = true;
                } else {
                    emitted_cancelled_notice = false;
                    if snapshot.state == ScanControlState::Paused {
                        let counters = (
                            snapshot.files_discovered,
                            snapshot.files_completed,
                            snapshot.files_failed,
                            snapshot.bytes_hashed,
                            snapshot.bytes_skipped,
                        );
                        if last_paused_counters == Some(counters) {
                            paused_settled = true;
                            continue;
                        }
                        last_paused_counters = Some(counters);
                        paused_settled = false;
                    } else {
                        last_paused_counters = None;
                        paused_settled = false;
                    }
                }

                let (active, paused) = timer.elapsed(&control);
                let hashing_active = control.hashing_active_elapsed();
                let event = calculator
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .sample(&snapshot, active, paused, hashing_active);
                (emit_fn)(event);
            }
        })
        .ok()
}

#[allow(clippy::cast_precision_loss)]
fn compute_percent(phase: ScanProgressPhase, snapshot: &ScanProgressSnapshot) -> (f64, bool) {
    match phase {
        ScanProgressPhase::Preparing | ScanProgressPhase::Discovering => (0.0, true),
        ScanProgressPhase::Finalizing | ScanProgressPhase::Completed => (100.0, false),
        ScanProgressPhase::Hashing | ScanProgressPhase::Cancelled | ScanProgressPhase::Failed => {
            if snapshot.bytes_total > 0 {
                let effective_done = snapshot
                    .bytes_hashed
                    .saturating_add(snapshot.bytes_skipped)
                    .min(snapshot.bytes_total);
                let mut pct = (effective_done as f64 / snapshot.bytes_total as f64) * 100.0;
                if snapshot.files_discovered > 0
                    && snapshot.files_completed < snapshot.files_discovered
                    && pct > INCOMPLETE_HASHING_PERCENT_CAP
                {
                    pct = INCOMPLETE_HASHING_PERCENT_CAP;
                }
                (sanitize_non_negative(pct).clamp(0.0, 100.0), false)
            } else if snapshot.files_discovered > 0 {
                let completed = snapshot.files_completed.min(snapshot.files_discovered);
                let pct = (completed as f64 / snapshot.files_discovered as f64) * 100.0;
                (sanitize_non_negative(pct).clamp(0.0, 100.0), false)
            } else {
                (100.0, false)
            }
        }
    }
}

#[allow(clippy::cast_precision_loss)]
fn compute_eta(
    phase: ScanProgressPhase,
    snapshot: &ScanProgressSnapshot,
    bytes_per_second: f64,
    hashing_active_elapsed: Duration,
) -> Option<f64> {
    if phase == ScanProgressPhase::Completed {
        return Some(0.0);
    }
    if phase != ScanProgressPhase::Hashing || snapshot.state != ScanControlState::Running {
        return None;
    }

    if snapshot.bytes_total > 0 {
        let effective_done = snapshot.bytes_hashed.saturating_add(snapshot.bytes_skipped);
        let remaining_bytes = snapshot.bytes_total.saturating_sub(effective_done);
        if remaining_bytes == 0 && snapshot.files_completed >= snapshot.files_discovered {
            return Some(0.0);
        }
        if bytes_per_second > 0.0 {
            let eta = remaining_bytes as f64 / bytes_per_second;
            return (eta.is_finite() && eta >= 0.0).then_some(eta);
        }
        return None;
    }

    if snapshot.files_discovered > 0 {
        let remaining_files = snapshot
            .files_discovered
            .saturating_sub(snapshot.files_completed);
        if remaining_files == 0 {
            return Some(0.0);
        }
        let secs = hashing_active_elapsed.as_secs_f64();
        if snapshot.files_completed > 0 && secs >= MIN_SPEED_SAMPLE_SECS {
            let files_per_sec = snapshot.files_completed as f64 / secs;
            if files_per_sec > 0.0 {
                let eta = remaining_files as f64 / files_per_sec;
                return (eta.is_finite() && eta >= 0.0).then_some(eta);
            }
        }
        return None;
    }

    Some(0.0)
}

#[allow(clippy::cast_precision_loss)]
fn average_bps(bytes_hashed: u64, duration: Duration) -> f64 {
    if bytes_hashed == 0 {
        return 0.0;
    }
    let secs = duration.as_secs_f64();
    if secs <= 0.0 {
        return 0.0;
    }
    sanitize_non_negative(bytes_hashed as f64 / secs)
}

fn sanitize_non_negative(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

fn duration_to_millis_u64(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    fn snapshot_with(
        phase: ScanProgressPhase,
        state: ScanControlState,
        files_discovered: usize,
        files_completed: usize,
        bytes_total: u64,
        bytes_hashed: u64,
        bytes_skipped: u64,
    ) -> ScanProgressSnapshot {
        ScanProgressSnapshot {
            phase,
            state,
            current_file: Some(String::from("/tmp/sample.bin")),
            files_discovered,
            files_completed,
            files_failed: 0,
            bytes_total,
            bytes_hashed,
            bytes_skipped,
            effective_algorithm: None,
        }
    }

    #[test]
    fn calculator_handles_lifecycle_ema_speed_eta_and_pause_exclusion() {
        let mut calc = ProgressCalculator::new(
            7,
            ScanJobKind::Directory,
            "/data/project",
            HashAlgorithm::Blake3,
        );

        // Preparing & Discovering are indeterminate with 0% and 0 MB/s.
        let prep = calc.sample(
            &snapshot_with(
                ScanProgressPhase::Preparing,
                ScanControlState::Running,
                0,
                0,
                0,
                0,
                0,
            ),
            Duration::from_millis(5),
            Duration::ZERO,
            Duration::ZERO,
        );
        assert_eq!(prep.seq, 0);
        assert!(prep.indeterminate);
        assert_eq!(prep.percent, 0.0);
        assert_eq!(prep.bytes_per_second, 0.0);
        assert_eq!(prep.megabytes_per_second, 0.0);
        assert_eq!(prep.eta_seconds, None);

        let disc = calc.sample(
            &snapshot_with(
                ScanProgressPhase::Discovering,
                ScanControlState::Running,
                42,
                0,
                100_000_000,
                0,
                0,
            ),
            Duration::from_millis(50),
            Duration::ZERO,
            Duration::ZERO,
        );
        assert_eq!(disc.seq, 1);
        assert!(disc.indeterminate);
        assert_eq!(disc.percent, 0.0);
        assert_eq!(disc.files_discovered, 42);
        assert_eq!(disc.eta_seconds, None);

        // Hashing 25 MB out of 100 MB in 250 ms => 100 MB/s, 25%, ETA ~0.75 s.
        let h1 = calc.sample(
            &snapshot_with(
                ScanProgressPhase::Hashing,
                ScanControlState::Running,
                10,
                2,
                100_000_000,
                25_000_000,
                0,
            ),
            Duration::from_millis(300),
            Duration::ZERO,
            Duration::from_millis(250),
        );
        assert_eq!(h1.seq, 2);
        assert!(!h1.indeterminate);
        assert!((h1.percent - 25.0).abs() < 1e-6);
        assert!((h1.megabytes_per_second - 100.0).abs() < 1e-6);
        assert!((h1.eta_seconds.expect("eta during hashing") - 0.75).abs() < 1e-3);

        // Paused: speed drops to 0 and ETA becomes None, without corrupting EMA baseline.
        let paused = calc.sample(
            &snapshot_with(
                ScanProgressPhase::Hashing,
                ScanControlState::Paused,
                10,
                2,
                100_000_000,
                25_000_000,
                0,
            ),
            Duration::from_millis(300),
            Duration::from_secs(10),
            Duration::from_millis(250),
        );
        assert_eq!(paused.state, ScanControlState::Paused);
        assert_eq!(paused.bytes_per_second, 0.0);
        assert_eq!(paused.megabytes_per_second, 0.0);
        assert_eq!(paused.eta_seconds, None);
        assert_eq!(paused.paused_ms, 10_000);

        // Resumed: 25 MB more in next 250 ms active => stays ~100 MB/s despite 10 s pause.
        let h2 = calc.sample(
            &snapshot_with(
                ScanProgressPhase::Hashing,
                ScanControlState::Running,
                10,
                5,
                100_000_000,
                50_000_000,
                0,
            ),
            Duration::from_millis(550),
            Duration::from_secs(10),
            Duration::from_millis(500),
        );
        assert!((h2.percent - 50.0).abs() < 1e-6);
        assert!((h2.megabytes_per_second - 100.0).abs() < 1e-3);
        assert!((h2.eta_seconds.expect("eta after resume") - 0.5).abs() < 1e-3);

        // Finalizing reports 100%, average hashing speed, and no ETA.
        let fin = calc.sample(
            &snapshot_with(
                ScanProgressPhase::Finalizing,
                ScanControlState::Running,
                10,
                10,
                100_000_000,
                100_000_000,
                0,
            ),
            Duration::from_millis(1200),
            Duration::from_secs(10),
            Duration::from_secs(1),
        );
        assert_eq!(fin.percent, 100.0);
        assert_eq!(fin.eta_seconds, None);
        assert!((fin.megabytes_per_second - 100.0).abs() < 1e-6);

        // Completed reports 100%, ETA 0.0, cleared current_file, and average hashing speed.
        let done = calc.finish_completed(
            &snapshot_with(
                ScanProgressPhase::Completed,
                ScanControlState::Running,
                10,
                10,
                100_000_000,
                100_000_000,
                0,
            ),
            Duration::from_millis(1500),
            Duration::from_secs(10),
            Duration::from_secs(1),
        );
        assert!(done.is_terminal());
        assert_eq!(done.percent, 100.0);
        assert_eq!(done.eta_seconds, Some(0.0));
        assert_eq!(done.current_file, None);
        assert!((done.megabytes_per_second - 100.0).abs() < 1e-6);
    }

    #[test]
    fn calculator_handles_zero_byte_files_empty_dirs_skipped_bytes_and_caps() {
        // 1. All-empty files fallback to file count ratio and file-rate ETA.
        let mut empty_files_calc = ProgressCalculator::new(
            1,
            ScanJobKind::Directory,
            "/empty-files",
            HashAlgorithm::Md5,
        );
        let ev = empty_files_calc.sample(
            &snapshot_with(
                ScanProgressPhase::Hashing,
                ScanControlState::Running,
                200,
                50,
                0,
                0,
                0,
            ),
            Duration::from_secs(1),
            Duration::ZERO,
            Duration::from_secs(1),
        );
        assert!(!ev.indeterminate);
        assert!((ev.percent - 25.0).abs() < 1e-6);
        assert_eq!(ev.bytes_per_second, 0.0);
        assert!((ev.eta_seconds.expect("file-rate eta") - 3.0).abs() < 1e-6);

        // 2. Empty directory (0 files, 0 bytes) never produces NaN.
        let mut empty_dir_calc = ProgressCalculator::new(
            2,
            ScanJobKind::Directory,
            "/empty-dir",
            HashAlgorithm::Sha256,
        );
        let empty_ev = empty_dir_calc.sample(
            &snapshot_with(
                ScanProgressPhase::Hashing,
                ScanControlState::Running,
                0,
                0,
                0,
                0,
                0,
            ),
            Duration::from_millis(10),
            Duration::ZERO,
            Duration::from_millis(10),
        );
        assert_eq!(empty_ev.percent, 100.0);
        assert_eq!(empty_ev.eta_seconds, Some(0.0));

        // 3. Bytes reached total while empty files remain -> capped at 99.9%.
        let mut mixed_calc =
            ProgressCalculator::new(3, ScanJobKind::Directory, "/mixed", HashAlgorithm::Blake3);
        let capped = mixed_calc.sample(
            &snapshot_with(
                ScanProgressPhase::Hashing,
                ScanControlState::Running,
                100,
                1,
                10_000_000,
                10_000_000,
                0,
            ),
            Duration::from_millis(100),
            Duration::ZERO,
            Duration::from_millis(100),
        );
        assert!((capped.percent - INCOMPLETE_HASHING_PERCENT_CAP).abs() < 1e-6);

        // 4. Unreadable/skipped bytes contribute to percent without inflating throughput.
        let mut err_calc = ProgressCalculator::new(
            4,
            ScanJobKind::Directory,
            "/partial-err",
            HashAlgorithm::Sha256,
        );
        let partial = err_calc.sample(
            &snapshot_with(
                ScanProgressPhase::Hashing,
                ScanControlState::Running,
                2,
                2,
                10_000_000,
                5_000_000,
                5_000_000,
            ),
            Duration::from_secs(1),
            Duration::ZERO,
            Duration::from_secs(1),
        );
        assert_eq!(partial.percent, 100.0);
        assert!((partial.megabytes_per_second - 5.0).abs() < 1e-6);
    }

    #[test]
    fn calculator_terminal_cancel_and_fail_preserve_progress_and_serde_roundtrip() {
        let mut calc = ProgressCalculator::new(
            9,
            ScanJobKind::SingleFile,
            "/big.iso",
            HashAlgorithm::Sha512,
        );
        let snap = snapshot_with(
            ScanProgressPhase::Hashing,
            ScanControlState::Running,
            1,
            0,
            1_000_000,
            400_000,
            0,
        );

        let cancelled = calc.finish_cancelled(&snap, Duration::from_millis(200), Duration::ZERO);
        assert_eq!(cancelled.phase, ScanProgressPhase::Cancelled);
        assert_eq!(cancelled.state, ScanControlState::Cancelled);
        assert!((cancelled.percent - 40.0).abs() < 1e-6);
        assert_eq!(cancelled.bytes_per_second, 0.0);
        assert_eq!(cancelled.eta_seconds, None);
        assert_eq!(cancelled.error_kind, None);

        let failed = calc.finish_failed(
            &snap,
            Duration::from_millis(250),
            Duration::ZERO,
            "PermissionDenied",
            "Permission denied: /big.iso",
        );
        assert_eq!(failed.phase, ScanProgressPhase::Failed);
        assert!((failed.percent - 40.0).abs() < 1e-6);
        assert_eq!(failed.error_kind.as_deref(), Some("PermissionDenied"));
        assert_eq!(
            failed.error_message.as_deref(),
            Some("Permission denied: /big.iso")
        );

        let json = serde_json::to_string(&failed).expect("serialize ScanProgressEvent");
        let parsed: ScanProgressEvent =
            serde_json::from_str(&json).expect("deserialize ScanProgressEvent");
        assert_eq!(parsed, failed);
    }

    #[test]
    fn clamp_progress_emit_interval_enforces_safe_bounds() {
        assert_eq!(
            clamp_progress_emit_interval(Duration::from_millis(0)),
            MIN_PROGRESS_EMIT_INTERVAL
        );
        assert_eq!(
            clamp_progress_emit_interval(Duration::from_millis(75)),
            Duration::from_millis(75)
        );
        assert_eq!(
            clamp_progress_emit_interval(Duration::from_mins(1)),
            MAX_PROGRESS_EMIT_INTERVAL
        );
    }
}
