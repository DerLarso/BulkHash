use crate::app::notifications::{
    NotificationLocale, NotificationSettings, clamp_notification_min_duration_ms,
    validate_notification_sound,
};
use crate::core::{
    hash_manager::HashAlgorithm,
    hidden_filter::HiddenFileFilter,
    ignore_list::IgnoreList,
    io::{bulk_hash_error::BulkHashError, compression::CompressionLevel},
};
use chrono::{DateTime, Utc};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Current JSON schema version written to `settings.json`.
pub const CURRENT_SETTINGS_SCHEMA_VERSION: u32 = 1;

/// Filename used to persist user preferences inside `AppDirectories::config_dir`.
pub const SETTINGS_FILE_NAME: &str = "settings.json";

/// Tauri event name emitted whenever persisted application settings or recent files change.
pub const SETTINGS_CHANGED_EVENT: &str = "bulkhash:settings-changed";

/// Default maximum number of unpinned recent file/directory entries kept in `settings.json`.
pub const DEFAULT_MAX_RECENT_FILES: usize = 15;

/// Upper bound for `max_recent_files`.
pub const MAX_RECENT_FILES_LIMIT: usize = 100;

/// Upper bound for `default_thread_count` (`None` = automatic / all Rayon worker threads).
pub const MAX_DEFAULT_THREAD_COUNT: usize = 256;

/// Maximum number of default ignore patterns stored in settings.
pub const MAX_DEFAULT_IGNORE_PATTERNS: usize = 256;

/// Maximum character length of a single default ignore pattern.
pub const MAX_IGNORE_PATTERN_LEN: usize = 512;

/// Maximum character length of a recent entry label.
pub const MAX_RECENT_LABEL_LEN: usize = 256;

/// Default light mode theme preset identifier.
pub const DEFAULT_LIGHT_THEME_ID: &str = "default-light";

/// Default dark mode theme preset identifier (Catppuccin Mocha).
pub const DEFAULT_DARK_THEME_ID: &str = "catppuccin-mocha";

/// Default UI font preset identifier (`Inter`).
pub const DEFAULT_FONT_FAMILY_ID: &str = "inter";

/// Maximum character length of a theme or font preset identifier.
pub const MAX_THEME_ID_LEN: usize = 64;

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(1);

const fn default_schema_version() -> u32 {
    CURRENT_SETTINGS_SCHEMA_VERSION
}

const fn default_max_recent_files() -> usize {
    DEFAULT_MAX_RECENT_FILES
}

const fn default_custom_titlebar_enabled() -> bool {
    true
}

fn default_light_theme() -> String {
    String::from(DEFAULT_LIGHT_THEME_ID)
}

fn default_dark_theme() -> String {
    String::from(DEFAULT_DARK_THEME_ID)
}

fn default_font_family() -> String {
    String::from(DEFAULT_FONT_FAMILY_ID)
}

/// Preferred UI color theme persisted in user settings.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Preferred UI display language persisted in user settings.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum AppLocale {
    #[default]
    En,
    De,
}

impl From<AppLocale> for NotificationLocale {
    fn from(value: AppLocale) -> Self {
        match value {
            AppLocale::En => Self::En,
            AppLocale::De => Self::De,
        }
    }
}

impl From<NotificationLocale> for AppLocale {
    fn from(value: NotificationLocale) -> Self {
        match value {
            NotificationLocale::En => Self::En,
            NotificationLocale::De => Self::De,
        }
    }
}

/// Default layout mode for the visual diff comparison view.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DiffViewMode {
    #[default]
    Unified,
    SideBySide,
}

/// Category of an entry recorded in the user's recent files/folders list.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RecentEntryKind {
    #[default]
    Snapshot,
    Directory,
    File,
}

