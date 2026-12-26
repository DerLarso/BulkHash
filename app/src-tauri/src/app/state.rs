use crate::app::{
    commands::dialog::DialogBackend,
    events::{DEFAULT_PROGRESS_EMIT_INTERVAL, clamp_progress_emit_interval},
    file_association::{
        FileAssociationBackend, FileOpenSource, OpenedFileEntry, classify_opened_path,
    },
    info::{
        AppDirectories, AppIdentity, AppInfo, AppStatus, FormatCapabilities, PlatformInfo,
        ProcessCpuSampler, ProcessIoSampler, current_process_memory_bytes,
    },
    notifications::{
        NotificationBackend, NotificationSettings, clamp_notification_min_duration_ms,
    },
    settings::{
        AppSettings, RecentFileEntry, SettingsLoadOutcome, load_settings_from_path,
        save_settings_to_path,
    },
};
use crate::core::{
    diff::{FileStatusCounts, FolderStatus, FolderStatusCounts, TreeDiff, WarningSeverity},
    hash_manager::HashAlgorithm,
    io::{
        bulk_hash_error::BulkHashError,
        compression::CompressionLevel,
        directory_node::{DirectoryNode, DirectoryTreeCounts},
        meta_data::MetaData,
    },
    scan_control::{ScanControl, ScanControlState, ScanProgressPhase},
    structs::bulk_hash_file_struct::BulkHashFileStruct,
};
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};
use std::time::{Duration, Instant};

/// Category of an active scan or verification operation tracked by [`AppState`].
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ScanJobKind {
    #[default]
    Directory,
    SingleFile,
    LiveCompare,
    IntegrityCheck,
}

impl ScanJobKind {
    /// Returns the canonical `snake_case` identifier for this job kind.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Directory => "directory",
            Self::SingleFile => "single_file",
            Self::LiveCompare => "live_compare",
            Self::IntegrityCheck => "integrity_check",
        }
    }
}

impl fmt::Display for ScanJobKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Serializable summary of an active scan job managed by [`AppState`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActiveScanSummary {
    pub job_id: u64,
    pub kind: ScanJobKind,
    pub target_path: String,
    pub algorithm: HashAlgorithm,
    #[serde(default)]
    pub phase: ScanProgressPhase,
    pub state: ScanControlState,
    pub started_at_utc: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_file: Option<String>,
    #[serde(default)]
    pub files_discovered: usize,
    #[serde(default)]
    pub files_completed: usize,
    #[serde(default)]
    pub files_failed: usize,
    #[serde(default)]
    pub bytes_total: u64,
    #[serde(default)]
    pub bytes_hashed: u64,
}

/// Serializable summary of a `.hashed` snapshot currently loaded in [`AppState`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LoadedSnapshotSummary {
    pub snapshot_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    pub opened_at_utc: DateTime<Utc>,
    pub files_hashed: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algorithm: Option<HashAlgorithm>,
    pub encrypted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compression_level: Option<CompressionLevel>,
    pub version: usize,
    pub was_migrated: bool,
    /// Hex SHA-256 digest of the snapshot's plaintext `tree.json` payload.
    pub tree_hash: String,
}

/// Precomputed per-directory subtree counts for a loaded snapshot, enabling $O(1)$ lookups
/// during lazy directory browsing and snapshot detail inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotSubtreeIndex {
    root: DirectoryTreeCounts,
    by_path: HashMap<String, DirectoryTreeCounts>,
}

impl SnapshotSubtreeIndex {
    /// Computes subtree counts for `root` and every descendant directory in a single stack-safe
    /// iterative pass (BFS discovery followed by bottom-up reverse accumulation).
    #[must_use]
    pub fn build(root: &DirectoryNode) -> Self {
        struct Frame<'a> {
            node: &'a DirectoryNode,
            rel_path: String,
            parent_idx: Option<usize>,
            counts: DirectoryTreeCounts,
        }

        let mut frames = vec![Frame {
            node: root,
            rel_path: String::new(),
            parent_idx: None,
            counts: direct_file_counts(root),
        }];

        let mut cursor = 0usize;
        while cursor < frames.len() {
            let node = frames[cursor].node;
            if !node.sub_directories.is_empty() {
                let parent_path = frames[cursor].rel_path.clone();
                frames.reserve(node.sub_directories.len());
                for (name, child) in &node.sub_directories {
                    let child_rel = if parent_path.is_empty() {
                        name.clone()
                    } else {
                        let mut combined =
                            String::with_capacity(parent_path.len() + 1 + name.len());
                        combined.push_str(&parent_path);
                        combined.push('/');
                        combined.push_str(name);
                        combined
                    };
                    frames.push(Frame {
                        node: child,
                        rel_path: child_rel,
                        parent_idx: Some(cursor),
                        counts: direct_file_counts(child),
                    });
                }
            }
            cursor += 1;
        }

        for idx in (1..frames.len()).rev() {
            let child_counts = frames[idx].counts;
            if let Some(parent_idx) = frames[idx].parent_idx {
                accumulate_counts(&mut frames[parent_idx].counts, child_counts);
            }
        }

        let root_counts = frames[0].counts;
        let mut by_path = HashMap::with_capacity(frames.len().saturating_sub(1));
        for frame in frames.into_iter().skip(1) {
            by_path.insert(frame.rel_path, frame.counts);
        }

        Self {
            root: root_counts,
            by_path,
        }
    }

    /// Returns aggregate file counts and byte totals for the snapshot root in $O(1)$ time.
    #[must_use]
    pub const fn root_counts(&self) -> DirectoryTreeCounts {
        self.root
    }

    /// Looks up precomputed subtree counts for a canonical `/`-separated relative directory path
    /// (`""` for root) in $O(1)$ time.
    #[must_use]
    pub fn get(&self, relative_path: &str) -> Option<DirectoryTreeCounts> {
        if relative_path.is_empty() {
            Some(self.root)
        } else {
            self.by_path.get(relative_path).copied()
        }
    }
}

fn direct_file_counts(node: &DirectoryNode) -> DirectoryTreeCounts {
    let mut counts = DirectoryTreeCounts {
        file_count: node.files.len(),
        ..DirectoryTreeCounts::default()
    };
    for entry in node.files.values() {
        if let Some(size) = entry.size {
            counts.total_size = counts.total_size.saturating_add(size);
            if entry.is_ok() {
                counts.hashed_size = counts.hashed_size.saturating_add(size);
            }
        }
        if entry.is_ok() {
            counts.hashed_file_count = counts.hashed_file_count.saturating_add(1);
        } else {
            counts.error_count = counts.error_count.saturating_add(1);
        }
    }
    counts
}

const fn accumulate_counts(target: &mut DirectoryTreeCounts, child: DirectoryTreeCounts) {
    target.file_count = target.file_count.saturating_add(child.file_count);
    target.hashed_file_count = target.hashed_file_count.saturating_add(child.hashed_file_count);
    target.error_count = target.error_count.saturating_add(child.error_count);
    target.total_size = target.total_size.saturating_add(child.total_size);
    target.hashed_size = target.hashed_size.saturating_add(child.hashed_size);
}

