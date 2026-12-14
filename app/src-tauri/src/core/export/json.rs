use crate::core::diff::{
    ComparisonWarning, DiffFileEntry, DiffStatistics, FileStatus, TreeDiff, TreeSideInfo,
    WarningSeverity,
};
use crate::core::export::csv::{
    change_detail_code, compute_size_delta, entry_matches_filters, format_iso_utc,
    normalize_extension, normalize_query, presence_code, status_code,
};
use crate::core::io::bulk_hash_error::BulkHashError;
use crate::core::io::directory_node::FileEntry;
use chrono::{DateTime, Utc};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Canonical lowercase file extension for exported `JSON` diff datasets.
pub const JSON_FILE_EXTENSION: &str = "json";

/// Schema version embedded into every exported `JSON` diff dataset.
pub const JSON_EXPORT_SCHEMA_VERSION: u32 = 1;

static JSON_EXPORT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn default_true() -> bool {
    true
}

/// Configuration controlling structure, formatting, and filters when exporting a [`TreeDiff`] as
/// machine-readable `JSON`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JsonExportOptions {
    /// Optional human-readable label for the baseline ("Before") side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_label: Option<String>,
    /// Optional human-readable label for the target ("After") side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_label: Option<String>,
    /// Whether this diff was produced by comparing a baseline snapshot against a live folder.
    #[serde(default)]
    pub is_live_comparison: bool,
    /// Pretty-print indented `JSON` (`true`) or emit compact single-line `JSON` (`false`).
    #[serde(default = "default_true")]
    pub pretty: bool,
    /// Include the `metadata` object (sides, comparison mode, active filter details).
    #[serde(default = "default_true")]
    pub include_metadata: bool,
    /// Include the `summary` object (file counts, directory counts, storage impact).
    #[serde(default = "default_true")]
    pub include_summary: bool,
    /// Include the `warnings` array when comparison warnings exist.
    #[serde(default = "default_true")]
    pub include_warnings: bool,
    /// Include [`FileStatus::Added`] entries.
    #[serde(default = "default_true")]
    pub include_added: bool,
    /// Include [`FileStatus::Modified`] entries.
    #[serde(default = "default_true")]
    pub include_modified: bool,
    /// Include [`FileStatus::Removed`] entries.
    #[serde(default = "default_true")]
    pub include_removed: bool,
    /// Include [`FileStatus::Error`] entries.
    #[serde(default = "default_true")]
    pub include_errors: bool,
    /// Include [`FileStatus::Unchanged`] entries (default: `false`).
    #[serde(default)]
    pub include_unchanged: bool,
    /// Include hash strings inside `left` and `right` side objects.
    #[serde(default = "default_true")]
    pub include_hashes: bool,
    /// Include `size_bytes` and `size_delta_bytes` numeric fields.
    #[serde(default = "default_true")]
    pub include_sizes: bool,
    /// Include `modified_utc` ISO-8601 timestamps inside `left` and `right` side objects.
    #[serde(default = "default_true")]
    pub include_timestamps: bool,
    /// Optional case-insensitive substring filter matched against relative paths and left names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Optional case-insensitive file extension filter (with or without leading `.`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    /// Optional total entry cap (used for lightweight UI previews).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_entries: Option<usize>,
    /// Optional explicit generation timestamp in `UTC` (defaults to `Utc::now()`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_at_utc: Option<DateTime<Utc>>,
}

impl Default for JsonExportOptions {
    fn default() -> Self {
        Self {
            left_label: None,
            right_label: None,
            is_live_comparison: false,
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
            generated_at_utc: None,
        }
    }
}