/// Single persisted entry in the user's recently opened snapshots, scanned directories, or hashed
/// files list.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RecentFileEntry {
    /// Absolute or user-supplied filesystem path.
    pub path: String,
    /// Kind of target (`snapshot`, `directory`, or `file`).
    #[serde(default)]
    pub kind: RecentEntryKind,
    /// Optional human-readable label (defaults to the path's file or directory name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// UTC timestamp of the most recent open/save/scan activity.
    pub last_opened_at_utc: DateTime<Utc>,
    /// Optional hash algorithm recorded for `.hashed` snapshots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub algorithm: Option<HashAlgorithm>,
    /// Optional total file count recorded for `.hashed` snapshots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_count: Option<usize>,
    /// Optional encryption indicator recorded for `.hashed` snapshots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted: Option<bool>,
    /// When `true`, this entry stays pinned at the top of the recent list and is not evicted by
    /// `max_recent_files`.
    #[serde(default)]
    pub pinned: bool,
}

impl RecentFileEntry {
    /// Constructs a new [`RecentFileEntry`] stamped with the current UTC time and an inferred
    /// display label from the path's final component.
    #[must_use]
    pub fn new(path: impl Into<String>, kind: RecentEntryKind) -> Self {
        let path = path.into();
        let label = infer_label_from_path(&path);
        Self {
            path,
            kind,
            label,
            last_opened_at_utc: Utc::now(),
            algorithm: None,
            file_count: None,
            encrypted: None,
            pinned: false,
        }
    }

    /// Creates a [`RecentFileEntry`] for a `.hashed` snapshot archive with optional metadata.
    #[must_use]
    pub fn snapshot(
        path: impl Into<String>,
        algorithm: Option<HashAlgorithm>,
        file_count: Option<usize>,
        encrypted: Option<bool>,
    ) -> Self {
        let mut entry = Self::new(path, RecentEntryKind::Snapshot);
        entry.algorithm = algorithm;
        entry.file_count = file_count;
        entry.encrypted = encrypted;
        entry
    }

    /// Creates a [`RecentFileEntry`] for a scanned directory.
    #[must_use]
    pub fn directory(path: impl Into<String>, algorithm: Option<HashAlgorithm>) -> Self {
        let mut entry = Self::new(path, RecentEntryKind::Directory);
        entry.algorithm = algorithm;
        entry
    }
}

/// Complete persisted user preferences and recent-files store serialized to `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppSettings {
    /// Schema version for forward/backward compatibility.
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// Default hash algorithm used for scans, single-file hashing, and live comparisons when not
    /// overridden per request.
    #[serde(default)]
    pub default_algorithm: HashAlgorithm,
    /// Default ZIP compression level used when saving `.hashed` snapshot archives.
    #[serde(default)]
    pub default_compression_level: CompressionLevel,
    /// Optional worker thread count override (`None` = automatic / all Rayon threads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_thread_count: Option<usize>,
    /// Default hidden/system file exclusion filter for directory scans.
    #[serde(default)]
    pub default_hidden_filter: HiddenFileFilter,
    /// Default gitignore-style ignore patterns applied when a scan does not provide an explicit
    /// ignore configuration.
    #[serde(default)]
    pub default_ignore_patterns: Vec<String>,
    /// Whether `default_ignore_patterns` are matched case-insensitively.
    #[serde(default)]
    pub default_ignore_case_insensitive: bool,
    /// Optional default directory for saving `.hashed` snapshots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_save_directory: Option<String>,
    /// Optional default directory pre-selected when picking a folder to scan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_scan_directory: Option<String>,
    /// Preferred UI color theme (`system`, `light`, `dark`).
    #[serde(default)]
    pub theme: ThemeMode,
    /// Selected light-mode theme preset identifier (e.g. `"default-light"`, `"catppuccin-latte"`).
    #[serde(default = "default_light_theme")]
    pub light_theme: String,
    /// Selected dark-mode theme preset identifier (e.g. `"catppuccin-mocha"`, `"nord-dark"`).
    #[serde(default = "default_dark_theme")]
    pub dark_theme: String,
    /// Selected UI font preset identifier (e.g. `"inter"`, `"ibm-plex-sans"`, `"system"`).
    #[serde(default = "default_font_family")]
    pub font_family: String,
    /// Preferred UI language (`en`, `de`).
    #[serde(default)]
    pub locale: AppLocale,
    /// Whether the custom frameless window headbar is enabled on supported desktop OSes.
    #[serde(default = "default_custom_titlebar_enabled")]
    pub custom_titlebar_enabled: bool,
    /// Whether optional completion sound effects are enabled in the frontend.
    #[serde(default)]
    pub sound_effects_enabled: bool,
    /// Whether the first-run onboarding tour has been completed or dismissed.
    #[serde(default)]
    pub onboarding_completed: bool,
    /// Preferred layout mode for the visual diff comparison view.
    #[serde(default)]
    pub diff_view_mode: DiffViewMode,
    /// Whether unchanged files are hidden by default in the visual diff view.
    #[serde(default)]
    pub diff_hide_unchanged: bool,
    /// OS desktop notification preferences.
    #[serde(default)]
    pub notifications: NotificationSettings,
    /// Maximum number of unpinned recent entries retained in `recent_files`.
    #[serde(default = "default_max_recent_files")]
    pub max_recent_files: usize,
    /// Recently opened `.hashed` snapshots, scanned directories, and hashed files (pinned first,
    /// then newest first).
    #[serde(default)]
    pub recent_files: Vec<RecentFileEntry>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SETTINGS_SCHEMA_VERSION,
            default_algorithm: HashAlgorithm::default(),
            default_compression_level: CompressionLevel::default(),
            default_thread_count: None,
            default_hidden_filter: HiddenFileFilter::include_all(),
            default_ignore_patterns: Vec::new(),
            default_ignore_case_insensitive: false,
            default_save_directory: None,
            default_scan_directory: None,
            theme: ThemeMode::System,
            light_theme: default_light_theme(),
            dark_theme: default_dark_theme(),
            font_family: default_font_family(),
            locale: AppLocale::En,
            custom_titlebar_enabled: default_custom_titlebar_enabled(),
            sound_effects_enabled: false,
            onboarding_completed: false,
            diff_view_mode: DiffViewMode::Unified,
            diff_hide_unchanged: false,
            notifications: NotificationSettings::default(),
            max_recent_files: DEFAULT_MAX_RECENT_FILES,
            recent_files: Vec::new(),
        }
    }
}