/// Serializable summary of a [`TreeDiff`] session currently held in [`AppState`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LoadedDiffSummary {
    pub diff_id: u64,
    pub created_at_utc: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_label: Option<String>,
    pub left_root_name: String,
    pub right_root_name: String,
    pub is_live_comparison: bool,
    #[serde(default)]
    pub has_live_snapshot: bool,
    pub is_identical: bool,
    pub truncated: bool,
    pub root_status: FolderStatus,
    pub file_counts: FileStatusCounts,
    pub directory_counts: FolderStatusCounts,
    pub warning_count: usize,
    pub critical_warning_count: usize,
}

#[derive(Debug)]
struct ActiveScanRecord {
    job_id: u64,
    kind: ScanJobKind,
    target_path: String,
    algorithm: HashAlgorithm,
    control: ScanControl,
    started_at_utc: DateTime<Utc>,
}

impl ActiveScanRecord {
    fn summary(&self) -> ActiveScanSummary {
        let snapshot = self.control.progress_snapshot();
        ActiveScanSummary {
            job_id: self.job_id,
            kind: self.kind,
            target_path: self.target_path.clone(),
            algorithm: snapshot.effective_algorithm.unwrap_or(self.algorithm),
            phase: snapshot.phase,
            state: snapshot.state,
            started_at_utc: self.started_at_utc,
            current_file: snapshot.current_file,
            files_discovered: snapshot.files_discovered,
            files_completed: snapshot.files_completed,
            files_failed: snapshot.files_failed,
            bytes_total: snapshot.bytes_total,
            bytes_hashed: snapshot.bytes_hashed,
        }
    }
}

#[derive(Debug)]
struct ScanRegistry {
    next_job_id: u64,
    jobs: BTreeMap<u64, ActiveScanRecord>,
}

impl ScanRegistry {
    const fn new() -> Self {
        Self {
            next_job_id: 1,
            jobs: BTreeMap::new(),
        }
    }
}

/// Maximum number of loaded snapshots kept simultaneously in session memory (oldest evicted first).
pub const MAX_LOADED_SNAPSHOTS: usize = 64;
/// Maximum number of loaded diff sessions kept simultaneously in session memory (oldest evicted first).
pub const MAX_LOADED_DIFFS: usize = 32;
/// Maximum number of pending external file-open entries queued for frontend consumption.
pub const MAX_PENDING_OPEN_FILES: usize = 256;

const MAX_SNAPSHOT_UPDATE_ATTEMPTS: usize = 8;

#[derive(Debug)]
struct LoadedSnapshotRecord {
    snapshot_id: u64,
    revision: u64,
    source_path: Option<PathBuf>,
    opened_at_utc: DateTime<Utc>,
    snapshot: Arc<BulkHashFileStruct>,
    subtree_index: Arc<SnapshotSubtreeIndex>,
}

impl LoadedSnapshotRecord {
    fn summary(&self) -> LoadedSnapshotSummary {
        let meta = self.snapshot.get_meta();
        LoadedSnapshotSummary {
            snapshot_id: self.snapshot_id,
            source_path: self
                .source_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            opened_at_utc: self.opened_at_utc,
            files_hashed: meta.get_files_hashed(),
            total_size: meta.get_total_size(),
            algorithm: meta.get_algorithm(),
            encrypted: self.snapshot.is_encrypted(),
            compression_level: self.snapshot.get_compression_level(),
            version: meta.get_version(),
            was_migrated: self.snapshot.was_migrated(),
            tree_hash: self.snapshot.get_hash().to_owned(),
        }
    }
}

#[derive(Debug)]
struct SnapshotStore {
    next_snapshot_id: u64,
    entries: BTreeMap<u64, LoadedSnapshotRecord>,
}

impl SnapshotStore {
    const fn new() -> Self {
        Self {
            next_snapshot_id: 1,
            entries: BTreeMap::new(),
        }
    }
}

fn count_critical_warnings(diff: &TreeDiff) -> usize {
    diff.warnings()
        .iter()
        .filter(|warning| warning.severity == WarningSeverity::Critical)
        .count()
}

fn build_diff_summary(
    diff_id: u64,
    created_at_utc: DateTime<Utc>,
    left_label: Option<String>,
    right_label: Option<String>,
    is_live_comparison: bool,
    has_live_snapshot: bool,
    diff: &TreeDiff,
    critical_warning_count: usize,
) -> LoadedDiffSummary {
    LoadedDiffSummary {
        diff_id,
        created_at_utc,
        left_label,
        right_label,
        left_root_name: diff.left_info().root_name.clone(),
        right_root_name: diff.right_info().root_name.clone(),
        is_live_comparison,
        has_live_snapshot,
        is_identical: diff.is_identical(),
        truncated: diff.is_truncated(),
        root_status: diff.root_status(),
        file_counts: diff.status_counts(),
        directory_counts: diff.directory_status_counts(),
        warning_count: diff.warnings().len(),
        critical_warning_count,
    }
}

#[derive(Debug)]
struct LoadedDiffRecord {
    revision: u64,
    diff: Arc<TreeDiff>,
    live_snapshot: Option<Arc<BulkHashFileStruct>>,
    summary: LoadedDiffSummary,
}

impl LoadedDiffRecord {
    fn summary(&self) -> LoadedDiffSummary {
        self.summary.clone()
    }
}

#[derive(Debug)]
struct DiffStore {
    next_diff_id: u64,
    entries: BTreeMap<u64, LoadedDiffRecord>,
}

impl DiffStore {
    const fn new() -> Self {
        Self {
            next_diff_id: 1,
            entries: BTreeMap::new(),
        }
    }
}

#[derive(Debug)]
struct AppRuntimeMetadata {
    initialized: bool,
    identity: AppIdentity,
    directories: AppDirectories,
    custom_titlebar_active: bool,
}

impl AppRuntimeMetadata {
    fn new() -> Self {
        Self {
            initialized: false,
            identity: AppIdentity::from_cargo_metadata(),
            directories: AppDirectories::default(),
            custom_titlebar_active: PlatformInfo::is_custom_titlebar_supported(),
        }
    }
}

/// RAII handle for an active scan registered in [`AppState`].
///
/// Automatically removes the scan job from [`AppState`] when dropped (including on early returns
/// or thread panics), preventing leaked active-scan entries.
#[derive(Debug)]
pub struct ActiveScanGuard {
    job_id: u64,
    control: ScanControl,
    registry: Weak<Mutex<ScanRegistry>>,
    finished: bool,
}

impl ActiveScanGuard {
    /// Returns the unique job identifier assigned by [`AppState`].
    #[must_use]
    pub const fn job_id(&self) -> u64 {
        self.job_id
    }

    /// Returns a cloned [`ScanControl`] handle linked to this scan job.
    #[must_use]
    pub fn control(&self) -> ScanControl {
        self.control.clone()
    }

    /// Returns a reference to this scan job's [`ScanControl`].
    #[must_use]
    pub const fn control_ref(&self) -> &ScanControl {
        &self.control
    }

    /// Returns `true` if cancellation has been requested for this job.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.control.is_cancelled()
    }

    /// Explicitly marks the scan job finished and removes it from [`AppState`].
    pub fn finish(mut self) {
        self.unregister();
    }

    fn unregister(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        if let Some(registry) = self.registry.upgrade() {
            let mut guard = registry.lock().unwrap_or_else(PoisonError::into_inner);
            guard.jobs.remove(&self.job_id);
        }
    }
}

impl Drop for ActiveScanGuard {
    fn drop(&mut self) {
        self.unregister();
    }
}

