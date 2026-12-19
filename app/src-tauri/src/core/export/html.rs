use crate::core::diff::{
    ComparisonWarning, DiffFileEntry, DiffStatistics, FileStatus, FileStatusDetail, TreeDiff,
    TreeSideInfo, WarningSeverity, format_bytes, format_signed_bytes,
};
use crate::core::export::html_crypto::{
    HTML_REPORT_DEFAULT_PBKDF2_ITERATIONS, HtmlEncryptedEnvelope, encrypt_html_payload,
};
use crate::core::export::html_template::{
    HTML_REPORT_APP_JS, HTML_REPORT_CRYPTO_FALLBACK_JS, HTML_REPORT_CSS,
};
use crate::core::export::markdown::MarkdownExportLocale;
use crate::core::io::bulk_hash_error::BulkHashError;
use crate::core::io::directory_node::FileEntry;
use chrono::{DateTime, Utc};
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Canonical lowercase file extension for exported standalone HTML reports.
pub const HTML_FILE_EXTENSION: &str = "html";

static HTML_EXPORT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Initial color theme embedded into a standalone HTML report.
///
/// Recipients can also toggle between Light and Dark dynamically inside the browser.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum HtmlReportTheme {
    #[default]
    System,
    Light,
    Dark,
}

impl HtmlReportTheme {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn default_true() -> bool {
    true
}

/// Configuration controlling what content, visual defaults, filters, and optional AES-256-GCM
/// password protection are applied when generating a standalone HTML report from a [`TreeDiff`].
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HtmlReportOptions {
    /// Optional custom document title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Optional human-readable label for the baseline ("Before") side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_label: Option<String>,
    /// Optional human-readable label for the target ("After") side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_label: Option<String>,
    /// Whether this diff was produced by comparing a baseline snapshot against a live folder.
    #[serde(default)]
    pub is_live_comparison: bool,
    /// Display language used in the standalone HTML report (`en` or `de`).
    #[serde(default)]
    pub locale: MarkdownExportLocale,
    /// Initial color theme (`system`, `light`, or `dark`).
    #[serde(default)]
    pub theme: HtmlReportTheme,
    /// Include [`FileStatus::Added`] files.
    #[serde(default = "default_true")]
    pub include_added: bool,
    /// Include [`FileStatus::Modified`] files.
    #[serde(default = "default_true")]
    pub include_modified: bool,
    /// Include [`FileStatus::Removed`] files.
    #[serde(default = "default_true")]
    pub include_removed: bool,
    /// Include [`FileStatus::Error`] files.
    #[serde(default = "default_true")]
    pub include_errors: bool,
    /// Include [`FileStatus::Unchanged`] files (default: `false`).
    #[serde(default)]
    pub include_unchanged: bool,
    /// Include hash columns (default: `true`).
    #[serde(default = "default_true")]
    pub include_hashes: bool,
    /// Default to showing full hashes instead of compact 12-character prefixes.
    #[serde(default)]
    pub full_hashes: bool,
    /// Include file size and size-delta columns (default: `true`).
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
    /// Default file view mode to grouped by parent folder (default: `false`).
    #[serde(default)]
    pub group_by_folder: bool,
    /// Optional case-insensitive substring filter matched against relative paths and left names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Optional case-insensitive file extension filter (with or without leading `.`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    /// Optional cap on exported rows per status category (used for lightweight UI previews).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_entries_per_section: Option<usize>,
    /// Optional password used to encrypt the entire report payload with AES-256-GCM +
    /// PBKDF2-HMAC-SHA256. When `Some`, no sensitive report metadata or file entries appear in
    /// the cleartext HTML shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// Optional unencrypted public hint displayed on the password unlock screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password_hint: Option<String>,
    /// Optional explicit PBKDF2-HMAC-SHA256 iteration count (defaults to `600_000`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kdf_iterations: Option<u32>,
    /// Optional explicit generation timestamp in UTC (defaults to `Utc::now()`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_at_utc: Option<DateTime<Utc>>,
}

impl fmt::Debug for HtmlReportOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HtmlReportOptions")
            .field("title", &self.title)
            .field("left_label", &self.left_label)
            .field("right_label", &self.right_label)
            .field("is_live_comparison", &self.is_live_comparison)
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
            .field(
                "password",
                &self.password.as_ref().map(|_| "[REDACTED]"),
            )
            .field("password_hint", &self.password_hint)
            .field("kdf_iterations", &self.kdf_iterations)
            .field("generated_at_utc", &self.generated_at_utc)
            .finish()
    }
}

impl Default for HtmlReportOptions {
    fn default() -> Self {
        Self {
            title: None,
            left_label: None,
            right_label: None,
            is_live_comparison: false,
            locale: MarkdownExportLocale::En,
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
            kdf_iterations: None,
            generated_at_utc: None,
        }
    }
}