impl AppSettings {
    /// Normalizes all bounds, deduplicates recent entries, and ensures internal invariants hold.
    ///
    /// Safe to run on settings loaded from disk (including older or hand-edited `settings.json`
    /// files) without failing.
    pub fn normalize(&mut self) {
        self.schema_version = CURRENT_SETTINGS_SCHEMA_VERSION;
        self.default_thread_count = normalize_thread_count(self.default_thread_count);
        self.max_recent_files = clamp_max_recent_files(self.max_recent_files);
        self.light_theme = sanitize_preset_id_lossy(&self.light_theme, DEFAULT_LIGHT_THEME_ID);
        self.dark_theme = sanitize_preset_id_lossy(&self.dark_theme, DEFAULT_DARK_THEME_ID);
        self.font_family = sanitize_preset_id_lossy(&self.font_family, DEFAULT_FONT_FAMILY_ID);
        self.notifications.min_duration_ms =
            clamp_notification_min_duration_ms(self.notifications.min_duration_ms);

        // Sanitize optional directory paths on load.
        self.default_save_directory = sanitize_optional_path_lossy(self.default_save_directory.take());
        self.default_scan_directory = sanitize_optional_path_lossy(self.default_scan_directory.take());

        // Sanitize default ignore patterns (drop empty/oversized/invalid entries when loading).
        let mut cleaned_patterns = Vec::with_capacity(self.default_ignore_patterns.len());
        let mut probe =
            IgnoreList::new().with_case_insensitive(self.default_ignore_case_insensitive);
        for raw in self.default_ignore_patterns.drain(..) {
            let trimmed = raw.trim();
            if trimmed.is_empty()
                || trimmed.contains('\0')
                || trimmed.chars().count() > MAX_IGNORE_PATTERN_LEN
            {
                continue;
            }
            if cleaned_patterns.len() >= MAX_DEFAULT_IGNORE_PATTERNS {
                break;
            }
            probe.clear();
            if probe.add_pattern(trimmed).is_ok() {
                cleaned_patterns.push(trimmed.to_owned());
            }
        }
        self.default_ignore_patterns = cleaned_patterns;

        // Sanitize notification sound if hand-edited.
        if let Some(ref sound) = self.notifications.sound
            && validate_notification_sound(Some(sound.as_str()), "notifications.sound").is_err()
        {
            self.notifications.sound = None;
        }

        // Deduplicate, sort, and trim recent files in O(n) using a hash index.
        let mut deduped: Vec<RecentFileEntry> = Vec::with_capacity(self.recent_files.len());
        let mut seen: std::collections::HashMap<(String, RecentEntryKind), usize> =
            std::collections::HashMap::with_capacity(self.recent_files.len());
        for mut entry in self.recent_files.drain(..) {
            if entry.path.trim().is_empty() || entry.path.contains('\0') {
                continue;
            }
            entry.label = normalize_recent_label(entry.label.as_deref(), &entry.path);
            let key = (recent_path_key(&entry.path), entry.kind);
            if let Some(&idx) = seen.get(&key) {
                let existing = &mut deduped[idx];
                if entry.last_opened_at_utc > existing.last_opened_at_utc {
                    let was_pinned = existing.pinned;
                    *existing = entry;
                    existing.pinned = existing.pinned || was_pinned;
                } else {
                    existing.pinned = existing.pinned || entry.pinned;
                }
            } else {
                seen.insert(key, deduped.len());
                deduped.push(entry);
            }
        }
        self.recent_files = deduped;
        self.sort_and_trim_recent_files();
    }

