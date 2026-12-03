use crate::app::{
    info::MAIN_WINDOW_LABEL,
    state::{AppState, ScanJobKind},
};
use crate::core::{
    diff::{IntegrityStatus, format_bytes},
    hash_manager::HashAlgorithm,
    io::bulk_hash_error::BulkHashError,
};
use std::fmt;
use std::path::Path;
use tauri::{Emitter, Manager};
use tauri_plugin_notification::{ActionPerformed, NotificationExt, PermissionState};

/// Tauri event name emitted when the user clicks an OS desktop notification or one of its actions.
pub const NOTIFICATION_ACTION_EVENT: &str = "bulkhash:notification-action";

/// Default minimum active scan duration (5 seconds) required before automatically firing an OS
/// desktop notification.
pub const DEFAULT_NOTIFICATION_MIN_DURATION_MS: u64 = 5_000;

/// Maximum configurable `min_duration_ms` threshold (1 hour).
pub const MAX_NOTIFICATION_MIN_DURATION_MS: u64 = 3_600_000;

/// Maximum allowed character length for a notification title.
pub const MAX_NOTIFICATION_TITLE_LEN: usize = 200;

/// Maximum allowed character length for a notification body.
pub const MAX_NOTIFICATION_BODY_LEN: usize = 1_000;

/// Maximum allowed character length for an optional notification sound identifier.
pub const MAX_NOTIFICATION_SOUND_LEN: usize = 128;

const EXTRA_CATEGORY_KEY: &str = "category";
const EXTRA_JOB_ID_KEY: &str = "job_id";
const EXTRA_JOB_KIND_KEY: &str = "job_kind";
const EXTRA_SNAPSHOT_ID_KEY: &str = "snapshot_id";
const EXTRA_DIFF_ID_KEY: &str = "diff_id";
const EXTRA_TARGET_PATH_KEY: &str = "target_path";

const fn default_true() -> bool {
    true
}

const fn default_min_duration_ms() -> u64 {
    DEFAULT_NOTIFICATION_MIN_DURATION_MS
}

/// Clamps a requested `min_duration_ms` threshold into `0..=MAX_NOTIFICATION_MIN_DURATION_MS`.
#[must_use]
pub const fn clamp_notification_min_duration_ms(ms: u64) -> u64 {
    if ms > MAX_NOTIFICATION_MIN_DURATION_MS {
        MAX_NOTIFICATION_MIN_DURATION_MS
    } else {
        ms
    }
}

/// Supported display locales for automatically generated OS desktop notifications.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum NotificationLocale {
    #[default]
    En,
    De,
}

/// Cross-platform notification permission state mirrored from `tauri-plugin-notification`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationPermissionState {
    Granted,
    Denied,
    Prompt,
    PromptWithRationale,
    Unknown,
}

impl NotificationPermissionState {
    /// Returns `true` when OS notifications are permitted to be displayed.
    #[must_use]
    pub const fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }

    /// Converts a `tauri_plugin_notification::PermissionState` into a serializable
    /// [`NotificationPermissionState`].
    #[must_use]
    pub const fn from_plugin(state: PermissionState) -> Self {
        match state {
            PermissionState::Granted => Self::Granted,
            PermissionState::Denied => Self::Denied,
            PermissionState::Prompt => Self::Prompt,
            PermissionState::PromptWithRationale => Self::PromptWithRationale,
        }
    }
}

/// Semantic category describing why an OS desktop notification was dispatched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationCategory {
    ScanCompleted,
    SingleFileCompleted,
    LiveCompareCompleted,
    IntegrityCheckCompleted,
    ScanFailed,
    Custom,
    Test,
}

impl NotificationCategory {
    /// Returns the canonical `snake_case` identifier for this category.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ScanCompleted => "scan_completed",
            Self::SingleFileCompleted => "single_file_completed",
            Self::LiveCompareCompleted => "live_compare_completed",
            Self::IntegrityCheckCompleted => "integrity_check_completed",
            Self::ScanFailed => "scan_failed",
            Self::Custom => "custom",
            Self::Test => "test",
        }
    }

    fn from_str(raw: &str) -> Option<Self> {
        match raw {
            "scan_completed" => Some(Self::ScanCompleted),
            "single_file_completed" => Some(Self::SingleFileCompleted),
            "live_compare_completed" => Some(Self::LiveCompareCompleted),
            "integrity_check_completed" => Some(Self::IntegrityCheckCompleted),
            "scan_failed" => Some(Self::ScanFailed),
            "custom" => Some(Self::Custom),
            "test" => Some(Self::Test),
            _ => None,
        }
    }
}

/// Runtime preferences controlling automatic OS desktop notifications for background scans.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NotificationSettings {
    /// Master switch for automatic OS notifications after background scans and verifications.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// When `true`, automatic notifications are suppressed while the main `BulkHash` window is
    /// already focused and visible.
    #[serde(default = "default_true")]
    pub only_when_unfocused: bool,
    /// Minimum active scan duration (milliseconds) required before sending an automatic
    /// notification. Set to `0` to notify regardless of scan duration.
    #[serde(default = "default_min_duration_ms")]
    pub min_duration_ms: u64,
    /// Whether to send an OS notification when a long-running background scan fails with an error
    /// (user-initiated cancellations are never notified).
    #[serde(default = "default_true")]
    pub notify_on_error: bool,
    /// Language used for automatically generated notification titles and bodies.
    #[serde(default)]
    pub locale: NotificationLocale,
    /// Optional OS notification sound identifier (e.g. `"default"` or platform sound name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            only_when_unfocused: true,
            min_duration_ms: DEFAULT_NOTIFICATION_MIN_DURATION_MS,
            notify_on_error: true,
            locale: NotificationLocale::En,
            sound: None,
        }
    }
}

