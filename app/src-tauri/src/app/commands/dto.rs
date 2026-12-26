use crate::app::{
    notifications::{
        NotificationCategory, NotificationDispatchOutcome, NotificationLocale,
        NotificationPermissionState,
    },
    settings::{AppLocale, AppSettings, DiffViewMode, RecentEntryKind, RecentFileEntry, ThemeMode},
    state::{LoadedDiffSummary, LoadedSnapshotSummary},
};
use crate::core::{
    diff::{
        ComparisonOptions, ComparisonWarning, DiffDirectoryNode, DiffDuplicateScope, DiffFileEntry,
        DiffStatistics, DuplicateOptions, DuplicateReport, EntryPresence, FileStatusDetail,
        FileStatusFilter, FileStatusPolicy, FolderDuplicateSummary, FolderIntegritySummary,
        FolderStatus, FolderStatusFilter, FolderStatusSummary, IntegrityCheckOptions,
        IntegrityReport, LiveComparisonOptions, TreeSideInfo,
    },
    export::{
        CsvDelimiter, CsvExportStats, HtmlExportStats, HtmlReportTheme, JsonExportStats,
        MarkdownExportLocale, MarkdownExportStats,
    },
    hash_manager::HashAlgorithm,
    hidden_filter::HiddenFileFilter,
    ignore_list::IgnoreList,
    io::{
        bulk_hash_error::BulkHashError,
        compression::{ArchiveCompressionStats, CompressionLevel},
        directory_node::{DirectoryNode, FileEntry},
        encryption::{EncryptionOptions, KdfParams, PayloadCompression},
        file_manager::{ArchiveMetadataInfo, SaveOptions},
        meta_data::MetaData,
        migration::{ArchiveVersionInfo, MigrationReport},
    },
    scan_control::ScanControl,
    structs::single_file_hash::SingleFileHash,
};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;
use zeroize::Zeroizing;

pub(crate) const fn default_true() -> bool {
    true
}

/// Zeroizing password wrapper for Tauri IPC requests.
///
/// Redacts its contents in [`fmt::Debug`], never trims whitespace (so passphrases with leading or
/// trailing spaces work verbatim), and scrubs the underlying heap allocation on drop.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(Zeroizing<String>);

impl SecretString {
    /// Wraps a password string inside a zeroizing buffer.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    /// Returns the raw password slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Returns `true` if the password string is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl<'de> Deserialize<'de> for SecretString {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Ok(Self::new(raw))
    }
}

/// Named Argon2id cost presets selectable from the desktop frontend when encrypting snapshots.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum KdfPreset {
    /// Standard interactive desktop preset (64 MiB, 3 iterations, 4 lanes).
    #[default]
    Standard,
    /// Lighter interactive preset for low-RAM devices (19 MiB, 2 iterations, 1 lane).
    Interactive,
    /// High-security archival preset (128 MiB, 4 iterations, 4 lanes).
    High,
}

impl KdfPreset {
    /// Converts this preset into validated Argon2id [`KdfParams`].
    #[must_use]
    pub const fn to_kdf_params(self) -> KdfParams {
        match self {
            Self::Standard => KdfParams::standard(),
            Self::Interactive => KdfParams::interactive(),
            Self::High => KdfParams::high(),
        }
    }
}

/// IPC payload configuring AES-256-GCM + Argon2id encryption when saving or encrypting a `.hashed`
/// snapshot.
#[derive(Clone, serde::Deserialize)]
pub struct EncryptionRequest {
    pub password: SecretString,
    #[serde(default)]
    pub kdf_preset: Option<KdfPreset>,
    #[serde(default)]
    pub kdf_params: Option<KdfParams>,
    #[serde(default)]
    pub payload_compression: Option<PayloadCompression>,
}

impl fmt::Debug for EncryptionRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptionRequest")
            .field("password", &"[REDACTED]")
            .field("kdf_preset", &self.kdf_preset)
            .field("kdf_params", &self.kdf_params)
            .field("payload_compression", &self.payload_compression)
            .finish()
    }
}

impl EncryptionRequest {
    /// Validates and converts this IPC request into core [`EncryptionOptions`].
    ///
    /// Explicit `kdf_params` take precedence over `kdf_preset` if both are supplied.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::EmptyPassword`] or [`BulkHashError::InvalidEncryptionParameters`].
    pub fn to_encryption_options(&self) -> Result<EncryptionOptions, BulkHashError> {
        let mut options = EncryptionOptions::new(self.password.as_str())?;
        if let Some(params) = self.kdf_params {
            options = options.with_kdf_params(params)?;
        } else if let Some(preset) = self.kdf_preset {
            options = options.with_kdf_params(preset.to_kdf_params())?;
        }
        if let Some(payload_compression) = self.payload_compression {
            options = options.with_payload_compression(payload_compression);
        }
        options.validate()?;
        Ok(options)
    }
}

/// IPC payload configuring gitignore-style patterns and optional ignore files for scans.
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IgnoreConfigRequest {
    #[serde(default)]
    pub patterns: Vec<String>,
    #[serde(default)]
    pub ignore_files: Vec<String>,
    #[serde(default)]
    pub case_insensitive: bool,
}