    /// Inserts or updates a recent file/directory entry, preserving its `pinned` flag if it
    /// already existed, and trims unpinned entries to `max_recent_files`.
    pub fn record_recent_entry(&mut self, mut entry: RecentFileEntry) {
        if entry.path.trim().is_empty() || entry.path.contains('\0') {
            return;
        }
        entry.label = normalize_recent_label(entry.label.as_deref(), &entry.path);

        let key = recent_path_key(&entry.path);
        if let Some(pos) = self
            .recent_files
            .iter()
            .position(|item| recent_path_key(&item.path) == key && item.kind == entry.kind)
        {
            let existing = self.recent_files.remove(pos);
            entry.pinned = entry.pinned || existing.pinned;
            if entry.algorithm.is_none() {
                entry.algorithm = existing.algorithm;
            }
            if entry.file_count.is_none() {
                entry.file_count = existing.file_count;
            }
            if entry.encrypted.is_none() {
                entry.encrypted = existing.encrypted;
            }
        }

        self.recent_files.push(entry);
        self.sort_and_trim_recent_files();
    }

    /// Removes all recent entries matching `path` (optionally filtered by `kind`).
    /// Returns the number of removed entries.
    pub fn remove_recent_entry(&mut self, path: &str, kind: Option<RecentEntryKind>) -> usize {
        let key = recent_path_key(path);
        let before = self.recent_files.len();
        self.recent_files.retain(|item| {
            let path_matches = recent_path_key(&item.path) == key;
            let kind_matches = kind.is_none_or(|k| item.kind == k);
            !(path_matches && kind_matches)
        });
        before.saturating_sub(self.recent_files.len())
    }

    /// Sets the `pinned` flag on the matching recent entry. Returns `true` if an entry was updated.
    pub fn set_recent_pinned(
        &mut self,
        path: &str,
        kind: Option<RecentEntryKind>,
        pinned: bool,
    ) -> bool {
        let key = recent_path_key(path);
        let mut updated = false;
        for item in &mut self.recent_files {
            let path_matches = recent_path_key(&item.path) == key;
            let kind_matches = kind.is_none_or(|k| item.kind == k);
            if path_matches && kind_matches {
                item.pinned = pinned;
                updated = true;
            }
        }
        if updated {
            self.sort_and_trim_recent_files();
        }
        updated
    }

    /// Clears recent entries (optionally keeping pinned entries). Returns the number of removed
    /// entries.
    pub fn clear_recent_entries(&mut self, keep_pinned: bool) -> usize {
        let before = self.recent_files.len();
        if keep_pinned {
            self.recent_files.retain(|item| item.pinned);
        } else {
            self.recent_files.clear();
        }
        before.saturating_sub(self.recent_files.len())
    }

    /// Removes recent entries whose paths no longer exist on disk (optionally keeping pinned
    /// entries). Returns the number of removed entries.
    pub fn prune_missing_recent_entries(&mut self, keep_pinned: bool) -> usize {
        let before = self.recent_files.len();
        self.recent_files.retain(|item| {
            if keep_pinned && item.pinned {
                return true;
            }
            Path::new(&item.path).try_exists().unwrap_or(false)
        });
        before.saturating_sub(self.recent_files.len())
    }

