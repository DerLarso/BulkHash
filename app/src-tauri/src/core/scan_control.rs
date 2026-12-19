use crate::core::hash_manager::HashAlgorithm;
use crate::core::io::bulk_hash_error::BulkHashError;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

const PAUSE_POLL_FALLBACK: Duration = Duration::from_millis(25);
const UNSET_ALGORITHM_TAG: u8 = u8::MAX;

/// Lifecycle phase of an active or finished scan job.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ScanProgressPhase {
    /// Initializing scan options, validating paths, or loading/decrypting baseline snapshots.
    #[default]
    Preparing,
    /// Walking the filesystem to discover files and collect total byte counts.
    Discovering,
    /// Streaming discovered files through the configured hash algorithm.
    Hashing,
    /// Building directory trees, saving/encrypting `.hashed` archives, or computing diffs/integrity.
    Finalizing,
    /// Scan job completed successfully.
    Completed,
    /// Scan job was cancelled before completion.
    Cancelled,
    /// Scan job terminated due to an error.
    Failed,
}

impl ScanProgressPhase {
    /// Returns the canonical `snake_case` identifier for this phase.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Discovering => "discovering",
            Self::Hashing => "hashing",
            Self::Finalizing => "finalizing",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    /// Returns `true` if this phase represents a terminal job outcome (`completed`, `cancelled`,
    /// or `failed`).
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Failed)
    }

    /// Returns `true` when progress percentage is indeterminate because final file/byte totals
    /// are not yet known (`preparing` or `discovering`).
    #[must_use]
    pub const fn is_indeterminate(self) -> bool {
        matches!(self, Self::Preparing | Self::Discovering)
    }

    const fn to_u8(self) -> u8 {
        match self {
            Self::Preparing => 0,
            Self::Discovering => 1,
            Self::Hashing => 2,
            Self::Finalizing => 3,
            Self::Completed => 4,
            Self::Cancelled => 5,
            Self::Failed => 6,
        }
    }

    const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Discovering,
            2 => Self::Hashing,
            3 => Self::Finalizing,
            4 => Self::Completed,
            5 => Self::Cancelled,
            6 => Self::Failed,
            _ => Self::Preparing,
        }
    }
}

impl fmt::Display for ScanProgressPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

const fn encode_algorithm(algorithm: HashAlgorithm) -> u8 {
    match algorithm {
        HashAlgorithm::Sha256 => 0,
        HashAlgorithm::Sha512 => 1,
        HashAlgorithm::Blake3 => 2,
        HashAlgorithm::Md5 => 3,
        HashAlgorithm::XxHash64 => 4,
        HashAlgorithm::XxHash3 => 5,
        HashAlgorithm::XxHash128 => 6,
    }
}

const fn decode_algorithm(raw: u8) -> Option<HashAlgorithm> {
    match raw {
        0 => Some(HashAlgorithm::Sha256),
        1 => Some(HashAlgorithm::Sha512),
        2 => Some(HashAlgorithm::Blake3),
        3 => Some(HashAlgorithm::Md5),
        4 => Some(HashAlgorithm::XxHash64),
        5 => Some(HashAlgorithm::XxHash3),
        6 => Some(HashAlgorithm::XxHash128),
        _ => None,
    }
}

/// Point-in-time raw progress counters captured from a [`ScanControl`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScanProgressSnapshot {
    pub phase: ScanProgressPhase,
    pub state: ScanControlState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_file: Option<String>,
    pub files_discovered: usize,
    pub files_completed: usize,
    pub files_failed: usize,
    pub bytes_total: u64,
    pub bytes_hashed: u64,
    pub bytes_skipped: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_algorithm: Option<HashAlgorithm>,
}

#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum ScanControlState {
    #[default]
    Running,
    Paused,
    Cancelled,
}

impl fmt::Display for ScanControlState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Running => f.write_str("Running"),
            Self::Paused => f.write_str("Paused"),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

#[derive(Debug)]
struct PauseState {
    paused: bool,
    paused_since: Option<Instant>,
    accumulated_pause: Duration,
    paused_waiters: usize,
    hashing_start: Option<(Instant, Duration)>,
    hashing_end: Option<(Instant, Duration)>,
}

impl PauseState {
    const fn new() -> Self {
        Self {
            paused: false,
            paused_since: None,
            accumulated_pause: Duration::ZERO,
            paused_waiters: 0,
            hashing_start: None,
            hashing_end: None,
        }
    }