impl IgnoreConfigRequest {
    /// Compiles and validates all configured ignore files and inline patterns into an
    /// [`IgnoreList`].
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::InvalidArgument`] for blank ignore file paths,
    /// [`BulkHashError::FileNotFound`] / [`BulkHashError::Io`] if an ignore file cannot be read,
    /// or [`BulkHashError::InvalidIgnorePattern`] if any pattern has invalid syntax.
    pub fn build_ignore_list(&self) -> Result<IgnoreList, BulkHashError> {
        let mut list = IgnoreList::new().with_case_insensitive(self.case_insensitive);
        for file_path in &self.ignore_files {
            let trimmed = file_path.trim();
            if trimmed.is_empty() {
                return Err(BulkHashError::InvalidArgument(String::from(
                    "ignore_files entry must not be empty",
                )));
            }
            list.add_from_file(trimmed)?;
        }
        list.add_patterns(&self.patterns)?;
        Ok(list)
    }
}

/// Identifies a snapshot input as either an in-memory session handle or a `.hashed` file on disk.
#[derive(Clone, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SnapshotInput {
    /// Reference an already loaded snapshot stored in [`crate::app::AppState`].
    Loaded { snapshot_id: u64 },
    /// Reference a `.hashed` archive file on disk (with optional decryption password).
    File {
        path: String,
        #[serde(default)]
        password: Option<SecretString>,
    },
}

impl fmt::Debug for SnapshotInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Loaded { snapshot_id } => f
                .debug_struct("SnapshotInput::Loaded")
                .field("snapshot_id", snapshot_id)
                .finish(),
            Self::File { path, password } => f
                .debug_struct("SnapshotInput::File")
                .field("path", path)
                .field("has_password", &password.is_some())
                .finish(),
        }
    }
}

// ---------------------------------------------------------------------------
// Scan & Single-File Hashing DTOs
// ---------------------------------------------------------------------------

/// Request payload for `scan_directory`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ScanDirectoryRequest {
    /// Directory or single-file path on disk to scan.
    pub path: String,
    /// Hash algorithm to use (default: [`HashAlgorithm::Blake3`]).
    #[serde(default)]
    pub algorithm: Option<HashAlgorithm>,
    /// Optional worker thread count override (`None` or `0` = all Rayon worker threads).
    #[serde(default)]
    pub thread_count: Option<usize>,
    /// Optional gitignore-style patterns and/or ignore files.
    #[serde(default)]
    pub ignore: Option<IgnoreConfigRequest>,
    /// Optional hidden/system file exclusion filter (default: include all).
    #[serde(default)]
    pub hidden_filter: Option<HiddenFileFilter>,
    /// Whether to keep the resulting snapshot loaded in [`crate::app::AppState`] (default: `true`).
    #[serde(default = "default_true")]
    pub store_in_session: bool,
    /// Whether to include the full [`DirectoryNode`] tree inline in the response (default: `false`).
    #[serde(default)]
    pub include_tree: bool,
    /// Optional destination folder to auto-save the `.hashed` snapshot (`<os>-<timestamp>.hashed`).
    #[serde(default)]
    pub save_to_folder: Option<String>,
    /// Optional exact `.hashed` file path for atomic save (mutually exclusive with
    /// `save_to_folder`).
    #[serde(default)]
    pub save_to_path: Option<String>,
    /// Optional ZIP/payload compression level applied when saving (default: balanced / level `6`).
    #[serde(default)]
    pub compression_level: Option<CompressionLevel>,
    /// Optional AES-256-GCM + Argon2id encryption configuration applied when saving.
    #[serde(default)]
    pub encryption: Option<EncryptionRequest>,
    /// When `true` on Linux (`pkexec`) or Windows (UAC + `SeBackupPrivilege`), runs a strictly
    /// read-only elevated scan worker so protected directories can be hashed while keeping the GUI
    /// and snapshot saving unprivileged (default: `false`). Unsupported on macOS.
    #[serde(default)]
    pub elevated: bool,
}

/// Response payload returned by `scan_directory`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScanDirectoryResponse {
    pub job_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<LoadedSnapshotSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_path: Option<String>,
    pub root_name: String,
    pub meta: MetaData,
    pub tree_hash: String,
    pub file_count: usize,
    pub hashed_file_count: usize,
    pub error_count: usize,
    pub total_size: u64,
    pub ignored_count: usize,
    pub hidden_skipped_count: usize,
    pub paused_time: Duration,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<DirectoryNode>,
}

/// Request payload for `hash_single_file`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct HashSingleFileRequest {
    /// Regular file path on disk to hash.
    pub path: String,
    /// Hash algorithm to use (default: [`HashAlgorithm::Blake3`]).
    #[serde(default)]
    pub algorithm: Option<HashAlgorithm>,
    /// Optional expected hex digest to verify against (case-insensitive, trimmed).
    #[serde(default)]
    pub expected_hash: Option<String>,
}

/// Response payload returned by `hash_single_file`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HashSingleFileResponse {
    pub job_id: u64,
    pub file: SingleFileHash,
    /// `Some(true)` if `expected_hash` matched, `Some(false)` if it did not match, or `None` if
    /// no `expected_hash` was supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<bool>,
}

// ---------------------------------------------------------------------------
// Snapshot Loading, Inspection, Browsing, Saving & Maintenance DTOs
// ---------------------------------------------------------------------------

/// Lightweight, passwordless inspection report returned by `inspect_snapshot`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SnapshotInspectionResponse {
    pub path: String,
    pub version_info: ArchiveVersionInfo,
    pub compression_stats: ArchiveCompressionStats,
    pub space_savings_percent: f64,
    /// Populated when the archive format version is supported by this build.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<ArchiveMetadataInfo>,
}

/// Request payload for `load_snapshot`.
#[derive(Clone, serde::Deserialize)]
pub struct LoadSnapshotRequest {
    pub path: String,
    #[serde(default)]
    pub password: Option<SecretString>,
    /// Whether to include the full [`DirectoryNode`] tree inline in the response (default: `false`).
    #[serde(default)]
    pub include_tree: bool,
}

impl fmt::Debug for LoadSnapshotRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoadSnapshotRequest")
            .field("path", &self.path)
            .field("has_password", &self.password.is_some())
            .field("include_tree", &self.include_tree)
            .finish()
    }
}

/// Response payload returned by `load_snapshot`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LoadSnapshotResponse {
    pub snapshot_id: u64,
    pub summary: LoadedSnapshotSummary,
    pub meta: MetaData,
    pub root_name: String,
    pub file_count: usize,
    pub hashed_file_count: usize,
    pub error_count: usize,
    pub total_size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration: Option<MigrationReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree: Option<DirectoryNode>,
}

/// Metadata and structural counts for a loaded snapshot returned by `get_snapshot_details`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SnapshotDetailsResponse {
    pub snapshot_id: u64,
    pub summary: LoadedSnapshotSummary,
    pub meta: MetaData,
    pub root_name: String,
    pub file_count: usize,
    pub hashed_file_count: usize,
    pub error_count: usize,
    pub total_size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration: Option<MigrationReport>,
}

/// Request payload for `save_snapshot`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct SaveSnapshotRequest {
    pub snapshot_id: u64,
    /// Destination directory where an auto-named `.hashed` archive is created.
    #[serde(default)]
    pub folder_path: Option<String>,
    /// Exact `.hashed` file destination path for atomic save/overwrite (mutually exclusive with
    /// `folder_path`).
    #[serde(default)]
    pub destination_path: Option<String>,
    /// ZIP/payload compression level (`0..=9` or preset name; default: balanced / `6`).
    #[serde(default)]
    pub compression_level: Option<CompressionLevel>,
    /// Optional AES-256-GCM + Argon2id encryption configuration.
    #[serde(default)]
    pub encryption: Option<EncryptionRequest>,
    /// Whether to update the loaded snapshot's recorded `source_path` in session state
    /// (default: `true`).
    #[serde(default = "default_true")]
    pub update_source_path: bool,
}

impl SaveSnapshotRequest {
    /// Builds validated [`SaveOptions`] from compression and encryption fields.
    ///
    /// # Errors
    ///
    /// Returns encryption validation errors if encryption options are invalid.
    pub fn build_save_options(&self) -> Result<SaveOptions, BulkHashError> {
        let mut options =
            SaveOptions::new().with_compression(self.compression_level.unwrap_or_default());
        if let Some(enc) = &self.encryption {
            options = options.with_encryption(enc.to_encryption_options()?);
        }
        options.validate()?;
        Ok(options)
    }
}

/// Response payload returned by `save_snapshot`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SaveSnapshotResponse {
    pub snapshot_id: u64,
    pub saved_path: String,
    pub encrypted: bool,
    pub compression_level: CompressionLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_file_size: Option<u64>,
    pub summary: LoadedSnapshotSummary,
}

/// Request payload for `save_live_diff_snapshot`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct SaveLiveDiffSnapshotRequest {
    pub diff_id: u64,
    #[serde(default)]
    pub folder_path: Option<String>,
    #[serde(default)]
    pub destination_path: Option<String>,
    #[serde(default)]
    pub compression_level: Option<CompressionLevel>,
}

/// Response payload returned by `save_live_diff_snapshot`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SaveLiveDiffSnapshotResponse {
    pub diff_id: u64,
    pub saved_path: String,
    pub compression_level: CompressionLevel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_file_size: Option<u64>,
}

/// Request payload for `get_snapshot_directory`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SnapshotDirectoryRequest {
    pub snapshot_id: u64,
    /// Canonical relative path (`""`, `"."`, or `"/"` for root).
    #[serde(default)]
    pub relative_path: String,
    /// Zero-based pagination offset applied to returned files and subdirectories.
    #[serde(default)]
    pub offset: usize,
    /// Optional page size cap (clamped to the server hard cap).
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Single file entry row inside a loaded snapshot directory view or search result.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SnapshotFileRow {
    pub name: String,
    pub relative_path: String,
    pub parent_path: String,
    pub entry: FileEntry,
}

/// Lightweight subdirectory summary row inside a loaded snapshot directory view.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SnapshotSubdirectoryRow {
    pub name: String,
    pub relative_path: String,
    pub direct_file_count: usize,
    pub direct_subdir_count: usize,
    pub total_file_count: usize,
    pub error_count: usize,
    pub total_size: u64,
}

/// Single-level directory view for lazy tree exploration of a loaded snapshot.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SnapshotDirectoryView {
    pub snapshot_id: u64,
    pub name: String,
    pub relative_path: String,
    pub files: Vec<SnapshotFileRow>,
    pub sub_directories: Vec<SnapshotSubdirectoryRow>,
    #[serde(default)]
    pub total_files: usize,
    #[serde(default)]
    pub total_sub_directories: usize,
    #[serde(default)]
    pub has_more_files: bool,
    #[serde(default)]
    pub has_more_sub_directories: bool,
}

/// Request payload for `get_snapshot_file`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SnapshotFileRequest {
    pub snapshot_id: u64,
    pub relative_path: String,
}

/// Request payload for `search_snapshot_files`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SearchSnapshotFilesRequest {
    pub snapshot_id: u64,
    /// Optional case-insensitive substring matched against relative path or filename.
    #[serde(default)]
    pub query: Option<String>,
    /// Optional file extension filter (with or without leading `.`, case-insensitive).
    #[serde(default)]
    pub extension: Option<String>,
    /// When `true`, returns only file entries that recorded a scan/hashing error.
    #[serde(default)]
    pub errors_only: bool,
    /// Pagination start offset (default: `0`).
    #[serde(default)]
    pub offset: usize,
    /// Optional maximum number of matched rows to return.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Paginated search response returned by `search_snapshot_files`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SearchSnapshotFilesResponse {
    pub snapshot_id: u64,
    pub total_matched: usize,
    pub offset: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    pub has_more: bool,
    pub items: Vec<SnapshotFileRow>,
}

/// Request payload for `encrypt_snapshot_file`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct EncryptSnapshotFileRequest {
    pub source_path: String,
    pub destination_path: String,
    pub encryption: EncryptionRequest,
}

/// Request payload for `decrypt_snapshot_file`.
#[derive(Clone, serde::Deserialize)]
pub struct DecryptSnapshotFileRequest {
    pub source_path: String,
    pub destination_path: String,
    pub password: SecretString,
}

impl fmt::Debug for DecryptSnapshotFileRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecryptSnapshotFileRequest")
            .field("source_path", &self.source_path)
            .field("destination_path", &self.destination_path)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

/// Request payload for `reencrypt_snapshot_file`.
#[derive(Clone, serde::Deserialize)]
pub struct ReencryptSnapshotFileRequest {
    pub source_path: String,
    pub destination_path: String,
    pub current_password: SecretString,
    pub new_encryption: EncryptionRequest,
}

impl fmt::Debug for ReencryptSnapshotFileRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReencryptSnapshotFileRequest")
            .field("source_path", &self.source_path)
            .field("destination_path", &self.destination_path)
            .field("current_password", &"[REDACTED]")
            .field("new_encryption", &self.new_encryption)
            .finish()
    }
}

/// Request payload for `recompress_snapshot_file`.
#[derive(Clone, serde::Deserialize)]
pub struct RecompressSnapshotFileRequest {
    pub source_path: String,
    pub destination_path: String,
    pub compression_level: CompressionLevel,
    #[serde(default)]
    pub password: Option<SecretString>,
}

impl fmt::Debug for RecompressSnapshotFileRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecompressSnapshotFileRequest")
            .field("source_path", &self.source_path)
            .field("destination_path", &self.destination_path)
            .field("compression_level", &self.compression_level)
            .field("has_password", &self.password.is_some())
            .finish()
    }
}

/// Request payload for `migrate_snapshot_file`.
#[derive(Clone, serde::Deserialize)]
pub struct MigrateSnapshotFileRequest {
    pub source_path: String,
    /// Target `.hashed` path when migrating to a new file (required when `in_place` is `false`).
    #[serde(default)]
    pub destination_path: Option<String>,
    /// When `true`, migrates `source_path` atomically in place (mutually exclusive with
    /// `destination_path`).
    #[serde(default)]
    pub in_place: bool,
    /// When `in_place` is `true`, creates a `.v<N>.bak` backup before replacing the original file
    /// (default: `true`).
    #[serde(default = "default_true")]
    pub create_backup: bool,
    #[serde(default)]
    pub password: Option<SecretString>,
}

impl fmt::Debug for MigrateSnapshotFileRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MigrateSnapshotFileRequest")
            .field("source_path", &self.source_path)
            .field("destination_path", &self.destination_path)
            .field("in_place", &self.in_place)
            .field("create_backup", &self.create_backup)
            .field("has_password", &self.password.is_some())
            .finish()
    }
}

// ---------------------------------------------------------------------------
// Diff, Live Comparison, Duplicates & Integrity DTOs
// ---------------------------------------------------------------------------

/// Request payload for `precheck_diff`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct PrecheckDiffRequest {
    pub left: SnapshotInput,
    pub right: SnapshotInput,
}

/// Request payload for `compare_snapshots`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct CompareSnapshotsRequest {
    pub left: SnapshotInput,
    pub right: SnapshotInput,
    #[serde(default)]
    pub options: ComparisonOptions,
    /// Whether to keep the resulting [`crate::core::diff::TreeDiff`] in [`crate::app::AppState`]
    /// (default: `true`).
    #[serde(default = "default_true")]
    pub store_in_session: bool,
    /// Whether to include the full aligned [`DiffDirectoryNode`] root inline in the response
    /// (default: `false`).
    #[serde(default)]
    pub include_tree: bool,
}

/// Response payload returned by `compare_snapshots` and embedded in live-comparison responses.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CompareSnapshotsResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<LoadedDiffSummary>,
    pub options: ComparisonOptions,
    pub left_info: TreeSideInfo,
    pub right_info: TreeSideInfo,
    pub statistics: DiffStatistics,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<ComparisonWarning>,
    pub truncated: bool,
    pub is_identical: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<DiffDirectoryNode>,
}

/// Serializable IPC counterpart to [`LiveComparisonOptions`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LiveComparisonRequestOptions {
    #[serde(default)]
    pub algorithm_override: Option<HashAlgorithm>,
    #[serde(default)]
    pub fallback_algorithm: Option<HashAlgorithm>,
    #[serde(default = "default_true")]
    pub inherit_ignore_list: bool,
    #[serde(default)]
    pub ignore_override: Option<IgnoreConfigRequest>,
    #[serde(default = "default_true")]
    pub inherit_hidden_filter: bool,
    #[serde(default)]
    pub hidden_filter_override: Option<HiddenFileFilter>,
    #[serde(default)]
    pub thread_count: Option<usize>,
    #[serde(default)]
    pub comparison: ComparisonOptions,
}

impl Default for LiveComparisonRequestOptions {
    fn default() -> Self {
        Self {
            algorithm_override: None,
            fallback_algorithm: None,
            inherit_ignore_list: true,
            ignore_override: None,
            inherit_hidden_filter: true,
            hidden_filter_override: None,
            thread_count: None,
            comparison: ComparisonOptions::new(),
        }
    }
}

impl LiveComparisonRequestOptions {
    /// Builds core [`LiveComparisonOptions`] with an optional attached [`ScanControl`].
    ///
    /// # Errors
    ///
    /// Propagates ignore-list compilation or file loading errors if `ignore_override` is invalid.
    pub fn to_live_options(
        &self,
        control: Option<ScanControl>,
    ) -> Result<LiveComparisonOptions, BulkHashError> {
        let mut opts = LiveComparisonOptions::new()
            .with_inherit_ignore_list(self.inherit_ignore_list)
            .with_inherit_hidden_filter(self.inherit_hidden_filter)
            .with_comparison_options(self.comparison.clone());

        if let Some(algo) = self.algorithm_override {
            opts = opts.with_algorithm(algo);
        }
        if let Some(fallback) = self.fallback_algorithm {
            opts = opts.with_fallback_algorithm(fallback);
        }
        if let Some(ignore_cfg) = &self.ignore_override {
            opts = opts.with_ignore_list(ignore_cfg.build_ignore_list()?);
        }
        if let Some(hidden) = self.hidden_filter_override {
            opts = opts.with_hidden_filter(hidden);
        }
        if let Some(threads) = self.thread_count {
            opts = opts.with_thread_count(threads);
        }
        if let Some(ctrl) = control {
            opts = opts.with_control(ctrl);
        }
        Ok(opts)
    }
}

/// Request payload for `precheck_live_compare`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct PrecheckLiveCompareRequest {
    pub baseline: SnapshotInput,
    pub target_path: String,
    #[serde(default)]
    pub options: LiveComparisonRequestOptions,
}

/// Request payload for `compare_live_folder`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct CompareLiveFolderRequest {
    pub baseline: SnapshotInput,
    pub target_path: String,
    #[serde(default)]
    pub options: LiveComparisonRequestOptions,
    /// Whether to keep the resulting diff in [`crate::app::AppState`] (default: `true`).
    #[serde(default = "default_true")]
    pub store_in_session: bool,
    /// Whether to include the full aligned [`DiffDirectoryNode`] root inline (default: `false`).
    #[serde(default)]
    pub include_tree: bool,
}

/// Live-scan execution metadata included in live comparison and live integrity responses.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LiveScanInfo {
    pub target_path: String,
    pub live_meta: MetaData,
    pub effective_algorithm: HashAlgorithm,
    pub inherited_algorithm: bool,
    pub inherited_ignore_list: bool,
    pub inherited_hidden_filter: bool,
    pub live_ignored_count: usize,
    pub live_hidden_skipped_count: usize,
    pub live_paused_time: Duration,
}

/// Response payload returned by `compare_live_folder`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CompareLiveFolderResponse {
    pub job_id: u64,
    pub live_scan: LiveScanInfo,
    pub comparison: CompareSnapshotsResponse,
}

/// Request payload for `get_diff_directory`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffDirectoryRequest {
    pub diff_id: u64,
    /// Canonical relative path (`""`, `"."`, or `"/"` for root).
    #[serde(default)]
    pub relative_path: String,
    /// Optional status filter applied to direct files in this directory.
    #[serde(default)]
    pub file_status_filter: Option<FileStatusFilter>,
    /// Optional status filter applied to direct subdirectories in this directory.
    #[serde(default)]
    pub folder_status_filter: Option<FolderStatusFilter>,
    /// Convenience toggle equivalent to hiding `unchanged` files and folders when explicit filters
    /// are not provided (or intersecting with them when provided).
    #[serde(default)]
    pub changes_only: bool,
    /// Zero-based pagination offset applied to returned files and subdirectories.
    #[serde(default)]
    pub offset: usize,
    /// Optional page size cap (clamped to the server hard cap).
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Lightweight subdirectory summary row returned inside a [`DiffDirectoryView`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffSubdirectoryRow {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_name: Option<String>,
    pub relative_path: String,
    pub depth: usize,
    pub presence: EntryPresence,
    pub status: FolderStatus,
    pub status_summary: FolderStatusSummary,
    pub direct_file_count: usize,
    pub direct_subdir_count: usize,
    pub name_case_differs: bool,
    pub type_conflict: bool,
}

/// Single-level directory view for lazy tree rendering of a loaded [`crate::core::diff::TreeDiff`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffDirectoryView {
    pub diff_id: u64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_name: Option<String>,
    pub relative_path: String,
    pub depth: usize,
    pub presence: EntryPresence,
    pub status: FolderStatus,
    pub status_summary: FolderStatusSummary,
    pub name_case_differs: bool,
    pub type_conflict: bool,
    pub files: Vec<DiffFileEntry>,
    pub sub_directories: Vec<DiffSubdirectoryRow>,
    #[serde(default)]
    pub total_files: usize,
    #[serde(default)]
    pub total_sub_directories: usize,
    #[serde(default)]
    pub has_more_files: bool,
    #[serde(default)]
    pub has_more_sub_directories: bool,
}

/// Request payload for `get_diff_file_detail`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffFileDetailRequest {
    pub diff_id: u64,
    pub relative_path: String,
}

/// Rich file detail payload returned by `get_diff_file_detail` for the file inspector sidebar.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffFileDetailResponse {
    pub diff_id: u64,
    pub entry: DiffFileEntry,
    pub status_detail: FileStatusDetail,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_delta: Option<i128>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_changed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hashes_equal: Option<bool>,
}

/// Request payload for `query_diff_files`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QueryDiffFilesRequest {
    pub diff_id: u64,
    /// Optional explicit set of [`crate::core::diff::FileStatus`] values to include.
    #[serde(default)]
    pub status_filter: Option<FileStatusFilter>,
    /// When `true`, excludes [`crate::core::diff::FileStatus::Unchanged`] entries.
    #[serde(default)]
    pub changes_only: bool,
    /// Optional case-insensitive substring matched against `relative_path`, `name`, or `left_name`.
    #[serde(default)]
    pub query: Option<String>,
    /// Optional file extension filter (with or without leading `.`, case-insensitive).
    #[serde(default)]
    pub extension: Option<String>,
    /// Pagination start offset (default: `0`).
    #[serde(default)]
    pub offset: usize,
    /// Optional maximum number of matched rows to return.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Paginated response returned by `query_diff_files`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct QueryDiffFilesResponse {
    pub diff_id: u64,
    pub total_matched: usize,
    pub offset: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    pub has_more: bool,
    pub items: Vec<DiffFileEntry>,
}

/// Request payload for `get_diff_statistics`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffStatisticsRequest {
    pub diff_id: u64,
    /// Optional subtree relative path (`None`, `""`, `"."`, or `"/"` for the entire diff).
    #[serde(default)]
    pub relative_path: Option<String>,
}

/// Query mode for `get_diff_folder_storage_stats`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum FolderStorageQueryMode {
    /// Return direct and recursive storage statistics for every directory in pre-order.
    All {
        #[serde(default)]
        offset: usize,
        #[serde(default)]
        limit: Option<usize>,
    },
    /// Return immediate child subdirectories of `parent_relative_path`, sorted by absolute
    /// recursive delta descending.
    Children {
        #[serde(default)]
        parent_relative_path: String,
        #[serde(default)]
        offset: usize,
        #[serde(default)]
        limit: Option<usize>,
    },
    /// Return up to `limit` directories with non-zero direct storage delta, ordered by absolute
    /// direct delta descending.
    TopChanges { limit: usize },
}

impl Default for FolderStorageQueryMode {
    fn default() -> Self {
        Self::All {
            offset: 0,
            limit: None,
        }
    }
}

/// Request payload for `get_diff_folder_storage_stats`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiffFolderStorageRequest {
    pub diff_id: u64,
    #[serde(flatten)]
    pub query: FolderStorageQueryMode,
}

/// Request payload for `reclassify_diff`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReclassifyDiffRequest {
    pub diff_id: u64,
    pub policy: FileStatusPolicy,
}

/// Refreshed summary and statistics returned by `reclassify_diff`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReclassifyDiffResponse {
    pub diff_id: u64,
    pub summary: LoadedDiffSummary,
    pub options: ComparisonOptions,
    pub statistics: DiffStatistics,
}

/// Target source for `find_duplicates`.
#[derive(Clone, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DuplicateTarget {
    /// Scan a snapshot already loaded in [`crate::app::AppState`].
    Snapshot { snapshot_id: u64 },
    /// Open a `.hashed` archive on disk (with optional password) and scan it for duplicates.
    Archive {
        path: String,
        #[serde(default)]
        password: Option<SecretString>,
    },
    /// Scan an already-computed diff stored in [`crate::app::AppState`].
    Diff {
        diff_id: u64,
        #[serde(default)]
        scope: DiffDuplicateScope,
    },
}

impl fmt::Debug for DuplicateTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Snapshot { snapshot_id } => f
                .debug_struct("DuplicateTarget::Snapshot")
                .field("snapshot_id", snapshot_id)
                .finish(),
            Self::Archive { path, password } => f
                .debug_struct("DuplicateTarget::Archive")
                .field("path", path)
                .field("has_password", &password.is_some())
                .finish(),
            Self::Diff { diff_id, scope } => f
                .debug_struct("DuplicateTarget::Diff")
                .field("diff_id", diff_id)
                .field("scope", scope)
                .finish(),
        }
    }
}

/// Request payload for `find_duplicates`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct FindDuplicatesRequest {
    pub target: DuplicateTarget,
    #[serde(default)]
    pub options: DuplicateOptions,
    /// When `true`, computes bottom-up per-folder duplicate overlay summaries.
    #[serde(default)]
    pub include_folder_summaries: bool,
}

/// Response payload returned by `find_duplicates`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DuplicateReportResponse {
    pub report: DuplicateReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_summaries: Option<BTreeMap<String, FolderDuplicateSummary>>,
}

/// Target source for `check_integrity`.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IntegrityTarget {
    /// Analyze an already-computed diff stored in [`crate::app::AppState`].
    Diff { diff_id: u64 },
    /// Compare two snapshots/archives and run bitrot & integrity verification on the diff.
    Snapshots {
        left: SnapshotInput,
        right: SnapshotInput,
        #[serde(default)]
        comparison_options: ComparisonOptions,
    },
}

/// Request payload for `check_integrity`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct CheckIntegrityRequest {
    pub target: IntegrityTarget,
    #[serde(default)]
    pub options: IntegrityCheckOptions,
    /// When `true`, computes bottom-up per-folder integrity overlay summaries.
    #[serde(default)]
    pub include_folder_summaries: bool,
}

/// Response payload returned by `check_integrity`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IntegrityReportResponse {
    pub report: IntegrityReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_summaries: Option<BTreeMap<String, FolderIntegritySummary>>,
}

/// Request payload for `check_live_integrity`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct CheckLiveIntegrityRequest {
    pub baseline: SnapshotInput,
    pub target_path: String,
    #[serde(default)]
    pub live_options: LiveComparisonRequestOptions,
    #[serde(default)]
    pub integrity_options: IntegrityCheckOptions,
    /// Whether to keep the resulting live diff in [`crate::app::AppState`] (default: `true`).
    #[serde(default = "default_true")]
    pub store_diff_in_session: bool,
    /// Whether to include the full aligned [`DiffDirectoryNode`] root inline (default: `false`).
    #[serde(default)]
    pub include_tree: bool,
    /// When `true`, computes bottom-up per-folder integrity overlay summaries.
    #[serde(default)]
    pub include_folder_summaries: bool,
}

/// Response payload returned by `check_live_integrity`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LiveIntegrityReportResponse {
    pub job_id: u64,
    pub live_scan: LiveScanInfo,
    pub comparison: CompareSnapshotsResponse,
    pub integrity: IntegrityReport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_summaries: Option<BTreeMap<String, FolderIntegritySummary>>,
}

// ---------------------------------------------------------------------------
// Native File Dialog DTOs
// ---------------------------------------------------------------------------

/// Single extension filter entry passed to native file picker dialogs.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DialogFileFilter {
    /// Human-readable label shown in the OS file type selector (e.g. `"Ignore Files"`).
    pub name: String,
    /// Allowed file extensions without leading dots or wildcards (e.g. `["txt", "ignore"]`).
    pub extensions: Vec<String>,
}

/// Supported report/changelog export formats for `pick_save_export_file`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportDialogFormat {
    Markdown,
    Html,
    Csv,
    Json,
}

impl ExportDialogFormat {
    /// Returns the canonical lowercase file extension (without leading dot) for this export format.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Html => "html",
            Self::Csv => "csv",
            Self::Json => "json",
        }
    }

    /// Returns the native OS file filter label for this export format.
    #[must_use]
    pub const fn filter_name(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown Changelog (*.md)",
            Self::Html => "HTML Report (*.html)",
            Self::Csv => "CSV Table (*.csv)",
            Self::Json => "JSON Data (*.json)",
        }
    }

    /// Returns the default OS save dialog title for this export format.
    #[must_use]
    pub const fn default_title(self) -> &'static str {
        match self {
            Self::Markdown => "Export Markdown Changelog",
            Self::Html => "Export HTML Report",
            Self::Csv => "Export CSV Data",
            Self::Json => "Export JSON Data",
        }
    }
}

/// Request payload for `pick_folder` (strict single-directory OS picker).
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PickFolderRequest {
    /// Optional custom dialog window title.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional starting directory opened by the system explorer.
    #[serde(default)]
    pub default_directory: Option<String>,
    /// Whether creating new directories is allowed inside the picker (macOS; default: `true`).
    #[serde(default)]
    pub can_create_directories: Option<bool>,
}

/// Request payload for `pick_snapshot_file` and `pick_snapshot_files` (strictly `.hashed` only).
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PickSnapshotFileRequest {
    /// Optional custom dialog window title.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional starting directory opened by the system explorer.
    #[serde(default)]
    pub default_directory: Option<String>,
}

/// Request payload for `pick_save_snapshot_file` (strictly `.hashed` save destination).
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SaveSnapshotDialogRequest {
    /// Optional custom dialog window title.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional starting directory opened by the system explorer.
    #[serde(default)]
    pub default_directory: Option<String>,
    /// Optional suggested file name (automatically ensured to end with `.hashed`).
    #[serde(default)]
    pub default_file_name: Option<String>,
    /// Whether creating new directories is allowed inside the save dialog (macOS; default: `true`).
    #[serde(default)]
    pub can_create_directories: Option<bool>,
}

/// Request payload for `pick_file` (strict single-regular-file OS picker).
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PickFileRequest {
    /// Optional custom dialog window title.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional starting directory opened by the system explorer.
    #[serde(default)]
    pub default_directory: Option<String>,
    /// Optional strict extension filters; when non-empty, only matching files can be chosen.
    #[serde(default)]
    pub filters: Vec<DialogFileFilter>,
}

/// Request payload for `pick_save_export_file` (strictly enforces the chosen export format).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SaveExportDialogRequest {
    /// Target export format controlling the OS filter and destination extension validation.
    pub format: ExportDialogFormat,
    /// Optional custom dialog window title.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional starting directory opened by the system explorer.
    #[serde(default)]
    pub default_directory: Option<String>,
    /// Optional suggested file name (automatically ensured to end with the format extension).
    #[serde(default)]
    pub default_file_name: Option<String>,
    /// Whether creating new directories is allowed inside the save dialog (macOS; default: `true`).
    #[serde(default)]
    pub can_create_directories: Option<bool>,
}

/// Response returned by single-path open dialogs (`pick_folder`, `pick_snapshot_file`, `pick_file`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DialogPathResponse {
    /// Validated local filesystem path, or `None` when the user cancelled the dialog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// `true` when the user closed or cancelled the dialog without choosing a path.
    pub cancelled: bool,
}

impl DialogPathResponse {
    /// Creates a cancelled single-path dialog response.
    #[must_use]
    pub const fn cancelled() -> Self {
        Self {
            path: None,
            cancelled: true,
        }
    }

    /// Creates a selected single-path dialog response.
    #[must_use]
    pub const fn selected(path: String) -> Self {
        Self {
            path: Some(path),
            cancelled: false,
        }
    }
}

/// Response returned by multi-path open dialogs (`pick_snapshot_files`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DialogPathsResponse {
    /// Validated, deduplicated local filesystem paths (empty when cancelled).
    pub paths: Vec<String>,
    /// `true` when the user closed or cancelled the dialog without choosing any path.
    pub cancelled: bool,
}

impl DialogPathsResponse {
    /// Creates a cancelled multi-path dialog response.
    #[must_use]
    pub const fn cancelled() -> Self {
        Self {
            paths: Vec::new(),
            cancelled: true,
        }
    }

    /// Creates a selected multi-path dialog response.
    #[must_use]
    pub const fn selected(paths: Vec<String>) -> Self {
        Self {
            paths,
            cancelled: false,
        }
    }
}

/// Response returned by save dialogs (`pick_save_snapshot_file`, `pick_save_export_file`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DialogSavePathResponse {
    /// Validated destination path with the required extension guaranteed, or `None` if cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// `true` when the user closed or cancelled the dialog.
    pub cancelled: bool,
    /// `true` when the required extension was automatically appended because the user omitted it.
    pub extension_appended: bool,
    /// `true` when a regular file already exists at the resolved destination path.
    pub already_exists: bool,
}

impl DialogSavePathResponse {
    /// Creates a cancelled save dialog response.
    #[must_use]
    pub const fn cancelled() -> Self {
        Self {
            path: None,
            cancelled: true,
            extension_appended: false,
            already_exists: false,
        }
    }
}

// ---------------------------------------------------------------------------
// OS Desktop Notification DTOs
// ---------------------------------------------------------------------------

#[allow(clippy::option_option)]
fn deserialize_optional_nullable_string<'de, D>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

/// Partial update payload for `update_notification_settings`.
///
/// Omitted fields preserve their current values. Passing `"sound": null` or an empty string clears
/// the configured notification sound.
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UpdateNotificationSettingsRequest {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub only_when_unfocused: Option<bool>,
    #[serde(default)]
    pub min_duration_ms: Option<u64>,
    #[serde(default)]
    pub notify_on_error: Option<bool>,
    #[serde(default)]
    pub locale: Option<NotificationLocale>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_nullable_string"
    )]
    pub sound: Option<Option<String>>,
}

/// Response payload for `get_notification_permission` and `request_notification_permission`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NotificationPermissionResponse {
    pub permission: NotificationPermissionState,
    pub granted: bool,
    pub supported: bool,
}

impl NotificationPermissionResponse {
    /// Builds a permission response from a resolved [`NotificationPermissionState`].
    #[must_use]
    pub const fn from_permission(permission: NotificationPermissionState) -> Self {
        Self {
            permission,
            granted: permission.is_granted(),
            supported: true,
        }
    }
}

/// Request payload for `send_notification`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SendNotificationRequest {
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub sound: Option<String>,
    #[serde(default)]
    pub category: Option<NotificationCategory>,
    /// When `true`, suppresses delivery if the primary `BulkHash` window is currently focused.
    #[serde(default)]
    pub only_when_unfocused: bool,
    /// When `true`, suppresses delivery if automatic notifications are disabled in settings.
    #[serde(default)]
    pub respect_enabled_setting: bool,
}

/// Optional request payload for `send_test_notification`.
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SendTestNotificationRequest {
    #[serde(default)]
    pub locale: Option<NotificationLocale>,
}

/// Response payload returned by `send_notification` and `send_test_notification`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SendNotificationResponse {
    pub delivered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification_id: Option<i32>,
    pub outcome: NotificationDispatchOutcome,
    pub permission: NotificationPermissionState,
}

// ---------------------------------------------------------------------------
// Local Settings & Recent Files DTOs
// ---------------------------------------------------------------------------

#[allow(clippy::option_option)]
fn deserialize_optional_nullable_usize<'de, D>(
    deserializer: D,
) -> Result<Option<Option<usize>>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Some(Option::<usize>::deserialize(deserializer)?))
}

/// Response payload returned by `get_settings_info`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SettingsInfoResponse {
    pub settings: AppSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_path: Option<String>,
    pub persisted: bool,
}

/// Partial update payload for `update_settings`.
///
/// Omitted fields preserve their current values. Passing `null` for `default_thread_count`,
/// `default_save_directory`, or `default_scan_directory` clears the corresponding override.
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UpdateSettingsRequest {
    #[serde(default)]
    pub default_algorithm: Option<HashAlgorithm>,
    #[serde(default)]
    pub default_compression_level: Option<CompressionLevel>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_nullable_usize"
    )]
    pub default_thread_count: Option<Option<usize>>,
    #[serde(default)]
    pub default_hidden_filter: Option<HiddenFileFilter>,
    #[serde(default)]
    pub default_ignore_patterns: Option<Vec<String>>,
    #[serde(default)]
    pub default_ignore_case_insensitive: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_nullable_string"
    )]
    pub default_save_directory: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_optional_nullable_string"
    )]
    pub default_scan_directory: Option<Option<String>>,
    #[serde(default)]
    pub theme: Option<ThemeMode>,
    #[serde(default)]
    pub light_theme: Option<String>,
    #[serde(default)]
    pub dark_theme: Option<String>,
    #[serde(default)]
    pub font_family: Option<String>,
    #[serde(default)]
    pub locale: Option<AppLocale>,
    #[serde(default)]
    pub custom_titlebar_enabled: Option<bool>,
    #[serde(default)]
    pub sound_effects_enabled: Option<bool>,
    #[serde(default)]
    pub onboarding_completed: Option<bool>,
    #[serde(default)]
    pub diff_view_mode: Option<DiffViewMode>,
    #[serde(default)]
    pub diff_hide_unchanged: Option<bool>,
    #[serde(default)]
    pub max_recent_files: Option<usize>,
    #[serde(default)]
    pub notifications: Option<UpdateNotificationSettingsRequest>,
}

/// Optional request payload for `reset_settings`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ResetSettingsRequest {
    #[serde(default)]
    pub preserve_recent_files: bool,
}

/// Optional filter payload for `list_recent_files`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ListRecentFilesRequest {
    #[serde(default)]
    pub kind: Option<RecentEntryKind>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Request payload for `add_recent_file`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AddRecentFileRequest {
    pub path: String,
    #[serde(default)]
    pub kind: RecentEntryKind,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub algorithm: Option<HashAlgorithm>,
    #[serde(default)]
    pub file_count: Option<usize>,
    #[serde(default)]
    pub encrypted: Option<bool>,
    #[serde(default)]
    pub pinned: bool,
}

/// Request payload for `remove_recent_file`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RemoveRecentFileRequest {
    pub path: String,
    #[serde(default)]
    pub kind: Option<RecentEntryKind>,
}

/// Request payload for `toggle_pin_recent_file`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PinRecentFileRequest {
    pub path: String,
    #[serde(default)]
    pub kind: Option<RecentEntryKind>,
    pub pinned: bool,
}

/// Optional request payload for `clear_recent_files`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClearRecentFilesRequest {
    #[serde(default)]
    pub keep_pinned: bool,
}

/// Optional request payload for `prune_missing_recent_files`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PruneRecentFilesRequest {
    #[serde(default)]
    pub keep_pinned: bool,
}

/// Response payload returned by `prune_missing_recent_files`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PruneRecentFilesResponse {
    pub removed_count: usize,
    pub recent_files: Vec<RecentFileEntry>,
}

/// Request payload for `reveal_in_file_manager`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RevealInFileManagerRequest {
    /// Absolute filesystem path to a file or directory (or base root directory when
    /// `relative_path` is provided).
    pub path: String,
    /// Optional `/`-separated relative path inside `path` (e.g. an entry inside a snapshot or
    /// diff tree).
    #[serde(default)]
    pub relative_path: Option<String>,
}

/// Response payload returned by `reveal_in_file_manager`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RevealInFileManagerResponse {
    /// Concrete filesystem path opened or highlighted in the OS file manager.
    pub revealed_path: String,
    /// `true` when the exact target did not exist on disk and the nearest existing parent
    /// directory was opened instead.
    pub fallback_to_parent: bool,
}

/// Configuration options for rendering or saving a Markdown changelog from a loaded diff session.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MarkdownChangelogRequestOptions {
    /// Optional custom top-level document heading (`# <title>`).
    #[serde(default)]
    pub title: Option<String>,
    /// Optional explicit output language (`en` or `de`); defaults to the active app locale.
    #[serde(default)]
    pub locale: Option<MarkdownExportLocale>,
    /// Include added files (default: `true`).
    #[serde(default = "default_true")]
    pub include_added: bool,
    /// Include modified files (default: `true`).
    #[serde(default = "default_true")]
    pub include_modified: bool,
    /// Include removed files (default: `true`).
    #[serde(default = "default_true")]
    pub include_removed: bool,
    /// Include errored files (default: `true`).
    #[serde(default = "default_true")]
    pub include_errors: bool,
    /// Include unchanged files (default: `false`).
    #[serde(default)]
    pub include_unchanged: bool,
    /// Include hash columns (default: `true`).
    #[serde(default = "default_true")]
    pub include_hashes: bool,
    /// Render full hashes instead of compact 12-character prefixes (default: `false`).
    #[serde(default)]
    pub full_hashes: bool,
    /// Include file size and delta columns (default: `true`).
    #[serde(default = "default_true")]
    pub include_sizes: bool,
    /// Include UTC modification timestamp columns (default: `false`).
    #[serde(default)]
    pub include_timestamps: bool,
    /// Include comparison warnings when present (default: `true`).
    #[serde(default = "default_true")]
    pub include_warnings: bool,
    /// Include storage impact summary table (default: `true`).
    #[serde(default = "default_true")]
    pub include_storage_summary: bool,
    /// Group file entries inside each status section by parent directory (default: `false`).
    #[serde(default)]
    pub group_by_folder: bool,
    /// Optional case-insensitive search substring filter.
    #[serde(default)]
    pub query: Option<String>,
    /// Optional case-insensitive file extension filter (with or without leading `.`).
    #[serde(default)]
    pub extension: Option<String>,
    /// Optional cap on rows per status section (primarily used for UI previews).
    #[serde(default)]
    pub max_entries_per_section: Option<usize>,
}