    fn sort_and_trim_recent_files(&mut self) {
        self.recent_files.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.last_opened_at_utc.cmp(&a.last_opened_at_utc))
                .then_with(|| a.path.cmp(&b.path))
        });

        let limit = clamp_max_recent_files(self.max_recent_files);
        let mut unpinned_kept = 0usize;
        self.recent_files.retain(|entry| {
            if entry.pinned {
                return true;
            }
            if unpinned_kept < limit {
                unpinned_kept += 1;
                true
            } else {
                false
            }
        });
    }
}

/// Outcome of loading `settings.json` from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsLoadOutcome {
    /// Successfully loaded and normalized settings from disk.
    Loaded(AppSettings),
    /// No settings file existed yet; defaults were returned.
    NotFound(AppSettings),
    /// The existing file was corrupted JSON; it was backed up (if possible) and defaults were
    /// returned.
    RecoveredFromCorruption {
        settings: AppSettings,
        backup_path: Option<PathBuf>,
        reason: String,
    },
}

impl SettingsLoadOutcome {
    /// Consumes the outcome and returns the resulting [`AppSettings`].
    #[must_use]
    pub fn into_settings(self) -> AppSettings {
        match self {
            Self::Loaded(s) | Self::NotFound(s) | Self::RecoveredFromCorruption { settings: s, .. } => {
                s
            }
        }
    }
}

/// Normalizes an optional thread count (`0` -> `None`, otherwise clamped to
/// `1..=MAX_DEFAULT_THREAD_COUNT`).
#[must_use]
pub const fn normalize_thread_count(count: Option<usize>) -> Option<usize> {
    match count {
        None | Some(0) => None,
        Some(n) if n > MAX_DEFAULT_THREAD_COUNT => Some(MAX_DEFAULT_THREAD_COUNT),
        Some(n) => Some(n),
    }
}

/// Clamps `max_recent_files` into `0..=MAX_RECENT_FILES_LIMIT`.
#[must_use]
pub const fn clamp_max_recent_files(limit: usize) -> usize {
    if limit > MAX_RECENT_FILES_LIMIT {
        MAX_RECENT_FILES_LIMIT
    } else {
        limit
    }
}

/// Validates and normalizes a theme preset identifier (`a-z`, `0-9`, `-`, `_`, max
/// [`MAX_THEME_ID_LEN`] characters, starting with an ASCII letter or digit).
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] if the identifier is empty, too long, or contains
/// disallowed characters.
pub fn validate_theme_id(raw: &str, field_name: &str) -> Result<String, BulkHashError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not be empty"
        )));
    }
    if trimmed.len() > MAX_THEME_ID_LEN {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' exceeds maximum length of {MAX_THEME_ID_LEN} characters"
        )));
    }
    let normalized = trimmed.to_ascii_lowercase();
    let mut bytes = normalized.bytes();
    let Some(first) = bytes.next() else {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not be empty"
        )));
    };
    let valid_first = first.is_ascii_lowercase() || first.is_ascii_digit();
    let valid_rest = bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if !valid_first || !valid_rest {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must start with an ASCII letter or digit and only contain lowercase letters, digits, '-' or '_'"
        )));
    }
    Ok(normalized)
}

/// Validates and normalizes a font preset identifier using the same safe ASCII identifier rules
/// as [`validate_theme_id`].
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] if the identifier is empty, too long, or contains
/// disallowed characters.
pub fn validate_font_family_id(raw: &str, field_name: &str) -> Result<String, BulkHashError> {
    validate_theme_id(raw, field_name)
}

/// Validates and normalizes an optional directory path for settings (`None` or empty/whitespace
/// clears the setting; rejects NUL bytes and `..` traversal segments).
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] on invalid characters or path traversal.
pub fn validate_optional_settings_path(
    raw: Option<&str>,
    field_name: &str,
) -> Result<Option<String>, BulkHashError> {
    let Some(value) = raw else {
        return Ok(None);
    };
    if value.trim().is_empty() {
        return Ok(None);
    }
    if value.contains('\0') {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not contain NUL bytes"
        )));
    }
    let has_parent = Path::new(value)
        .components()
        .any(|component| matches!(component, Component::ParentDir))
        || value.split(['/', '\\']).any(|segment| segment == "..");
    if has_parent {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not contain '..' path traversal segments"
        )));
    }
    Ok(Some(value.to_owned()))
}

