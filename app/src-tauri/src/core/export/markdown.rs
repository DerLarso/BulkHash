use crate::core::diff::{
    ComparisonWarning, DiffFileEntry, DiffStatistics, EntryPresence, FileStatus, FileStatusDetail,
    TreeDiff, TreeSideInfo, WarningSeverity, format_bytes, format_signed_bytes,
};
use crate::core::io::bulk_hash_error::BulkHashError;
use crate::core::io::directory_node::FileEntry;
use chrono::{DateTime, Utc};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Canonical lowercase file extension for exported Markdown changelogs.
pub const MARKDOWN_FILE_EXTENSION: &str = "md";

/// Default number of leading hash characters rendered when `full_hashes` is disabled.
pub const DEFAULT_SHORT_HASH_LEN: usize = 12;

static EXPORT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Display language used for headings, labels, and tables inside an exported Markdown changelog.
#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MarkdownExportLocale {
    #[default]
    En,
    De,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn default_true() -> bool {
    true
}

/// Configuration controlling what sections, columns, and filters are applied when generating a
/// Markdown changelog from a [`TreeDiff`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MarkdownChangelogOptions {
    /// Optional custom top-level document heading (`# <title>`).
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
    /// Language used for rendered headings, table columns, and status descriptions.
    #[serde(default)]
    pub locale: MarkdownExportLocale,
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
    /// Include hash columns in file tables.
    #[serde(default = "default_true")]
    pub include_hashes: bool,
    /// Render complete hashes instead of compact 12-character prefixes.
    #[serde(default)]
    pub full_hashes: bool,
    /// Include file size and size-delta columns.
    #[serde(default = "default_true")]
    pub include_sizes: bool,
    /// Include UTC modification timestamp columns.
    #[serde(default)]
    pub include_timestamps: bool,
    /// Include the comparison warnings section when warnings exist.
    #[serde(default = "default_true")]
    pub include_warnings: bool,
    /// Include the storage impact summary table.
    #[serde(default = "default_true")]
    pub include_storage_summary: bool,
    /// Sub-group entries inside each status section by parent directory path.
    #[serde(default)]
    pub group_by_folder: bool,
    /// Optional case-insensitive substring filter matched against relative paths and left names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Optional case-insensitive file extension filter (with or without leading `.`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    /// Optional cap on rendered rows per status section (useful for lightweight UI previews).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_entries_per_section: Option<usize>,
    /// Optional explicit generation timestamp in UTC (defaults to `Utc::now()`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_at_utc: Option<DateTime<Utc>>,
}

impl Default for MarkdownChangelogOptions {
    fn default() -> Self {
        Self {
            title: None,
            left_label: None,
            right_label: None,
            is_live_comparison: false,
            locale: MarkdownExportLocale::En,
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
            generated_at_utc: None,
        }
    }
}

/// Summary statistics returned after rendering or writing a Markdown changelog.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MarkdownExportStats {
    /// Total file rows rendered across all included status sections.
    pub total_entries_written: usize,
    /// Number of [`FileStatus::Added`] rows rendered.
    pub added_written: usize,
    /// Number of [`FileStatus::Modified`] rows rendered.
    pub modified_written: usize,
    /// Number of [`FileStatus::Removed`] rows rendered.
    pub removed_written: usize,
    /// Number of [`FileStatus::Error`] rows rendered.
    pub error_written: usize,
    /// Number of [`FileStatus::Unchanged`] rows rendered.
    pub unchanged_written: usize,
    /// Number of matching file entries omitted due to `max_entries_per_section`.
    pub truncated_entries: usize,
    /// Number of comparison warnings rendered.
    pub warnings_written: usize,
    /// Total UTF-8 bytes written for the Markdown document.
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

#[derive(Clone, Copy)]
struct Labels {
    default_title_prefix: &'static str,
    generated_at: &'static str,
    comparison_mode: &'static str,
    mode_snapshot: &'static str,
    mode_live: &'static str,
    before_side: &'static str,
    after_side: &'static str,
    active_filter: &'static str,
    filter_query: &'static str,
    filter_ext: &'static str,
    truncated_notice: &'static str,
    summary_heading: &'static str,
    col_category: &'static str,
    col_count: &'static str,
    status_added: &'static str,
    status_modified: &'static str,
    status_removed: &'static str,
    status_error: &'static str,
    status_unchanged: &'static str,
    total_changes: &'static str,
    total_files: &'static str,
    affected_dirs: &'static str,
    storage_heading: &'static str,
    col_metric: &'static str,
    col_value: &'static str,
    storage_before: &'static str,
    storage_after: &'static str,
    storage_net_delta: &'static str,
    storage_added: &'static str,
    storage_removed: &'static str,
    storage_modified_delta: &'static str,
    storage_unknown_note: &'static str,
    warnings_heading: &'static str,
    severity_critical: &'static str,
    severity_warning: &'static str,
    severity_info: &'static str,
    identical_notice: &'static str,
    no_matching_entries: &'static str,
    section_added: &'static str,
    section_modified: &'static str,
    section_removed: &'static str,
    section_errors: &'static str,
    section_unchanged: &'static str,
    root_folder_label: &'static str,
    col_file: &'static str,
    col_change: &'static str,
    col_size: &'static str,
    col_modified_utc: &'static str,
    col_hash: &'static str,
    col_side: &'static str,
    col_error: &'static str,
    change_content: &'static str,
    change_metadata_only: &'static str,
    change_case_diff: &'static str,
    change_type_conflict: &'static str,
    side_before: &'static str,
    side_after: &'static str,
    side_both: &'static str,
    unknown_error: &'static str,
    more_entries_prefix: &'static str,
    more_entries_suffix: &'static str,
    footer_prefix: &'static str,
    snapshot_meta_os: &'static str,
    snapshot_meta_algo: &'static str,
    snapshot_meta_date: &'static str,
}