/// Central thread-safe managed state for the `BulkHash` Tauri desktop application.
///
/// Registered with Tauri via `Builder::manage` during startup and accessed by IPC commands and
/// window/application lifecycle hooks via `tauri::State<'_, AppState>`.
#[derive(Debug)]
pub struct AppState {
    started_at: Instant,
    shutting_down: AtomicBool,
    progress_emit_interval_ms: AtomicU64,
    metadata: RwLock<AppRuntimeMetadata>,
    scans: Arc<Mutex<ScanRegistry>>,
    snapshots: Mutex<SnapshotStore>,
    diffs: Mutex<DiffStore>,
    diff_reclassify_lock: Mutex<()>,
    pending_open_files: Mutex<Vec<OpenedFileEntry>>,
    dialog_backend: RwLock<Option<Arc<dyn DialogBackend>>>,
    file_association_backend: RwLock<Option<Arc<dyn FileAssociationBackend>>>,
    settings: RwLock<AppSettings>,
    settings_path: RwLock<Option<PathBuf>>,
    settings_persist_lock: Mutex<()>,
    notification_backend: RwLock<Option<Arc<dyn NotificationBackend>>>,
    main_window_focused: RwLock<Option<bool>>,
    next_notification_id: AtomicI32,
    cpu_sampler: Mutex<ProcessCpuSampler>,
    io_sampler: Mutex<ProcessIoSampler>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    /// Creates a fresh uninitialized [`AppState`] instance ready to be managed by Tauri.
    #[must_use]
    pub fn new() -> Self {
        let default_interval_ms =
            u64::try_from(DEFAULT_PROGRESS_EMIT_INTERVAL.as_millis()).unwrap_or(100);
        Self {
            started_at: Instant::now(),
            shutting_down: AtomicBool::new(false),
            progress_emit_interval_ms: AtomicU64::new(default_interval_ms),
            metadata: RwLock::new(AppRuntimeMetadata::new()),
            scans: Arc::new(Mutex::new(ScanRegistry::new())),
            snapshots: Mutex::new(SnapshotStore::new()),
            diffs: Mutex::new(DiffStore::new()),
            diff_reclassify_lock: Mutex::new(()),
            pending_open_files: Mutex::new(Vec::new()),
            dialog_backend: RwLock::new(None),
            file_association_backend: RwLock::new(None),
            settings: RwLock::new(AppSettings::default()),
            settings_path: RwLock::new(None),
            settings_persist_lock: Mutex::new(()),
            notification_backend: RwLock::new(None),
            main_window_focused: RwLock::new(None),
            next_notification_id: AtomicI32::new(1),
            cpu_sampler: Mutex::new(ProcessCpuSampler::new()),
            io_sampler: Mutex::new(ProcessIoSampler::new()),
        }
    }

    /// Installs an optional custom [`DialogBackend`] override (used by automated tests to intercept
    /// native OS file dialogs deterministically).
    #[must_use]
    pub fn with_dialog_backend(self, backend: Arc<dyn DialogBackend>) -> Self {
        self.set_dialog_backend(Some(backend));
        self
    }

    /// Replaces or clears the optional [`DialogBackend`] override.
    pub fn set_dialog_backend(&self, backend: Option<Arc<dyn DialogBackend>>) {
        *self
            .dialog_backend
            .write()
            .unwrap_or_else(PoisonError::into_inner) = backend;
    }