/// Validates a list of gitignore-style default ignore patterns.
///
/// # Errors
///
/// Returns [`BulkHashError::InvalidArgument`] if the list exceeds limits or contains NUL bytes,
/// or [`BulkHashError::InvalidIgnorePattern`] if any pattern fails syntax validation.
pub fn validate_default_ignore_patterns(
    patterns: &[String],
    case_insensitive: bool,
) -> Result<Vec<String>, BulkHashError> {
    if patterns.len() > MAX_DEFAULT_IGNORE_PATTERNS {
        return Err(BulkHashError::InvalidArgument(format!(
            "'default_ignore_patterns' exceeds maximum of {MAX_DEFAULT_IGNORE_PATTERNS} entries"
        )));
    }

    let mut cleaned = Vec::with_capacity(patterns.len());
    for raw in patterns {
        if raw.contains('\0') {
            return Err(BulkHashError::InvalidArgument(String::from(
                "'default_ignore_patterns' entries must not contain NUL bytes",
            )));
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().count() > MAX_IGNORE_PATTERN_LEN {
            return Err(BulkHashError::InvalidArgument(format!(
                "ignore pattern exceeds maximum length of {MAX_IGNORE_PATTERN_LEN} characters"
            )));
        }
        cleaned.push(trimmed.to_owned());
    }

    let mut validator = IgnoreList::new().with_case_insensitive(case_insensitive);
    validator.add_patterns(&cleaned)?;
    Ok(cleaned)
}

/// Loads [`AppSettings`] from `path` on disk.
///
/// - If the file does not exist, returns [`SettingsLoadOutcome::NotFound`] with default settings.
/// - If the file contains invalid JSON, attempts to back it up next to `path` and returns
///   [`SettingsLoadOutcome::RecoveredFromCorruption`] with default settings so startup never fails.
/// - Returns an error only on unexpected I/O failures (e.g. permission denied).
///
/// # Errors
///
/// Returns [`BulkHashError::SettingsError`] if the file cannot be read due to an OS I/O error
/// other than `NotFound`.
pub fn load_settings_from_path(path: &Path) -> Result<SettingsLoadOutcome, BulkHashError> {
    let raw = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(SettingsLoadOutcome::NotFound(AppSettings::default()));
        }
        Err(err) => {
            return Err(BulkHashError::SettingsError(format!(
                "failed to read settings file '{}': {err}",
                path.display()
            )));
        }
    };

    if raw.trim().is_empty() {
        return Ok(SettingsLoadOutcome::NotFound(AppSettings::default()));
    }

    match serde_json::from_str::<AppSettings>(&raw) {
        Ok(mut parsed) => {
            parsed.normalize();
            Ok(SettingsLoadOutcome::Loaded(parsed))
        }
        Err(parse_err) => {
            let backup_path = backup_corrupted_settings_file(path);
            Ok(SettingsLoadOutcome::RecoveredFromCorruption {
                settings: AppSettings::default(),
                backup_path,
                reason: parse_err.to_string(),
            })
        }
    }
}

/// Atomically persists [`AppSettings`] as pretty-printed JSON to `path`.
///
/// Creates missing parent directories, writes to a unique sibling temporary file, flushes/syncs
/// to disk, and atomically renames the temporary file over `path`.
///
/// # Errors
///
/// Returns [`BulkHashError::SettingsError`] if parent directories cannot be created, serialization
/// fails, or the atomic write/rename fails.
pub fn save_settings_to_path(path: &Path, settings: &AppSettings) -> Result<(), BulkHashError> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    fs::create_dir_all(parent).map_err(|err| {
        BulkHashError::SettingsError(format!(
            "failed to create settings directory '{}': {err}",
            parent.display()
        ))
    })?;

    let mut json = serde_json::to_string_pretty(settings).map_err(|err| {
        BulkHashError::SettingsError(format!("failed to serialize settings: {err}"))
    })?;
    json.push('\n');

    let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(SETTINGS_FILE_NAME);
    let temp_path = parent.join(format!(".{file_name}.tmp.{}.{seq}", std::process::id()));

    let write_result = (|| -> io::Result<()> {
        let mut file = File::create(&temp_path)?;
        file.write_all(json.as_bytes())?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, path)?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(BulkHashError::SettingsError(format!(
            "failed to write settings file '{}': {err}",
            path.display()
        )));
    }

    Ok(())
}