const LABELS_EN: Labels = Labels {
    default_title_prefix: "Changelog",
    generated_at: "Generated",
    comparison_mode: "Comparison",
    mode_snapshot: "Snapshot vs. Snapshot",
    mode_live: "Snapshot vs. Live Folder",
    before_side: "Before",
    after_side: "After",
    active_filter: "Active Filter",
    filter_query: "search",
    filter_ext: "extension",
    truncated_notice: "Comparison depth was truncated (`max_depth` limit reached); results may be incomplete.",
    summary_heading: "Summary",
    col_category: "Category",
    col_count: "Count",
    status_added: "Added",
    status_modified: "Modified",
    status_removed: "Removed",
    status_error: "Errors",
    status_unchanged: "Unchanged",
    total_changes: "Total Changes",
    total_files: "Total Files",
    affected_dirs: "Affected Directories",
    storage_heading: "Storage Impact",
    col_metric: "Metric",
    col_value: "Size",
    storage_before: "Before (Total)",
    storage_after: "After (Total)",
    storage_net_delta: "Net Delta",
    storage_added: "Added Files",
    storage_removed: "Removed Files",
    storage_modified_delta: "Modified Files (Net)",
    storage_unknown_note: "Some files were missing size metadata; totals reflect known sizes only.",
    warnings_heading: "Comparison Warnings",
    severity_critical: "CRITICAL",
    severity_warning: "WARNING",
    severity_info: "INFO",
    identical_notice: "No differences detected — both sides are identical.",
    no_matching_entries: "No file entries match the selected export filters.",
    section_added: "Added",
    section_modified: "Modified",
    section_removed: "Removed",
    section_errors: "Errors",
    section_unchanged: "Unchanged",
    root_folder_label: "(root)",
    col_file: "File",
    col_change: "Change",
    col_size: "Size",
    col_modified_utc: "Modified (UTC)",
    col_hash: "Hash",
    col_side: "Side",
    col_error: "Error",
    change_content: "Content changed",
    change_metadata_only: "Metadata only",
    change_case_diff: "Case differs",
    change_type_conflict: "Type conflict",
    side_before: "Before",
    side_after: "After",
    side_both: "Both",
    unknown_error: "Unknown hashing error",
    more_entries_prefix: "… and ",
    more_entries_suffix: " more file(s) omitted.",
    footer_prefix: "Generated by BulkHash",
    snapshot_meta_os: "OS",
    snapshot_meta_algo: "Algorithm",
    snapshot_meta_date: "Date",
};

const LABELS_DE: Labels = Labels {
    default_title_prefix: "Änderungsprotokoll",
    generated_at: "Erstellt am",
    comparison_mode: "Vergleichsmodus",
    mode_snapshot: "Snapshot vs. Snapshot",
    mode_live: "Snapshot vs. Live-Ordner",
    before_side: "Vorher",
    after_side: "Nachher",
    active_filter: "Aktiver Filter",
    filter_query: "Suche",
    filter_ext: "Endung",
    truncated_notice: "Die Vergleichstiefe wurde begrenzt (`max_depth` erreicht); Ergebnisse können unvollständig sein.",
    summary_heading: "Zusammenfassung",
    col_category: "Kategorie",
    col_count: "Anzahl",
    status_added: "Hinzugefügt",
    status_modified: "Geändert",
    status_removed: "Gelöscht",
    status_error: "Fehler",
    status_unchanged: "Unverändert",
    total_changes: "Änderungen gesamt",
    total_files: "Dateien gesamt",
    affected_dirs: "Betroffene Ordner",
    storage_heading: "Speicherplatz-Auswirkung",
    col_metric: "Kennzahl",
    col_value: "Größe",
    storage_before: "Vorher (Gesamt)",
    storage_after: "Nachher (Gesamt)",
    storage_net_delta: "Netto-Differenz",
    storage_added: "Neue Dateien",
    storage_removed: "Gelöschte Dateien",
    storage_modified_delta: "Geänderte Dateien (Netto)",
    storage_unknown_note: "Für einzelne Dateien fehlen Größenangaben; Summen enthalten nur bekannte Dateigrößen.",
    warnings_heading: "Vergleichshinweise",
    severity_critical: "KRITISCH",
    severity_warning: "WARNUNG",
    severity_info: "INFO",
    identical_notice: "Keine Unterschiede gefunden — beide Seiten sind identisch.",
    no_matching_entries: "Keine Dateien entsprechen den ausgewählten Exportfiltern.",
    section_added: "Hinzugefügt",
    section_modified: "Geändert",
    section_removed: "Gelöscht",
    section_errors: "Fehler",
    section_unchanged: "Unverändert",
    root_folder_label: "(Wurzelverzeichnis)",
    col_file: "Datei",
    col_change: "Änderung",
    col_size: "Größe",
    col_modified_utc: "Geändert (UTC)",
    col_hash: "Hash",
    col_side: "Seite",
    col_error: "Fehlerursache",
    change_content: "Inhalt geändert",
    change_metadata_only: "Nur Metadaten",
    change_case_diff: "Groß-/Kleinschreibung",
    change_type_conflict: "Typkonflikt",
    side_before: "Vorher",
    side_after: "Nachher",
    side_both: "Beide",
    unknown_error: "Unbekannter Hash-Fehler",
    more_entries_prefix: "… und ",
    more_entries_suffix: " weitere Datei(en) ausgelassen.",
    footer_prefix: "Erstellt mit BulkHash",
    snapshot_meta_os: "OS",
    snapshot_meta_algo: "Algorithmus",
    snapshot_meta_date: "Datum",
};