    /// Returns the currently installed [`DialogBackend`] override, if any.
    #[must_use]
    pub fn dialog_backend(&self) -> Option<Arc<dyn DialogBackend>> {
        self.dialog_backend
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Installs an optional custom [`FileAssociationBackend`] override (used by automated tests to
    /// exercise file-association IPC commands without mutating the host desktop or registry).
    #[must_use]
    pub fn with_file_association_backend(self, backend: Arc<dyn FileAssociationBackend>) -> Self {
        self.set_file_association_backend(Some(backend));
        self
    }

    /// Replaces or clears the optional [`FileAssociationBackend`] override.
    pub fn set_file_association_backend(&self, backend: Option<Arc<dyn FileAssociationBackend>>) {
        *self
            .file_association_backend
            .write()
            .unwrap_or_else(PoisonError::into_inner) = backend;
    }

    /// Returns the currently installed [`FileAssociationBackend`] override, if any.
    #[must_use]
    pub fn file_association_backend(&self) -> Option<Arc<dyn FileAssociationBackend>> {
        self.file_association_backend
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Installs an optional custom [`NotificationBackend`] override (used by automated tests to
    /// intercept OS desktop notifications deterministically).
    #[must_use]
    pub fn with_notification_backend(self, backend: Arc<dyn NotificationBackend>) -> Self {
        self.set_notification_backend(Some(backend));
        self
    }

    /// Replaces or clears the optional [`NotificationBackend`] override.
    pub fn set_notification_backend(&self, backend: Option<Arc<dyn NotificationBackend>>) {
        *self
            .notification_backend
            .write()
            .unwrap_or_else(PoisonError::into_inner) = backend;
    }

    /// Returns the currently installed [`NotificationBackend`] override, if any.
    #[must_use]
    pub fn notification_backend(&self) -> Option<Arc<dyn NotificationBackend>> {
        self.notification_backend
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Configures initial [`AppSettings`] (normalized) in memory.
    #[must_use]
    pub fn with_settings(self, settings: AppSettings) -> Self {
        let _ = self.set_settings_in_memory(settings);
        self
    }

    /// Configures an explicit on-disk `settings.json` path (primarily used by automated tests to
    /// isolate persistence from the user's real OS config directory).
    #[must_use]
    pub fn with_settings_path(self, path: impl Into<PathBuf>) -> Self {
        self.set_settings_path(Some(path.into()));
        self
    }

    /// Replaces or clears the configured on-disk `settings.json` path.
    pub fn set_settings_path(&self, path: Option<PathBuf>) {
        *self
            .settings_path
            .write()
            .unwrap_or_else(PoisonError::into_inner) = path;
    }

    /// Returns the currently configured on-disk `settings.json` path, if persistence is enabled.
    #[must_use]
    pub fn settings_path(&self) -> Option<PathBuf> {
        self.settings_path
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Returns a cloned snapshot of the active [`AppSettings`].
    #[must_use]
    pub fn settings(&self) -> AppSettings {
        self.settings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Replaces the in-memory [`AppSettings`] (normalizing all fields) without touching disk.
    pub fn set_settings_in_memory(&self, mut settings: AppSettings) -> AppSettings {
        settings.normalize();
        let mut guard = self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = settings.clone();
        settings
    }

    /// Applies `mutate` to a copy of the current [`AppSettings`], normalizes the result,
    /// atomically persists it to disk if `settings_path` is configured, and commits the updated
    /// settings into memory.
    ///
    /// Serializes concurrent mutations via an internal lock so disk writes cannot race.
    ///
    /// # Errors
    ///
    /// Returns any validation error from `mutate` or [`BulkHashError::SettingsError`] if writing
    /// `settings.json` fails.
    pub fn update_settings_and_persist<F>(&self, mutate: F) -> Result<AppSettings, BulkHashError>
    where
        F: FnOnce(&mut AppSettings) -> Result<(), BulkHashError>,
    {
        let _io_guard = self
            .settings_persist_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);

        let mut candidate = self.settings();
        mutate(&mut candidate)?;
        candidate.normalize();

        if let Some(path) = self.settings_path() {
            save_settings_to_path(&path, &candidate)?;
        }

        let mut guard = self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = candidate.clone();
        Ok(candidate)
    }

    /// Records a recently opened/saved/scanned entry in `recent_files` and persists best-effort
    /// when `settings_path` is configured.
    pub fn record_recent_file(&self, entry: RecentFileEntry) -> AppSettings {
        match self.update_settings_and_persist(|settings| {
            settings.record_recent_entry(entry);
            Ok(())
        }) {
            Ok(updated) => updated,
            Err(err) => {
                eprintln!("Warning: failed to persist recent file entry: {err}");
                self.settings()
            }
        }
    }

    /// Loads settings from the configured `settings_path` (if any) and updates in-memory state.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::SettingsError`] on unexpected I/O errors reading `settings.json`.
    pub fn load_settings_from_disk(&self) -> Result<SettingsLoadOutcome, BulkHashError> {
        let _io_guard = self
            .settings_persist_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);

        let Some(path) = self.settings_path() else {
            return Ok(SettingsLoadOutcome::Loaded(self.settings()));
        };

        let outcome = load_settings_from_path(&path)?;
        match &outcome {
            SettingsLoadOutcome::Loaded(loaded) => {
                let mut guard = self
                    .settings
                    .write()
                    .unwrap_or_else(PoisonError::into_inner);
                *guard = loaded.clone();
            }
            SettingsLoadOutcome::RecoveredFromCorruption { settings, .. } => {
                let mut guard = self
                    .settings
                    .write()
                    .unwrap_or_else(PoisonError::into_inner);
                *guard = settings.clone();
            }
            SettingsLoadOutcome::NotFound(_) => {}
        }
        Ok(outcome)
    }

    /// Configures initial [`NotificationSettings`] (clamping `min_duration_ms`).
    #[must_use]
    pub fn with_notification_settings(self, settings: NotificationSettings) -> Self {
        let _ = self.set_notification_settings(settings);
        self
    }

    /// Returns the current [`NotificationSettings`].
    #[must_use]
    pub fn notification_settings(&self) -> NotificationSettings {
        self.settings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .notifications
            .clone()
    }

    /// Replaces the active [`NotificationSettings`] (clamping `min_duration_ms`), persists
    /// best-effort when `settings_path` is configured, and returns the normalized configuration.
    pub fn set_notification_settings(
        &self,
        mut settings: NotificationSettings,
    ) -> NotificationSettings {
        settings.min_duration_ms = clamp_notification_min_duration_ms(settings.min_duration_ms);
        let next = settings.clone();
        match self.update_settings_and_persist(|app_settings| {
            app_settings.notifications = next;
            Ok(())
        }) {
            Ok(updated) => updated.notifications,
            Err(err) => {
                eprintln!("Warning: failed to persist notification settings: {err}");
                let mut guard = self
                    .settings
                    .write()
                    .unwrap_or_else(PoisonError::into_inner);
                guard.notifications = settings.clone();
                settings
            }
        }
    }

    /// Returns the last observed focus state of the primary desktop window, if known.
    #[must_use]
    pub fn main_window_focused(&self) -> Option<bool> {
        *self
            .main_window_focused
            .read()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Updates the tracked focus state of the primary desktop window (`WindowEvent::Focused` or
    /// deterministic test override).
    pub fn set_main_window_focused(&self, focused: Option<bool>) {
        *self
            .main_window_focused
            .write()
            .unwrap_or_else(PoisonError::into_inner) = focused;
    }

    /// Allocates the next positive OS notification identifier (`1..=i32::MAX`).
    #[must_use]
    pub fn next_notification_id(&self) -> i32 {
        self.next_notification_id
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                if (1..i32::MAX).contains(&current) {
                    Some(current + 1)
                } else {
                    Some(1)
                }
            })
            .unwrap_or(1)
    }

    /// Configures the periodic emission interval for live scan progress events (clamped to the
    /// supported range).
    #[must_use]
    pub fn with_progress_emit_interval(self, interval: Duration) -> Self {
        self.set_progress_emit_interval(interval);
        self
    }

    /// Returns the currently configured periodic emission interval for live scan progress events.
    #[must_use]
    pub fn progress_emit_interval(&self) -> Duration {
        Duration::from_millis(self.progress_emit_interval_ms.load(Ordering::Relaxed))
    }

    /// Updates the periodic emission interval for live scan progress events (clamped to the
    /// supported range).
    pub fn set_progress_emit_interval(&self, interval: Duration) {
        let clamped = clamp_progress_emit_interval(interval);
        let millis = u64::try_from(clamped.as_millis()).unwrap_or(100);
        self.progress_emit_interval_ms
            .store(millis, Ordering::Relaxed);
    }

    fn read_metadata(&self) -> RwLockReadGuard<'_, AppRuntimeMetadata> {
        self.metadata.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_metadata(&self) -> RwLockWriteGuard<'_, AppRuntimeMetadata> {
        self.metadata
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_scans(&self) -> MutexGuard<'_, ScanRegistry> {
        self.scans.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_snapshots(&self) -> MutexGuard<'_, SnapshotStore> {
        self.snapshots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_diffs(&self) -> MutexGuard<'_, DiffStore> {
        self.diffs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_open_files(&self) -> MutexGuard<'_, Vec<OpenedFileEntry>> {
        self.pending_open_files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Populates resolved Tauri package metadata and OS directories during `.setup()`.
    pub fn mark_initialized(&self, identity: AppIdentity, directories: AppDirectories) {
        let mut meta = self.write_metadata();
        meta.identity = identity;
        meta.directories = directories;
        meta.initialized = true;
    }

    /// Records whether the custom frameless titlebar is active for the lifetime of the current
    /// application session (applied once at startup so setting changes take effect on restart).
    pub fn set_custom_titlebar_active(&self, active: bool) {
        self.write_metadata().custom_titlebar_active = active;
    }

    /// Returns `true` once Tauri's `.setup()` hook has completed initialization.
    #[must_use]
    pub fn is_initialized(&self) -> bool {
        self.read_metadata().initialized
    }

    /// Returns the resolved [`AppIdentity`].
    #[must_use]
    pub fn identity(&self) -> AppIdentity {
        self.read_metadata().identity.clone()
    }

    /// Returns the resolved [`AppDirectories`].
    #[must_use]
    pub fn directories(&self) -> AppDirectories {
        self.read_metadata().directories.clone()
    }

    /// Returns how long this [`AppState`] instance has been alive.
    #[must_use]
    pub fn uptime(&self) -> Duration {
        self.started_at.elapsed()
    }

    /// Builds a complete [`AppInfo`] payload describing identity, platform, format capabilities,
    /// and resolved directories.
    #[must_use]
    pub fn app_info(&self) -> AppInfo {
        let meta = self.read_metadata();
        AppInfo {
            identity: meta.identity.clone(),
            platform: PlatformInfo::detect(),
            capabilities: FormatCapabilities::current(),
            directories: meta.directories.clone(),
            initialized: meta.initialized,
            custom_titlebar_active: meta.custom_titlebar_active,
        }
    }

    /// Builds a point-in-time [`AppStatus`] snapshot of active jobs, loaded snapshots, and
    /// lifecycle flags.
    #[must_use]
    pub fn app_status(&self) -> AppStatus {
        let initialized = self.is_initialized();
        let shutting_down = self.is_shutting_down();
        let uptime_ms = u64::try_from(self.uptime().as_millis()).unwrap_or(u64::MAX);
        let active_scans = self.list_active_scans();
        let active_scan_count = active_scans.len();
        let paused_scan_count = active_scans
            .iter()
            .filter(|scan| scan.state == ScanControlState::Paused)
            .count();
        let loaded_snapshots = self.list_snapshots();
        let loaded_snapshot_count = loaded_snapshots.len();
        let loaded_diffs = self.list_diffs();
        let loaded_diff_count = loaded_diffs.len();
        let pending_startup_paths_count = self.pending_startup_paths_count();
        let memory_usage_bytes = current_process_memory_bytes();
        let logical_cpus =
            std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let cpu_usage_percent = self
            .cpu_sampler
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sample(logical_cpus);
        let read_bytes_per_second = self
            .io_sampler
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sample();

        AppStatus {
            initialized,
            shutting_down,
            uptime_ms,
            active_scan_count,
            paused_scan_count,
            active_scans,
            loaded_snapshot_count,
            loaded_snapshots,
            loaded_diff_count,
            loaded_diffs,
            pending_startup_paths_count,
            memory_usage_bytes,
            cpu_usage_percent,
            read_bytes_per_second,
        }
    }

    /// Returns `true` if graceful application shutdown has been initiated.
    #[must_use]
    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::Acquire)
    }

    /// Marks the application as shutting down and cancels all active scan jobs immediately.
    ///
    /// This operation is idempotent and safe to invoke from both window-close and run-loop exit
    /// hooks. Returns the number of active scans that were signalled to cancel.
    pub fn begin_shutdown(&self) -> usize {
        self.shutting_down.store(true, Ordering::Release);
        self.cancel_all_scans()
    }

    /// Registers a new active scan job with a fresh [`ScanControl`] and returns an RAII
    /// [`ActiveScanGuard`] that removes the job upon drop.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::AppShuttingDown`] if application shutdown has already started.
    pub fn register_scan(
        &self,
        kind: ScanJobKind,
        target_path: impl Into<String>,
        algorithm: HashAlgorithm,
    ) -> Result<ActiveScanGuard, BulkHashError> {
        self.register_scan_with_control(kind, target_path, algorithm, ScanControl::new())
    }

    /// Registers a new active scan job using a caller-provided [`ScanControl`].
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::AppShuttingDown`] if application shutdown has already started.
    pub fn register_scan_with_control(
        &self,
        kind: ScanJobKind,
        target_path: impl Into<String>,
        algorithm: HashAlgorithm,
        control: ScanControl,
    ) -> Result<ActiveScanGuard, BulkHashError> {
        if self.is_shutting_down() {
            return Err(BulkHashError::AppShuttingDown);
        }

        let mut registry = self.lock_scans();
        // Re-check under the registry lock so a concurrent `begin_shutdown()` can never miss
        // a newly registered scan.
        if self.is_shutting_down() {
            return Err(BulkHashError::AppShuttingDown);
        }

        let job_id = registry.next_job_id;
        registry.next_job_id = registry.next_job_id.saturating_add(1);

        registry.jobs.insert(
            job_id,
            ActiveScanRecord {
                job_id,
                kind,
                target_path: target_path.into(),
                algorithm,
                control: control.clone(),
                started_at_utc: Utc::now(),
            },
        );
        drop(registry);

        Ok(ActiveScanGuard {
            job_id,
            control,
            registry: Arc::downgrade(&self.scans),
            finished: false,
        })
    }

    /// Looks up the [`ScanControl`] for an active scan job by `job_id`.
    #[must_use]
    pub fn get_scan_control(&self, job_id: u64) -> Option<ScanControl> {
        let registry = self.lock_scans();
        registry.jobs.get(&job_id).map(|job| job.control.clone())
    }

    /// Pauses an active scan job and returns its resulting [`ScanControlState`].
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::ScanJobNotFound`] if no active job exists with `job_id`.
    pub fn pause_scan(&self, job_id: u64) -> Result<ScanControlState, BulkHashError> {
        let control = self
            .get_scan_control(job_id)
            .ok_or(BulkHashError::ScanJobNotFound(job_id))?;
        control.pause();
        Ok(control.state())
    }

    /// Resumes a paused scan job and returns its resulting [`ScanControlState`].
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::ScanJobNotFound`] if no active job exists with `job_id`.
    pub fn resume_scan(&self, job_id: u64) -> Result<ScanControlState, BulkHashError> {
        let control = self
            .get_scan_control(job_id)
            .ok_or(BulkHashError::ScanJobNotFound(job_id))?;
        control.resume();
        Ok(control.state())
    }

    /// Toggles pause/resume on an active scan job and returns its resulting [`ScanControlState`].
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::ScanJobNotFound`] if no active job exists with `job_id`.
    pub fn toggle_pause_scan(&self, job_id: u64) -> Result<ScanControlState, BulkHashError> {
        let control = self
            .get_scan_control(job_id)
            .ok_or(BulkHashError::ScanJobNotFound(job_id))?;
        let _ = control.toggle_pause();
        Ok(control.state())
    }

    /// Requests cancellation of an active scan job and returns its resulting [`ScanControlState`].
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::ScanJobNotFound`] if no active job exists with `job_id`.
    pub fn cancel_scan(&self, job_id: u64) -> Result<ScanControlState, BulkHashError> {
        let control = self
            .get_scan_control(job_id)
            .ok_or(BulkHashError::ScanJobNotFound(job_id))?;
        control.cancel();
        Ok(control.state())
    }

    /// Requests cancellation on every currently active scan job and returns the number of jobs
    /// signalled.
    pub fn cancel_all_scans(&self) -> usize {
        let controls: Vec<ScanControl> = {
            let registry = self.lock_scans();
            registry
                .jobs
                .values()
                .map(|job| job.control.clone())
                .collect()
        };

        for control in &controls {
            control.cancel();
        }
        controls.len()
    }

    /// Returns the number of currently active scan jobs.
    #[must_use]
    pub fn active_scan_count(&self) -> usize {
        self.lock_scans().jobs.len()
    }

    /// Returns deterministic summaries of all currently active scan jobs, ordered by `job_id`.
    #[must_use]
    pub fn list_active_scans(&self) -> Vec<ActiveScanSummary> {
        let registry = self.lock_scans();
        registry
            .jobs
            .values()
            .map(ActiveScanRecord::summary)
            .collect()
    }

    /// Stores a loaded `.hashed` snapshot in session memory, pre-indexing per-directory subtree
    /// counts for $O(1)$ lazy browsing, and returns its assigned handle ID.
    #[must_use]
    pub fn insert_snapshot(
        &self,
        source_path: Option<PathBuf>,
        snapshot: BulkHashFileStruct,
    ) -> u64 {
        let subtree_index = SnapshotSubtreeIndex::build(snapshot.get_tree());
        self.insert_snapshot_with_index_and_summary(source_path, snapshot, subtree_index)
            .0
    }

    /// Stores a loaded `.hashed` snapshot together with a prebuilt [`SnapshotSubtreeIndex`]
    /// (computed off the main thread) and returns its assigned handle ID and summary.
    #[must_use]
    pub fn insert_snapshot_with_index_and_summary(
        &self,
        source_path: Option<PathBuf>,
        snapshot: BulkHashFileStruct,
        subtree_index: SnapshotSubtreeIndex,
    ) -> (u64, LoadedSnapshotSummary) {
        let snapshot = Arc::new(snapshot);
        let subtree_index = Arc::new(subtree_index);
        let opened_at_utc = Utc::now();

        let (snapshot_id, summary, evicted) = {
            let mut store = self.lock_snapshots();
            let mut evicted = Vec::new();
            while store.entries.len() >= MAX_LOADED_SNAPSHOTS {
                if let Some((_, oldest)) = store.entries.pop_first() {
                    evicted.push(oldest);
                } else {
                    break;
                }
            }

            let snapshot_id = store.next_snapshot_id;
            store.next_snapshot_id = store.next_snapshot_id.saturating_add(1);

            let record = LoadedSnapshotRecord {
                snapshot_id,
                revision: 0,
                source_path,
                opened_at_utc,
                snapshot,
                subtree_index,
            };
            let summary = record.summary();
            store.entries.insert(snapshot_id, record);
            (snapshot_id, summary, evicted)
        };
        drop(evicted);
        (snapshot_id, summary)
    }

    /// Retrieves a shared reference to a loaded snapshot by `snapshot_id`.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::SnapshotNotFound`] if no loaded snapshot matches `snapshot_id`.
    pub fn get_snapshot(&self, snapshot_id: u64) -> Result<Arc<BulkHashFileStruct>, BulkHashError> {
        let store = self.lock_snapshots();
        store
            .entries
            .get(&snapshot_id)
            .map(|entry| Arc::clone(&entry.snapshot))
            .ok_or(BulkHashError::SnapshotNotFound(snapshot_id))
    }