/// Summary statistics returned after rendering or writing a standalone HTML report.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct HtmlExportStats {
    /// Total file entries embedded in the report across all included statuses.
    pub total_entries_written: usize,
    /// Number of [`FileStatus::Added`] entries included.
    pub added_written: usize,
    /// Number of [`FileStatus::Modified`] entries included.
    pub modified_written: usize,
    /// Number of [`FileStatus::Removed`] entries included.
    pub removed_written: usize,
    /// Number of [`FileStatus::Error`] entries included.
    pub error_written: usize,
    /// Number of [`FileStatus::Unchanged`] entries included.
    pub unchanged_written: usize,
    /// Number of matching entries omitted due to `max_entries_per_section`.
    pub truncated_entries: usize,
    /// Number of comparison warnings embedded.
    pub warnings_written: usize,
    /// Total UTF-8 bytes written for the standalone HTML file.
    pub bytes_written: u64,
    /// `true` when the report payload was encrypted with AES-256-GCM.
    pub encrypted: bool,
}

#[derive(serde::Serialize)]
struct HtmlPublicConfig {
    locale: &'static str,
    theme: &'static str,
    encrypted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    password_hint: Option<String>,
}

#[derive(serde::Serialize)]
struct HtmlSidePayload {
    display_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    algorithm: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    os: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    date_utc: Option<String>,
}

#[derive(serde::Serialize)]
struct HtmlSummaryPayload {
    added: usize,
    modified: usize,
    removed: usize,
    error: usize,
    unchanged: usize,
    total_changes: usize,
    total_files: usize,
    affected_directories: usize,
}

#[derive(serde::Serialize)]
struct HtmlStoragePayload {
    left_total_display: String,
    right_total_display: String,
    net_delta_display: String,
    net_delta_sign: i8,
    added_display: String,
    removed_display: String,
    modified_delta_display: String,
    added_bytes: u64,
    removed_bytes: u64,
    modified_delta_bytes: i128,
    has_unknown_sizes: bool,
}

#[derive(serde::Serialize)]
struct HtmlWarningPayload {
    severity: &'static str,
    message: String,
}

#[derive(serde::Serialize)]
struct HtmlEntryPayload {
    status: &'static str,
    path: String,
    folder: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size_display: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timestamp_display: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    left_hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    right_hash: Option<String>,
}

#[derive(serde::Serialize)]
struct HtmlReportPayload {
    locale: &'static str,
    title: String,
    generated_at_utc: String,
    is_live_comparison: bool,
    is_identical: bool,
    diff_truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    active_filter_summary: Option<String>,
    truncated_entries: usize,
    include_hashes: bool,
    full_hashes: bool,
    include_sizes: bool,
    include_timestamps: bool,
    default_group_by_folder: bool,
    left_side: HtmlSidePayload,
    right_side: HtmlSidePayload,
    summary: HtmlSummaryPayload,
    #[serde(skip_serializing_if = "Option::is_none")]
    storage: Option<HtmlStoragePayload>,
    warnings: Vec<HtmlWarningPayload>,
    entries: Vec<HtmlEntryPayload>,
}

struct CountingWriter<W> {
    inner: W,
    bytes_written: u64,
}

impl<W> CountingWriter<W> {
    const fn new(inner: W) -> Self {
        Self {
            inner,
            bytes_written: 0,
        }
    }
}

impl<W: Write> Write for CountingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.bytes_written = self.bytes_written.saturating_add(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Validates a destination path for exporting a `.html` standalone report without performing I/O.
///
/// Rejects empty/whitespace paths, NUL bytes, `..` traversal segments, and non-`.html` extensions.
pub fn validate_html_destination_path(raw: &str) -> Result<PathBuf, BulkHashError> {
    if raw.trim().is_empty() {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'destination_path' must not be empty",
        )));
    }
    if raw.contains('\0') {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'destination_path' must not contain NUL bytes",
        )));
    }
    let has_parent = Path::new(raw)
        .components()
        .any(|component| matches!(component, Component::ParentDir))
        || raw.split(['/', '\\']).any(|segment| segment == "..");
    if has_parent {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'destination_path' must not contain '..' path traversal segments",
        )));
    }

    let path = PathBuf::from(raw);
    let has_html_ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(HTML_FILE_EXTENSION));
    if !has_html_ext {
        return Err(BulkHashError::InvalidFileExtension {
            path: raw.to_owned(),
            expected: vec![String::from(HTML_FILE_EXTENSION)],
        });
    }

    Ok(path)
}

/// Renders a complete standalone HTML report for `diff` into a [`String`].
pub fn render_html_report(
    diff: &TreeDiff,
    options: &HtmlReportOptions,
) -> Result<(String, HtmlExportStats), BulkHashError> {
    let mut buffer = Vec::with_capacity(32 * 1024);
    let stats = write_html_report(diff, options, &mut buffer)?;
    let html = String::from_utf8(buffer).map_err(|err| BulkHashError::Io {
        path: None,
        source: io::Error::new(io::ErrorKind::InvalidData, err),
    })?;
    Ok((html, stats))
}