/// Concrete notification payload handed to the OS notification backend.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NotificationPayload {
    /// Positive numeric notification identifier.
    pub id: i32,
    /// Concise notification headline.
    pub title: String,
    /// Notification body text.
    pub body: String,
    /// Optional OS sound resource/theme name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
    /// Semantic notification category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<NotificationCategory>,
    /// Associated scan job id, if triggered by a scan/comparison/integrity job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<u64>,
    /// Associated scan job kind, if triggered by a scan/comparison/integrity job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_kind: Option<ScanJobKind>,
    /// Associated loaded snapshot handle in [`AppState`], if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<u64>,
    /// Associated loaded diff handle in [`AppState`], if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_id: Option<u64>,
    /// Associated filesystem target path, if applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
}

/// Outcome of attempting to dispatch an automatic or manual OS desktop notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationDispatchOutcome {
    /// The notification was accepted by the OS notification backend.
    Sent,
    /// Suppressed because automatic notifications are disabled in [`NotificationSettings`].
    SuppressedDisabled,
    /// Suppressed because `only_when_unfocused` is enabled and the main window is focused.
    SuppressedWindowFocused,
    /// Suppressed because the scan duration was shorter than `min_duration_ms`.
    SuppressedBelowMinDuration,
    /// Suppressed because the application is shutting down.
    SuppressedShuttingDown,
    /// Suppressed because the scan was cancelled by the user.
    SuppressedCancelled,
    /// Suppressed because `notify_on_error` is disabled in [`NotificationSettings`].
    SuppressedErrorNotificationsDisabled,
    /// Suppressed because OS notification permission is not granted.
    SuppressedPermissionDenied,
    /// The OS notification backend returned a delivery error.
    Failed,
}

impl NotificationDispatchOutcome {
    /// Returns `true` when the notification was delivered.
    #[must_use]
    pub const fn was_sent(self) -> bool {
        matches!(self, Self::Sent)
    }
}

/// Event emitted on [`NOTIFICATION_ACTION_EVENT`] when the user interacts with a delivered OS
/// notification (such as clicking the notification toast to focus `BulkHash`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct NotificationActionEvent {
    /// Performed action identifier (e.g. `"tap"` for clicking the notification body).
    pub action_id: String,
    /// Notification identifier, when reported by the platform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification_id: Option<i32>,
    /// Semantic notification category carried in the notification extras, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<NotificationCategory>,
    /// Associated scan job id, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<u64>,
    /// Associated scan job kind, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_kind: Option<ScanJobKind>,
    /// Associated snapshot id, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<u64>,
    /// Associated diff id, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_id: Option<u64>,
    /// Associated filesystem target path, if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_path: Option<String>,
}

/// Injectable execution backend for OS desktop notifications.
///
/// Production builds use `tauri-plugin-notification` directly. Automated tests can register a
/// custom [`NotificationBackend`] on [`AppState`] via [`AppState::with_notification_backend`] to
/// capture notifications and simulate permission states deterministically without spawning desktop
/// toast popups.
pub trait NotificationBackend: fmt::Debug + Send + Sync + 'static {
    /// Checks the current OS notification permission state.
    fn permission_state(&self) -> Result<NotificationPermissionState, BulkHashError>;

    /// Requests OS notification permission from the platform.
    fn request_permission(&self) -> Result<NotificationPermissionState, BulkHashError>;

    /// Dispatches a prepared [`NotificationPayload`] to the OS notification daemon.
    fn send(&self, payload: &NotificationPayload) -> Result<(), BulkHashError>;
}

/// Structured terminal scan/verification outcome passed to [`notify_scan_outcome`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanCompletionNotice {
    DirectoryScan {
        job_id: u64,
        snapshot_id: Option<u64>,
        target_path: String,
        root_name: String,
        file_count: usize,
        error_count: usize,
        total_size: u64,
        saved: bool,
        elapsed_ms: u64,
    },
    SingleFileHash {
        job_id: u64,
        target_path: String,
        file_size: u64,
        algorithm: HashAlgorithm,
        verified: Option<bool>,
        elapsed_ms: u64,
    },
    LiveCompare {
        job_id: u64,
        diff_id: Option<u64>,
        target_path: String,
        is_identical: bool,
        added: usize,
        modified: usize,
        removed: usize,
        errors: usize,
        elapsed_ms: u64,
    },
    LiveIntegrity {
        job_id: u64,
        diff_id: Option<u64>,
        target_path: String,
        status: IntegrityStatus,
        suspected_bitrot: usize,
        total_findings: usize,
        read_errors: usize,
        elapsed_ms: u64,
    },
    Failed {
        job_id: u64,
        kind: ScanJobKind,
        target_path: String,
        error_kind: String,
        error_message: String,
        is_cancelled: bool,
        is_shutting_down: bool,
        elapsed_ms: u64,
    },
}