    fn total_paused_at(&self, now: Instant) -> Duration {
        let active_pause = self
            .paused_since
            .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        self.accumulated_pause.saturating_add(active_pause)
    }
}

#[derive(Debug)]
pub(crate) struct PauseInner {
    state: Mutex<PauseState>,
    condvar: Condvar,
    waiters_changed: Condvar,
    paused: AtomicBool,
    phase: AtomicU8,
    effective_algorithm: AtomicU8,
    files_discovered: AtomicUsize,
    files_completed: AtomicUsize,
    files_failed: AtomicUsize,
    bytes_total: AtomicU64,
    bytes_hashed: AtomicU64,
    bytes_skipped: AtomicU64,
    sample_current_file: AtomicBool,
    current_file: Mutex<Option<String>>,
    progress_signal: Mutex<u64>,
    progress_notify: Condvar,
}

impl PauseInner {
    const fn new() -> Self {
        Self {
            state: Mutex::new(PauseState::new()),
            condvar: Condvar::new(),
            waiters_changed: Condvar::new(),
            paused: AtomicBool::new(false),
            phase: AtomicU8::new(ScanProgressPhase::Preparing.to_u8()),
            effective_algorithm: AtomicU8::new(UNSET_ALGORITHM_TAG),
            files_discovered: AtomicUsize::new(0),
            files_completed: AtomicUsize::new(0),
            files_failed: AtomicUsize::new(0),
            bytes_total: AtomicU64::new(0),
            bytes_hashed: AtomicU64::new(0),
            bytes_skipped: AtomicU64::new(0),
            sample_current_file: AtomicBool::new(true),
            current_file: Mutex::new(None),
            progress_signal: Mutex::new(0),
            progress_notify: Condvar::new(),
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, PauseState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_current_file(&self) -> MutexGuard<'_, Option<String>> {
        self.current_file
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_progress_signal(&self) -> MutexGuard<'_, u64> {
        self.progress_signal
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn notify_progress(&self) {
        let mut generation = self.lock_progress_signal();
        *generation = generation.wrapping_add(1);
        drop(generation);
        self.progress_notify.notify_all();
    }

    fn pause(&self) {
        let mut guard = self.lock_state();
        let changed = if guard.paused {
            false
        } else {
            guard.paused = true;
            guard.paused_since = Some(Instant::now());
            self.paused.store(true, Ordering::Release);
            true
        };
        drop(guard);
        if changed {
            self.notify_progress();
        }
    }

    fn resume(&self) {
        let mut guard = self.lock_state();
        if guard.paused {
            let now = Instant::now();
            guard.paused = false;
            if let Some(since) = guard.paused_since.take() {
                guard.accumulated_pause = guard
                    .accumulated_pause
                    .saturating_add(now.saturating_duration_since(since));
            }
            self.paused.store(false, Ordering::Release);
            drop(guard);
            self.condvar.notify_all();
            self.waiters_changed.notify_all();
            self.notify_progress();
        }
    }

    fn reset_all(&self) {
        {
            let mut guard = self.lock_state();
            guard.paused = false;
            guard.paused_since = None;
            guard.accumulated_pause = Duration::ZERO;
            guard.hashing_start = None;
            guard.hashing_end = None;
            self.paused.store(false, Ordering::Release);
        }
        self.reset_progress_counters();
        self.condvar.notify_all();
        self.waiters_changed.notify_all();
        self.notify_progress();
    }

    fn reset_progress(&self) {
        {
            let mut guard = self.lock_state();
            guard.hashing_start = None;
            guard.hashing_end = None;
        }
        self.reset_progress_counters();
    }

    fn reset_progress_counters(&self) {
        self.phase
            .store(ScanProgressPhase::Preparing.to_u8(), Ordering::Release);
        self.effective_algorithm
            .store(UNSET_ALGORITHM_TAG, Ordering::Release);
        self.files_discovered.store(0, Ordering::Relaxed);
        self.files_completed.store(0, Ordering::Relaxed);
        self.files_failed.store(0, Ordering::Relaxed);
        self.bytes_total.store(0, Ordering::Relaxed);
        self.bytes_hashed.store(0, Ordering::Relaxed);
        self.bytes_skipped.store(0, Ordering::Relaxed);
        *self.lock_current_file() = None;
        self.sample_current_file.store(true, Ordering::Release);
    }

    fn toggle_pause(&self) -> bool {
        let mut guard = self.lock_state();
        let now = Instant::now();
        let paused_now = if guard.paused {
            guard.paused = false;
            if let Some(since) = guard.paused_since.take() {
                guard.accumulated_pause = guard
                    .accumulated_pause
                    .saturating_add(now.saturating_duration_since(since));
            }
            self.paused.store(false, Ordering::Release);
            drop(guard);
            self.condvar.notify_all();
            self.waiters_changed.notify_all();
            false
        } else {
            guard.paused = true;
            guard.paused_since = Some(now);
            self.paused.store(true, Ordering::Release);
            drop(guard);
            true
        };
        self.notify_progress();
        paused_now
    }

    fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    fn paused_thread_count(&self) -> usize {
        self.lock_state().paused_waiters
    }

    fn wake_all(&self) {
        // Lock and release state before notifying so a worker checking cancellation
        // under the same mutex cannot miss the notification.
        let guard = self.lock_state();
        drop(guard);
        self.condvar.notify_all();
        self.waiters_changed.notify_all();
        self.notify_progress();
    }

    fn snapshot_clock(&self) -> (Instant, Duration) {
        let guard = self.lock_state();
        let now = Instant::now();
        (now, guard.total_paused_at(now))
    }

    fn mark_hashing_started(&self) {
        let mut guard = self.lock_state();
        if guard.hashing_start.is_none() {
            let now = Instant::now();
            let paused = guard.total_paused_at(now);
            guard.hashing_start = Some((now, paused));
        }
    }

    fn mark_hashing_ended(&self) {
        let mut guard = self.lock_state();
        if guard.hashing_start.is_some() && guard.hashing_end.is_none() {
            let now = Instant::now();
            let paused = guard.total_paused_at(now);
            guard.hashing_end = Some((now, paused));
        }
    }

    fn hashing_active_elapsed(&self) -> Duration {
        let guard = self.lock_state();
        let Some((started_at, paused_at_start)) = guard.hashing_start else {
            return Duration::ZERO;
        };
        let (ended_at, paused_at_end) = guard.hashing_end.unwrap_or_else(|| {
            let now = Instant::now();
            (now, guard.total_paused_at(now))
        });
        let wall_elapsed = ended_at.saturating_duration_since(started_at);
        let paused_elapsed = paused_at_end.saturating_sub(paused_at_start);
        wall_elapsed.saturating_sub(paused_elapsed)
    }

    fn set_current_file_string(&self, path: &str) {
        let mut slot = self.lock_current_file();
        match slot.as_mut() {
            Some(existing) => {
                existing.clear();
                existing.push_str(path);
            }
            None => *slot = Some(path.to_owned()),
        }
    }

    fn clear_current_file(&self) {
        *self.lock_current_file() = None;
    }

    fn current_file(&self) -> Option<String> {
        self.lock_current_file().clone()
    }
}

#[derive(Debug, Clone)]
pub struct ScanCancelToken {
    cancelled: Arc<AtomicBool>,
    raw_atomic_exposed: Arc<AtomicBool>,
    pause_waiters: Arc<Mutex<Vec<Weak<PauseInner>>>>,
}

impl Default for ScanCancelToken {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanCancelToken {
    #[must_use]
    pub fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            raw_atomic_exposed: Arc::new(AtomicBool::new(false)),
            pause_waiters: Arc::new(Mutex::new(Vec::new())),
        }
    }

    #[must_use]
    pub fn from_atomic(flag: Arc<AtomicBool>) -> Self {
        Self {
            cancelled: flag,
            raw_atomic_exposed: Arc::new(AtomicBool::new(true)),
            pause_waiters: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.notify_pause_waiters();
    }

    pub fn reset(&self) {
        self.cancelled.store(false, Ordering::Release);
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn as_atomic(&self) -> &AtomicBool {
        if !self.raw_atomic_exposed.swap(true, Ordering::Release) {
            self.notify_pause_waiters();
        }
        &self.cancelled
    }

    #[must_use]
    pub fn clone_atomic(&self) -> Arc<AtomicBool> {
        if !self.raw_atomic_exposed.swap(true, Ordering::Release) {
            self.notify_pause_waiters();
        }
        Arc::clone(&self.cancelled)
    }

    fn is_raw_atomic_exposed(&self) -> bool {
        self.raw_atomic_exposed.load(Ordering::Acquire)
    }

    pub(crate) fn register_pause_waiter(&self, pause: &Arc<PauseInner>) {
        let mut waiters = self
            .pause_waiters
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let candidate = Arc::downgrade(pause);
        let mut already_registered = false;
        waiters.retain(|existing| {
            if existing.strong_count() == 0 {
                return false;
            }
            if Weak::ptr_eq(existing, &candidate) {
                already_registered = true;
            }
            true
        });
        if !already_registered {
            waiters.push(candidate);
        }
    }

    pub(crate) fn unregister_pause_waiter(&self, pause: &Arc<PauseInner>) {
        let mut waiters = self
            .pause_waiters
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let target = Arc::downgrade(pause);
        waiters.retain(|existing| existing.strong_count() > 0 && !Weak::ptr_eq(existing, &target));
    }

    fn notify_pause_waiters(&self) {
        let live_waiters: Vec<Arc<PauseInner>> = {
            let mut waiters = self
                .pause_waiters
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let mut live = Vec::with_capacity(waiters.len());
            waiters.retain(|weak| {
                if let Some(strong) = weak.upgrade() {
                    live.push(strong);
                    true
                } else {
                    false
                }
            });
            live
        };

        for pause in live_waiters {
            pause.wake_all();
        }
    }
}

impl From<Arc<AtomicBool>> for ScanCancelToken {
    fn from(flag: Arc<AtomicBool>) -> Self {
        Self::from_atomic(flag)
    }
}

impl AsRef<AtomicBool> for ScanCancelToken {
    fn as_ref(&self) -> &AtomicBool {
        self.as_atomic()
    }
}

#[derive(Debug, Clone)]
pub struct ScanControl {
    cancel_token: ScanCancelToken,
    pause: Arc<PauseInner>,
}

impl Default for ScanControl {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanControl {
    #[must_use]
    pub fn new() -> Self {
        Self::with_cancel_token(ScanCancelToken::new())
    }

    #[must_use]
    pub fn with_cancel_token(cancel_token: impl Into<ScanCancelToken>) -> Self {
        let cancel_token = cancel_token.into();
        let pause = Arc::new(PauseInner::new());
        cancel_token.register_pause_waiter(&pause);
        Self {
            cancel_token,
            pause,
        }
    }

    pub fn set_cancel_token(&mut self, cancel_token: impl Into<ScanCancelToken>) {
        self.cancel_token.unregister_pause_waiter(&self.pause);
        let cancel_token = cancel_token.into();
        cancel_token.register_pause_waiter(&self.pause);
        self.cancel_token = cancel_token;
        if self.cancel_token.is_cancelled() {
            self.pause.wake_all();
        }
    }

    pub fn pause(&self) {
        self.pause.pause();
    }

    pub fn resume(&self) {
        self.pause.resume();
    }

    pub fn toggle_pause(&self) -> bool {
        self.pause.toggle_pause()
    }

    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.pause.is_paused()
    }

    pub fn cancel(&self) {
        self.cancel_token.cancel();
    }

    pub fn reset_cancel(&self) {
        self.cancel_token.reset();
    }

    pub fn reset(&self) {
        self.cancel_token.reset();
        self.pause.reset_all();
    }

    pub(crate) fn reset_progress(&self) {
        self.pause.reset_progress();
    }

    pub(crate) fn set_phase(&self, phase: ScanProgressPhase) {
        let new_raw = phase.to_u8();
        let prev = self.pause.phase.swap(new_raw, Ordering::AcqRel);
        if prev != new_raw {
            match phase {
                ScanProgressPhase::Hashing => {
                    self.pause.mark_hashing_started();
                    self.pause.clear_current_file();
                    self.pause
                        .sample_current_file
                        .store(true, Ordering::Release);
                }
                ScanProgressPhase::Discovering => {
                    self.pause.clear_current_file();
                    self.pause
                        .sample_current_file
                        .store(true, Ordering::Release);
                }
                ScanProgressPhase::Finalizing
                | ScanProgressPhase::Completed
                | ScanProgressPhase::Cancelled
                | ScanProgressPhase::Failed => {
                    self.pause.mark_hashing_ended();
                    self.pause.clear_current_file();
                }
                ScanProgressPhase::Preparing => {}
            }
            self.pause.notify_progress();
        }
    }

    #[must_use]
    pub fn hashing_active_elapsed(&self) -> Duration {
        self.pause.hashing_active_elapsed()
    }

    pub(crate) fn set_effective_algorithm(&self, algorithm: HashAlgorithm) {
        self.pause
            .effective_algorithm
            .store(encode_algorithm(algorithm), Ordering::Release);
    }

    pub(crate) fn set_files_discovered(&self, count: usize) {
        self.pause.files_discovered.store(count, Ordering::Relaxed);
    }

    pub(crate) fn record_file_discovered(&self, size: u64) {
        self.pause.files_discovered.fetch_add(1, Ordering::Relaxed);
        self.pause.bytes_total.fetch_add(size, Ordering::Relaxed);
    }

    pub(crate) fn set_bytes_total(&self, bytes: u64) {
        self.pause.bytes_total.store(bytes, Ordering::Relaxed);
    }

    pub(crate) fn inc_files_completed(&self) {
        self.pause.files_completed.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn inc_files_failed(&self) {
        self.pause.files_failed.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn record_file_failed(&self) {
        self.pause.files_completed.fetch_add(1, Ordering::Relaxed);
        self.pause.files_failed.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn add_bytes_hashed(&self, bytes: u64) {
        self.pause.bytes_hashed.fetch_add(bytes, Ordering::Relaxed);
    }

    pub(crate) fn add_bytes_skipped(&self, bytes: u64) {
        if bytes > 0 {
            self.pause.bytes_skipped.fetch_add(bytes, Ordering::Relaxed);
        }
    }

    /// Lock-free check indicating whether a worker should capture the current file path for the
    /// next progress update.
    #[inline]
    pub(crate) fn wants_current_file_sample(&self) -> bool {
        self.pause.sample_current_file.load(Ordering::Relaxed)
    }

    /// Captures `path` as the currently active file if a progress sample is pending, claiming the
    /// sample slot atomically so concurrent Rayon workers never contend on the mutex.
    #[inline]
    pub(crate) fn try_set_current_file(&self, path: &str) {
        if self
            .pause
            .sample_current_file
            .compare_exchange(true, false, Ordering::AcqRel, Ordering::Relaxed)
            .is_ok()
        {
            self.pause.set_current_file_string(path);
        }
    }

    /// Unconditionally sets `current_file` (used for single-file scans where contention is absent).
    pub(crate) fn set_current_file(&self, path: &str) {
        self.pause.set_current_file_string(path);
        self.pause
            .sample_current_file
            .store(false, Ordering::Release);
    }

    /// Arms the lock-free sampler so the next file/directory visited by a worker refreshes
    /// `current_file`.
    pub(crate) fn request_current_file_sample(&self) {
        self.pause
            .sample_current_file
            .store(true, Ordering::Release);
    }

    pub(crate) fn notify_progress(&self) {
        self.pause.notify_progress();
    }

    pub(crate) fn progress_generation(&self) -> u64 {
        *self.pause.lock_progress_signal()
    }

    pub(crate) fn wait_for_progress_signal(
        &self,
        last_gen: u64,
        stop_flag: &AtomicBool,
        timeout: Option<Duration>,
    ) -> u64 {
        let mut guard = self.pause.lock_progress_signal();
        if stop_flag.load(Ordering::Acquire) || *guard != last_gen {
            return *guard;
        }

        let deadline = timeout.and_then(|dur| Instant::now().checked_add(dur));
        let poll_raw_cancel = self.cancel_token.is_raw_atomic_exposed();

        while *guard == last_gen && !stop_flag.load(Ordering::Acquire) {
            if poll_raw_cancel && self.is_cancelled() {
                break;
            }
            let wait_slice = match deadline {
                Some(dl) => {
                    let remaining = dl.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        break;
                    }
                    if poll_raw_cancel {
                        remaining.min(PAUSE_POLL_FALLBACK)
                    } else {
                        remaining
                    }
                }
                None if poll_raw_cancel => PAUSE_POLL_FALLBACK,
                None => {
                    guard = self
                        .pause
                        .progress_notify
                        .wait(guard)
                        .unwrap_or_else(PoisonError::into_inner);
                    continue;
                }
            };

            let (next_guard, wait_res) = self
                .pause
                .progress_notify
                .wait_timeout(guard, wait_slice)
                .unwrap_or_else(PoisonError::into_inner);
            guard = next_guard;
            if wait_res.timed_out() && deadline.is_some_and(|dl| Instant::now() >= dl) {
                break;
            }
        }

        *guard
    }

    #[must_use]
    pub fn phase(&self) -> ScanProgressPhase {
        ScanProgressPhase::from_u8(self.pause.phase.load(Ordering::Acquire))
    }

    #[must_use]
    pub fn effective_algorithm(&self) -> Option<HashAlgorithm> {
        decode_algorithm(self.pause.effective_algorithm.load(Ordering::Acquire))
    }

    #[must_use]
    pub fn current_file(&self) -> Option<String> {
        self.pause.current_file()
    }

    #[must_use]
    pub fn files_discovered(&self) -> usize {
        self.pause.files_discovered.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn files_completed(&self) -> usize {
        self.pause.files_completed.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn files_failed(&self) -> usize {
        self.pause.files_failed.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn bytes_total(&self) -> u64 {
        self.pause.bytes_total.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn bytes_hashed(&self) -> u64 {
        self.pause.bytes_hashed.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn bytes_skipped(&self) -> u64 {
        self.pause.bytes_skipped.load(Ordering::Relaxed)
    }

    /// Captures a point-in-time [`ScanProgressSnapshot`] of all live counters, phase, control
    /// state, and sampled current file path.
    #[must_use]
    pub fn progress_snapshot(&self) -> ScanProgressSnapshot {
        ScanProgressSnapshot {
            phase: self.phase(),
            state: self.state(),
            current_file: self.current_file(),
            files_discovered: self.files_discovered(),
            files_completed: self.files_completed(),
            files_failed: self.files_failed(),
            bytes_total: self.bytes_total(),
            bytes_hashed: self.bytes_hashed(),
            bytes_skipped: self.bytes_skipped(),
            effective_algorithm: self.effective_algorithm(),
        }
    }

    /// Mirrors a remote [`ScanProgressSnapshot`] (for example from a read-only elevated scan
    /// worker) into this controller's live counters and wakes progress listeners.
    pub fn apply_progress_snapshot(&self, snapshot: &ScanProgressSnapshot) {
        // Update counters, current file, and algorithm BEFORE publishing the new phase so readers
        // never observe a new phase (e.g. `Completed` / `Hashing`) paired with stale counters.
        self.pause
            .files_discovered
            .store(snapshot.files_discovered, Ordering::Relaxed);
        self.pause
            .files_completed
            .store(snapshot.files_completed, Ordering::Relaxed);
        self.pause
            .files_failed
            .store(snapshot.files_failed, Ordering::Relaxed);
        self.pause
            .bytes_total
            .store(snapshot.bytes_total, Ordering::Relaxed);
        self.pause
            .bytes_hashed
            .store(snapshot.bytes_hashed, Ordering::Relaxed);
        self.pause
            .bytes_skipped
            .store(snapshot.bytes_skipped, Ordering::Relaxed);
        if let Some(ref file) = snapshot.current_file {
            self.pause.set_current_file_string(file);
        } else {
            self.pause.clear_current_file();
        }
        if let Some(alg) = snapshot.effective_algorithm {
            self.pause
                .effective_algorithm
                .store(encode_algorithm(alg), Ordering::Release);
        }

        let new_raw = snapshot.phase.to_u8();
        let prev = self.pause.phase.swap(new_raw, Ordering::AcqRel);
        if prev != new_raw {
            match snapshot.phase {
                ScanProgressPhase::Hashing => {
                    self.pause.mark_hashing_started();
                    self.pause
                        .sample_current_file
                        .store(true, Ordering::Release);
                }
                ScanProgressPhase::Discovering => {
                    self.pause
                        .sample_current_file
                        .store(true, Ordering::Release);
                }
                ScanProgressPhase::Finalizing
                | ScanProgressPhase::Completed
                | ScanProgressPhase::Cancelled
                | ScanProgressPhase::Failed => {
                    self.pause.mark_hashing_ended();
                }
                ScanProgressPhase::Preparing => {}
            }
        }
        self.pause.notify_progress();
    }

    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancel_token.is_cancelled()
    }

    #[must_use]
    pub fn state(&self) -> ScanControlState {
        if self.is_cancelled() {
            ScanControlState::Cancelled
        } else if self.is_paused() {
            ScanControlState::Paused
        } else {
            ScanControlState::Running
        }
    }

    #[must_use]
    pub fn cancel_token(&self) -> ScanCancelToken {
        self.cancel_token.clone()
    }

    #[must_use]
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.cancel_token.clone_atomic()
    }

    #[must_use]
    pub fn as_cancel_atomic(&self) -> &AtomicBool {
        self.cancel_token.as_atomic()
    }

    #[must_use]
    pub fn paused_thread_count(&self) -> usize {
        self.pause.paused_thread_count()
    }

    #[must_use]
    pub fn wait_for_paused_threads(&self, min_threads: usize, timeout: Duration) -> bool {
        let deadline = Instant::now().checked_add(timeout);
        let mut guard = self.pause.lock_state();

        while guard.paused && !self.is_cancelled() && guard.paused_waiters < min_threads {
            let remaining = match deadline {
                Some(dl) => dl.saturating_duration_since(Instant::now()),
                None => PAUSE_POLL_FALLBACK,
            };
            if remaining.is_zero() {
                break;
            }
            let wait_slice = if self.cancel_token.is_raw_atomic_exposed() {
                remaining.min(PAUSE_POLL_FALLBACK)
            } else {
                remaining
            };
            let (next_guard, _) = self
                .pause
                .waiters_changed
                .wait_timeout(guard, wait_slice)
                .unwrap_or_else(PoisonError::into_inner);
            guard = next_guard;
        }

        guard.paused && !self.is_cancelled() && guard.paused_waiters >= min_threads
    }

    /// Checks whether the scan has been cancelled or paused, blocking while paused until resumed
    /// or cancelled.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::ScanCancelled`] if the scan is cancelled before or during a pause.
    #[inline]
    pub fn checkpoint(&self) -> Result<(), BulkHashError> {
        if self.is_cancelled() {
            return Err(BulkHashError::ScanCancelled);
        }
        if !self.is_paused() {
            return Ok(());
        }
        self.wait_while_paused()
    }

    #[cold]
    fn wait_while_paused(&self) -> Result<(), BulkHashError> {
        let mut guard = self.pause.lock_state();
        let mut counted = false;

        while guard.paused && !self.is_cancelled() {
            if !counted {
                guard.paused_waiters = guard.paused_waiters.saturating_add(1);
                counted = true;
                self.pause.waiters_changed.notify_all();
            }

            guard = if self.cancel_token.is_raw_atomic_exposed() {
                let (next_guard, _) = self
                    .pause
                    .condvar
                    .wait_timeout(guard, PAUSE_POLL_FALLBACK)
                    .unwrap_or_else(PoisonError::into_inner);
                next_guard
            } else {
                self.pause
                    .condvar
                    .wait(guard)
                    .unwrap_or_else(PoisonError::into_inner)
            };
        }

        if counted {
            guard.paused_waiters = guard.paused_waiters.saturating_sub(1);
            self.pause.waiters_changed.notify_all();
        }

        drop(guard);

        if self.is_cancelled() {
            Err(BulkHashError::ScanCancelled)
        } else {
            Ok(())
        }
    }

    pub(crate) fn start_timer(&self) -> ScanTimer {
        ScanTimer::start(self)
    }
}

impl From<ScanCancelToken> for ScanControl {
    fn from(cancel_token: ScanCancelToken) -> Self {
        Self::with_cancel_token(cancel_token)
    }
}

impl From<Arc<AtomicBool>> for ScanControl {
    fn from(flag: Arc<AtomicBool>) -> Self {
        Self::with_cancel_token(flag)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ScanTimer {
    started_at: Instant,
    paused_at_start: Duration,
}

impl ScanTimer {
    pub(crate) fn start(control: &ScanControl) -> Self {
        let (started_at, paused_at_start) = control.pause.snapshot_clock();
        Self {
            started_at,
            paused_at_start,
        }
    }

    pub(crate) fn elapsed(&self, control: &ScanControl) -> (Duration, Duration) {
        let (now, paused_now) = control.pause.snapshot_clock();
        let wall_elapsed = now.saturating_duration_since(self.started_at);
        let paused_elapsed = paused_now.saturating_sub(self.paused_at_start);
        let active_elapsed = wall_elapsed.saturating_sub(paused_elapsed);
        (active_elapsed, paused_elapsed)
    }

    pub(crate) fn finish(self, control: &ScanControl) -> (Duration, Duration) {
        self.elapsed(control)
    }
}