impl Default for MarkdownChangelogRequestOptions {
    fn default() -> Self {
        Self {
            title: None,
            locale: None,
            include_added: true,
            include_modified: true,
            include_removed: true,
            include_errors: true,
            include_unchanged: false,
            include_hashes: true,
            full_hashes: false,
            include_sizes: true,
            include_timestamps: false,
            include_warnings: true,
            include_storage_summary: true,
            group_by_folder: false,
            query: None,
            extension: None,
            max_entries_per_section: None,
        }
    }
}

/// Request payload for `export_diff_markdown`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExportDiffMarkdownRequest {
    /// Active backend diff session ID.
    pub diff_id: u64,
    /// Destination `.md` file path on disk.
    pub destination_path: String,
    /// Optional formatting and filtering configuration.
    #[serde(default)]
    pub options: MarkdownChangelogRequestOptions,
}

/// Response payload returned by `export_diff_markdown`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExportDiffMarkdownResponse {
    /// Diff session ID that was exported.
    pub diff_id: u64,
    /// Concrete filesystem path where the `.md` changelog was written.
    pub saved_path: String,
    /// Rendering and file-size summary for the exported Markdown document.
    pub stats: MarkdownExportStats,
}

/// Request payload for `preview_diff_markdown`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewDiffMarkdownRequest {
    /// Active backend diff session ID.
    pub diff_id: u64,
    /// Optional formatting and filtering configuration.
    #[serde(default)]
    pub options: MarkdownChangelogRequestOptions,
}