impl ScanCompletionNotice {
    /// Returns the active scan duration in milliseconds for threshold evaluation.
    #[must_use]
    pub const fn elapsed_ms(&self) -> u64 {
        match self {
            Self::DirectoryScan { elapsed_ms, .. }
            | Self::SingleFileHash { elapsed_ms, .. }
            | Self::LiveCompare { elapsed_ms, .. }
            | Self::LiveIntegrity { elapsed_ms, .. }
            | Self::Failed { elapsed_ms, .. } => *elapsed_ms,
        }
    }

    /// Returns `true` when this notice represents a scan error rather than a completed scan.
    #[must_use]
    pub const fn is_failure(&self) -> bool {
        matches!(self, Self::Failed { .. })
    }

    /// Returns `true` when this notice represents a user-initiated cancellation.
    #[must_use]
    pub const fn is_cancelled(&self) -> bool {
        matches!(
            self,
            Self::Failed {
                is_cancelled: true,
                ..
            }
        )
    }

    /// Returns `true` when the failure was caused by application shutdown.
    #[must_use]
    pub const fn is_shutting_down(&self) -> bool {
        matches!(
            self,
            Self::Failed {
                is_shutting_down: true,
                ..
            }
        )
    }
}

/// Validates and normalizes a notification title or body text string.
pub(crate) fn validate_notification_text(
    raw: &str,
    field_name: &str,
    max_chars: usize,
) -> Result<String, BulkHashError> {
    if raw.contains('\0') {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not contain NUL bytes"
        )));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not be empty"
        )));
    }
    if trimmed.chars().count() > max_chars {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' exceeds maximum length of {max_chars} characters"
        )));
    }
    Ok(trimmed.to_owned())
}

/// Validates and normalizes an optional OS notification sound name.
pub(crate) fn validate_notification_sound(
    raw: Option<&str>,
    field_name: &str,
) -> Result<Option<String>, BulkHashError> {
    let Some(value) = raw else {
        return Ok(None);
    };
    if value.contains('\0') || value.chars().any(char::is_control) {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not contain NUL or control characters"
        )));
    }
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_NOTIFICATION_SOUND_LEN {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' exceeds maximum length of {MAX_NOTIFICATION_SOUND_LEN} characters"
        )));
    }
    Ok(Some(trimmed.to_owned()))
}

/// Formats an active duration in milliseconds into a concise human-readable string.
#[must_use]
pub fn format_duration_ms(elapsed_ms: u64) -> String {
    if elapsed_ms < 1_000 {
        return format!("{elapsed_ms} ms");
    }
    let total_secs = elapsed_ms / 1_000;
    if total_secs < 60 {
        let tenths = (elapsed_ms % 1_000) / 100;
        return format!("{total_secs}.{tenths} s");
    }
    let hours = total_secs / 3_600;
    let minutes = (total_secs % 3_600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}h {minutes:02}m {seconds:02}s")
    } else {
        format!("{minutes}m {seconds:02}s")
    }
}

fn display_target_name(target_path: &str, fallback: Option<&str>) -> String {
    if let Some(name) = fallback {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return truncate_chars(trimmed, 80);
        }
    }
    let cleaned = target_path.trim().trim_end_matches(['/', '\\']);
    let leaf = Path::new(cleaned)
        .file_name()
        .and_then(|os| os.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(cleaned);
    let candidate = if leaf.is_empty() {
        target_path.trim()
    } else {
        leaf
    };
    truncate_chars(candidate, 80)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let take = max_chars.saturating_sub(1);
    let mut out: String = text.chars().take(take).collect();
    out.push('…');
    out
}

fn job_kind_label(kind: ScanJobKind, locale: NotificationLocale) -> &'static str {
    match (kind, locale) {
        (ScanJobKind::Directory, NotificationLocale::En) => "Directory scan",
        (ScanJobKind::SingleFile, NotificationLocale::En) => "File hash",
        (ScanJobKind::LiveCompare, NotificationLocale::En) => "Live comparison",
        (ScanJobKind::IntegrityCheck, NotificationLocale::En) => "Integrity check",
        (ScanJobKind::Directory, NotificationLocale::De) => "Ordner-Scan",
        (ScanJobKind::SingleFile, NotificationLocale::De) => "Datei-Hash",
        (ScanJobKind::LiveCompare, NotificationLocale::De) => "Live-Vergleich",
        (ScanJobKind::IntegrityCheck, NotificationLocale::De) => "Integritätsprüfung",
    }
}

/// Evaluates whether an automatic background notification should fire under the current
/// [`NotificationSettings`], shutdown flag, and window focus state.
///
/// Returns `Ok(())` when the notification is eligible to be sent, or `Err(outcome)` specifying
/// the exact suppression reason.
pub fn evaluate_auto_notification(
    settings: &NotificationSettings,
    shutting_down: bool,
    window_in_background: bool,
    notice: &ScanCompletionNotice,
) -> Result<(), NotificationDispatchOutcome> {
    if shutting_down || notice.is_shutting_down() {
        return Err(NotificationDispatchOutcome::SuppressedShuttingDown);
    }
    if notice.is_cancelled() {
        return Err(NotificationDispatchOutcome::SuppressedCancelled);
    }
    if !settings.enabled {
        return Err(NotificationDispatchOutcome::SuppressedDisabled);
    }
    if notice.is_failure() && !settings.notify_on_error {
        return Err(NotificationDispatchOutcome::SuppressedErrorNotificationsDisabled);
    }
    if settings.only_when_unfocused && !window_in_background {
        return Err(NotificationDispatchOutcome::SuppressedWindowFocused);
    }
    let min_ms = clamp_notification_min_duration_ms(settings.min_duration_ms);
    if notice.elapsed_ms() < min_ms {
        return Err(NotificationDispatchOutcome::SuppressedBelowMinDuration);
    }
    Ok(())
}