/// Atomically writes a standalone HTML report for `diff` to `destination_path`.
///
/// Writes to a temporary file in the destination's parent directory, flushes and syncs it, then
/// atomically renames it into place so interrupted writes never leave corrupted files behind.
pub fn export_html_report_to_file(
    diff: &TreeDiff,
    options: &HtmlReportOptions,
    destination_path: impl AsRef<Path>,
) -> Result<HtmlExportStats, BulkHashError> {
    let dest = destination_path.as_ref();
    let dest_display = dest.to_string_lossy().into_owned();
    let _ = validate_html_destination_path(&dest_display)?;

    let parent_dir = match dest.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let parent_display = parent_dir.to_string_lossy().into_owned();
    let parent_exists = parent_dir
        .try_exists()
        .map_err(|err| BulkHashError::from_io(err, parent_display.clone()))?;
    if !parent_exists {
        return Err(BulkHashError::PathNotFound(parent_display));
    }
    if !parent_dir.is_dir() {
        return Err(BulkHashError::NotADirectory(parent_display));
    }

    let dest_exists = dest
        .try_exists()
        .map_err(|err| BulkHashError::from_io(err, dest_display.clone()))?;
    if dest_exists && dest.is_dir() {
        return Err(BulkHashError::NotAFile(dest_display));
    }

    let seq = HTML_EXPORT_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_stem = dest
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("report.html");
    let temp_path = parent_dir.join(format!(
        ".{file_stem}.bulkhash-tmp-{}-{seq}",
        std::process::id()
    ));
    let temp_display = temp_path.to_string_lossy().into_owned();

    let write_result = (|| -> Result<HtmlExportStats, BulkHashError> {
        let file = File::create(&temp_path)
            .map_err(|err| BulkHashError::from_io(err, temp_display.clone()))?;
        let mut buffered = BufWriter::with_capacity(64 * 1024, file);
        let stats = write_html_report(diff, options, &mut buffered).map_err(|err| match err {
            BulkHashError::Io { path: None, source } => BulkHashError::Io {
                path: Some(temp_display.clone()),
                source,
            },
            other => other,
        })?;
        buffered
            .flush()
            .map_err(|err| BulkHashError::from_io(err, temp_display.clone()))?;
        let inner_file = buffered
            .into_inner()
            .map_err(|err| BulkHashError::from_io(err.into_error(), temp_display.clone()))?;
        inner_file
            .sync_all()
            .map_err(|err| BulkHashError::from_io(err, temp_display.clone()))?;
        Ok(stats)
    })();

    let stats = match write_result {
        Ok(stats) => stats,
        Err(err) => {
            let _ = fs::remove_file(&temp_path);
            return Err(err);
        }
    };

    if let Err(rename_err) = fs::rename(&temp_path, dest) {
        #[cfg(windows)]
        let replace_result = if dest.exists() {
            fs::remove_file(dest).and_then(|()| fs::rename(&temp_path, dest))
        } else {
            Err(rename_err)
        };
        #[cfg(not(windows))]
        let replace_result: io::Result<()> = Err(rename_err);

        if let Err(err) = replace_result {
            let _ = fs::remove_file(&temp_path);
            return Err(BulkHashError::from_io(err, dest_display));
        }
    }

    Ok(stats)
}