/// Response payload returned by `preview_diff_markdown`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewDiffMarkdownResponse {
    /// Diff session ID that was rendered.
    pub diff_id: u64,
    /// Rendered GitHub-Flavored Markdown preview text.
    pub markdown: String,
    /// Rendering summary for the preview document.
    pub stats: MarkdownExportStats,
    /// `true` when one or more entries were omitted due to `max_entries_per_section`.
    pub preview_truncated: bool,
}

/// Configuration options for rendering or saving a standalone HTML report from a loaded diff
/// session, with optional client-side AES-256-GCM password encryption.
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HtmlReportRequestOptions {
    /// Optional custom document title.
    #[serde(default)]
    pub title: Option<String>,
    /// Optional explicit output language (`en` or `de`); defaults to the active app locale.
    #[serde(default)]
    pub locale: Option<MarkdownExportLocale>,
    /// Initial color theme (`system`, `light`, or `dark`).
    #[serde(default)]
    pub theme: HtmlReportTheme,
    /// Include added files (default: `true`).
    #[serde(default = "default_true")]
    pub include_added: bool,
    /// Include modified files (default: `true`).
    #[serde(default = "default_true")]
    pub include_modified: bool,
    /// Include removed files (default: `true`).
    #[serde(default = "default_true")]
    pub include_removed: bool,
    /// Include errored files (default: `true`).
    #[serde(default = "default_true")]
    pub include_errors: bool,
    /// Include unchanged files (default: `false`).
    #[serde(default)]
    pub include_unchanged: bool,
    /// Include hash columns (default: `true`).
    #[serde(default = "default_true")]
    pub include_hashes: bool,
    /// Default to showing full hashes instead of compact 12-character prefixes (default: `false`).
    #[serde(default)]
    pub full_hashes: bool,
    /// Include file size and delta columns (default: `true`).
    #[serde(default = "default_true")]
    pub include_sizes: bool,
    /// Include UTC modification timestamp columns (default: `false`).
    #[serde(default)]
    pub include_timestamps: bool,
    /// Include comparison warnings when present (default: `true`).
    #[serde(default = "default_true")]
    pub include_warnings: bool,
    /// Include storage impact summary card (default: `true`).
    #[serde(default = "default_true")]
    pub include_storage_summary: bool,
    /// Default file view mode to grouped by parent directory (default: `false`).
    #[serde(default)]
    pub group_by_folder: bool,
    /// Optional case-insensitive search substring filter.
    #[serde(default)]
    pub query: Option<String>,
    /// Optional case-insensitive file extension filter (with or without leading `.`).
    #[serde(default)]
    pub extension: Option<String>,
    /// Optional cap on rows per status section (primarily used for UI previews).
    #[serde(default)]
    pub max_entries_per_section: Option<usize>,
    /// Optional password for AES-256-GCM + PBKDF2-HMAC-SHA256 encryption of the report payload.
    #[serde(default, skip_serializing)]
    pub password: Option<SecretString>,
    /// Optional unencrypted public hint shown on the password unlock screen.
    #[serde(default)]
    pub password_hint: Option<String>,
}