/// Builds a localized, concise [`NotificationPayload`] for a completed or failed scan job.
#[must_use]
pub fn build_scan_notification_payload(
    id: i32,
    settings: &NotificationSettings,
    notice: &ScanCompletionNotice,
) -> NotificationPayload {
    let locale = settings.locale;
    let sound = settings.sound.clone();

    match notice {
        ScanCompletionNotice::DirectoryScan {
            job_id,
            snapshot_id,
            target_path,
            root_name,
            file_count,
            error_count,
            total_size,
            saved,
            elapsed_ms,
        } => {
            let name = display_target_name(target_path, Some(root_name));
            let size_text = format_bytes(*total_size);
            let dur_text = format_duration_ms(*elapsed_ms);

            let (title, body) = match locale {
                NotificationLocale::En => {
                    let title = if *error_count > 0 {
                        format!("BulkHash: Scan finished with {error_count} errors")
                    } else {
                        String::from("BulkHash: Scan complete")
                    };
                    let file_word = if *file_count == 1 { "file" } else { "files" };
                    let saved_suffix = if *saved { " · saved" } else { "" };
                    let body = format!(
                        "\"{name}\" — {file_count} {file_word} ({size_text}) in {dur_text}{saved_suffix}"
                    );
                    (title, body)
                }
                NotificationLocale::De => {
                    let title = if *error_count > 0 {
                        format!("BulkHash: Scan mit {error_count} Fehlern abgeschlossen")
                    } else {
                        String::from("BulkHash: Scan abgeschlossen")
                    };
                    let file_word = if *file_count == 1 { "Datei" } else { "Dateien" };
                    let saved_suffix = if *saved { " · gespeichert" } else { "" };
                    let body = format!(
                        "„{name}“ — {file_count} {file_word} ({size_text}) in {dur_text}{saved_suffix}"
                    );
                    (title, body)
                }
            };

            NotificationPayload {
                id,
                title: truncate_chars(&title, MAX_NOTIFICATION_TITLE_LEN),
                body: truncate_chars(&body, MAX_NOTIFICATION_BODY_LEN),
                sound,
                category: Some(NotificationCategory::ScanCompleted),
                job_id: Some(*job_id),
                job_kind: Some(ScanJobKind::Directory),
                snapshot_id: *snapshot_id,
                diff_id: None,
                target_path: Some(target_path.clone()),
            }
        }
        ScanCompletionNotice::SingleFileHash {
            job_id,
            target_path,
            file_size,
            algorithm,
            verified,
            elapsed_ms,
        } => {
            let name = display_target_name(target_path, None);
            let size_text = format_bytes(*file_size);
            let dur_text = format_duration_ms(*elapsed_ms);
            let algo_name = algorithm.display_name();

            let (title, body) = match locale {
                NotificationLocale::En => {
                    let title = match verified {
                        Some(true) => String::from("BulkHash: File hash verified"),
                        Some(false) => String::from("BulkHash: File hash mismatch"),
                        None => String::from("BulkHash: File hash complete"),
                    };
                    let body =
                        format!("\"{name}\" ({size_text}, {algo_name}) finished in {dur_text}");
                    (title, body)
                }
                NotificationLocale::De => {
                    let title = match verified {
                        Some(true) => String::from("BulkHash: Datei-Hash bestätigt"),
                        Some(false) => String::from("BulkHash: Datei-Hash weicht ab"),
                        None => String::from("BulkHash: Datei-Hash abgeschlossen"),
                    };
                    let body =
                        format!("„{name}“ ({size_text}, {algo_name}) in {dur_text} abgeschlossen");
                    (title, body)
                }
            };

            NotificationPayload {
                id,
                title: truncate_chars(&title, MAX_NOTIFICATION_TITLE_LEN),
                body: truncate_chars(&body, MAX_NOTIFICATION_BODY_LEN),
                sound,
                category: Some(NotificationCategory::SingleFileCompleted),
                job_id: Some(*job_id),
                job_kind: Some(ScanJobKind::SingleFile),
                snapshot_id: None,
                diff_id: None,
                target_path: Some(target_path.clone()),
            }
        }
        ScanCompletionNotice::LiveCompare {
            job_id,
            diff_id,
            target_path,
            is_identical,
            added,
            modified,
            removed,
            errors,
            elapsed_ms,
        } => {
            let name = display_target_name(target_path, None);
            let dur_text = format_duration_ms(*elapsed_ms);

            let (title, body) = match locale {
                NotificationLocale::En => {
                    let title = String::from("BulkHash: Live comparison complete");
                    let summary = if *is_identical {
                        String::from("No changes detected")
                    } else if *errors > 0 {
                        format!("+{added} new, ~{modified} modified, -{removed} removed, {errors} errors")
                    } else {
                        format!("+{added} new, ~{modified} modified, -{removed} removed")
                    };
                    let body = format!("\"{name}\" — {summary} ({dur_text})");
                    (title, body)
                }
                NotificationLocale::De => {
                    let title = String::from("BulkHash: Live-Vergleich abgeschlossen");
                    let summary = if *is_identical {
                        String::from("Keine Änderungen gefunden")
                    } else if *errors > 0 {
                        format!("+{added} neu, ~{modified} geändert, -{removed} gelöscht, {errors} Fehler")
                    } else {
                        format!("+{added} neu, ~{modified} geändert, -{removed} gelöscht")
                    };
                    let body = format!("„{name}“ — {summary} ({dur_text})");
                    (title, body)
                }
            };

            NotificationPayload {
                id,
                title: truncate_chars(&title, MAX_NOTIFICATION_TITLE_LEN),
                body: truncate_chars(&body, MAX_NOTIFICATION_BODY_LEN),
                sound,
                category: Some(NotificationCategory::LiveCompareCompleted),
                job_id: Some(*job_id),
                job_kind: Some(ScanJobKind::LiveCompare),
                snapshot_id: None,
                diff_id: *diff_id,
                target_path: Some(target_path.clone()),
            }
        }
        ScanCompletionNotice::LiveIntegrity {
            job_id,
            diff_id,
            target_path,
            status,
            suspected_bitrot,
            total_findings,
            read_errors,
            elapsed_ms,
        } => {
            let name = display_target_name(target_path, None);
            let dur_text = format_duration_ms(*elapsed_ms);

            let (title, body) = match locale {
                NotificationLocale::En => match status {
                    IntegrityStatus::Healthy => (
                        String::from("BulkHash: Integrity check passed"),
                        format!("\"{name}\" — no corruption detected ({dur_text})"),
                    ),
                    IntegrityStatus::IssuesDetected => (
                        String::from("BulkHash: Integrity issues detected"),
                        format!(
                            "\"{name}\" — {total_findings} findings ({suspected_bitrot} suspected bitrot, {read_errors} read errors) in {dur_text}"
                        ),
                    ),
                    IntegrityStatus::Unreliable => (
                        String::from("BulkHash: Integrity check unreliable"),
                        format!(
                            "\"{name}\" — comparison could not be reliably verified ({dur_text})"
                        ),
                    ),
                },
                NotificationLocale::De => match status {
                    IntegrityStatus::Healthy => (
                        String::from("BulkHash: Integritätsprüfung bestanden"),
                        format!("„{name}“ — keine Beschädigungen gefunden ({dur_text})"),
                    ),
                    IntegrityStatus::IssuesDetected => (
                        String::from("BulkHash: Integritätsprobleme erkannt"),
                        format!(
                            "„{name}“ — {total_findings} Befunde ({suspected_bitrot} Bitrot-Verdacht, {read_errors} Lesefehler) in {dur_text}"
                        ),
                    ),
                    IntegrityStatus::Unreliable => (
                        String::from("BulkHash: Integritätsprüfung unzuverlässig"),
                        format!(
                            "„{name}“ — Vergleich konnte nicht zuverlässig verifiziert werden ({dur_text})"
                        ),
                    ),
                },
            };

            NotificationPayload {
                id,
                title: truncate_chars(&title, MAX_NOTIFICATION_TITLE_LEN),
                body: truncate_chars(&body, MAX_NOTIFICATION_BODY_LEN),
                sound,
                category: Some(NotificationCategory::IntegrityCheckCompleted),
                job_id: Some(*job_id),
                job_kind: Some(ScanJobKind::IntegrityCheck),
                snapshot_id: None,
                diff_id: *diff_id,
                target_path: Some(target_path.clone()),
            }
        }
        ScanCompletionNotice::Failed {
            job_id,
            kind,
            target_path,
            error_kind,
            error_message,
            elapsed_ms,
            ..
        } => {
            let name = display_target_name(target_path, None);
            let kind_text = job_kind_label(*kind, locale);
            let dur_text = format_duration_ms(*elapsed_ms);
            let reason = if error_message.trim().is_empty() {
                error_kind.as_str()
            } else {
                error_message.trim()
            };

            let (title, body) = match locale {
                NotificationLocale::En => (
                    format!("BulkHash: {kind_text} failed"),
                    format!("\"{name}\" ({dur_text}) — {reason}"),
                ),
                NotificationLocale::De => (
                    format!("BulkHash: {kind_text} fehlgeschlagen"),
                    format!("„{name}“ ({dur_text}) — {reason}"),
                ),
            };

            NotificationPayload {
                id,
                title: truncate_chars(&title, MAX_NOTIFICATION_TITLE_LEN),
                body: truncate_chars(&body, MAX_NOTIFICATION_BODY_LEN),
                sound,
                category: Some(NotificationCategory::ScanFailed),
                job_id: Some(*job_id),
                job_kind: Some(*kind),
                snapshot_id: None,
                diff_id: None,
                target_path: Some(target_path.clone()),
            }
        }
    }
}