/// Streams a standalone HTML report for `diff` into `writer`.
pub fn write_html_report<W: Write>(
    diff: &TreeDiff,
    options: &HtmlReportOptions,
    writer: W,
) -> Result<HtmlExportStats, BulkHashError> {
    let locale_code = match options.locale {
        MarkdownExportLocale::En => "en",
        MarkdownExportLocale::De => "de",
    };

    let (payload, mut stats) = build_report_payload(diff, options, locale_code);
    let payload_json = serde_json::to_string(&payload).map_err(BulkHashError::JsonError)?;

    let encrypted_envelope: Option<HtmlEncryptedEnvelope> = if let Some(password) =
        options.password.as_deref()
    {
        let iterations = options
            .kdf_iterations
            .unwrap_or(HTML_REPORT_DEFAULT_PBKDF2_ITERATIONS);
        let env = encrypt_html_payload(payload_json.as_bytes(), password, iterations)?;
        stats.encrypted = true;
        Some(env)
    } else {
        None
    };

    let public_config = HtmlPublicConfig {
        locale: locale_code,
        theme: options.theme.as_str(),
        encrypted: encrypted_envelope.is_some(),
        password_hint: if encrypted_envelope.is_some() {
            options
                .password_hint
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(sanitize_inline)
        } else {
            None
        },
    };
    let config_json = serde_json::to_string(&public_config).map_err(BulkHashError::JsonError)?;

    // Never expose the real report title in the HTML <title> tag when encrypted.
    let html_title = if encrypted_envelope.is_some() {
        match options.locale {
            MarkdownExportLocale::De => String::from("BulkHash — Passwortgeschützter Bericht"),
            MarkdownExportLocale::En => String::from("BulkHash — Password-Protected Report"),
        }
    } else {
        payload.title.clone()
    };

    let noscript_msg = match options.locale {
        MarkdownExportLocale::De => {
            "Bitte aktiviere JavaScript in deinem Browser, um diesen BulkHash-Bericht anzuzeigen."
        }
        MarkdownExportLocale::En => {
            "Please enable JavaScript in your browser to view this BulkHash report."
        }
    };

    let mut out = CountingWriter::new(writer);
    write!(
        out,
        "<!DOCTYPE html>\n<html lang=\"{lang}\" data-theme=\"{theme}\">\n<head>\n\
         <meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"generator\" content=\"BulkHash\">\n\
         <title>{title}</title>\n\
         <style>\n{css}\n</style>\n\
         </head>\n<body>\n\
         <div id=\"bh-app\"></div>\n\
         <noscript><div style=\"max-width:640px;margin:40px auto;padding:18px;border:1px solid #ccc;border-radius:10px;font-family:sans-serif;\">{noscript}</div></noscript>\n\
         <script id=\"bh-report-config\" type=\"application/json\">{config}</script>\n",
        lang = locale_code,
        theme = options.theme.as_str(),
        title = escape_html(&html_title),
        css = HTML_REPORT_CSS,
        noscript = escape_html(noscript_msg),
        config = escape_json_for_script(&config_json),
    )
    .map_err(io_err)?;

    if let Some(envelope) = encrypted_envelope {
        let env_json = serde_json::to_string(&envelope).map_err(BulkHashError::JsonError)?;
        write!(
            out,
            "<script id=\"bh-report-encrypted\" type=\"application/json\">{env}</script>\n\
             <script>\n{fallback_js}\n</script>\n",
            env = escape_json_for_script(&env_json),
            fallback_js = HTML_REPORT_CRYPTO_FALLBACK_JS,
        )
        .map_err(io_err)?;
    } else {
        writeln!(
            out,
            "<script id=\"bh-report-data\" type=\"application/json\">{data}</script>",
            data = escape_json_for_script(&payload_json),
        )
        .map_err(io_err)?;
    }

    write!(
        out,
        "<script>\n{HTML_REPORT_APP_JS}\n</script>\n</body>\n</html>\n",
    )
    .map_err(io_err)?;
    out.flush().map_err(io_err)?;

    stats.bytes_written = out.bytes_written;
    Ok(stats)
}

fn build_report_payload(
    diff: &TreeDiff,
    options: &HtmlReportOptions,
    locale_code: &'static str,
) -> (HtmlReportPayload, HtmlExportStats) {
    let generated_at = options.generated_at_utc.unwrap_or_else(Utc::now);
    let diff_stats = diff.statistics();

    let left_name = resolve_side_display_name(
        options.left_label.as_deref(),
        &diff.left_info().root_name,
    );
    let right_name = resolve_side_display_name(
        options.right_label.as_deref(),
        &diff.right_info().root_name,
    );

    let default_prefix = match options.locale {
        MarkdownExportLocale::De => "Diff-Bericht",
        MarkdownExportLocale::En => "Diff Report",
    };

    let title = options
        .title
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map_or_else(
            || format!("{default_prefix}: {left_name} → {right_name}"),
            sanitize_inline,
        );

    let query_lower = normalize_query(options.query.as_deref());
    let ext_lower = normalize_extension(options.extension.as_deref());

    let active_filter_summary = if query_lower.is_some() || ext_lower.is_some() {
        let mut parts = Vec::with_capacity(2);
        if let Some(q) = query_lower.as_deref() {
            parts.push(format!("\"{q}\""));
        }
        if let Some(ext) = ext_lower.as_deref() {
            parts.push(format!(".{ext}"));
        }
        Some(parts.join(" · "))
    } else {
        None
    };

    let mut added: Vec<&DiffFileEntry> = Vec::new();
    let mut modified: Vec<&DiffFileEntry> = Vec::new();
    let mut removed: Vec<&DiffFileEntry> = Vec::new();
    let mut errors: Vec<&DiffFileEntry> = Vec::new();
    let mut unchanged: Vec<&DiffFileEntry> = Vec::new();

    for entry in diff.iter_files() {
        let include = match entry.status() {
            FileStatus::Added => options.include_added,
            FileStatus::Modified => options.include_modified,
            FileStatus::Removed => options.include_removed,
            FileStatus::Error => options.include_errors,
            FileStatus::Unchanged => options.include_unchanged,
        };
        if !include {
            continue;
        }
        if !entry_matches_filters(entry, query_lower.as_deref(), ext_lower.as_deref()) {
            continue;
        }
        match entry.status() {
            FileStatus::Added => added.push(entry),
            FileStatus::Modified => modified.push(entry),
            FileStatus::Removed => removed.push(entry),
            FileStatus::Error => errors.push(entry),
            FileStatus::Unchanged => unchanged.push(entry),
        }
    }

    let mut stats = HtmlExportStats::default();
    let mut entries = Vec::new();

    let buckets = [
        (FileStatus::Added, &added),
        (FileStatus::Modified, &modified),
        (FileStatus::Removed, &removed),
        (FileStatus::Error, &errors),
        (FileStatus::Unchanged, &unchanged),
    ];

    for (status, bucket) in buckets {
        let limit = options
            .max_entries_per_section
            .map_or(bucket.len(), |cap| cap.min(bucket.len()));
        let omitted = bucket.len().saturating_sub(limit);
        stats.truncated_entries = stats.truncated_entries.saturating_add(omitted);

        match status {
            FileStatus::Added => stats.added_written = limit,
            FileStatus::Modified => stats.modified_written = limit,
            FileStatus::Removed => stats.removed_written = limit,
            FileStatus::Error => stats.error_written = limit,
            FileStatus::Unchanged => stats.unchanged_written = limit,
        }

        for entry in &bucket[..limit] {
            entries.push(build_entry_payload(diff, entry, status, options));
        }
    }

    stats.total_entries_written = stats.added_written
        + stats.modified_written
        + stats.removed_written
        + stats.error_written
        + stats.unchanged_written;

    let warnings: Vec<HtmlWarningPayload> = if options.include_warnings {
        diff.warnings().iter().map(build_warning_payload).collect()
    } else {
        Vec::new()
    };
    stats.warnings_written = warnings.len();

    let storage = options
        .include_storage_summary
        .then(|| build_storage_payload(&diff_stats));

    let files = diff_stats.files;
    let total_files = files.added + files.modified + files.removed + files.error + files.unchanged;

    let payload = HtmlReportPayload {
        locale: locale_code,
        title,
        generated_at_utc: format_utc(generated_at),
        is_live_comparison: options.is_live_comparison,
        is_identical: diff.is_identical(),
        diff_truncated: diff.is_truncated(),
        active_filter_summary,
        truncated_entries: stats.truncated_entries,
        include_hashes: options.include_hashes,
        full_hashes: options.full_hashes,
        include_sizes: options.include_sizes,
        include_timestamps: options.include_timestamps,
        default_group_by_folder: options.group_by_folder,
        left_side: build_side_payload(&left_name, diff.left_info()),
        right_side: build_side_payload(&right_name, diff.right_info()),
        summary: HtmlSummaryPayload {
            added: files.added,
            modified: files.modified,
            removed: files.removed,
            error: files.error,
            unchanged: files.unchanged,
            total_changes: diff_stats.total_file_changes,
            total_files,
            affected_directories: diff_stats.total_affected_directories,
        },
        storage,
        warnings,
        entries,
    };

    (payload, stats)
}