impl fmt::Debug for HtmlReportRequestOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HtmlReportRequestOptions")
            .field("title", &self.title)
            .field("locale", &self.locale)
            .field("theme", &self.theme)
            .field("include_added", &self.include_added)
            .field("include_modified", &self.include_modified)
            .field("include_removed", &self.include_removed)
            .field("include_errors", &self.include_errors)
            .field("include_unchanged", &self.include_unchanged)
            .field("include_hashes", &self.include_hashes)
            .field("full_hashes", &self.full_hashes)
            .field("include_sizes", &self.include_sizes)
            .field("include_timestamps", &self.include_timestamps)
            .field("include_warnings", &self.include_warnings)
            .field("include_storage_summary", &self.include_storage_summary)
            .field("group_by_folder", &self.group_by_folder)
            .field("query", &self.query)
            .field("extension", &self.extension)
            .field("max_entries_per_section", &self.max_entries_per_section)
            .field("password", &self.password.as_ref().map(|_| "[REDACTED]"))
            .field("password_hint", &self.password_hint)
            .finish()
    }
}

impl Default for HtmlReportRequestOptions {
    fn default() -> Self {
        Self {
            title: None,
            locale: None,
            theme: HtmlReportTheme::System,
            include_added: true,
            include_modified: true,
            include_removed: true,
            include_errors: true,
            include_unchanged: false,
            include_hashes: true,
            full_hashes: false,
            include_sizes: true,
            include_timestamps: false,
            include_warnings: true,
            include_storage_summary: true,
            group_by_folder: false,
            query: None,
            extension: None,
            max_entries_per_section: None,
            password: None,
            password_hint: None,
        }
    }
}

