use crate::core::diff::{DiffFileEntry, EntryPresence, FileStatus, FileStatusDetail, TreeDiff};
use crate::core::io::bulk_hash_error::BulkHashError;
use crate::core::io::directory_node::FileEntry;
use chrono::{DateTime, SecondsFormat, Utc};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Canonical lowercase file extension for exported `CSV` tables.
pub const CSV_FILE_EXTENSION: &str = "csv";

const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

static CSV_EXPORT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Field delimiter used when serializing `CSV` rows.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum CsvDelimiter {
    /// Standard `RFC 4180` comma (`,`).
    #[default]
    Comma,
    /// Semicolon (`;`), preferred by European/German `Excel` locales.
    Semicolon,
    /// Tab character (`\t`) for tab-delimited tables.
    Tab,
}

impl CsvDelimiter {
    /// Returns the single ASCII byte separator for this delimiter.
    #[must_use]
    pub const fn as_byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Semicolon => b';',
            Self::Tab => b'\t',
        }
    }

    /// Returns the character representation of this delimiter.
    #[must_use]
    pub const fn as_char(self) -> char {
        match self {
            Self::Comma => ',',
            Self::Semicolon => ';',
            Self::Tab => '\t',
        }
    }
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn default_true() -> bool {
    true
}

/// Configuration controlling columns, formatting, Excel compatibility, and filters when exporting
/// a [`TreeDiff`] as a `CSV` table.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CsvExportOptions {
    /// Column separator (`comma`, `semicolon`, or `tab`).
    #[serde(default)]
    pub delimiter: CsvDelimiter,
    /// Prepend a `UTF-8` byte-order mark (`BOM`) so `Excel` detects Unicode filenames cleanly.
    #[serde(default = "default_true")]
    pub include_bom: bool,
    /// Emit the column header row as the first line.
    #[serde(default = "default_true")]
    pub include_header: bool,
    /// Prefix text cells beginning with spreadsheet formula characters (`=`, `+`, `-`, `@`,
    /// `\t`, `\r`) with an apostrophe (`'`) to neutralize `CSV` formula injection in `Excel`.
    #[serde(default = "default_true")]
    pub sanitize_formulas: bool,
    /// Include [`FileStatus::Added`] rows.
    #[serde(default = "default_true")]
    pub include_added: bool,
    /// Include [`FileStatus::Modified`] rows.
    #[serde(default = "default_true")]
    pub include_modified: bool,
    /// Include [`FileStatus::Removed`] rows.
    #[serde(default = "default_true")]
    pub include_removed: bool,
    /// Include [`FileStatus::Error`] rows.
    #[serde(default = "default_true")]
    pub include_errors: bool,
    /// Include [`FileStatus::Unchanged`] rows (default: `false`).
    #[serde(default)]
    pub include_unchanged: bool,
    /// Include `left_hash` and `right_hash` columns.
    #[serde(default = "default_true")]
    pub include_hashes: bool,
    /// Include `left_size_bytes`, `right_size_bytes`, and `size_delta_bytes` columns.
    #[serde(default = "default_true")]
    pub include_sizes: bool,
    /// Include `left_modified_utc` and `right_modified_utc` columns.
    #[serde(default = "default_true")]
    pub include_timestamps: bool,
    /// Optional case-insensitive substring filter matched against relative paths and left names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Optional case-insensitive file extension filter (with or without leading `.`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    /// Optional total row cap (used for lightweight UI previews).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_entries: Option<usize>,
}

impl Default for CsvExportOptions {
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

/// Summary statistics returned after rendering or writing a `CSV` diff export.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CsvExportStats {
    /// Total data rows written (excluding the optional header row).
    pub total_entries_written: usize,
    /// Number of [`FileStatus::Added`] rows written.
    pub added_written: usize,
    /// Number of [`FileStatus::Modified`] rows written.
    pub modified_written: usize,
    /// Number of [`FileStatus::Removed`] rows written.
    pub removed_written: usize,
    /// Number of [`FileStatus::Error`] rows written.
    pub error_written: usize,
    /// Number of [`FileStatus::Unchanged`] rows written.
    pub unchanged_written: usize,
    /// Number of matching rows omitted due to `max_entries`.
    pub truncated_entries: usize,
    /// Total `UTF-8` bytes written (including optional `BOM` and header).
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

/// Validates a caller-supplied destination path for saving a `CSV` export.
///
/// Rejects empty/whitespace paths, NUL bytes, parent-directory (`..`) traversal segments, and any
/// extension other than `.csv` (case-insensitive).
pub fn validate_csv_destination_path(raw: &str) -> Result<PathBuf, BulkHashError> {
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
    let has_csv_ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(CSV_FILE_EXTENSION));
    if !has_csv_ext {
        return Err(BulkHashError::InvalidFileExtension {
            path: raw.to_owned(),
            expected: vec![String::from(CSV_FILE_EXTENSION)],
        });
    }