fn build_side_payload(display_name: &str, info: &TreeSideInfo) -> HtmlSidePayload {
    HtmlSidePayload {
        display_name: sanitize_inline(display_name),
        algorithm: info.algorithm.map(|a| a.to_string()),
        os: info
            .os
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(sanitize_inline),
        date_utc: info.date_utc.map(format_utc),
    }
}

fn build_storage_payload(diff_stats: &DiffStatistics) -> HtmlStoragePayload {
    let storage = diff_stats.storage;
    let net_delta = format_signed_bytes(storage.net_delta_bytes);
    let net_delta_display = match storage.net_delta_percent() {
        Some(pct) if storage.net_delta_bytes != 0 => format!("{net_delta} ({pct:+.1}%)"),
        _ => net_delta,
    };
    let net_delta_sign = match storage.net_delta_bytes.cmp(&0) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
    };
    HtmlStoragePayload {
        left_total_display: format_bytes(storage.left_total_bytes),
        right_total_display: format_bytes(storage.right_total_bytes),
        net_delta_display,
        net_delta_sign,
        added_display: format_bytes(storage.added_bytes),
        removed_display: format_bytes(storage.removed_bytes),
        modified_delta_display: format_signed_bytes(storage.modified_net_delta_bytes),
        added_bytes: storage.added_bytes,
        removed_bytes: storage.removed_bytes,
        modified_delta_bytes: storage.modified_net_delta_bytes,
        has_unknown_sizes: storage.has_unknown_sizes(),
    }
}

fn build_warning_payload(warning: &ComparisonWarning) -> HtmlWarningPayload {
    let severity = match warning.severity {
        WarningSeverity::Critical => "critical",
        WarningSeverity::Warning => "warning",
        WarningSeverity::Info => "info",
    };
    HtmlWarningPayload {
        severity,
        message: sanitize_inline(&warning.message),
    }
}