/// Request payload for `export_diff_html`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExportDiffHtmlRequest {
    /// Active backend diff session ID.
    pub diff_id: u64,
    /// Destination `.html` file path on disk.
    pub destination_path: String,
    /// Optional formatting, filtering, theme, and password encryption options.
    #[serde(default)]
    pub options: HtmlReportRequestOptions,
}

/// Response payload returned by `export_diff_html`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExportDiffHtmlResponse {
    /// Diff session ID that was exported.
    pub diff_id: u64,
    /// Concrete filesystem path where the `.html` report was written.
    pub saved_path: String,
    /// Rendering, encryption, and file-size summary for the exported HTML report.
    pub stats: HtmlExportStats,
}

/// Request payload for `preview_diff_html`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewDiffHtmlRequest {
    /// Active backend diff session ID.
    pub diff_id: u64,
    /// Optional formatting, filtering, theme, and password encryption options.
    #[serde(default)]
    pub options: HtmlReportRequestOptions,
}

/// Response payload returned by `preview_diff_html`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewDiffHtmlResponse {
    /// Diff session ID that was rendered.
    pub diff_id: u64,
    /// Rendered standalone HTML document preview.
    pub html: String,
    /// Rendering summary for the preview document.
    pub stats: HtmlExportStats,
    /// `true` when one or more entries were omitted due to `max_entries_per_section`.
    pub preview_truncated: bool,
}