    Ok(path)
}

/// Renders a `CSV` diff table into an in-memory `UTF-8` [`String`] (stripped of any leading `BOM`
/// only if `options.include_bom` is `false`; otherwise preserves the exact written bytes).
pub fn render_diff_csv(
    diff: &TreeDiff,
    options: &CsvExportOptions,
) -> Result<(String, CsvExportStats), BulkHashError> {
    let mut buffer = Vec::with_capacity(4096);
    let stats = write_diff_csv(diff, options, &mut buffer)?;
    let csv = String::from_utf8(buffer).map_err(|err| BulkHashError::Io {
        path: None,
        source: io::Error::new(io::ErrorKind::InvalidData, err),
    })?;
    Ok((csv, stats))
}

/// Atomically writes a `CSV` diff export to `destination_path`.
///
/// Streams rows into a temporary file in the destination's parent directory, flushes and syncs
/// it, then atomically renames it into place.
pub fn export_diff_csv_to_file(
    diff: &TreeDiff,
    options: &CsvExportOptions,
    destination_path: impl AsRef<Path>,
) -> Result<CsvExportStats, BulkHashError> {
    let dest = destination_path.as_ref();
    let dest_display = dest.to_string_lossy().into_owned();
    let _ = validate_csv_destination_path(&dest_display)?;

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

    let seq = CSV_EXPORT_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_stem = dest
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("diff.csv");
    let temp_path = parent_dir.join(format!(
        ".{file_stem}.bulkhash-tmp-{}-{seq}",
        std::process::id()
    ));
    let temp_display = temp_path.to_string_lossy().into_owned();

    let write_result = (|| -> Result<CsvExportStats, BulkHashError> {
        let file = File::create(&temp_path)
            .map_err(|err| BulkHashError::from_io(err, temp_display.clone()))?;
        let mut buffered = BufWriter::with_capacity(64 * 1024, file);
        let stats = write_diff_csv(diff, options, &mut buffered).map_err(|err| match err {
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

/// Streams an `RFC 4180`-compliant `CSV` table of matching file entries from `diff` into `writer`.
pub fn write_diff_csv<W: Write>(
    diff: &TreeDiff,
    options: &CsvExportOptions,
    writer: W,
) -> Result<CsvExportStats, BulkHashError> {
    let query_lower = normalize_query(options.query.as_deref());
    let ext_lower = normalize_extension(options.extension.as_deref());
    let delimiter = options.delimiter;

    let mut out = CountingWriter::new(writer);
    let mut stats = CsvExportStats::default();

    if options.include_bom {
        out.write_all(UTF8_BOM).map_err(io_err)?;
    }

    if options.include_header {
        write_header_row(&mut out, options, delimiter)?;
    }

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

        write_entry_row(&mut out, diff, entry, options, delimiter)?;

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

    out.flush().map_err(io_err)?;
    stats.bytes_written = out.bytes_written;
    Ok(stats)
}

fn write_header_row<W: Write>(
    out: &mut W,
    options: &CsvExportOptions,
    delimiter: CsvDelimiter,
) -> Result<(), BulkHashError> {
    let mut cols: Vec<&str> = Vec::with_capacity(18);
    cols.extend_from_slice(&[
        "status",
        "change_detail",
        "presence",
        "relative_path",
        "parent_dir",
        "file_name",
        "extension",
    ]);
    if options.include_sizes {
        cols.extend_from_slice(&["left_size_bytes", "right_size_bytes", "size_delta_bytes"]);
    }
    if options.include_hashes {
        cols.extend_from_slice(&["left_hash", "right_hash"]);
    }
    if options.include_timestamps {
        cols.extend_from_slice(&["left_modified_utc", "right_modified_utc"]);
    }
    cols.extend_from_slice(&[
        "left_error",
        "right_error",
        "name_case_differs",
        "type_conflict",
    ]);

    for (idx, col) in cols.iter().enumerate() {
        if idx > 0 {
            out.write_all(&[delimiter.as_byte()]).map_err(io_err)?;
        }
        write_csv_field(out, col, delimiter, false)?;
    }
    out.write_all(b"\r\n").map_err(io_err)?;
    Ok(())
}

fn write_entry_row<W: Write>(
    out: &mut W,
    diff: &TreeDiff,
    entry: &DiffFileEntry,
    options: &CsvExportOptions,
    delimiter: CsvDelimiter,
) -> Result<(), BulkHashError> {
    let status = status_code(entry.status());
    let change_detail = change_detail_code(diff, entry);
    let presence = presence_code(entry.presence());
    let rel_path = entry.relative_path();
    let parent_dir = rel_path
        .rsplit_once('/')
        .map_or("", |(parent, _)| parent);
    let file_name = entry.name();
    let extension = Path::new(file_name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("");

    let sanitize = options.sanitize_formulas;
    let sep = [delimiter.as_byte()];

    write_csv_field(out, status, delimiter, false)?;
    out.write_all(&sep).map_err(io_err)?;
    write_csv_field(out, change_detail, delimiter, false)?;
    out.write_all(&sep).map_err(io_err)?;
    write_csv_field(out, presence, delimiter, false)?;
    out.write_all(&sep).map_err(io_err)?;
    write_csv_field(out, rel_path, delimiter, sanitize)?;
    out.write_all(&sep).map_err(io_err)?;
    write_csv_field(out, parent_dir, delimiter, sanitize)?;
    out.write_all(&sep).map_err(io_err)?;
    write_csv_field(out, file_name, delimiter, sanitize)?;
    out.write_all(&sep).map_err(io_err)?;
    write_csv_field(out, extension, delimiter, sanitize)?;

    if options.include_sizes {
        let left_size = entry.left().and_then(FileEntry::size);
        let right_size = entry.right().and_then(FileEntry::size);
        let size_delta = compute_size_delta(entry.status(), left_size, right_size);

        out.write_all(&sep).map_err(io_err)?;
        if let Some(v) = left_size {
            write!(out, "{v}").map_err(io_err)?;
        }
        out.write_all(&sep).map_err(io_err)?;
        if let Some(v) = right_size {
            write!(out, "{v}").map_err(io_err)?;
        }
        out.write_all(&sep).map_err(io_err)?;
        if let Some(delta) = size_delta {
            write!(out, "{delta}").map_err(io_err)?;
        }
    }

    if options.include_hashes {
        out.write_all(&sep).map_err(io_err)?;
        if let Some(h) = entry.left_hash() {
            write_csv_field(out, h, delimiter, false)?;
        }
        out.write_all(&sep).map_err(io_err)?;
        if let Some(h) = entry.right_hash() {
            write_csv_field(out, h, delimiter, false)?;
        }
    }

    if options.include_timestamps {
        out.write_all(&sep).map_err(io_err)?;
        if let Some(ts) = entry.left().and_then(FileEntry::modified_utc) {
            write_csv_field(out, &format_iso_utc(ts), delimiter, false)?;
        }
        out.write_all(&sep).map_err(io_err)?;
        if let Some(ts) = entry.right().and_then(FileEntry::modified_utc) {
            write_csv_field(out, &format_iso_utc(ts), delimiter, false)?;
        }
    }

    out.write_all(&sep).map_err(io_err)?;
    if let Some(err_msg) = entry.left_error() {
        write_csv_field(out, err_msg, delimiter, sanitize)?;
    }
    out.write_all(&sep).map_err(io_err)?;
    if let Some(err_msg) = entry.right_error() {
        write_csv_field(out, err_msg, delimiter, sanitize)?;
    }
    out.write_all(&sep).map_err(io_err)?;
    out.write_all(if entry.name_case_differs { b"true" } else { b"false" })
        .map_err(io_err)?;
    out.write_all(&sep).map_err(io_err)?;
    out.write_all(if entry.type_conflict { b"true" } else { b"false" })
        .map_err(io_err)?;

    out.write_all(b"\r\n").map_err(io_err)?;
    Ok(())
}

fn write_csv_field<W: Write>(
    out: &mut W,
    raw: &str,
    delimiter: CsvDelimiter,
    sanitize_formula: bool,
) -> Result<(), BulkHashError> {
    let needs_formula_prefix = sanitize_formula && starts_with_formula_trigger(raw);
    let sep_char = delimiter.as_char();
    let needs_quoting = needs_formula_prefix
        || raw.contains(sep_char)
        || raw.contains('"')
        || raw.contains('\n')
        || raw.contains('\r');

    if !needs_quoting {
        out.write_all(raw.as_bytes()).map_err(io_err)?;
        return Ok(());
    }

    out.write_all(b"\"").map_err(io_err)?;
    if needs_formula_prefix {
        out.write_all(b"'").map_err(io_err)?;
    }
    for byte in raw.bytes() {
        if byte == b'"' {
            out.write_all(b"\"\"").map_err(io_err)?;
        } else {
            out.write_all(&[byte]).map_err(io_err)?;
        }
    }
    out.write_all(b"\"").map_err(io_err)?;
    Ok(())
}

fn starts_with_formula_trigger(value: &str) -> bool {
    let Some(first) = value.bytes().next() else {
        return false;
    };
    matches!(first, b'=' | b'+' | b'-' | b'@' | b'\t' | b'\r')
}

pub(crate) fn compute_size_delta(
    status: FileStatus,
    left_size: Option<u64>,
    right_size: Option<u64>,
) -> Option<i128> {
    match status {
        FileStatus::Added => right_size.map(i128::from),
        FileStatus::Removed => left_size.map(|v| -i128::from(v)),
        FileStatus::Modified | FileStatus::Unchanged | FileStatus::Error => {
            match (left_size, right_size) {
                (Some(l), Some(r)) => Some(i128::from(r) - i128::from(l)),
                _ => None,
            }
        }
    }
}

pub(crate) const fn status_code(status: FileStatus) -> &'static str {
    match status {
        FileStatus::Added => "added",
        FileStatus::Modified => "modified",
        FileStatus::Removed => "removed",
        FileStatus::Error => "error",
        FileStatus::Unchanged => "unchanged",
    }
}

pub(crate) const fn presence_code(presence: EntryPresence) -> &'static str {
    match presence {
        EntryPresence::OnlyLeft => "only_left",
        EntryPresence::OnlyRight => "only_right",
        EntryPresence::Both => "both",
    }
}

pub(crate) fn change_detail_code(diff: &TreeDiff, entry: &DiffFileEntry) -> &'static str {
    match diff.file_status_detail(entry) {
        FileStatusDetail::Unchanged {
            name_case_differs,
            metadata_differs,
        } => {
            if name_case_differs {
                "unchanged_case_diff"
            } else if metadata_differs {
                "unchanged_metadata_diff"
            } else {
                "identical"
            }
        }
        FileStatusDetail::Modified {
            content_changed, ..
        } => {
            if content_changed {
                "content_changed"
            } else {
                "metadata_only"
            }
        }
        FileStatusDetail::Added { type_conflict, .. } => {
            if type_conflict {
                "added_type_conflict"
            } else {
                "added"
            }
        }
        FileStatusDetail::Removed { type_conflict, .. } => {
            if type_conflict {
                "removed_type_conflict"
            } else {
                "removed"
            }
        }
        FileStatusDetail::Error { .. } => "scan_error",
    }
}

pub(crate) fn format_iso_utc(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub(crate) fn normalize_query(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

pub(crate) fn normalize_extension(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim().trim_start_matches('.');
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

pub(crate) fn entry_matches_filters(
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
                ext.chars()
                    .flat_map(char::to_lowercase)
                    .eq(ext_lower.chars())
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
        let Some((&first, rest)) = n.split_first() else {
            return true;
        };
        return h.windows(n.len()).any(|window| {
            window[0].to_ascii_lowercase() == first && window[1..].eq_ignore_ascii_case(rest)
        });
    }
    haystack.to_lowercase().contains(needle_lower)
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
        let mut sub = DirectoryNode::new("sub".to_owned());
        sub.files.insert(
            "=cmd, \"quoted\".csv".to_owned(),
            FileEntry::from_hash(
                "eeee5555eeee5555".to_owned(),
                Some(42),
                Some(ts(1_700_020_000)),
            ),
        );
        sub.files.insert(
            "locked.bin".to_owned(),
            FileEntry::from_error("permission denied, \"root\" only".to_owned(), None, None),
        );
        right.sub_directories.insert("sub".to_owned(), sub);

        TreeComparer::new().compare_trees(&left, &right)
    }

    #[test]
    fn renders_rfc4180_csv_with_bom_formula_protection_and_quoting() {
        let diff = build_sample_diff();
        let options = CsvExportOptions::default();

        let (csv, stats) = render_diff_csv(&diff, &options).expect("render csv");
        assert!(csv.starts_with('\u{FEFF}'), "UTF-8 BOM expected by default");
        let without_bom = csv.trim_start_matches('\u{FEFF}');
        let lines: Vec<&str> = without_bom.lines().collect();

        assert_eq!(stats.total_entries_written, 4);
        assert_eq!(stats.added_written, 1);
        assert_eq!(stats.modified_written, 1);
        assert_eq!(stats.removed_written, 1);
        assert_eq!(stats.error_written, 1);
        assert_eq!(stats.unchanged_written, 0);
        assert_eq!(lines.len(), 5, "header + 4 rows");
        assert_eq!(
            lines[0],
            "status,change_detail,presence,relative_path,parent_dir,file_name,extension,left_size_bytes,right_size_bytes,size_delta_bytes,left_hash,right_hash,left_modified_utc,right_modified_utc,left_error,right_error,name_case_differs,type_conflict"
        );

        // Formula injection neutralization on filename starting with '=' + RFC 4180 quote doubling
        assert!(
            csv.contains("\"'=cmd, \"\"quoted\"\".csv\""),
            "expected formula-sanitized & quoted filename in:\n{csv}"
        );
        // Numeric deltas remain unprefixed numeric values (negative delta for removed file)
        assert!(csv.contains(",250,,-250,"), "expected -250 delta for removed file");
        // Positive delta for modified file (620 - 500 = 120)
        assert!(csv.contains(",500,620,120,"), "expected +120 delta for modified file");
        // Error message with quotes and comma is RFC 4180 escaped
        assert!(csv.contains("\"permission denied, \"\"root\"\" only\""));
    }

    #[test]
    fn supports_semicolon_delimiter_no_bom_filters_and_row_cap() {
        let diff = build_sample_diff();
        let options = CsvExportOptions {
            delimiter: CsvDelimiter::Semicolon,
            include_bom: false,
            include_header: false,
            include_hashes: false,
            include_timestamps: false,
            include_unchanged: true,
            max_entries: Some(2),
            ..CsvExportOptions::default()
        };

        let (csv, stats) = render_diff_csv(&diff, &options).expect("render csv");
        assert!(!csv.starts_with('\u{FEFF}'));
        assert_eq!(stats.total_entries_written, 2);
        assert_eq!(stats.truncated_entries, 3);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains(';'));
        assert!(!csv.contains("bbbb2222"));

        // Extension filter
        let filtered_opts = CsvExportOptions {
            include_bom: false,
            extension: Some(".dll".to_owned()),
            ..CsvExportOptions::default()
        };
        let (filtered_csv, filtered_stats) =
            render_diff_csv(&diff, &filtered_opts).expect("filtered csv");
        assert_eq!(filtered_stats.total_entries_written, 1);
        assert!(filtered_csv.contains("core.dll"));
        assert!(!filtered_csv.contains("legacy.ini"));
    }

    #[test]
    fn exports_csv_atomically_and_rejects_invalid_paths() {
        assert!(validate_csv_destination_path("").is_err());
        assert!(validate_csv_destination_path("../escape.csv").is_err());
        assert!(validate_csv_destination_path("/tmp/report.json").is_err());

        let diff = build_sample_diff();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "bulkhash_csv_export_test_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        let dest = dir.join("changes.csv");

        let stats = export_diff_csv_to_file(&diff, &CsvExportOptions::default(), &dest)
            .expect("export csv");
        assert!(dest.is_file());
        let written = fs::read(&dest).expect("read csv");
        assert_eq!(written.len() as u64, stats.bytes_written);
        assert!(written.starts_with(UTF8_BOM));

        let _ = fs::remove_dir_all(&dir);
    }
}