/// Summary statistics returned after rendering or writing a `JSON` diff export.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JsonExportStats {
    /// Total file entries serialized into `entries`.
    pub total_entries_written: usize,
    /// Number of [`FileStatus::Added`] entries written.
    pub added_written: usize,
    /// Number of [`FileStatus::Modified`] entries written.
    pub modified_written: usize,
    /// Number of [`FileStatus::Removed`] entries written.
    pub removed_written: usize,
    /// Number of [`FileStatus::Error`] entries written.
    pub error_written: usize,
    /// Number of [`FileStatus::Unchanged`] entries written.
    pub unchanged_written: usize,
    /// Number of matching entries omitted due to `max_entries`.
    pub truncated_entries: usize,
    /// Number of comparison warnings serialized into `warnings`.
    pub warnings_written: usize,
    /// Total `UTF-8` bytes written for the `JSON` document.
    pub bytes_written: u64,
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

#[derive(serde::Serialize)]
struct JsonExportDocument<'a> {
    schema_version: u32,
    generator: &'static str,
    generated_at_utc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    metadata: Option<JsonMetadataPayload<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<JsonSummaryPayload>,
    #[serde(skip_serializing_if = "Option::is_none")]
    warnings: Option<Vec<JsonWarningPayload<'a>>>,
    entries: Vec<JsonEntryPayload<'a>>,
}

#[derive(serde::Serialize)]
struct JsonMetadataPayload<'a> {
    comparison_mode: &'static str,
    is_identical: bool,
    diff_truncated: bool,
    left: JsonSideInfoPayload<'a>,
    right: JsonSideInfoPayload<'a>,
    filters: JsonFilterMetadataPayload<'a>,
}

#[derive(serde::Serialize)]
struct JsonSideInfoPayload<'a> {
    label: Option<&'a str>,
    root_name: &'a str,
    algorithm: Option<String>,
    os: Option<&'a str>,
    date_utc: Option<String>,
}

#[derive(serde::Serialize)]
struct JsonFilterMetadataPayload<'a> {
    included_statuses: Vec<&'static str>,
    query: Option<&'a str>,
    extension: Option<&'a str>,
    max_entries: Option<usize>,
    truncated_entries: usize,
}

#[derive(serde::Serialize)]
struct JsonSummaryPayload {
    files: JsonFileCountsPayload,
    directories: JsonDirectoryCountsPayload,
    storage: JsonStoragePayload,
}

#[derive(serde::Serialize)]
struct JsonFileCountsPayload {
    added: usize,
    modified: usize,
    removed: usize,
    unchanged: usize,
    error: usize,
    total_files: usize,
    total_changes: usize,
}

#[derive(serde::Serialize)]
struct JsonDirectoryCountsPayload {
    added: usize,
    modified: usize,
    removed: usize,
    unchanged: usize,
    error: usize,
    total_affected: usize,
}

#[derive(serde::Serialize)]
struct JsonStoragePayload {
    left_total_bytes: u64,
    right_total_bytes: u64,
    net_delta_bytes: i128,
    added_bytes: u64,
    removed_bytes: u64,
    modified_net_delta_bytes: i128,
    has_unknown_sizes: bool,
}

#[derive(serde::Serialize)]
struct JsonWarningPayload<'a> {
    severity: &'static str,
    message: &'a str,
}

#[derive(serde::Serialize)]
struct JsonEntryPayload<'a> {
    status: &'static str,
    change_detail: &'static str,
    presence: &'static str,
    relative_path: &'a str,
    parent_dir: &'a str,
    file_name: &'a str,
    extension: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    left_name: Option<&'a str>,
    name_case_differs: bool,
    type_conflict: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    size_delta_bytes: Option<i128>,
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<JsonEntrySidePayload<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    right: Option<JsonEntrySidePayload<'a>>,
}

#[derive(serde::Serialize)]
struct JsonEntrySidePayload<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hash: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modified_utc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a str>,
}

/// Validates a caller-supplied destination path for saving a `JSON` export.
///
/// Rejects empty/whitespace paths, NUL bytes, parent-directory (`..`) traversal segments, and any
/// extension other than `.json` (case-insensitive).
pub fn validate_json_destination_path(raw: &str) -> Result<PathBuf, BulkHashError> {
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
    let has_traversal = Path::new(raw)
        .components()
        .any(|component| matches!(component, Component::ParentDir))
        || raw.split(['/', '\\']).any(|segment| segment == "..");
    if has_traversal {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'destination_path' must not contain '..' path traversal segments",
        )));
    }

    let path = PathBuf::from(raw);
    let has_json_ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(JSON_FILE_EXTENSION));
    if !has_json_ext {
        return Err(BulkHashError::InvalidFileExtension {
            path: raw.to_owned(),
            expected: vec![String::from(JSON_FILE_EXTENSION)],
        });
    }

    Ok(path)
}