/// Configuration options for rendering or saving a `CSV` table from a loaded diff session.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CsvExportRequestOptions {
    /// Column delimiter (`comma`, `semicolon`, or `tab`).
    #[serde(default)]
    pub delimiter: CsvDelimiter,
    /// Prepend a `UTF-8` byte-order mark (`BOM`) for `Excel` compatibility (default: `true`).
    #[serde(default = "default_true")]
    pub include_bom: bool,
    /// Include the header row (default: `true`).
    #[serde(default = "default_true")]
    pub include_header: bool,
    /// Prefix text cells starting with formula trigger characters to guard against `CSV` formula
    /// injection in `Excel` (default: `true`).
    #[serde(default = "default_true")]
    pub sanitize_formulas: bool,
    /// Include added files (default: `true`).
    #[serde(default = "default_true")]
    pub include_added: bool,
    /// Include modified files (default: `true`).
    #[serde(default = "default_true")]
    pub include_modified: bool,
    /// Include removed files (default: `true`).
    #[serde(default = "default_true")]
    pub include_removed: bool,
    /// Include errored files (default: `true`).
    #[serde(default = "default_true")]
    pub include_errors: bool,
    /// Include unchanged files (default: `false`).
    #[serde(default)]
    pub include_unchanged: bool,
    /// Include hash columns (default: `true`).
    #[serde(default = "default_true")]
    pub include_hashes: bool,
    /// Include byte size and delta columns (default: `true`).
    #[serde(default = "default_true")]
    pub include_sizes: bool,
    /// Include `UTC` modification timestamp columns (default: `true`).
    #[serde(default = "default_true")]
    pub include_timestamps: bool,
    /// Optional case-insensitive path/filename substring filter.
    #[serde(default)]
    pub query: Option<String>,
    /// Optional case-insensitive file extension filter (with or without leading `.`).
    #[serde(default)]
    pub extension: Option<String>,
    /// Optional maximum row cap (primarily used for UI previews).
    #[serde(default)]
    pub max_entries: Option<usize>,
}