    /// Retrieves both a loaded snapshot and its precomputed [`SnapshotSubtreeIndex`] in a single
    /// lock acquisition.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::SnapshotNotFound`] if no loaded snapshot matches `snapshot_id`.
    pub fn get_snapshot_with_index(
        &self,
        snapshot_id: u64,
    ) -> Result<(Arc<BulkHashFileStruct>, Arc<SnapshotSubtreeIndex>), BulkHashError> {
        let store = self.lock_snapshots();
        store
            .entries
            .get(&snapshot_id)
            .map(|entry| (Arc::clone(&entry.snapshot), Arc::clone(&entry.subtree_index)))
            .ok_or(BulkHashError::SnapshotNotFound(snapshot_id))
    }

    /// Retrieves a loaded snapshot, its summary, and its precomputed [`SnapshotSubtreeIndex`]
    /// atomically in a single lock acquisition.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::SnapshotNotFound`] if no loaded snapshot matches `snapshot_id`.
    pub fn get_snapshot_record(
        &self,
        snapshot_id: u64,
    ) -> Result<
        (
            Arc<BulkHashFileStruct>,
            LoadedSnapshotSummary,
            Arc<SnapshotSubtreeIndex>,
        ),
        BulkHashError,
    > {
        let store = self.lock_snapshots();
        store
            .entries
            .get(&snapshot_id)
            .map(|entry| {
                (
                    Arc::clone(&entry.snapshot),
                    entry.summary(),
                    Arc::clone(&entry.subtree_index),
                )
            })
            .ok_or(BulkHashError::SnapshotNotFound(snapshot_id))
    }