/// Renders a `JSON` diff dataset into an in-memory `UTF-8` [`String`].
pub fn render_diff_json(
    diff: &TreeDiff,
    options: &JsonExportOptions,
) -> Result<(String, JsonExportStats), BulkHashError> {
    let mut buffer = Vec::with_capacity(4096);
    let stats = write_diff_json(diff, options, &mut buffer)?;
    let json = String::from_utf8(buffer).map_err(|err| BulkHashError::Io {
        path: None,
        source: io::Error::new(io::ErrorKind::InvalidData, err),
    })?;
    Ok((json, stats))
}

/// Atomically writes a `JSON` diff export to `destination_path`.
pub fn export_diff_json_to_file(
    diff: &TreeDiff,
    options: &JsonExportOptions,
    destination_path: impl AsRef<Path>,
) -> Result<JsonExportStats, BulkHashError> {
    let dest = destination_path.as_ref();
    let dest_display = dest.to_string_lossy().into_owned();
    let _ = validate_json_destination_path(&dest_display)?;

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

    let seq = JSON_EXPORT_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_stem = dest
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("diff.json");
    let temp_path = parent_dir.join(format!(
        ".{file_stem}.bulkhash-tmp-{}-{seq}",
        std::process::id()
    ));
    let temp_display = temp_path.to_string_lossy().into_owned();

    let write_result = (|| -> Result<JsonExportStats, BulkHashError> {
        let file = File::create(&temp_path)
            .map_err(|err| BulkHashError::from_io(err, temp_display.clone()))?;
        let mut buffered = BufWriter::with_capacity(64 * 1024, file);
        let stats = write_diff_json(diff, options, &mut buffered).map_err(|err| match err {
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

/// Streams a structured `JSON` diff dataset for `diff` into `writer`.
pub fn write_diff_json<W: Write>(
    diff: &TreeDiff,
    options: &JsonExportOptions,
    writer: W,
) -> Result<JsonExportStats, BulkHashError> {
    let generated_at = options.generated_at_utc.unwrap_or_else(Utc::now);
    let query_lower = normalize_query(options.query.as_deref());
    let ext_lower = normalize_extension(options.extension.as_deref());

    let mut stats = JsonExportStats::default();
    let mut entries: Vec<JsonEntryPayload<'_>> = Vec::new();

    for entry in diff.iter_files() {
        let file_status = entry.status();
        let include_status = match file_status {
            FileStatus::Added => options.include_added,
            FileStatus::Modified => options.include_modified,
            FileStatus::Removed => options.include_removed,
            FileStatus::Error => options.include_errors,
            FileStatus::Unchanged => options.include_unchanged,
        };
        if !include_status {
            continue;
        }
        if !entry_matches_filters(entry, query_lower.as_deref(), ext_lower.as_deref()) {
            continue;
        }

        if let Some(cap) = options.max_entries
            && stats.total_entries_written >= cap
        {
            stats.truncated_entries = stats.truncated_entries.saturating_add(1);
            continue;
        }

        entries.push(build_entry_payload(diff, entry, options));
        stats.total_entries_written = stats.total_entries_written.saturating_add(1);
        match file_status {
            FileStatus::Added => stats.added_written = stats.added_written.saturating_add(1),
            FileStatus::Modified => {
                stats.modified_written = stats.modified_written.saturating_add(1);
            }
            FileStatus::Removed => stats.removed_written = stats.removed_written.saturating_add(1),
            FileStatus::Error => stats.error_written = stats.error_written.saturating_add(1),
            FileStatus::Unchanged => {
                stats.unchanged_written = stats.unchanged_written.saturating_add(1);
            }
        }
    }

    let warnings = if options.include_warnings {
        let list: Vec<JsonWarningPayload<'_>> = diff
            .warnings()
            .iter()
            .map(build_warning_payload)
            .collect();
        stats.warnings_written = list.len();
        Some(list)
    } else {
        None
    };

    let metadata = options.include_metadata.then(|| {
        let mut included_statuses = Vec::with_capacity(5);
        if options.include_added {
            included_statuses.push("added");
        }
        if options.include_modified {
            included_statuses.push("modified");
        }
        if options.include_removed {
            included_statuses.push("removed");
        }
        if options.include_errors {
            included_statuses.push("error");
        }
        if options.include_unchanged {
            included_statuses.push("unchanged");
        }

        JsonMetadataPayload {
            comparison_mode: if options.is_live_comparison {
                "live_folder"
            } else {
                "snapshot_diff"
            },
            is_identical: diff.is_identical(),
            diff_truncated: diff.is_truncated(),
            left: build_side_info(options.left_label.as_deref(), diff.left_info()),
            right: build_side_info(options.right_label.as_deref(), diff.right_info()),
            filters: JsonFilterMetadataPayload {
                included_statuses,
                query: options
                    .query
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                extension: options
                    .extension
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                max_entries: options.max_entries,
                truncated_entries: stats.truncated_entries,
            },
        }
    });

    let summary = options
        .include_summary
        .then(|| build_summary_payload(&diff.statistics()));

    let document = JsonExportDocument {
        schema_version: JSON_EXPORT_SCHEMA_VERSION,
        generator: "BulkHash",
        generated_at_utc: format_iso_utc(generated_at),
        metadata,
        summary,
        warnings,
        entries,
    };

    let mut out = CountingWriter::new(writer);
    if options.pretty {
        serde_json::to_writer_pretty(&mut out, &document).map_err(BulkHashError::JsonError)?;
    } else {
        serde_json::to_writer(&mut out, &document).map_err(BulkHashError::JsonError)?;
    }
    out.write_all(b"\n").map_err(io_err)?;
    out.flush().map_err(io_err)?;

    stats.bytes_written = out.bytes_written;
    Ok(stats)
}

fn build_side_info<'a>(label: Option<&'a str>, info: &'a TreeSideInfo) -> JsonSideInfoPayload<'a> {
    JsonSideInfoPayload {
        label: label.map(str::trim).filter(|s| !s.is_empty()),
        root_name: &info.root_name,
        algorithm: info.algorithm.map(|a| a.to_string()),
        os: info.os.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        date_utc: info.date_utc.map(format_iso_utc),
    }
}

fn build_summary_payload(diff_stats: &DiffStatistics) -> JsonSummaryPayload {
    let files = diff_stats.files;
    let dirs = diff_stats.directories;
    let storage = diff_stats.storage;
    let total_files = files.added + files.modified + files.removed + files.unchanged + files.error;

    JsonSummaryPayload {
        files: JsonFileCountsPayload {
            added: files.added,
            modified: files.modified,
            removed: files.removed,
            unchanged: files.unchanged,
            error: files.error,
            total_files,
            total_changes: diff_stats.total_file_changes,
        },
        directories: JsonDirectoryCountsPayload {
            added: dirs.added,
            modified: dirs.modified,
            removed: dirs.removed,
            unchanged: dirs.unchanged,
            error: dirs.error,
            total_affected: diff_stats.total_affected_directories,
        },
        storage: JsonStoragePayload {
            left_total_bytes: storage.left_total_bytes,
            right_total_bytes: storage.right_total_bytes,
            net_delta_bytes: storage.net_delta_bytes,
            added_bytes: storage.added_bytes,
            removed_bytes: storage.removed_bytes,
            modified_net_delta_bytes: storage.modified_net_delta_bytes,
            has_unknown_sizes: storage.has_unknown_sizes(),
        },
    }
}

fn build_warning_payload(warning: &ComparisonWarning) -> JsonWarningPayload<'_> {
    let severity = match warning.severity {
        WarningSeverity::Critical => "critical",
        WarningSeverity::Warning => "warning",
        WarningSeverity::Info => "info",
    };
    JsonWarningPayload {
        severity,
        message: &warning.message,
    }
}

fn build_entry_payload<'a>(
    diff: &TreeDiff,
    entry: &'a DiffFileEntry,
    options: &JsonExportOptions,
) -> JsonEntryPayload<'a> {
    let rel_path = entry.relative_path();
    let parent_dir = rel_path.rsplit_once('/').map_or("", |(parent, _)| parent);
    let file_name = entry.name();
    let extension = Path::new(file_name)
        .extension()
        .and_then(|ext| ext.to_str())
        .filter(|ext| !ext.is_empty());

    let left_size = entry.left().and_then(FileEntry::size);
    let right_size = entry.right().and_then(FileEntry::size);
    let size_delta_bytes = if options.include_sizes {
        compute_size_delta(entry.status(), left_size, right_size)
    } else {
        None
    };

    let left = entry
        .left()
        .map(|side| build_entry_side(side, entry.left_hash(), entry.left_error(), options));
    let right = entry
        .right()
        .map(|side| build_entry_side(side, entry.right_hash(), entry.right_error(), options));

    JsonEntryPayload {
        status: status_code(entry.status()),
        change_detail: change_detail_code(diff, entry),
        presence: presence_code(entry.presence()),
        relative_path: rel_path,
        parent_dir,
        file_name,
        extension,
        left_name: entry.left_name.as_deref(),
        name_case_differs: entry.name_case_differs,
        type_conflict: entry.type_conflict,
        size_delta_bytes,
        left,
        right,
    }
}

fn build_entry_side<'a>(
    side: &'a FileEntry,
    hash: Option<&'a str>,
    error: Option<&'a str>,
    options: &JsonExportOptions,
) -> JsonEntrySidePayload<'a> {
    JsonEntrySidePayload {
        size_bytes: options.include_sizes.then(|| side.size()).flatten(),
        hash: options.include_hashes.then_some(hash).flatten(),
        modified_utc: options
            .include_timestamps
            .then(|| side.modified_utc().map(format_iso_utc))
            .flatten(),
        error,
    }
}