impl Default for CsvExportRequestOptions {
    fn default() -> Self {
        Self {
            delimiter: CsvDelimiter::Comma,
            include_bom: true,
            include_header: true,
            sanitize_formulas: true,
            include_added: true,
            include_modified: true,
            include_removed: true,
            include_errors: true,
            include_unchanged: false,
            include_hashes: true,
            include_sizes: true,
            include_timestamps: true,
            query: None,
            extension: None,
            max_entries: None,
        }
    }
}

/// Request payload for `export_diff_csv`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExportDiffCsvRequest {
    /// Active backend diff session ID.
    pub diff_id: u64,
    /// Destination `.csv` file path on disk.
    pub destination_path: String,
    /// Optional formatting and filtering options.
    #[serde(default)]
    pub options: CsvExportRequestOptions,
}

/// Response payload returned by `export_diff_csv`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExportDiffCsvResponse {
    /// Diff session ID that was exported.
    pub diff_id: u64,
    /// Concrete filesystem path where the `.csv` table was written.
    pub saved_path: String,
    /// Row count and byte-size summary for the exported `CSV` file.
    pub stats: CsvExportStats,
}

/// Request payload for `preview_diff_csv`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewDiffCsvRequest {
    /// Active backend diff session ID.
    pub diff_id: u64,
    /// Optional formatting and filtering options.
    #[serde(default)]
    pub options: CsvExportRequestOptions,
}

/// Response payload returned by `preview_diff_csv`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewDiffCsvResponse {
    /// Diff session ID that was rendered.
    pub diff_id: u64,
    /// Rendered `CSV` preview text.
    pub csv: String,
    /// Rendering summary for the preview document.
    pub stats: CsvExportStats,
    /// `true` when one or more rows were omitted due to `max_entries`.
    pub preview_truncated: bool,
}

/// Configuration options for rendering or saving a `JSON` dataset from a loaded diff session.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JsonExportRequestOptions {
    /// Pretty-print indented `JSON` (`true`, default) or emit compact single-line `JSON` (`false`).
    #[serde(default = "default_true")]
    pub pretty: bool,
    /// Include the `metadata` object (default: `true`).
    #[serde(default = "default_true")]
    pub include_metadata: bool,
    /// Include the `summary` object (default: `true`).
    #[serde(default = "default_true")]
    pub include_summary: bool,
    /// Include comparison warnings (default: `true`).
    #[serde(default = "default_true")]
    pub include_warnings: bool,
    /// Include added files (default: `true`).
    #[serde(default = "default_true")]
    pub include_added: bool,
    /// Include modified files (default: `true`).
    #[serde(default = "default_true")]
    pub include_modified: bool,
    /// Include removed files (default: `true`).
    #[serde(default = "default_true")]
    pub include_removed: bool,
    /// Include errored files (default: `true`).
    #[serde(default = "default_true")]
    pub include_errors: bool,
    /// Include unchanged files (default: `false`).
    #[serde(default)]
    pub include_unchanged: bool,
    /// Include file hashes (default: `true`).
    #[serde(default = "default_true")]
    pub include_hashes: bool,
    /// Include file sizes and deltas (default: `true`).
    #[serde(default = "default_true")]
    pub include_sizes: bool,
    /// Include `UTC` modification timestamps (default: `true`).
    #[serde(default = "default_true")]
    pub include_timestamps: bool,
    /// Optional case-insensitive path/filename substring filter.
    #[serde(default)]
    pub query: Option<String>,
    /// Optional case-insensitive file extension filter (with or without leading `.`).
    #[serde(default)]
    pub extension: Option<String>,
    /// Optional maximum entry cap (primarily used for UI previews).
    #[serde(default)]
    pub max_entries: Option<usize>,
}

impl Default for JsonExportRequestOptions {
    fn default() -> Self {
        Self {
            pretty: true,
            include_metadata: true,
            include_summary: true,
            include_warnings: true,
            include_added: true,
            include_modified: true,
            include_removed: true,
            include_errors: true,
            include_unchanged: false,
            include_hashes: true,
            include_sizes: true,
            include_timestamps: true,
            query: None,
            extension: None,
            max_entries: None,
        }
    }
}

/// Request payload for `export_diff_json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExportDiffJsonRequest {
    /// Active backend diff session ID.
    pub diff_id: u64,
    /// Destination `.json` file path on disk.
    pub destination_path: String,
    /// Optional formatting and filtering options.
    #[serde(default)]
    pub options: JsonExportRequestOptions,
}

/// Response payload returned by `export_diff_json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExportDiffJsonResponse {
    /// Diff session ID that was exported.
    pub diff_id: u64,
    /// Concrete filesystem path where the `.json` dataset was written.
    pub saved_path: String,
    /// Entry count and byte-size summary for the exported `JSON` file.
    pub stats: JsonExportStats,
}

/// Request payload for `preview_diff_json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewDiffJsonRequest {
    /// Active backend diff session ID.
    pub diff_id: u64,
    /// Optional formatting and filtering options.
    #[serde(default)]
    pub options: JsonExportRequestOptions,
}

/// Response payload returned by `preview_diff_json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewDiffJsonResponse {
    /// Diff session ID that was rendered.
    pub diff_id: u64,
    /// Rendered `JSON` preview text.
    pub json: String,
    /// Rendering summary for the preview document.
    pub stats: JsonExportStats,
    /// `true` when one or more entries were omitted due to `max_entries`.
    pub preview_truncated: bool,
}