    /// Retrieves metadata summary information for a loaded snapshot by `snapshot_id`.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::SnapshotNotFound`] if no loaded snapshot matches `snapshot_id`.
    pub fn get_snapshot_summary(
        &self,
        snapshot_id: u64,
    ) -> Result<LoadedSnapshotSummary, BulkHashError> {
        let store = self.lock_snapshots();
        store
            .entries
            .get(&snapshot_id)
            .map(LoadedSnapshotRecord::summary)
            .ok_or(BulkHashError::SnapshotNotFound(snapshot_id))
    }

    /// Updates the recorded on-disk `source_path` of a loaded snapshot (for example, after saving
    /// an in-memory scan to disk) and returns its updated summary.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::SnapshotNotFound`] if no loaded snapshot matches `snapshot_id`.
    pub fn set_snapshot_source_path(
        &self,
        snapshot_id: u64,
        source_path: Option<PathBuf>,
    ) -> Result<LoadedSnapshotSummary, BulkHashError> {
        let mut store = self.lock_snapshots();
        let entry = store
            .entries
            .get_mut(&snapshot_id)
            .ok_or(BulkHashError::SnapshotNotFound(snapshot_id))?;
        entry.source_path = source_path;
        Ok(entry.summary())
    }

    /// Updates a loaded snapshot after saving it to disk: records its new `source_path` (when
    /// supplied) and updates its persisted [`MetaData`] (including `encryption` and `compression`
    /// headers), returning the refreshed [`LoadedSnapshotSummary`].
    ///
    /// Mutates the stored snapshot in place via [`Arc::get_mut`] when no concurrent reader holds a
    /// reference; if a concurrent reader is active, clones outside the lock before swapping.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::SnapshotNotFound`] if no loaded snapshot matches `snapshot_id`.
    pub fn update_snapshot_after_save(
        &self,
        snapshot_id: u64,
        source_path: Option<PathBuf>,
        effective_meta: MetaData,
    ) -> Result<LoadedSnapshotSummary, BulkHashError> {
        for _ in 0..MAX_SNAPSHOT_UPDATE_ATTEMPTS {
            let (shared, expected_revision) = {
                let mut store = self.lock_snapshots();
                let entry = store
                    .entries
                    .get_mut(&snapshot_id)
                    .ok_or(BulkHashError::SnapshotNotFound(snapshot_id))?;

                if let Some(snap) = Arc::get_mut(&mut entry.snapshot) {
                    snap.set_meta(effective_meta);
                    entry.revision = entry.revision.saturating_add(1);
                    if let Some(path) = source_path {
                        entry.source_path = Some(path);
                    }
                    return Ok(entry.summary());
                }

                (Arc::clone(&entry.snapshot), entry.revision)
            };

            let mut cloned = (*shared).clone();
            cloned.set_meta(effective_meta.clone());
            let updated = Arc::new(cloned);

            let mut store = self.lock_snapshots();
            let entry = store
                .entries
                .get_mut(&snapshot_id)
                .ok_or(BulkHashError::SnapshotNotFound(snapshot_id))?;
            if entry.revision == expected_revision {
                entry.snapshot = updated;
                entry.revision = entry.revision.saturating_add(1);
                if let Some(path) = source_path {
                    entry.source_path = Some(path);
                }
                return Ok(entry.summary());
            }
        }

        Err(BulkHashError::InvalidArgument(String::from(
            "snapshot update conflicted with concurrent modifications; please retry",
        )))
    }

    /// Removes a loaded snapshot from session memory by `snapshot_id`.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::SnapshotNotFound`] if no loaded snapshot matches `snapshot_id`.
    pub fn remove_snapshot(&self, snapshot_id: u64) -> Result<(), BulkHashError> {
        let removed = {
            let mut store = self.lock_snapshots();
            store.entries.remove(&snapshot_id)
        };
        if let Some(record) = removed {
            drop(record);
            reclaim_unused_heap();
            Ok(())
        } else {
            Err(BulkHashError::SnapshotNotFound(snapshot_id))
        }
    }

    /// Clears all loaded snapshots from session memory and returns how many were removed.
    pub fn clear_snapshots(&self) -> usize {
        let drained = {
            let mut store = self.lock_snapshots();
            std::mem::take(&mut store.entries)
        };
        let count = drained.len();
        drop(drained);
        if count > 0 {
            reclaim_unused_heap();
        }
        count
    }

    /// Returns the number of snapshots currently held in session memory.
    #[must_use]
    pub fn snapshot_count(&self) -> usize {
        self.lock_snapshots().entries.len()
    }