const fn labels_for(locale: MarkdownExportLocale) -> &'static Labels {
    match locale {
        MarkdownExportLocale::En => &LABELS_EN,
        MarkdownExportLocale::De => &LABELS_DE,
    }
}

/// Validates a destination path for exporting a `.md` Markdown changelog without performing I/O.
///
/// Rejects empty/whitespace paths, NUL bytes, `..` traversal segments, and non-`.md` extensions.
pub fn validate_markdown_destination_path(raw: &str) -> Result<PathBuf, BulkHashError> {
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
    let has_md_ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(MARKDOWN_FILE_EXTENSION));
    if !has_md_ext {
        return Err(BulkHashError::InvalidFileExtension {
            path: raw.to_owned(),
            expected: vec![String::from(MARKDOWN_FILE_EXTENSION)],
        });
    }

    Ok(path)
}

/// Renders a formatted GitHub-Flavored Markdown changelog for `diff` into a [`String`].
pub fn render_markdown_changelog(
    diff: &TreeDiff,
    options: &MarkdownChangelogOptions,
) -> Result<(String, MarkdownExportStats), BulkHashError> {
    let mut buffer = Vec::with_capacity(4096);
    let stats = write_markdown_changelog(diff, options, &mut buffer)?;
    let markdown = String::from_utf8(buffer).map_err(|err| {
        BulkHashError::Io {
            path: None,
            source: io::Error::new(io::ErrorKind::InvalidData, err),
        }
    })?;
    Ok((markdown, stats))
}