/// Builds a localized test notification payload for manual verification from the UI.
#[must_use]
pub fn build_test_notification_payload(
    id: i32,
    locale: NotificationLocale,
    sound: Option<String>,
) -> NotificationPayload {
    let (title, body) = match locale {
        NotificationLocale::En => (
            String::from("BulkHash: Test notification"),
            String::from(
                "Desktop notifications are active. You will be notified when long background scans finish.",
            ),
        ),
        NotificationLocale::De => (
            String::from("BulkHash: Test-Benachrichtigung"),
            String::from(
                "OS-Benachrichtigungen sind aktiv. Du wirst informiert, sobald ein großer Scan im Hintergrund fertig ist.",
            ),
        ),
    };

    NotificationPayload {
        id,
        title,
        body,
        sound,
        category: Some(NotificationCategory::Test),
        job_id: None,
        job_kind: None,
        snapshot_id: None,
        diff_id: None,
        target_path: None,
    }
}

/// Returns `true` when the primary `BulkHash` window is currently in the background (unfocused,
/// minimized, or hidden).
#[must_use]
pub fn is_app_in_background<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
) -> bool {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        if window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(true) {
            return true;
        }
        if let Some(focused) = state.main_window_focused() {
            return !focused;
        }
        if let Ok(focused) = window.is_focused() {
            return !focused;
        }
    }

    state.main_window_focused().is_some_and(|focused| !focused)
}