fn io_err(source: io::Error) -> BulkHashError {
    BulkHashError::Io { path: None, source }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::diff::TreeComparer;
    use crate::core::io::directory_node::DirectoryNode;
    use chrono::TimeZone;
    use serde_json::Value;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).single().expect("valid ts")
    }

    fn build_sample_diff() -> TreeDiff {
        let mut left = DirectoryNode::new("app-v1".to_owned());
        left.files.insert(
            "unchanged.txt".to_owned(),
            FileEntry::from_hash(
                "aaaa1111aaaa1111".to_owned(),
                Some(100),
                Some(ts(1_700_000_000)),
            ),
        );
        left.files.insert(
            "core.dll".to_owned(),
            FileEntry::from_hash(
                "bbbb2222bbbb2222".to_owned(),
                Some(500),
                Some(ts(1_700_000_100)),
            ),
        );
        left.files.insert(
            "legacy.ini".to_owned(),
            FileEntry::from_hash(
                "cccc3333cccc3333".to_owned(),
                Some(250),
                Some(ts(1_700_000_200)),
            ),
        );

        let mut right = DirectoryNode::new("app-v2".to_owned());
        right.files.insert(
            "unchanged.txt".to_owned(),
            FileEntry::from_hash(
                "aaaa1111aaaa1111".to_owned(),
                Some(100),
                Some(ts(1_700_000_000)),
            ),
        );
        right.files.insert(
            "core.dll".to_owned(),
            FileEntry::from_hash(
                "dddd4444dddd4444".to_owned(),
                Some(620),
                Some(ts(1_700_010_000)),
            ),
        );
        right.files.insert(
            "added.json".to_owned(),
            FileEntry::from_hash(
                "eeee5555eeee5555".to_owned(),
                Some(80),
                Some(ts(1_700_020_000)),
            ),
        );

        TreeComparer::new().compare_trees(&left, &right)
    }

    #[test]
    fn renders_pretty_json_with_schema_metadata_summary_and_entries() {
        let diff = build_sample_diff();
        let options = JsonExportOptions {
            left_label: Some("v1.hashed".to_owned()),
            right_label: Some("v2.hashed".to_owned()),
            generated_at_utc: Some(ts(1_700_030_000)),
            ..JsonExportOptions::default()
        };

        let (json_text, stats) = render_diff_json(&diff, &options).expect("render json");
        assert!(json_text.contains('\n'), "pretty JSON must span multiple lines");
        assert_eq!(stats.total_entries_written, 3);
        assert_eq!(stats.added_written, 1);
        assert_eq!(stats.modified_written, 1);
        assert_eq!(stats.removed_written, 1);
        assert_eq!(stats.unchanged_written, 0);

        let parsed: Value = serde_json::from_str(&json_text).expect("valid JSON");
        assert_eq!(parsed["schema_version"], JSON_EXPORT_SCHEMA_VERSION);
        assert_eq!(parsed["generator"], "BulkHash");
        assert_eq!(parsed["metadata"]["comparison_mode"], "snapshot_diff");
        assert_eq!(parsed["metadata"]["left"]["label"], "v1.hashed");
        assert_eq!(parsed["metadata"]["right"]["label"], "v2.hashed");
        assert_eq!(parsed["summary"]["files"]["total_changes"], 3);
        assert_eq!(parsed["summary"]["storage"]["net_delta_bytes"], -50);

        let entries = parsed["entries"].as_array().expect("entries array");
        assert_eq!(entries.len(), 3);
        let core = entries
            .iter()
            .find(|e| e["relative_path"] == "core.dll")
            .expect("core.dll entry");
        assert_eq!(core["status"], "modified");
        assert_eq!(core["change_detail"], "content_changed");
        assert_eq!(core["size_delta_bytes"], 120);
        assert_eq!(core["left"]["hash"], "bbbb2222bbbb2222");
        assert_eq!(core["right"]["hash"], "dddd4444dddd4444");
    }

    #[test]
    fn supports_compact_json_stripped_sections_and_entry_cap() {
        let diff = build_sample_diff();
        let options = JsonExportOptions {
            pretty: false,
            include_metadata: false,
            include_summary: false,
            include_warnings: false,
            include_hashes: false,
            include_timestamps: false,
            include_unchanged: true,
            max_entries: Some(2),
            ..JsonExportOptions::default()
        };

        let (json_text, stats) = render_diff_json(&diff, &options).expect("render compact json");
        assert_eq!(json_text.lines().count(), 1, "compact JSON must be single-line");
        assert_eq!(stats.total_entries_written, 2);
        assert_eq!(stats.truncated_entries, 2);

        let parsed: Value = serde_json::from_str(&json_text).expect("valid compact JSON");
        assert!(parsed.get("metadata").is_none());
        assert!(parsed.get("summary").is_none());
        assert!(parsed.get("warnings").is_none());
        let first = &parsed["entries"][0];
        assert!(first["left"].get("hash").is_none());
        assert!(first["right"].get("hash").is_none());
    }

    #[test]
    fn exports_json_atomically_and_rejects_invalid_paths() {
        assert!(validate_json_destination_path("").is_err());
        assert!(validate_json_destination_path("../bad.json").is_err());
        assert!(validate_json_destination_path("/tmp/data.csv").is_err());

        let diff = build_sample_diff();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "bulkhash_json_export_test_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        let dest = dir.join("diff.json");

        let stats = export_diff_json_to_file(&diff, &JsonExportOptions::default(), &dest)
            .expect("export json");
        assert!(dest.is_file());
        let content = fs::read_to_string(&dest).expect("read json");
        assert_eq!(content.len() as u64, stats.bytes_written);
        let parsed: Value = serde_json::from_str(&content).expect("valid saved JSON");
        assert_eq!(parsed["entries"].as_array().map(Vec::len), Some(3));

        let _ = fs::remove_dir_all(&dir);
    }
}