/// Atomically writes a formatted Markdown changelog for `diff` to `destination_path`.
///
/// Streams the rendered document into a temporary file in the destination's parent directory,
/// flushes it, and atomically replaces `destination_path` so interrupted writes never leave a
/// truncated file behind.
pub fn export_markdown_changelog_to_file(
    diff: &TreeDiff,
    options: &MarkdownChangelogOptions,
    destination_path: impl AsRef<Path>,
) -> Result<MarkdownExportStats, BulkHashError> {
    let dest = destination_path.as_ref();
    let dest_display = dest.to_string_lossy().into_owned();
    let _ = validate_markdown_destination_path(&dest_display)?;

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

    let seq = EXPORT_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let file_stem = dest
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("changelog.md");
    let temp_path = parent_dir.join(format!(
        ".{file_stem}.bulkhash-tmp-{}-{seq}",
        std::process::id()
    ));
    let temp_display = temp_path.to_string_lossy().into_owned();

    let write_result = (|| -> Result<MarkdownExportStats, BulkHashError> {
        let file =
            File::create(&temp_path).map_err(|err| BulkHashError::from_io(err, temp_display.clone()))?;
        let mut buffered = BufWriter::with_capacity(64 * 1024, file);
        let stats = write_markdown_changelog(diff, options, &mut buffered).map_err(|err| {
            match err {
                BulkHashError::Io { path: None, source } => BulkHashError::Io {
                    path: Some(temp_display.clone()),
                    source,
                },
                other => other,
            }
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

/// Streams a formatted GitHub-Flavored Markdown changelog for `diff` into `writer`.
pub fn write_markdown_changelog<W: Write>(
    diff: &TreeDiff,
    options: &MarkdownChangelogOptions,
    writer: W,
) -> Result<MarkdownExportStats, BulkHashError> {
    let labels = labels_for(options.locale);
    let generated_at = options.generated_at_utc.unwrap_or_else(Utc::now);
    let stats_summary = diff.statistics();

    let left_name = resolve_side_display_name(
        options.left_label.as_deref(),
        &diff.left_info().root_name,
    );
    let right_name = resolve_side_display_name(
        options.right_label.as_deref(),
        &diff.right_info().root_name,
    );

    let title = options
        .title
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map_or_else(
            || format!("{}: {} → {}", labels.default_title_prefix, left_name, right_name),
            str::to_owned,
        );

    let query_lower = normalize_query(options.query.as_deref());
    let ext_lower = normalize_extension(options.extension.as_deref());
    let has_content_filter = query_lower.is_some() || ext_lower.is_some();

    let mut added: Vec<&DiffFileEntry> = Vec::new();
    let mut modified: Vec<&DiffFileEntry> = Vec::new();
    let mut removed: Vec<&DiffFileEntry> = Vec::new();
    let mut errors: Vec<&DiffFileEntry> = Vec::new();
    let mut unchanged: Vec<&DiffFileEntry> = Vec::new();

    for entry in diff.iter_files() {
        let include_status = match entry.status() {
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
        match entry.status() {
            FileStatus::Added => added.push(entry),
            FileStatus::Modified => modified.push(entry),
            FileStatus::Removed => removed.push(entry),
            FileStatus::Error => errors.push(entry),
            FileStatus::Unchanged => unchanged.push(entry),
        }
    }

    let mut out = CountingWriter::new(writer);
    let mut export_stats = MarkdownExportStats::default();

    write_header_section(
        &mut out,
        diff,
        options,
        labels,
        &title,
        &left_name,
        &right_name,
        generated_at,
        query_lower.as_deref(),
        ext_lower.as_deref(),
    )?;

    write_summary_section(&mut out, &stats_summary, labels)?;

    if options.include_storage_summary {
        write_storage_section(&mut out, &stats_summary, labels)?;
    }

    if options.include_warnings && !diff.warnings().is_empty() {
        write_warnings_section(&mut out, diff.warnings(), labels)?;
        export_stats.warnings_written = diff.warnings().len();
    }

    let total_matching =
        added.len() + modified.len() + removed.len() + errors.len() + unchanged.len();

    if total_matching == 0 {
        let notice = if diff.is_identical() && !options.include_unchanged && !has_content_filter {
            labels.identical_notice
        } else {
            labels.no_matching_entries
        };
        writeln!(out, "> {notice}\n").map_err(io_err)?;
    } else {
        if !added.is_empty() {
            let (written, truncated) = write_status_section(
                &mut out,
                diff,
                FileStatus::Added,
                &added,
                options,
                labels,
            )?;
            export_stats.added_written = written;
            export_stats.truncated_entries =
                export_stats.truncated_entries.saturating_add(truncated);
        }
        if !modified.is_empty() {
            let (written, truncated) = write_status_section(
                &mut out,
                diff,
                FileStatus::Modified,
                &modified,
                options,
                labels,
            )?;
            export_stats.modified_written = written;
            export_stats.truncated_entries =
                export_stats.truncated_entries.saturating_add(truncated);
        }
        if !removed.is_empty() {
            let (written, truncated) = write_status_section(
                &mut out,
                diff,
                FileStatus::Removed,
                &removed,
                options,
                labels,
            )?;
            export_stats.removed_written = written;
            export_stats.truncated_entries =
                export_stats.truncated_entries.saturating_add(truncated);
        }
        if !errors.is_empty() {
            let (written, truncated) = write_status_section(
                &mut out,
                diff,
                FileStatus::Error,
                &errors,
                options,
                labels,
            )?;
            export_stats.error_written = written;
            export_stats.truncated_entries =
                export_stats.truncated_entries.saturating_add(truncated);
        }
        if !unchanged.is_empty() {
            let (written, truncated) = write_status_section(
                &mut out,
                diff,
                FileStatus::Unchanged,
                &unchanged,
                options,
                labels,
            )?;
            export_stats.unchanged_written = written;
            export_stats.truncated_entries =
                export_stats.truncated_entries.saturating_add(truncated);
        }
    }

    writeln!(
        out,
        "---\n\n_{} ({})_",
        labels.footer_prefix,
        format_utc(generated_at)
    )
    .map_err(io_err)?;
    out.flush().map_err(io_err)?;

    export_stats.total_entries_written = export_stats.added_written
        + export_stats.modified_written
        + export_stats.removed_written
        + export_stats.error_written
        + export_stats.unchanged_written;
    export_stats.bytes_written = out.bytes_written;

    Ok(export_stats)
}

#[allow(clippy::too_many_arguments)]
fn write_header_section<W: Write>(
    out: &mut CountingWriter<W>,
    diff: &TreeDiff,
    options: &MarkdownChangelogOptions,
    labels: &Labels,
    title: &str,
    left_name: &str,
    right_name: &str,
    generated_at: DateTime<Utc>,
    query_lower: Option<&str>,
    ext_lower: Option<&str>,
) -> Result<(), BulkHashError> {
    writeln!(out, "# {}\n", sanitize_inline(title)).map_err(io_err)?;
    writeln!(
        out,
        "- **{}:** {}",
        labels.generated_at,
        format_utc(generated_at)
    )
    .map_err(io_err)?;
    writeln!(
        out,
        "- **{}:** {}",
        labels.comparison_mode,
        if options.is_live_comparison {
            labels.mode_live
        } else {
            labels.mode_snapshot
        }
    )
    .map_err(io_err)?;
    writeln!(
        out,
        "- **{}:** {}",
        labels.before_side,
        format_side_line(left_name, diff.left_info(), labels)
    )
    .map_err(io_err)?;
    writeln!(
        out,
        "- **{}:** {}",
        labels.after_side,
        format_side_line(right_name, diff.right_info(), labels)
    )
    .map_err(io_err)?;

    if query_lower.is_some() || ext_lower.is_some() {
        let mut parts = Vec::with_capacity(2);
        if let Some(q) = query_lower {
            parts.push(format!("{}: {}", labels.filter_query, format_inline_code(q)));
        }
        if let Some(ext) = ext_lower {
            parts.push(format!(
                "{}: {}",
                labels.filter_ext,
                format_inline_code(&format!(".{ext}"))
            ));
        }
        writeln!(out, "- **{}:** {}", labels.active_filter, parts.join(" · ")).map_err(io_err)?;
    }

    writeln!(out).map_err(io_err)?;

    if diff.is_truncated() {
        writeln!(out, "> **Note:** {}\n", labels.truncated_notice).map_err(io_err)?;
    }

    Ok(())
}

fn format_side_line(display_name: &str, info: &TreeSideInfo, labels: &Labels) -> String {
    let mut meta_parts = Vec::new();
    if let Some(algo) = info.algorithm {
        meta_parts.push(format!("{}: `{algo}`", labels.snapshot_meta_algo));
    }
    if let Some(os) = info.os.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        meta_parts.push(format!("{}: {}", labels.snapshot_meta_os, sanitize_inline(os)));
    }
    if let Some(date) = info.date_utc {
        meta_parts.push(format!("{}: {}", labels.snapshot_meta_date, format_utc(date)));
    }
    if meta_parts.is_empty() {
        format_inline_code(display_name)
    } else {
        format!("{} ({})", format_inline_code(display_name), meta_parts.join(" · "))
    }
}

fn write_summary_section<W: Write>(
    out: &mut CountingWriter<W>,
    stats: &DiffStatistics,
    labels: &Labels,
) -> Result<(), BulkHashError> {
    let files = stats.files;
    let total_files = files.added + files.modified + files.removed + files.error + files.unchanged;

    writeln!(out, "## {}\n", labels.summary_heading).map_err(io_err)?;
    writeln!(out, "| {} | {} |", labels.col_category, labels.col_count).map_err(io_err)?;
    writeln!(out, "| :--- | ---: |").map_err(io_err)?;
    writeln!(out, "| + {} | {} |", labels.status_added, files.added).map_err(io_err)?;
    writeln!(out, "| ~ {} | {} |", labels.status_modified, files.modified).map_err(io_err)?;
    writeln!(out, "| - {} | {} |", labels.status_removed, files.removed).map_err(io_err)?;
    writeln!(out, "| ! {} | {} |", labels.status_error, files.error).map_err(io_err)?;
    writeln!(out, "| = {} | {} |", labels.status_unchanged, files.unchanged).map_err(io_err)?;
    writeln!(
        out,
        "| **{}** | **{}** |",
        labels.total_changes, stats.total_file_changes
    )
    .map_err(io_err)?;
    writeln!(out, "| {} | {} |", labels.total_files, total_files).map_err(io_err)?;
    writeln!(
        out,
        "| {} | {} |\n",
        labels.affected_dirs, stats.total_affected_directories
    )
    .map_err(io_err)?;

    Ok(())
}

fn write_storage_section<W: Write>(
    out: &mut CountingWriter<W>,
    stats: &DiffStatistics,
    labels: &Labels,
) -> Result<(), BulkHashError> {
    let storage = stats.storage;
    let net_delta = format_signed_bytes(storage.net_delta_bytes);
    let net_delta_display = match storage.net_delta_percent() {
        Some(pct) if storage.net_delta_bytes != 0 => format!("{net_delta} ({pct:+.1}%)"),
        _ => net_delta,
    };

    writeln!(out, "## {}\n", labels.storage_heading).map_err(io_err)?;
    writeln!(out, "| {} | {} |", labels.col_metric, labels.col_value).map_err(io_err)?;
    writeln!(out, "| :--- | ---: |").map_err(io_err)?;
    writeln!(
        out,
        "| {} | {} |",
        labels.storage_before,
        format_bytes(storage.left_total_bytes)
    )
    .map_err(io_err)?;
    writeln!(
        out,
        "| {} | {} |",
        labels.storage_after,
        format_bytes(storage.right_total_bytes)
    )
    .map_err(io_err)?;
    writeln!(
        out,
        "| **{}** | **{}** |",
        labels.storage_net_delta, net_delta_display
    )
    .map_err(io_err)?;
    writeln!(
        out,
        "| + {} | +{} |",
        labels.storage_added,
        format_bytes(storage.added_bytes)
    )
    .map_err(io_err)?;
    writeln!(
        out,
        "| - {} | -{} |",
        labels.storage_removed,
        format_bytes(storage.removed_bytes)
    )
    .map_err(io_err)?;
    writeln!(
        out,
        "| ~ {} | {} |\n",
        labels.storage_modified_delta,
        format_signed_bytes(storage.modified_net_delta_bytes)
    )
    .map_err(io_err)?;

    if storage.has_unknown_sizes() {
        writeln!(out, "> {}\n", labels.storage_unknown_note).map_err(io_err)?;
    }

    Ok(())
}

fn write_warnings_section<W: Write>(
    out: &mut CountingWriter<W>,
    warnings: &[ComparisonWarning],
    labels: &Labels,
) -> Result<(), BulkHashError> {
    writeln!(out, "## {} ({})\n", labels.warnings_heading, warnings.len()).map_err(io_err)?;
    for warning in warnings {
        let sev = match warning.severity {
            WarningSeverity::Critical => labels.severity_critical,
            WarningSeverity::Warning => labels.severity_warning,
            WarningSeverity::Info => labels.severity_info,
        };
        writeln!(out, "- **[{}]** {}", sev, sanitize_inline(&warning.message)).map_err(io_err)?;
    }
    writeln!(out).map_err(io_err)?;
    Ok(())
}

fn write_status_section<W: Write>(
    out: &mut CountingWriter<W>,
    diff: &TreeDiff,
    status: FileStatus,
    entries: &[&DiffFileEntry],
    options: &MarkdownChangelogOptions,
    labels: &Labels,
) -> Result<(usize, usize), BulkHashError> {
    let heading = match status {
        FileStatus::Added => labels.section_added,
        FileStatus::Modified => labels.section_modified,
        FileStatus::Removed => labels.section_removed,
        FileStatus::Error => labels.section_errors,
        FileStatus::Unchanged => labels.section_unchanged,
    };

    writeln!(out, "## {} ({})\n", heading, entries.len()).map_err(io_err)?;

    let (slice, omitted) = match options.max_entries_per_section {
        Some(limit) if entries.len() > limit => (&entries[..limit], entries.len() - limit),
        _ => (entries, 0),
    };

    if options.group_by_folder {
        let mut grouped: BTreeMap<&str, Vec<&DiffFileEntry>> = BTreeMap::new();
        for &entry in slice {
            let folder = parent_dir_of(entry.relative_path());
            grouped.entry(folder).or_default().push(entry);
        }

        for (folder, folder_entries) in grouped {
            if folder.is_empty() {
                writeln!(out, "### {}\n", labels.root_folder_label).map_err(io_err)?;
            } else {
                writeln!(out, "### {}\n", format_inline_code(&format!("{folder}/"))).map_err(io_err)?;
            }
            write_entries_table(out, diff, status, &folder_entries, options, labels, true)?;
        }
    } else {
        write_entries_table(out, diff, status, slice, options, labels, false)?;
    }

    if omitted > 0 {
        writeln!(
            out,
            "_{}{omitted}{}_\n",
            labels.more_entries_prefix, labels.more_entries_suffix
        )
        .map_err(io_err)?;
    }

    Ok((slice.len(), omitted))
}

fn write_entries_table<W: Write>(
    out: &mut CountingWriter<W>,
    diff: &TreeDiff,
    status: FileStatus,
    entries: &[&DiffFileEntry],
    options: &MarkdownChangelogOptions,
    labels: &Labels,
    use_short_filename: bool,
) -> Result<(), BulkHashError> {
    if status == FileStatus::Error {
        writeln!(
            out,
            "| {} | {} | {} |",
            labels.col_file, labels.col_side, labels.col_error
        )
        .map_err(io_err)?;
        writeln!(out, "| :--- | :--- | :--- |").map_err(io_err)?;
        for &entry in entries {
            let file_display = format_entry_path_cell(entry, use_short_filename);
            let side = match entry.presence() {
                EntryPresence::OnlyLeft => labels.side_before,
                EntryPresence::OnlyRight => labels.side_after,
                EntryPresence::Both => labels.side_both,
            };
            let error_msg = format_error_cell(entry, labels);
            writeln!(out, "| {file_display} | {side} | {error_msg} |").map_err(io_err)?;
        }
        writeln!(out).map_err(io_err)?;
        return Ok(());
    }

    let show_change = status == FileStatus::Modified;
    let show_size = options.include_sizes;
    let show_time = options.include_timestamps;
    let show_hash = options.include_hashes;

    let mut header = vec![labels.col_file];
    let mut align = vec![":---"];
    if show_change {
        header.push(labels.col_change);
        align.push(":---");
    }
    if show_size {
        header.push(labels.col_size);
        align.push("---:");
    }
    if show_time {
        header.push(labels.col_modified_utc);
        align.push(":---");
    }
    if show_hash {
        header.push(labels.col_hash);
        align.push(":---");
    }

    writeln!(out, "| {} |", header.join(" | ")).map_err(io_err)?;
    writeln!(out, "| {} |", align.join(" | ")).map_err(io_err)?;

    for &entry in entries {
        let mut cells = Vec::with_capacity(header.len());
        cells.push(format_entry_path_cell(entry, use_short_filename));

        if show_change {
            cells.push(format_modified_detail_cell(diff, entry, labels));
        }
        if show_size {
            cells.push(format_size_cell(entry, status));
        }
        if show_time {
            cells.push(format_timestamp_cell(entry, status));
        }
        if show_hash {
            cells.push(format_hash_cell(entry, status, options.full_hashes));
        }

        writeln!(out, "| {} |", cells.join(" | ")).map_err(io_err)?;
    }
    writeln!(out).map_err(io_err)?;

    Ok(())
}

fn format_entry_path_cell(entry: &DiffFileEntry, use_short_filename: bool) -> String {
    let display = if use_short_filename {
        entry.name()
    } else {
        entry.relative_path()
    };
    if entry.name_case_differs
        && let Some(left_name) = entry.left_name()
        && left_name != entry.name()
    {
        return format!(
            "{} ← {}",
            format_table_code(display),
            format_table_code(left_name)
        );
    }
    format_table_code(display)
}

fn format_modified_detail_cell(
    diff: &TreeDiff,
    entry: &DiffFileEntry,
    labels: &Labels,
) -> String {
    let mut tags = Vec::new();
    match diff.file_status_detail(entry) {
        FileStatusDetail::Modified {
            content_changed, ..
        } => {
            if content_changed {
                tags.push(labels.change_content);
            } else {
                tags.push(labels.change_metadata_only);
            }
        }
        _ => tags.push(labels.change_content),
    }
    if entry.name_case_differs {
        tags.push(labels.change_case_diff);
    }
    if entry.type_conflict {
        tags.push(labels.change_type_conflict);
    }
    tags.join(", ")
}

fn format_size_cell(entry: &DiffFileEntry, status: FileStatus) -> String {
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

fn format_timestamp_cell(entry: &DiffFileEntry, status: FileStatus) -> String {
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

fn format_hash_cell(entry: &DiffFileEntry, status: FileStatus, full_hashes: bool) -> String {
    match status {
        FileStatus::Added => entry
            .right_hash()
            .map_or_else(|| String::from("—"), |h| format_hash_value(h, full_hashes)),
        FileStatus::Removed => entry
            .left_hash()
            .map_or_else(|| String::from("—"), |h| format_hash_value(h, full_hashes)),
        FileStatus::Unchanged => entry
            .right_hash()
            .or_else(|| entry.left_hash())
            .map_or_else(|| String::from("—"), |h| format_hash_value(h, full_hashes)),
        FileStatus::Modified => match (entry.left_hash(), entry.right_hash()) {
            (Some(l), Some(r)) if l.eq_ignore_ascii_case(r) => format_hash_value(r, full_hashes),
            (Some(l), Some(r)) => format!(
                "{} → {}",
                format_hash_value(l, full_hashes),
                format_hash_value(r, full_hashes)
            ),
            (Some(l), None) => format!("{} → —", format_hash_value(l, full_hashes)),
            (None, Some(r)) => format!("— → {}", format_hash_value(r, full_hashes)),
            (None, None) => String::from("—"),
        },
        FileStatus::Error => String::from("—"),
    }
}

fn format_hash_value(hash: &str, full_hashes: bool) -> String {
    let sanitized = sanitize_inline(hash);
    if full_hashes || sanitized.chars().count() <= DEFAULT_SHORT_HASH_LEN {
        format_table_code(&sanitized)
    } else {
        let prefix: String = sanitized.chars().take(DEFAULT_SHORT_HASH_LEN).collect();
        format_table_code(&format!("{prefix}…"))
    }
}

fn format_error_cell(entry: &DiffFileEntry, labels: &Labels) -> String {
    match (entry.left_error(), entry.right_error()) {
        (Some(l), Some(r)) if l == r => escape_table_text(l),
        (Some(l), Some(r)) => format!(
            "{}: {} · {}: {}",
            labels.side_before,
            escape_table_text(l),
            labels.side_after,
            escape_table_text(r)
        ),
        (Some(l), None) => escape_table_text(l),
        (None, Some(r)) => escape_table_text(r),
        (None, None) => String::from(labels.unknown_error),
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

fn parent_dir_of(relative_path: &str) -> &str {
    relative_path
        .rsplit_once('/')
        .map_or("", |(parent, _)| parent)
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

fn escape_table_text(text: &str) -> String {
    let cleaned = sanitize_inline(text);
    let mut out = String::with_capacity(cleaned.len());
    for ch in cleaned.chars() {
        if ch == '|' {
            out.push_str(r"\|");
        } else {
            out.push(ch);
        }
    }
    out
}

fn format_inline_code(text: &str) -> String {
    let cleaned = sanitize_inline(text);
    wrap_backticks(&cleaned)
}

fn format_table_code(text: &str) -> String {
    // Inside GFM tables, literal `|` characters still terminate table cells even within inline
    // backtick spans unless escaped as `\|`.
    let cleaned = escape_table_text(text);
    wrap_backticks(&cleaned)
}

fn wrap_backticks(content: &str) -> String {
    let mut max_run = 0usize;
    let mut current_run = 0usize;
    for ch in content.chars() {
        if ch == '`' {
            current_run += 1;
            if current_run > max_run {
                max_run = current_run;
            }
        } else {
            current_run = 0;
        }
    }
    let fence = "`".repeat(max_run + 1);
    let needs_pad = content.starts_with('`')
        || content.ends_with('`')
        || (content.starts_with(' ') && content.ends_with(' ') && !content.trim().is_empty());
    if needs_pad {
        format!("{fence} {content} {fence}")
    } else {
        format!("{fence}{content}{fence}")
    }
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
    use crate::core::diff::{ComparisonOptions, FileStatusPolicy, TreeComparer};
    use crate::core::io::directory_node::DirectoryNode;
    use chrono::TimeZone;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn ts(secs: i64) -> DateTime<Utc> {
        Utc.timestamp_opt(secs, 0).single().expect("valid ts")
    }

    fn build_sample_diff() -> TreeDiff {
        let mut left = DirectoryNode::new("game-v1".to_owned());
        left.files.insert(
            "unchanged.txt".to_owned(),
            FileEntry::from_hash(
                "aaaaaaaaaaaaaaaa1111111111111111".to_owned(),
                Some(128),
                Some(ts(1_700_000_000)),
            ),
        );
        left.files.insert(
            "engine.dll".to_owned(),
            FileEntry::from_hash(
                "11111111111111112222222222222222".to_owned(),
                Some(1024),
                Some(ts(1_700_000_000)),
            ),
        );
        left.files.insert(
            "obsolete.pak".to_owned(),
            FileEntry::from_hash(
                "33333333333333334444444444444444".to_owned(),
                Some(4096),
                Some(ts(1_700_000_000)),
            ),
        );

        let mut left_sub = DirectoryNode::new("assets".to_owned());
        left_sub.files.insert(
            "meta_only.cfg".to_owned(),
            FileEntry::from_hash(
                "55555555555555556666666666666666".to_owned(),
                Some(64),
                Some(ts(1_700_000_000)),
            ),
        );
        left.sub_directories.insert("assets".to_owned(), left_sub);

        let mut right = DirectoryNode::new("game-v2".to_owned());
        right.files.insert(
            "unchanged.txt".to_owned(),
            FileEntry::from_hash(
                "aaaaaaaaaaaaaaaa1111111111111111".to_owned(),
                Some(128),
                Some(ts(1_700_000_000)),
            ),
        );
        right.files.insert(
            "engine.dll".to_owned(),
            FileEntry::from_hash(
                "99999999999999998888888888888888".to_owned(),
                Some(2048),
                Some(ts(1_700_100_000)),
            ),
        );
        right.files.insert(
            "patch_notes.md".to_owned(),
            FileEntry::from_hash(
                "77777777777777778888888888888888".to_owned(),
                Some(512),
                Some(ts(1_700_100_000)),
            ),
        );
        right.files.insert(
            "locked.bin".to_owned(),
            FileEntry::from_error("Permission denied | read failed".to_owned(), None, None),
        );

        let mut right_sub = DirectoryNode::new("assets".to_owned());
        right_sub.files.insert(
            "meta_only.cfg".to_owned(),
            FileEntry::from_hash(
                "55555555555555556666666666666666".to_owned(),
                Some(64),
                Some(ts(1_700_200_000)),
            ),
        );
        right_sub.files.insert(
            "weird|name`test.dat".to_owned(),
            FileEntry::from_hash(
                "abcdef0123456789abcdef0123456789".to_owned(),
                Some(256),
                Some(ts(1_700_200_000)),
            ),
        );
        right
            .sub_directories
            .insert("assets".to_owned(), right_sub);

        let opts = ComparisonOptions {
            compare_metadata: true,
            status_policy: FileStatusPolicy {
                treat_metadata_only_as_modified: true,
                classify_single_side_errors_as_error: true,
            },
            ..ComparisonOptions::default()
        };
        TreeComparer::with_options(opts).compare_trees(&left, &right)
    }

    #[test]
    fn renders_english_changelog_with_all_change_sections_and_escaping() {
        let diff = build_sample_diff();
        let options = MarkdownChangelogOptions {
            left_label: Some("/snapshots/v1.0.hashed".to_owned()),
            right_label: Some("/snapshots/v2.0.hashed".to_owned()),
            generated_at_utc: Some(ts(1_700_300_000)),
            ..MarkdownChangelogOptions::default()
        };

        let (md, stats) = render_markdown_changelog(&diff, &options).expect("render markdown");

        assert!(md.starts_with("# Changelog: v1.0.hashed → v2.0.hashed\n"));
        assert!(md.contains("## Summary"));
        assert!(md.contains("## Storage Impact"));
        assert!(md.contains("## Added (2)"));
        assert!(md.contains("## Modified (2)"));
        assert!(md.contains("## Removed (1)"));
        assert!(md.contains("## Errors (1)"));
        assert!(!md.contains("## Unchanged"));
        assert!(md.contains("Content changed"));
        assert!(md.contains("Metadata only"));
        // Pipe & backtick escaping inside table code spans and error cells
        assert!(md.contains(r"``assets/weird\|name`test.dat``"));
        assert!(md.contains(r"Permission denied \| read failed"));
        // Short hash truncation by default
        assert!(md.contains("`111111111111…` → `999999999999…`"));

        assert_eq!(stats.added_written, 2);
        assert_eq!(stats.modified_written, 2);
        assert_eq!(stats.removed_written, 1);
        assert_eq!(stats.error_written, 1);
        assert_eq!(stats.unchanged_written, 0);
        assert_eq!(stats.total_entries_written, 6);
        assert_eq!(stats.truncated_entries, 0);
        assert_eq!(stats.bytes_written, md.len() as u64);
    }

    #[test]
    fn renders_german_grouped_changelog_with_full_hashes_timestamps_and_unchanged() {
        let diff = build_sample_diff();
        let options = MarkdownChangelogOptions {
            locale: MarkdownExportLocale::De,
            is_live_comparison: true,
            include_unchanged: true,
            full_hashes: true,
            include_timestamps: true,
            group_by_folder: true,
            generated_at_utc: Some(ts(1_700_300_000)),
            ..MarkdownChangelogOptions::default()
        };

        let (md, stats) = render_markdown_changelog(&diff, &options).expect("render german md");

        assert!(md.contains("# Änderungsprotokoll: game-v1 → game-v2"));
        assert!(md.contains("Snapshot vs. Live-Ordner"));
        assert!(md.contains("## Zusammenfassung"));
        assert!(md.contains("## Speicherplatz-Auswirkung"));
        assert!(md.contains("## Hinzugefügt (2)"));
        assert!(md.contains("## Geändert (2)"));
        assert!(md.contains("## Gelöscht (1)"));
        assert!(md.contains("## Fehler (1)"));
        assert!(md.contains("## Unverändert (1)"));
        assert!(md.contains("### (Wurzelverzeichnis)"));
        assert!(md.contains("### `assets/`"));
        assert!(md.contains("`11111111111111112222222222222222` → `99999999999999998888888888888888`"));
        assert!(md.contains("2023-11-14 22:13:20 UTC"));
        assert_eq!(stats.unchanged_written, 1);
        assert_eq!(stats.total_entries_written, 7);
    }

    #[test]
    fn supports_query_extension_filters_and_section_cap() {
        let diff = build_sample_diff();
        let options = MarkdownChangelogOptions {
            extension: Some(".dll".to_owned()),
            include_storage_summary: false,
            include_warnings: false,
            ..MarkdownChangelogOptions::default()
        };

        let (md, stats) = render_markdown_changelog(&diff, &options).expect("render filtered");
        assert_eq!(stats.total_entries_written, 1);
        assert_eq!(stats.modified_written, 1);
        assert!(md.contains("`engine.dll`"));
        assert!(!md.contains("## Storage Impact"));
        assert!(md.contains("extension: `.dll`"));

        let capped_options = MarkdownChangelogOptions {
            max_entries_per_section: Some(1),
            ..MarkdownChangelogOptions::default()
        };
        let (capped_md, capped_stats) =
            render_markdown_changelog(&diff, &capped_options).expect("render capped");
        assert_eq!(capped_stats.added_written, 1);
        assert_eq!(capped_stats.modified_written, 1);
        assert_eq!(capped_stats.truncated_entries, 2);
        assert!(capped_md.contains("… and 1 more file(s) omitted."));
    }

    #[test]
    fn identical_diff_renders_clean_notice() {
        let mut tree = DirectoryNode::new("app".to_owned());
        tree.files.insert(
            "readme.txt".to_owned(),
            FileEntry::from_hash("deadbeef".to_owned(), Some(10), None),
        );
        let diff = TreeComparer::new().compare_trees(&tree, &tree);

        let (md, stats) =
            render_markdown_changelog(&diff, &MarkdownChangelogOptions::default()).unwrap();
        assert_eq!(stats.total_entries_written, 0);
        assert!(md.contains("No differences detected — both sides are identical."));
    }

    #[test]
    fn exports_atomically_to_disk_and_rejects_invalid_targets() {
        let diff = build_sample_diff();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!(
            "bulkhash_md_export_test_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&temp_dir).expect("create temp dir");

        let dest = temp_dir.join("release-changelog.md");
        let stats = export_markdown_changelog_to_file(
            &diff,
            &MarkdownChangelogOptions::default(),
            &dest,
        )
        .expect("export to file");

        let on_disk = fs::read_to_string(&dest).expect("read exported file");
        assert_eq!(stats.bytes_written, on_disk.len() as u64);
        assert!(on_disk.contains("## Added (2)"));

        // Invalid extension rejected
        let bad_ext = temp_dir.join("notes.txt");
        let err = export_markdown_changelog_to_file(
            &diff,
            &MarkdownChangelogOptions::default(),
            &bad_ext,
        )
        .unwrap_err();
        assert!(matches!(err, BulkHashError::InvalidFileExtension { .. }));

        // Directory target rejected
        let dir_md = temp_dir.join("folder.md");
        fs::create_dir_all(&dir_md).expect("create dir named folder.md");
        let err = export_markdown_changelog_to_file(
            &diff,
            &MarkdownChangelogOptions::default(),
            &dir_md,
        )
        .unwrap_err();
        assert!(matches!(err, BulkHashError::NotAFile(_)));

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