fn build_entry_payload(
    diff: &TreeDiff,
    entry: &DiffFileEntry,
    status: FileStatus,
    options: &HtmlReportOptions,
) -> HtmlEntryPayload {
    let status_key = match status {
        FileStatus::Added => "added",
        FileStatus::Modified => "modified",
        FileStatus::Removed => "removed",
        FileStatus::Error => "error",
        FileStatus::Unchanged => "unchanged",
    };

    let rel_path = entry.relative_path().to_owned();
    let folder = rel_path
        .rsplit_once('/')
        .map_or_else(String::new, |(parent, _)| parent.to_owned());

    let detail = if status == FileStatus::Modified {
        Some(format_modified_detail(diff, entry, options.locale))
    } else if entry.name_case_differs {
        Some(match options.locale {
            MarkdownExportLocale::De => String::from("Groß-/Kleinschreibung"),
            MarkdownExportLocale::En => String::from("Case change"),
        })
    } else if entry.type_conflict {
        Some(match options.locale {
            MarkdownExportLocale::De => String::from("Typkonflikt"),
            MarkdownExportLocale::En => String::from("Type conflict"),
        })
    } else {
        None
    };

    let error = if status == FileStatus::Error {
        Some(format_error_detail(entry, options.locale))
    } else {
        None
    };

    let size_display = options
        .include_sizes
        .then(|| format_size_display(entry, status));
    let timestamp_display = options
        .include_timestamps
        .then(|| format_timestamp_display(entry, status));

    let (left_hash, right_hash) = if options.include_hashes {
        (
            entry.left_hash().map(str::to_owned),
            entry.right_hash().map(str::to_owned),
        )
    } else {
        (None, None)
    };

    HtmlEntryPayload {
        status: status_key,
        path: rel_path,
        folder,
        detail,
        error,
        size_display,
        timestamp_display,
        left_hash,
        right_hash,
    }
}

fn format_modified_detail(
    diff: &TreeDiff,
    entry: &DiffFileEntry,
    locale: MarkdownExportLocale,
) -> String {
    let mut tags = Vec::new();
    match diff.file_status_detail(entry) {
        FileStatusDetail::Modified {
            content_changed, ..
        } => {
            if content_changed {
                tags.push(match locale {
                    MarkdownExportLocale::De => "Inhalt geändert",
                    MarkdownExportLocale::En => "Content changed",
                });
            } else {
                tags.push(match locale {
                    MarkdownExportLocale::De => "Nur Metadaten",
                    MarkdownExportLocale::En => "Metadata only",
                });
            }
        }
        _ => tags.push(match locale {
            MarkdownExportLocale::De => "Inhalt geändert",
            MarkdownExportLocale::En => "Content changed",
        }),
    }
    if entry.name_case_differs {
        tags.push(match locale {
            MarkdownExportLocale::De => "Groß-/Kleinschreibung",
            MarkdownExportLocale::En => "Case change",
        });
    }
    if entry.type_conflict {
        tags.push(match locale {
            MarkdownExportLocale::De => "Typkonflikt",
            MarkdownExportLocale::En => "Type conflict",
        });
    }
    tags.join(", ")
}

fn format_error_detail(entry: &DiffFileEntry, locale: MarkdownExportLocale) -> String {
    let (before, after, unknown) = match locale {
        MarkdownExportLocale::De => ("Vorher", "Nachher", "Unbekannter Hash-Fehler"),
        MarkdownExportLocale::En => ("Before", "After", "Unknown hash error"),
    };
    match (entry.left_error(), entry.right_error()) {
        (Some(l), Some(r)) if l == r => sanitize_inline(l),
        (Some(l), Some(r)) => format!(
            "{before}: {} · {after}: {}",
            sanitize_inline(l),
            sanitize_inline(r)
        ),
        (Some(l), None) => sanitize_inline(l),
        (None, Some(r)) => sanitize_inline(r),
        (None, None) => String::from(unknown),
    }
}

fn format_size_display(entry: &DiffFileEntry, status: FileStatus) -> String {
    match status {
        FileStatus::Added => entry
            .right()
            .and_then(FileEntry::size)
            .map_or_else(|| String::from("—"), format_bytes),
        FileStatus::Removed => entry
            .left()
            .and_then(FileEntry::size)
            .map_or_else(|| String::from("—"), format_bytes),
        FileStatus::Unchanged => entry
            .right()
            .and_then(FileEntry::size)
            .or_else(|| entry.left().and_then(FileEntry::size))
            .map_or_else(|| String::from("—"), format_bytes),
        FileStatus::Modified => {
            let left = entry.left().and_then(FileEntry::size);
            let right = entry.right().and_then(FileEntry::size);
            match (left, right) {
                (Some(l), Some(r)) => {
                    let delta = i128::from(r) - i128::from(l);
                    if delta == 0 {
                        format_bytes(r)
                    } else {
                        format!(
                            "{} → {} ({})",
                            format_bytes(l),
                            format_bytes(r),
                            format_signed_bytes(delta)
                        )
                    }
                }
                (Some(l), None) => format!("{} → —", format_bytes(l)),
                (None, Some(r)) => format!("— → {}", format_bytes(r)),
                (None, None) => String::from("—"),
            }
        }
        FileStatus::Error => String::from("—"),
    }
}

fn format_timestamp_display(entry: &DiffFileEntry, status: FileStatus) -> String {
    match status {
        FileStatus::Added => entry
            .right()
            .and_then(FileEntry::modified_utc)
            .map_or_else(|| String::from("—"), format_utc),
        FileStatus::Removed => entry
            .left()
            .and_then(FileEntry::modified_utc)
            .map_or_else(|| String::from("—"), format_utc),
        FileStatus::Unchanged => entry
            .right()
            .and_then(FileEntry::modified_utc)
            .or_else(|| entry.left().and_then(FileEntry::modified_utc))
            .map_or_else(|| String::from("—"), format_utc),
        FileStatus::Modified => {
            let left = entry.left().and_then(FileEntry::modified_utc);
            let right = entry.right().and_then(FileEntry::modified_utc);
            match (left, right) {
                (Some(l), Some(r)) if l == r => format_utc(r),
                (Some(l), Some(r)) => format!("{} → {}", format_utc(l), format_utc(r)),
                (Some(l), None) => format!("{} → —", format_utc(l)),
                (None, Some(r)) => format!("— → {}", format_utc(r)),
                (None, None) => String::from("—"),
            }
        }
        FileStatus::Error => String::from("—"),
    }
}