/// Queries the current OS notification permission state via the injected [`NotificationBackend`] or
/// `tauri-plugin-notification`.
pub fn check_notification_permission<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
) -> Result<NotificationPermissionState, BulkHashError> {
    if let Some(backend) = state.notification_backend() {
        return backend.permission_state();
    }

    app.notification()
        .permission_state()
        .map(NotificationPermissionState::from_plugin)
        .map_err(|err| BulkHashError::NotificationError(err.to_string()))
}

/// Requests OS notification permission via the injected [`NotificationBackend`] or
/// `tauri-plugin-notification`.
pub fn request_os_notification_permission<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
) -> Result<NotificationPermissionState, BulkHashError> {
    if let Some(backend) = state.notification_backend() {
        return backend.request_permission();
    }

    app.notification()
        .request_permission()
        .map(NotificationPermissionState::from_plugin)
        .map_err(|err| BulkHashError::NotificationError(err.to_string()))
}

/// Dispatches a prepared [`NotificationPayload`] via the injected [`NotificationBackend`] or
/// `tauri-plugin-notification`.
pub fn dispatch_notification_payload<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    payload: &NotificationPayload,
) -> Result<(), BulkHashError> {
    if let Some(backend) = state.notification_backend() {
        return backend.send(payload);
    }

    let mut builder = app
        .notification()
        .builder()
        .id(payload.id)
        .title(&payload.title)
        .body(&payload.body)
        .auto_cancel();

    if let Some(ref sound) = payload.sound {
        builder = builder.sound(sound);
    }
    if let Some(category) = payload.category {
        builder = builder.extra(EXTRA_CATEGORY_KEY, category.as_str());
    }
    if let Some(job_id) = payload.job_id {
        builder = builder.extra(EXTRA_JOB_ID_KEY, job_id);
    }
    if let Some(job_kind) = payload.job_kind {
        builder = builder.extra(EXTRA_JOB_KIND_KEY, job_kind.as_str());
    }
    if let Some(snapshot_id) = payload.snapshot_id {
        builder = builder.extra(EXTRA_SNAPSHOT_ID_KEY, snapshot_id);
    }
    if let Some(diff_id) = payload.diff_id {
        builder = builder.extra(EXTRA_DIFF_ID_KEY, diff_id);
    }
    if let Some(ref target_path) = payload.target_path {
        builder = builder.extra(EXTRA_TARGET_PATH_KEY, target_path);
    }

    builder
        .show()
        .map_err(|err| BulkHashError::NotificationError(err.to_string()))
}

/// Evaluates settings and window focus, then sends a best-effort OS desktop notification for a
/// finished or failed scan job.
///
/// Delivery errors never fail the underlying scan command; they are logged and reported via
/// [`NotificationDispatchOutcome::Failed`].
pub fn notify_scan_outcome<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    notice: &ScanCompletionNotice,
) -> NotificationDispatchOutcome {
    let settings = state.notification_settings();
    let in_background = is_app_in_background(app, state);

    if let Err(suppressed) =
        evaluate_auto_notification(&settings, state.is_shutting_down(), in_background, notice)
    {
        return suppressed;
    }

    match check_notification_permission(app, state) {
        Ok(perm) if perm.is_granted() => {}
        Ok(_) => return NotificationDispatchOutcome::SuppressedPermissionDenied,
        Err(err) => {
            eprintln!("Warning: could not verify OS notification permission: {err}");
            return NotificationDispatchOutcome::Failed;
        }
    }

    let notification_id = state.next_notification_id();
    let payload = build_scan_notification_payload(notification_id, &settings, notice);

    if let Err(err) = dispatch_notification_payload(app, state, &payload) {
        eprintln!("Warning: could not display OS notification: {err}");
        return NotificationDispatchOutcome::Failed;
    }

    NotificationDispatchOutcome::Sent
}