    /// Returns summaries of all loaded snapshots ordered by `snapshot_id`.
    #[must_use]
    pub fn list_snapshots(&self) -> Vec<LoadedSnapshotSummary> {
        let store = self.lock_snapshots();
        store
            .entries
            .values()
            .map(LoadedSnapshotRecord::summary)
            .collect()
    }

    /// Stores a computed [`TreeDiff`] in session memory with a precomputed cached
    /// [`LoadedDiffSummary`] and returns its assigned handle ID.
    #[must_use]
    pub fn insert_diff(
        &self,
        left_label: Option<String>,
        right_label: Option<String>,
        is_live_comparison: bool,
        diff: TreeDiff,
    ) -> u64 {
        self.insert_diff_with_summary(left_label, right_label, is_live_comparison, diff)
            .0
    }

    /// Stores a computed [`TreeDiff`] in session memory with a precomputed cached
    /// [`LoadedDiffSummary`] and returns both the assigned handle ID and the cached summary.
    #[must_use]
    pub fn insert_diff_with_summary(
        &self,
        left_label: Option<String>,
        right_label: Option<String>,
        is_live_comparison: bool,
        diff: TreeDiff,
    ) -> (u64, LoadedDiffSummary) {
        self.insert_diff_with_summary_and_live_snapshot(
            left_label,
            right_label,
            is_live_comparison,
            diff,
            None,
        )
    }

    /// Stores a computed [`TreeDiff`] along with an optional live-scanned [`BulkHashFileStruct`]
    /// in session memory so the live snapshot can later be saved to disk without re-scanning.
    #[must_use]
    pub fn insert_diff_with_summary_and_live_snapshot(
        &self,
        left_label: Option<String>,
        right_label: Option<String>,
        is_live_comparison: bool,
        diff: TreeDiff,
        live_snapshot: Option<BulkHashFileStruct>,
    ) -> (u64, LoadedDiffSummary) {
        let created_at_utc = Utc::now();
        let critical_warning_count = count_critical_warnings(&diff);
        let has_live_snapshot = live_snapshot.is_some();
        let mut summary = build_diff_summary(
            0,
            created_at_utc,
            left_label,
            right_label,
            is_live_comparison,
            has_live_snapshot,
            &diff,
            critical_warning_count,
        );
        let diff = Arc::new(diff);
        let live_snapshot = live_snapshot.map(Arc::new);

        let (diff_id, returned_summary, evicted) = {
            let mut store = self.lock_diffs();
            let mut evicted = Vec::new();
            while store.entries.len() >= MAX_LOADED_DIFFS {
                if let Some((_, oldest)) = store.entries.pop_first() {
                    evicted.push(oldest);
                } else {
                    break;
                }
            }

            let diff_id = store.next_diff_id;
            store.next_diff_id = store.next_diff_id.saturating_add(1);
            summary.diff_id = diff_id;
            let returned_summary = summary.clone();

            store.entries.insert(
                diff_id,
                LoadedDiffRecord {
                    revision: 0,
                    diff,
                    live_snapshot,
                    summary,
                },
            );
            (diff_id, returned_summary, evicted)
        };
        drop(evicted);
        (diff_id, returned_summary)
    }

    /// Retrieves the cached live [`BulkHashFileStruct`] attached to a live diff session.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::DiffNotFound`] if `diff_id` is unknown, or
    /// [`BulkHashError::InvalidArgument`] if the diff does not have a live snapshot attached.
    pub fn get_diff_live_snapshot(
        &self,
        diff_id: u64,
    ) -> Result<Arc<BulkHashFileStruct>, BulkHashError> {
        let store = self.lock_diffs();
        let entry = store
            .entries
            .get(&diff_id)
            .ok_or(BulkHashError::DiffNotFound(diff_id))?;
        entry.live_snapshot.as_ref().map(Arc::clone).ok_or_else(|| {
            BulkHashError::InvalidArgument(format!(
                "diff {diff_id} does not have an in-memory live snapshot to save"
            ))
        })
    }

    /// Serializes diff reclassification under `diff_reclassify_lock` so concurrent requests for
    /// the same diff never trigger repeated full-tree CAS retries, while keeping `DiffStore`
    /// unlocked for readers during reclassification.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::DiffNotFound`] if `diff_id` is unknown or was closed concurrently.
    pub fn reclassify_diff(
        &self,
        diff_id: u64,
        policy: crate::core::diff::FileStatusPolicy,
    ) -> Result<
        (
            LoadedDiffSummary,
            crate::core::diff::ComparisonOptions,
            crate::core::diff::DiffStatistics,
        ),
        BulkHashError,
    > {
        let _reclassify_guard = self
            .diff_reclassify_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);

        let (current, expected_revision) = self.get_diff_with_revision(diff_id)?;
        if current.options().status_policy == policy {
            let summary = self.get_diff_summary(diff_id)?;
            let options = current.options().clone();
            let statistics = current.statistics();
            return Ok((summary, options, statistics));
        }

        let mut cloned = (*current).clone();
        drop(current);
        cloned.reclassify_statuses(policy);
        let options = cloned.options().clone();
        let statistics = cloned.statistics();