fn resolve_side_display_name(label: Option<&str>, root_name: &str) -> String {
    let raw = label
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(root_name);
    let trimmed = raw.trim_end_matches(['/', '\\']);
    let basename = trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|segment| !segment.is_empty())
        .unwrap_or(raw);
    if basename.is_empty() {
        String::from("snapshot")
    } else {
        basename.to_owned()
    }
}

fn format_utc(dt: DateTime<Utc>) -> String {
    dt.format("%Y-%m-%d %H:%M:%S UTC").to_string()
}

fn sanitize_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if matches!(ch, '\r' | '\n' | '\t') || ch.is_control() {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escapes JSON text so it can be safely embedded inside an HTML `<script type="application/json">`
/// tag without ever allowing `</script>`, `<!--`, or JS line-separator breakout.
fn escape_json_for_script(json: &str) -> String {
    let mut out = String::with_capacity(json.len() + 16);
    for ch in json.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out
}

fn normalize_query(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

fn normalize_extension(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim().trim_start_matches('.');
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

fn entry_matches_filters(
    entry: &DiffFileEntry,
    query_lower: Option<&str>,
    ext_lower: Option<&str>,
) -> bool {
    if let Some(ext) = ext_lower {
        let matches_ext = matches_extension(entry.name(), ext)
            || entry
                .left_name()
                .is_some_and(|left_name| matches_extension(left_name, ext));
        if !matches_ext {
            return false;
        }
    }
    if let Some(q) = query_lower {
        let matches_q = contains_ignore_case(entry.relative_path(), q)
            || entry
                .left_name()
                .is_some_and(|left_name| contains_ignore_case(left_name, q));
        if !matches_q {
            return false;
        }
    }
    true
}

fn matches_extension(name: &str, ext_lower: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            if ext.is_ascii() && ext_lower.is_ascii() {
                ext.eq_ignore_ascii_case(ext_lower)
            } else {
                ext.chars().flat_map(char::to_lowercase).eq(ext_lower.chars())
            }
        })
}

fn contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        h.windows(n.len())
            .any(|window| window.eq_ignore_ascii_case(n))
    } else {
        haystack.to_lowercase().contains(needle_lower)
    }
}