/// Parses a `tauri_plugin_notification::ActionPerformed` callback payload into a typed
/// [`NotificationActionEvent`].
#[must_use]
pub fn parse_action_performed(performed: &ActionPerformed) -> NotificationActionEvent {
    let active = performed.notification();
    let extra = active.map(tauri_plugin_notification::ActiveNotification::extra);

    let category = extra
        .and_then(|map| map.get(EXTRA_CATEGORY_KEY))
        .and_then(serde_json::Value::as_str)
        .and_then(NotificationCategory::from_str);
    let job_id = extra
        .and_then(|map| map.get(EXTRA_JOB_ID_KEY))
        .and_then(serde_json::Value::as_u64);
    let job_kind = extra
        .and_then(|map| map.get(EXTRA_JOB_KIND_KEY))
        .and_then(serde_json::Value::as_str)
        .and_then(|raw| match raw {
            "directory" => Some(ScanJobKind::Directory),
            "single_file" => Some(ScanJobKind::SingleFile),
            "live_compare" => Some(ScanJobKind::LiveCompare),
            "integrity_check" => Some(ScanJobKind::IntegrityCheck),
            _ => None,
        });
    let snapshot_id = extra
        .and_then(|map| map.get(EXTRA_SNAPSHOT_ID_KEY))
        .and_then(serde_json::Value::as_u64);
    let diff_id = extra
        .and_then(|map| map.get(EXTRA_DIFF_ID_KEY))
        .and_then(serde_json::Value::as_u64);
    let target_path = extra
        .and_then(|map| map.get(EXTRA_TARGET_PATH_KEY))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);

    NotificationActionEvent {
        action_id: performed.action_id().to_owned(),
        notification_id: active.map(tauri_plugin_notification::ActiveNotification::id),
        category,
        job_id,
        job_kind,
        snapshot_id,
        diff_id,
        target_path,
    }
}