        let summary = self
            .replace_diff_if_revision(diff_id, expected_revision, cloned)?
            .ok_or_else(|| {
                BulkHashError::InvalidArgument(format!(
                    "concurrent modification conflict while reclassifying diff {diff_id}"
                ))
            })?;
        Ok((summary, options, statistics))
    }

    /// Retrieves a shared reference to a loaded [`TreeDiff`] by `diff_id`.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
    pub fn get_diff(&self, diff_id: u64) -> Result<Arc<TreeDiff>, BulkHashError> {
        let store = self.lock_diffs();
        store
            .entries
            .get(&diff_id)
            .map(|entry| Arc::clone(&entry.diff))
            .ok_or(BulkHashError::DiffNotFound(diff_id))
    }

    /// Retrieves a shared reference to a loaded [`TreeDiff`] together with its monotonic
    /// `revision` token for optimistic concurrency control (e.g. `reclassify_diff`).
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
    pub fn get_diff_with_revision(
        &self,
        diff_id: u64,
    ) -> Result<(Arc<TreeDiff>, u64), BulkHashError> {
        let store = self.lock_diffs();
        store
            .entries
            .get(&diff_id)
            .map(|entry| (Arc::clone(&entry.diff), entry.revision))
            .ok_or(BulkHashError::DiffNotFound(diff_id))
    }

    /// Retrieves the cached metadata summary for a loaded [`TreeDiff`] by `diff_id` in $O(1)$ time.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
    pub fn get_diff_summary(&self, diff_id: u64) -> Result<LoadedDiffSummary, BulkHashError> {
        let store = self.lock_diffs();
        store
            .entries
            .get(&diff_id)
            .map(LoadedDiffRecord::summary)
            .ok_or(BulkHashError::DiffNotFound(diff_id))
    }

    /// Retrieves both a shared reference to a loaded [`TreeDiff`] and its cached
    /// [`LoadedDiffSummary`] under a single lock acquisition.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
    pub fn get_diff_with_summary(
        &self,
        diff_id: u64,
    ) -> Result<(Arc<TreeDiff>, LoadedDiffSummary), BulkHashError> {
        let store = self.lock_diffs();
        store
            .entries
            .get(&diff_id)
            .map(|entry| (Arc::clone(&entry.diff), entry.summary()))
            .ok_or(BulkHashError::DiffNotFound(diff_id))
    }

    /// Replaces the stored [`TreeDiff`] for an existing `diff_id` unconditionally, bumping its
    /// `revision` and refreshing its cached [`LoadedDiffSummary`].
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
    pub fn replace_diff(
        &self,
        diff_id: u64,
        diff: TreeDiff,
    ) -> Result<LoadedDiffSummary, BulkHashError> {
        let critical_warning_count = count_critical_warnings(&diff);
        let mut store = self.lock_diffs();
        let entry = store
            .entries
            .get_mut(&diff_id)
            .ok_or(BulkHashError::DiffNotFound(diff_id))?;
        entry.revision = entry.revision.wrapping_add(1);
        entry.summary = build_diff_summary(
            entry.summary.diff_id,
            entry.summary.created_at_utc,
            entry.summary.left_label.clone(),
            entry.summary.right_label.clone(),
            entry.summary.is_live_comparison,
            entry.live_snapshot.is_some(),
            &diff,
            critical_warning_count,
        );
        entry.diff = Arc::new(diff);
        Ok(entry.summary())
    }

    /// Atomically replaces the stored [`TreeDiff`] for `diff_id` only if its current revision
    /// matches `expected_revision`, preventing lost updates across concurrent mutations.
    ///
    /// Returns `Ok(Some(summary))` when the swap succeeded (bumping `revision` and refreshing the
    /// cached summary), or `Ok(None)` if a concurrent modification already advanced `revision`.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
    pub fn replace_diff_if_revision(
        &self,
        diff_id: u64,
        expected_revision: u64,
        diff: TreeDiff,
    ) -> Result<Option<LoadedDiffSummary>, BulkHashError> {
        let critical_warning_count = count_critical_warnings(&diff);
        let mut store = self.lock_diffs();
        let entry = store
            .entries
            .get_mut(&diff_id)
            .ok_or(BulkHashError::DiffNotFound(diff_id))?;
        if entry.revision != expected_revision {
            return Ok(None);
        }
        entry.revision = entry.revision.wrapping_add(1);
        entry.summary = build_diff_summary(
            entry.summary.diff_id,
            entry.summary.created_at_utc,
            entry.summary.left_label.clone(),
            entry.summary.right_label.clone(),
            entry.summary.is_live_comparison,
            entry.live_snapshot.is_some(),
            &diff,
            critical_warning_count,
        );
        entry.diff = Arc::new(diff);
        Ok(Some(entry.summary()))
    }

    /// Removes a loaded [`TreeDiff`] from session memory by `diff_id`.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::DiffNotFound`] if no loaded diff matches `diff_id`.
    pub fn remove_diff(&self, diff_id: u64) -> Result<(), BulkHashError> {
        let removed = {
            let mut store = self.lock_diffs();
            store.entries.remove(&diff_id)
        };
        if let Some(record) = removed {
            drop(record);
            reclaim_unused_heap();
            Ok(())
        } else {
            Err(BulkHashError::DiffNotFound(diff_id))
        }
    }

    /// Clears all loaded [`TreeDiff`] sessions from memory and returns how many were removed.
    pub fn clear_diffs(&self) -> usize {
        let drained = {
            let mut store = self.lock_diffs();
            std::mem::take(&mut store.entries)
        };
        let count = drained.len();
        drop(drained);
        if count > 0 {
            reclaim_unused_heap();
        }
        count
    }

    /// Returns the number of [`TreeDiff`] sessions currently held in memory.
    #[must_use]
    pub fn diff_count(&self) -> usize {
        self.lock_diffs().entries.len()
    }

    /// Returns summaries of all loaded [`TreeDiff`] sessions ordered by `diff_id`.
    #[must_use]
    pub fn list_diffs(&self) -> Vec<LoadedDiffSummary> {
        let store = self.lock_diffs();
        store
            .entries
            .values()
            .map(LoadedDiffRecord::summary)
            .collect()
    }

    /// Queues a startup path (for example, a `.hashed` file or folder passed at launch) for the
    /// frontend to consume once ready.
    #[allow(clippy::needless_pass_by_value)]
    pub fn push_startup_path(&self, path: PathBuf) {
        let mut queue = self.lock_open_files();
        if queue.len() >= MAX_PENDING_OPEN_FILES {
            return;
        }
        queue.push(classify_opened_path(&path, FileOpenSource::StartupArgs));
    }

    /// Queues multiple startup paths in order.
    pub fn push_startup_paths<I>(&self, paths: I)
    where
        I: IntoIterator<Item = PathBuf>,
    {
        let mut queue = self.lock_open_files();
        let remaining = MAX_PENDING_OPEN_FILES.saturating_sub(queue.len());
        queue.extend(
            paths
                .into_iter()
                .take(remaining)
                .map(|path| classify_opened_path(&path, FileOpenSource::StartupArgs)),
        );
    }

    /// Queues classified externally opened file/directory entries in FIFO order.
    pub fn push_open_files<I>(&self, entries: I)
    where
        I: IntoIterator<Item = OpenedFileEntry>,
    {
        let mut queue = self.lock_open_files();
        let remaining = MAX_PENDING_OPEN_FILES.saturating_sub(queue.len());
        queue.extend(entries.into_iter().take(remaining));
    }

    /// Drains and returns all queued startup / externally opened paths as [`PathBuf`]s in FIFO
    /// order.
    #[must_use]
    pub fn take_startup_paths(&self) -> Vec<PathBuf> {
        let mut queue = self.lock_open_files();
        std::mem::take(&mut *queue)
            .into_iter()
            .map(|entry| PathBuf::from(entry.path))
            .collect()
    }

    /// Drains and returns all queued externally opened entries in FIFO order.
    #[must_use]
    pub fn take_pending_open_files(&self) -> Vec<OpenedFileEntry> {
        let mut queue = self.lock_open_files();
        std::mem::take(&mut *queue)
    }

    /// Clones currently queued startup paths without removing them.
    #[must_use]
    pub fn peek_startup_paths(&self) -> Vec<PathBuf> {
        self.lock_open_files()
            .iter()
            .map(|entry| PathBuf::from(&entry.path))
            .collect()
    }

    /// Clones currently queued externally opened entries without removing them.
    #[must_use]
    pub fn peek_pending_open_files(&self) -> Vec<OpenedFileEntry> {
        self.lock_open_files().clone()
    }

    /// Returns the number of startup / externally opened paths awaiting consumption by the
    /// frontend.
    #[must_use]
    pub fn pending_startup_paths_count(&self) -> usize {
        self.lock_open_files().len()
    }
}

/// Hints the OS allocator on a detached background thread to release unused free-list pages back
/// to the kernel so process RSS drops promptly after unloading large snapshot trees or diffs
/// without stalling the IPC/UI thread.
pub(crate) fn reclaim_unused_heap() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        static TRIM_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
        if TRIM_IN_FLIGHT
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let _ = std::thread::Builder::new()
            .name(String::from("bulkhash-heap-trim"))
            .spawn(|| {
                unsafe extern "C" {
                    fn malloc_trim(pad: usize) -> libc::c_int;
                }
                // SAFETY: `malloc_trim(0)` is a standard glibc call that trims free heap pages
                // across arenas back to the OS without affecting any live allocations.
                unsafe {
                    let _ = malloc_trim(0);
                }
                TRIM_IN_FLIGHT.store(false, Ordering::Release);
            });
    }
}