fn io_err(source: io::Error) -> BulkHashError {
    BulkHashError::Io { path: None, source }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::diff::TreeComparer;
    use crate::core::export::html_crypto::decrypt_html_payload;
    use crate::core::io::directory_node::DirectoryNode;

    fn sample_diff() -> TreeDiff {
        let mut left = DirectoryNode::new("app-v1".to_owned());
        left.files.insert(
            "core.dll".to_owned(),
            FileEntry::from_hash("1111111111111111aaaa".to_owned(), Some(1024), None),
        );
        left.files.insert(
            "legacy.cfg".to_owned(),
            FileEntry::from_hash("2222222222222222bbbb".to_owned(), Some(256), None),
        );
        left.files.insert(
            "same.txt".to_owned(),
            FileEntry::from_hash("3333333333333333cccc".to_owned(), Some(64), None),
        );

        let mut right = DirectoryNode::new("app-v2".to_owned());
        right.files.insert(
            "core.dll".to_owned(),
            FileEntry::from_hash("4444444444444444dddd".to_owned(), Some(2048), None),
        );
        right.files.insert(
            "plugin</script><img src=x>.wasm".to_owned(),
            FileEntry::from_hash("5555555555555555eeee".to_owned(), Some(4096), None),
        );
        right.files.insert(
            "same.txt".to_owned(),
            FileEntry::from_hash("3333333333333333cccc".to_owned(), Some(64), None),
        );

        TreeComparer::new().compare_trees(&left, &right)
    }

    fn extract_script_tag<'a>(html: &'a str, id: &str) -> Option<&'a str> {
        let marker = format!("<script id=\"{id}\" type=\"application/json\">");
        let start = html.find(&marker)? + marker.len();
        let rest = &html[start..];
        let end = rest.find("</script>")?;
        Some(&rest[..end])
    }

    #[test]
    fn renders_unencrypted_standalone_html_with_script_tag_escaping() {
        let diff = sample_diff();
        let options = HtmlReportOptions {
            title: Some("Release <2.0> & Security".to_owned()),
            left_label: Some("/snaps/app-v1.hashed".to_owned()),
            right_label: Some("/snaps/app-v2.hashed".to_owned()),
            locale: MarkdownExportLocale::De,
            theme: HtmlReportTheme::Dark,
            include_unchanged: false,
            ..HtmlReportOptions::default()
        };

        let (html, stats) = render_html_report(&diff, &options).expect("render html");
        assert!(!stats.encrypted);
        assert_eq!(stats.added_written, 1);
        assert_eq!(stats.modified_written, 1);
        assert_eq!(stats.removed_written, 1);
        assert_eq!(stats.unchanged_written, 0);
        assert_eq!(stats.total_entries_written, 3);
        assert_eq!(stats.bytes_written, html.len() as u64);

        assert!(html.starts_with("<!DOCTYPE html>\n<html lang=\"de\" data-theme=\"dark\">"));
        assert!(html.contains("<title>Release &lt;2.0&gt; &amp; Security</title>"));
        // Malicious filename must NEVER break out of JSON script block
        assert!(!html.contains("plugin</script><img"));
        assert!(html.contains("plugin\\u003c/script\\u003e\\u003cimg src=x\\u003e.wasm"));
        assert!(extract_script_tag(&html, "bh-report-data").is_some());
        assert!(extract_script_tag(&html, "bh-report-encrypted").is_none());
        // Crypto fallback JS should NOT be embedded in unencrypted reports
        assert!(!html.contains("aes256GcmDecrypt"));
    }

    #[test]
    fn renders_password_encrypted_html_with_zero_cleartext_leakage() {
        let diff = sample_diff();
        let options = HtmlReportOptions {
            title: Some("TopSecretProject-2026".to_owned()),
            left_label: Some("/vault/secret-before.hashed".to_owned()),
            right_label: Some("/vault/secret-after.hashed".to_owned()),
            locale: MarkdownExportLocale::De,
            theme: HtmlReportTheme::System,
            password: Some("My$trongReportPass!".to_owned()),
            password_hint: Some("Team Release Vault".to_owned()),
            kdf_iterations: Some(super::super::html_crypto::HTML_REPORT_MIN_PBKDF2_ITERATIONS),
            ..HtmlReportOptions::default()
        };

        let debug_repr = format!("{options:?}");
        assert!(!debug_repr.contains("My$trongReportPass!"));
        assert!(debug_repr.contains("[REDACTED]"));

        let (html, stats) = render_html_report(&diff, &options).expect("render encrypted html");
        assert!(stats.encrypted);
        assert_eq!(stats.total_entries_written, 3);

        // Zero cleartext leakage of sensitive title, filenames, snapshot labels, or hashes
        assert!(!html.contains("TopSecretProject-2026"));
        assert!(!html.contains("secret-before"));
        assert!(!html.contains("secret-after"));
        assert!(!html.contains("core.dll"));
        assert!(!html.contains("legacy.cfg"));
        assert!(!html.contains("1111111111111111aaaa"));
        assert!(!html.contains("4444444444444444dddd"));
        assert!(html.contains("Team Release Vault"));
        assert!(html.contains("__BH_CRYPTO_FALLBACK__"));
        assert!(extract_script_tag(&html, "bh-report-data").is_none());

        let env_raw = extract_script_tag(&html, "bh-report-encrypted")
            .expect("encrypted envelope script tag");
        let envelope: HtmlEncryptedEnvelope =
            serde_json::from_str(env_raw).expect("parse encrypted envelope");
        assert_eq!(
            envelope.iter,
            super::super::html_crypto::HTML_REPORT_MIN_PBKDF2_ITERATIONS
        );

        let plain_bytes =
            decrypt_html_payload(&envelope, "My$trongReportPass!").expect("decrypt envelope");
        let plain_json = String::from_utf8(plain_bytes).expect("utf8 decrypted payload");
        assert!(plain_json.contains("TopSecretProject-2026"));
        assert!(plain_json.contains("core.dll"));
        assert!(plain_json.contains("legacy.cfg"));
        assert!(plain_json.contains("4444444444444444dddd"));
    }

    #[test]
    fn validates_destination_path_and_exports_atomically() {
        assert!(validate_html_destination_path("/tmp/report.html").is_ok());
        assert!(validate_html_destination_path("/tmp/report.HTML").is_ok());
        assert!(matches!(
            validate_html_destination_path("/tmp/report.md"),
            Err(BulkHashError::InvalidFileExtension { .. })
        ));
        assert!(matches!(
            validate_html_destination_path("../escape.html"),
            Err(BulkHashError::InvalidArgument(_))
        ));
        assert!(matches!(
            validate_html_destination_path("   "),
            Err(BulkHashError::InvalidArgument(_))
        ));

        let temp_dir = std::env::temp_dir().join(format!(
            "bulkhash_html_export_unit_{}",
            std::process::id()
        ));
        fs::create_dir_all(&temp_dir).expect("create temp dir");
        let dest = temp_dir.join("diff-report.html");

        let diff = sample_diff();
        let stats = export_html_report_to_file(&diff, &HtmlReportOptions::default(), &dest)
            .expect("export html file");
        let content = fs::read_to_string(&dest).expect("read exported html");
        assert_eq!(stats.bytes_written, content.len() as u64);
        assert!(content.contains("core.dll"));

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