/// Brings the primary `BulkHash` desktop window back to the foreground (best-effort) when the user
/// clicks an OS notification.
pub fn focus_main_window<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW_LABEL) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Registers the `tauri-plugin-notification` action handler during app setup so clicking a desktop
/// notification brings `BulkHash` to the foreground and emits [`NOTIFICATION_ACTION_EVENT`] to the
/// frontend.
pub fn register_notification_action_handler<R: tauri::Runtime>(app: &tauri::App<R>) {
    let app_handle = app.handle().clone();
    if let Err(err) = app.notification().on_action(move |performed| {
        if app_handle.state::<AppState>().is_shutting_down() {
            return;
        }
        focus_main_window(&app_handle);
        let event = parse_action_performed(performed);
        let _ = app_handle.emit(NOTIFICATION_ACTION_EVENT, event);
    }) {
        eprintln!("Warning: could not register OS notification action handler: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_duration_handles_milliseconds_seconds_minutes_and_hours() {
        assert_eq!(format_duration_ms(0), "0 ms");
        assert_eq!(format_duration_ms(450), "450 ms");
        assert_eq!(format_duration_ms(1_000), "1.0 s");
        assert_eq!(format_duration_ms(12_490), "12.4 s");
        assert_eq!(format_duration_ms(65_000), "1m 05s");
        assert_eq!(format_duration_ms(3_661_000), "1h 01m 01s");
    }

    #[test]
    fn clamp_min_duration_caps_excessive_values() {
        assert_eq!(clamp_notification_min_duration_ms(0), 0);
        assert_eq!(clamp_notification_min_duration_ms(5_000), 5_000);
        assert_eq!(
            clamp_notification_min_duration_ms(MAX_NOTIFICATION_MIN_DURATION_MS + 99),
            MAX_NOTIFICATION_MIN_DURATION_MS
        );
    }

    #[test]
    fn evaluate_auto_notification_enforces_all_suppression_rules() {
        let settings = NotificationSettings {
            enabled: true,
            only_when_unfocused: true,
            min_duration_ms: 5_000,
            notify_on_error: true,
            locale: NotificationLocale::En,
            sound: None,
        };
        let long_scan = ScanCompletionNotice::DirectoryScan {
            job_id: 1,
            snapshot_id: Some(2),
            target_path: String::from("/tmp/project"),
            root_name: String::from("project"),
            file_count: 100,
            error_count: 0,
            total_size: 1024,
            saved: false,
            elapsed_ms: 5_000,
        };
        let short_scan = ScanCompletionNotice::DirectoryScan {
            job_id: 1,
            snapshot_id: Some(2),
            target_path: String::from("/tmp/project"),
            root_name: String::from("project"),
            file_count: 100,
            error_count: 0,
            total_size: 1024,
            saved: false,
            elapsed_ms: 4_999,
        };

        assert_eq!(
            evaluate_auto_notification(&settings, false, true, &long_scan),
            Ok(())
        );
        assert_eq!(
            evaluate_auto_notification(&settings, true, true, &long_scan),
            Err(NotificationDispatchOutcome::SuppressedShuttingDown)
        );
        assert_eq!(
            evaluate_auto_notification(&settings, false, false, &long_scan),
            Err(NotificationDispatchOutcome::SuppressedWindowFocused)
        );
        assert_eq!(
            evaluate_auto_notification(&settings, false, true, &short_scan),
            Err(NotificationDispatchOutcome::SuppressedBelowMinDuration)
        );

        let disabled = NotificationSettings {
            enabled: false,
            ..settings.clone()
        };
        assert_eq!(
            evaluate_auto_notification(&disabled, false, true, &long_scan),
            Err(NotificationDispatchOutcome::SuppressedDisabled)
        );

        let always_notify = NotificationSettings {
            only_when_unfocused: false,
            ..settings.clone()
        };
        assert_eq!(
            evaluate_auto_notification(&always_notify, false, false, &long_scan),
            Ok(())
        );

        let cancelled = ScanCompletionNotice::Failed {
            job_id: 2,
            kind: ScanJobKind::Directory,
            target_path: String::from("/tmp/project"),
            error_kind: String::from("ScanCancelled"),
            error_message: String::from("Scan was cancelled"),
            is_cancelled: true,
            is_shutting_down: false,
            elapsed_ms: 10_000,
        };
        assert_eq!(
            evaluate_auto_notification(&settings, false, true, &cancelled),
            Err(NotificationDispatchOutcome::SuppressedCancelled)
        );

        let failed = ScanCompletionNotice::Failed {
            job_id: 2,
            kind: ScanJobKind::Directory,
            target_path: String::from("/tmp/project"),
            error_kind: String::from("PermissionDenied"),
            error_message: String::from("Permission denied"),
            is_cancelled: false,
            is_shutting_down: false,
            elapsed_ms: 10_000,
        };
        assert_eq!(
            evaluate_auto_notification(&settings, false, true, &failed),
            Ok(())
        );

        let no_error_notify = NotificationSettings {
            notify_on_error: false,
            ..settings
        };
        assert_eq!(
            evaluate_auto_notification(&no_error_notify, false, true, &failed),
            Err(NotificationDispatchOutcome::SuppressedErrorNotificationsDisabled)
        );
    }

    #[test]
    fn build_scan_notification_payload_formats_english_and_german() {
        let notice = ScanCompletionNotice::DirectoryScan {
            job_id: 7,
            snapshot_id: Some(3),
            target_path: String::from("/home/user/Documents"),
            root_name: String::from("Documents"),
            file_count: 42,
            error_count: 0,
            total_size: 2 * 1024 * 1024,
            saved: true,
            elapsed_ms: 12_500,
        };

        let en = build_scan_notification_payload(1, &NotificationSettings::default(), &notice);
        assert_eq!(en.title, "BulkHash: Scan complete");
        assert!(en.body.contains("42 files"));
        assert!(en.body.contains("12.5 s"));
        assert!(en.body.contains("saved"));
        assert_eq!(en.category, Some(NotificationCategory::ScanCompleted));
        assert_eq!(en.snapshot_id, Some(3));

        let de_settings = NotificationSettings {
            locale: NotificationLocale::De,
            ..NotificationSettings::default()
        };
        let de = build_scan_notification_payload(2, &de_settings, &notice);
        assert_eq!(de.title, "BulkHash: Scan abgeschlossen");
        assert!(de.body.contains("42 Dateien"));
        assert!(de.body.contains("gespeichert"));
    }

    #[test]
    fn build_live_compare_and_integrity_payloads_include_summaries() {
        let de_settings = NotificationSettings {
            locale: NotificationLocale::De,
            ..NotificationSettings::default()
        };

        let compare = ScanCompletionNotice::LiveCompare {
            job_id: 10,
            diff_id: Some(4),
            target_path: String::from("/srv/data"),
            is_identical: false,
            added: 3,
            modified: 2,
            removed: 1,
            errors: 0,
            elapsed_ms: 8_200,
        };
        let compare_payload = build_scan_notification_payload(10, &de_settings, &compare);
        assert_eq!(compare_payload.title, "BulkHash: Live-Vergleich abgeschlossen");
        assert!(compare_payload.body.contains("+3 neu"));
        assert!(compare_payload.body.contains("~2 geändert"));
        assert!(compare_payload.body.contains("-1 gelöscht"));
        assert_eq!(compare_payload.diff_id, Some(4));

        let integrity = ScanCompletionNotice::LiveIntegrity {
            job_id: 11,
            diff_id: Some(5),
            target_path: String::from("/srv/archive"),
            status: IntegrityStatus::IssuesDetected,
            suspected_bitrot: 2,
            total_findings: 3,
            read_errors: 1,
            elapsed_ms: 61_000,
        };
        let integrity_payload = build_scan_notification_payload(11, &de_settings, &integrity);
        assert_eq!(integrity_payload.title, "BulkHash: Integritätsprobleme erkannt");
        assert!(integrity_payload.body.contains("3 Befunde"));
        assert!(integrity_payload.body.contains("2 Bitrot-Verdacht"));
        assert!(integrity_payload.body.contains("1m 01s"));
    }

    #[test]
    fn validate_notification_text_and_sound_reject_invalid_inputs() {
        assert!(validate_notification_text("", "title", 200).is_err());
        assert!(validate_notification_text("   ", "title", 200).is_err());
        assert!(validate_notification_text("bad\0title", "title", 200).is_err());
        assert!(validate_notification_text(&"a".repeat(201), "title", 200).is_err());
        assert_eq!(
            validate_notification_text("  Hello  ", "title", 200).unwrap(),
            "Hello"
        );

        assert_eq!(validate_notification_sound(None, "sound").unwrap(), None);
        assert_eq!(
            validate_notification_sound(Some("   "), "sound").unwrap(),
            None
        );
        assert_eq!(
            validate_notification_sound(Some("default"), "sound").unwrap(),
            Some(String::from("default"))
        );
        assert!(validate_notification_sound(Some("ping\n"), "sound").is_err());
        assert!(validate_notification_sound(Some("ping\0"), "sound").is_err());
    }
}