fn backup_corrupted_settings_file(path: &Path) -> Option<PathBuf> {
    let parent = path.parent()?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("settings");
    let ts_ms = Utc::now().timestamp_millis();
    for _ in 0..32 {
        let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let backup = parent.join(format!("{stem}.corrupted.{ts_ms}.{seq}.json"));
        if backup.exists() {
            continue;
        }
        if fs::rename(path, &backup).is_ok() {
            return Some(backup);
        }
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        if let (Ok(mut src), Ok(mut dst)) = (File::open(path), opts.open(&backup)) {
            if io::copy(&mut src, &mut dst).is_ok() && dst.sync_all().is_ok() {
                return Some(backup);
            }
            drop(dst);
            let _ = fs::remove_file(&backup);
        }
    }
    None
}

fn sanitize_optional_path_lossy(raw: Option<String>) -> Option<String> {
    let value = raw?;
    validate_optional_settings_path(Some(value.as_str()), "path")
        .ok()
        .flatten()
}

fn sanitize_preset_id_lossy(raw: &str, fallback: &str) -> String {
    validate_theme_id(raw, "preset")
        .unwrap_or_else(|_| String::from(fallback))
}

fn infer_label_from_path(path: &str) -> Option<String> {
    let name = Path::new(path)
        .file_name()
        .and_then(|os| os.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(truncate_chars(name, MAX_RECENT_LABEL_LEN))
}

fn normalize_recent_label(raw_label: Option<&str>, path: &str) -> Option<String> {
    if let Some(label) = raw_label {
        let trimmed = label.trim();
        if !trimmed.is_empty() && !trimmed.contains('\0') {
            return Some(truncate_chars(trimmed, MAX_RECENT_LABEL_LEN));
        }
    }
    infer_label_from_path(path)
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn recent_path_key(path: &str) -> String {
    let normalized = path.trim_end_matches(['/', '\\']);
    let effective = if normalized.is_empty() {
        path
    } else {
        normalized
    };
    if cfg!(windows) {
        effective.to_lowercase()
    } else {
        effective.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "bulkhash_settings_unit_{name}_{}_{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp test dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn save_and_load_roundtrip_preserves_all_fields() {
        let dir = TestDir::new("roundtrip");
        let file = dir.path().join(SETTINGS_FILE_NAME);

        let mut settings = AppSettings {
            default_algorithm: HashAlgorithm::Sha256,
            default_compression_level: CompressionLevel::new(9).expect("valid level"),
            default_thread_count: Some(4),
            default_hidden_filter: HiddenFileFilter::exclude_hidden(),
            default_ignore_patterns: vec![String::from("node_modules/"), String::from(".git/")],
            default_ignore_case_insensitive: true,
            default_save_directory: Some(String::from("/tmp/snapshots")),
            default_scan_directory: Some(String::from("/tmp/projects")),
            theme: ThemeMode::Dark,
            light_theme: String::from("catppuccin-latte"),
            dark_theme: String::from("nord-dark"),
            font_family: String::from("ibm-plex-sans"),
            locale: AppLocale::De,
            sound_effects_enabled: true,
            onboarding_completed: true,
            diff_view_mode: DiffViewMode::SideBySide,
            diff_hide_unchanged: true,
            max_recent_files: 10,
            ..AppSettings::default()
        };
        settings.notifications.enabled = false;
        settings.notifications.min_duration_ms = 12_000;
        settings.notifications.locale = NotificationLocale::De;
        settings.record_recent_entry(RecentFileEntry::snapshot(
            "/tmp/snapshots/v1.hashed",
            Some(HashAlgorithm::Sha256),
            Some(42),
            Some(true),
        ));

        save_settings_to_path(&file, &settings).expect("save settings");
        let loaded = load_settings_from_path(&file)
            .expect("load settings")
            .into_settings();

        assert_eq!(loaded, settings);
    }

    #[test]
    fn missing_file_returns_defaults() {
        let dir = TestDir::new("missing");
        let file = dir.path().join("nonexistent.json");

        let outcome = load_settings_from_path(&file).expect("load missing");
        assert!(matches!(outcome, SettingsLoadOutcome::NotFound(_)));
        assert_eq!(outcome.into_settings(), AppSettings::default());
    }

    #[test]
    fn corrupted_json_recovers_and_creates_backup() {
        let dir = TestDir::new("corrupted");
        let file = dir.path().join(SETTINGS_FILE_NAME);
        fs::write(&file, "{ not valid json !!!").expect("write corrupted file");

        let outcome = load_settings_from_path(&file).expect("recover from corruption");
        match outcome {
            SettingsLoadOutcome::RecoveredFromCorruption {
                settings,
                backup_path,
                ..
            } => {
                assert_eq!(settings, AppSettings::default());
                let backup = backup_path.expect("backup path created");
                assert!(backup.exists(), "backup file should exist on disk");
            }
            other => panic!("expected RecoveredFromCorruption, got {other:?}"),
        }
    }

    #[test]
    fn recent_files_deduplicate_keep_pinned_and_trim_unpinned() {
        let mut settings = AppSettings {
            max_recent_files: 2,
            ..AppSettings::default()
        };

        let mut pinned = RecentFileEntry::snapshot("/a.hashed", Some(HashAlgorithm::Blake3), None, None);
        pinned.pinned = true;
        settings.record_recent_entry(pinned);
        settings.record_recent_entry(RecentFileEntry::snapshot("/b.hashed", None, None, None));
        settings.record_recent_entry(RecentFileEntry::snapshot("/c.hashed", None, None, None));
        settings.record_recent_entry(RecentFileEntry::snapshot("/d.hashed", None, None, None));

        // 1 pinned + 2 newest unpinned = 3 entries total
        assert_eq!(settings.recent_files.len(), 3);
        assert!(settings.recent_files[0].pinned);
        assert_eq!(settings.recent_files[0].path, "/a.hashed");

        // Re-recording /a.hashed preserves pinned status
        settings.record_recent_entry(RecentFileEntry::snapshot(
            "/a.hashed",
            Some(HashAlgorithm::Sha512),
            Some(10),
            Some(false),
        ));
        assert!(settings.recent_files[0].pinned);
        assert_eq!(settings.recent_files[0].algorithm, Some(HashAlgorithm::Sha512));
    }

    #[test]
    fn partial_or_unknown_json_fields_deserialize_with_defaults() {
        let raw = r#"{
            "default_algorithm": "Sha512",
            "theme": "dark",
            "unknown_future_field": 12345
        }"#;
        let mut parsed: AppSettings = serde_json::from_str(raw).expect("parse partial settings");
        parsed.normalize();
        assert_eq!(parsed.default_algorithm, HashAlgorithm::Sha512);
        assert_eq!(parsed.theme, ThemeMode::Dark);
        assert_eq!(parsed.light_theme, DEFAULT_LIGHT_THEME_ID);
        assert_eq!(parsed.dark_theme, DEFAULT_DARK_THEME_ID);
        assert_eq!(parsed.font_family, DEFAULT_FONT_FAMILY_ID);
        assert_eq!(parsed.schema_version, CURRENT_SETTINGS_SCHEMA_VERSION);
        assert_eq!(parsed.max_recent_files, DEFAULT_MAX_RECENT_FILES);
    }

    #[test]
    fn invalid_theme_ids_fall_back_to_defaults_on_normalize() {
        let mut settings = AppSettings {
            light_theme: String::from("   "),
            dark_theme: String::from("../escape"),
            font_family: String::from("not a valid font!"),
            ..AppSettings::default()
        };
        settings.normalize();
        assert_eq!(settings.light_theme, DEFAULT_LIGHT_THEME_ID);
        assert_eq!(settings.dark_theme, DEFAULT_DARK_THEME_ID);
        assert_eq!(settings.font_family, DEFAULT_FONT_FAMILY_ID);
    }
}
