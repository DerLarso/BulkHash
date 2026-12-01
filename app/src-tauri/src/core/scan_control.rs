use crate::core::io::bulk_hash_error::BulkHashError;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

const PAUSE_POLL_FALLBACK: Duration = Duration::from_millis(25);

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
}

impl PauseState {
    const fn new() -> Self {
        Self {
            paused: false,
            paused_since: None,
            accumulated_pause: Duration::ZERO,
            paused_waiters: 0,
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
    files_discovered: AtomicUsize,
    files_completed: AtomicUsize,
    bytes_hashed: AtomicU64,
}

impl PauseInner {
    const fn new() -> Self {
        Self {
            state: Mutex::new(PauseState::new()),
            condvar: Condvar::new(),
            waiters_changed: Condvar::new(),
            paused: AtomicBool::new(false),
            files_discovered: AtomicUsize::new(0),
            files_completed: AtomicUsize::new(0),
            bytes_hashed: AtomicU64::new(0),
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, PauseState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn pause(&self) {
        let mut guard = self.lock_state();
        if !guard.paused {
            guard.paused = true;
            guard.paused_since = Some(Instant::now());
            self.paused.store(true, Ordering::Release);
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
        }
    }

    fn reset_all(&self) {
        let mut guard = self.lock_state();
        guard.paused = false;
        guard.paused_since = None;
        guard.accumulated_pause = Duration::ZERO;
        self.paused.store(false, Ordering::Release);
        drop(guard);
        self.reset_progress();
        self.condvar.notify_all();
        self.waiters_changed.notify_all();
    }

    fn reset_progress(&self) {
        self.files_discovered.store(0, Ordering::Relaxed);
        self.files_completed.store(0, Ordering::Relaxed);
        self.bytes_hashed.store(0, Ordering::Relaxed);
    }

    fn toggle_pause(&self) -> bool {
        let mut guard = self.lock_state();
        let now = Instant::now();
        if guard.paused {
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
            true
        }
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
    }

    fn snapshot_clock(&self) -> (Instant, Duration) {
        let guard = self.lock_state();
        let now = Instant::now();
        (now, guard.total_paused_at(now))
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

    pub(crate) fn set_files_discovered(&self, count: usize) {
        self.pause.files_discovered.store(count, Ordering::Relaxed);
    }

    pub(crate) fn inc_files_completed(&self) {
        self.pause.files_completed.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn add_bytes_hashed(&self, bytes: u64) {
        self.pause.bytes_hashed.fetch_add(bytes, Ordering::Relaxed);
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
    pub fn bytes_hashed(&self) -> u64 {
        self.pause.bytes_hashed.load(Ordering::Relaxed)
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

    pub(crate) fn finish(self, control: &ScanControl) -> (Duration, Duration) {
        let (ended_at, paused_at_end) = control.pause.snapshot_clock();
        let wall_elapsed = ended_at.saturating_duration_since(self.started_at);
        let paused_elapsed = paused_at_end.saturating_sub(self.paused_at_start);
        let active_elapsed = wall_elapsed.saturating_sub(paused_elapsed);
        (active_elapsed, paused_elapsed)
    }
}
