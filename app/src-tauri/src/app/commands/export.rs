use crate::app::{
    commands::{
        dto::{
            CsvExportRequestOptions, ExportDiffCsvRequest, ExportDiffCsvResponse,
            ExportDiffHtmlRequest, ExportDiffHtmlResponse, ExportDiffJsonRequest,
            ExportDiffJsonResponse, ExportDiffMarkdownRequest, ExportDiffMarkdownResponse,
            HtmlReportRequestOptions, JsonExportRequestOptions, MarkdownChangelogRequestOptions,
            PreviewDiffCsvRequest, PreviewDiffCsvResponse, PreviewDiffHtmlRequest,
            PreviewDiffHtmlResponse, PreviewDiffJsonRequest, PreviewDiffJsonResponse,
            PreviewDiffMarkdownRequest, PreviewDiffMarkdownResponse,
        },
        run_blocking,
    },
    settings::AppLocale,
    state::{AppState, LoadedDiffSummary},
};
use crate::core::{
    export::{
        CsvExportOptions, HtmlReportOptions, JsonExportOptions, MarkdownChangelogOptions,
        MarkdownExportLocale, export_diff_csv_to_file, export_diff_json_to_file,
        export_html_report_to_file, export_markdown_changelog_to_file, render_diff_csv,
        render_diff_json, render_html_report, render_markdown_changelog,
        validate_csv_destination_path, validate_html_destination_path,
        validate_json_destination_path, validate_markdown_destination_path,
    },
    io::bulk_hash_error::BulkHashError,
};

/// Default per-section entry cap applied by [`preview_diff_markdown`] when the caller omits
/// `max_entries_per_section`, keeping previews fast even for 100,000+ file diffs.
pub const DEFAULT_PREVIEW_MAX_ENTRIES_PER_SECTION: usize = 50;

/// Default total row/entry cap applied by [`preview_diff_csv`] and [`preview_diff_json`] when the
/// caller omits `max_entries`.
pub const DEFAULT_PREVIEW_MAX_DATA_ENTRIES: usize = 100;

const fn locale_from_app(locale: AppLocale) -> MarkdownExportLocale {
    match locale {
        AppLocale::En => MarkdownExportLocale::En,
        AppLocale::De => MarkdownExportLocale::De,
    }
}

fn validate_optional_text(
    raw: Option<&str>,
    field_name: &str,
) -> Result<Option<String>, BulkHashError> {
    let Some(value) = raw else {
        return Ok(None);
    };
    if value.contains('\0') {
        return Err(BulkHashError::InvalidArgument(format!(
            "'{field_name}' must not contain NUL bytes"
        )));
    }
    let trimmed = value.trim();
    Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
}

fn build_markdown_options(
    request_opts: &MarkdownChangelogRequestOptions,
    summary: &LoadedDiffSummary,
    default_locale: AppLocale,
    fallback_max_entries: Option<usize>,
) -> Result<MarkdownChangelogOptions, BulkHashError> {
    let title = validate_optional_text(request_opts.title.as_deref(), "options.title")?;
    let query = validate_optional_text(request_opts.query.as_deref(), "options.query")?;
    let extension = validate_optional_text(request_opts.extension.as_deref(), "options.extension")?;

    Ok(MarkdownChangelogOptions {
        title,
        left_label: summary.left_label.clone(),
        right_label: summary.right_label.clone(),
        is_live_comparison: summary.is_live_comparison,
        locale: request_opts
            .locale
            .unwrap_or_else(|| locale_from_app(default_locale)),
        include_added: request_opts.include_added,
        include_modified: request_opts.include_modified,
        include_removed: request_opts.include_removed,
        include_errors: request_opts.include_errors,
        include_unchanged: request_opts.include_unchanged,
        include_hashes: request_opts.include_hashes,
        full_hashes: request_opts.full_hashes,
        include_sizes: request_opts.include_sizes,
        include_timestamps: request_opts.include_timestamps,
        include_warnings: request_opts.include_warnings,
        include_storage_summary: request_opts.include_storage_summary,
        group_by_folder: request_opts.group_by_folder,
        query,
        extension,
        max_entries_per_section: request_opts.max_entries_per_section.or(fallback_max_entries),
        generated_at_utc: None,
    })
}

/// Exports a loaded [`crate::core::diff::TreeDiff`] session as a formatted GitHub-Flavored
/// Markdown changelog (`.md`) file on disk using an atomic write-and-rename strategy.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`] if `diff_id` is unknown,
/// [`BulkHashError::InvalidArgument`] or [`BulkHashError::InvalidFileExtension`] for invalid
/// destinations, or filesystem I/O errors if writing fails.
#[tauri::command]
pub async fn export_diff_markdown(
    state: tauri::State<'_, AppState>,
    request: ExportDiffMarkdownRequest,
) -> Result<ExportDiffMarkdownResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    let ExportDiffMarkdownRequest {
        diff_id,
        destination_path,
        options,
    } = request;

    let validated_dest = validate_markdown_destination_path(&destination_path)?;
    let (diff, summary) = state.get_diff_with_summary(diff_id)?;
    let default_locale = state.settings().locale;
    let md_options = build_markdown_options(&options, &summary, default_locale, None)?;

    let saved_path = validated_dest.to_string_lossy().into_owned();
    let export_stats = run_blocking(move || {
        export_markdown_changelog_to_file(&diff, &md_options, &validated_dest)
    })
    .await?;

    Ok(ExportDiffMarkdownResponse {
        diff_id,
        saved_path,
        stats: export_stats,
    })
}

/// Renders an in-memory Markdown changelog preview for a loaded diff session without writing to
/// disk.
///
/// When `options.max_entries_per_section` is omitted, defaults to
/// [`DEFAULT_PREVIEW_MAX_ENTRIES_PER_SECTION`] so large diffs stay responsive in the UI.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`] if `diff_id` is unknown or
/// [`BulkHashError::InvalidArgument`] if text options contain NUL bytes.
#[tauri::command]
pub async fn preview_diff_markdown(
    state: tauri::State<'_, AppState>,
    request: PreviewDiffMarkdownRequest,
) -> Result<PreviewDiffMarkdownResponse, BulkHashError> {
    let PreviewDiffMarkdownRequest { diff_id, options } = request;
    let (diff, summary) = state.get_diff_with_summary(diff_id)?;
    let default_locale = state.settings().locale;
    let md_options = build_markdown_options(
        &options,
        &summary,
        default_locale,
        Some(DEFAULT_PREVIEW_MAX_ENTRIES_PER_SECTION),
    )?;

    let (markdown, preview_stats) =
        run_blocking(move || render_markdown_changelog(&diff, &md_options)).await?;
    let preview_truncated = preview_stats.truncated_entries > 0;

    Ok(PreviewDiffMarkdownResponse {
        diff_id,
        markdown,
        stats: preview_stats,
        preview_truncated,
    })
}

fn build_html_options(
    request_opts: &HtmlReportRequestOptions,
    summary: &LoadedDiffSummary,
    default_locale: AppLocale,
    fallback_max_entries: Option<usize>,
) -> Result<HtmlReportOptions, BulkHashError> {
    let title = validate_optional_text(request_opts.title.as_deref(), "options.title")?;
    let query = validate_optional_text(request_opts.query.as_deref(), "options.query")?;
    let extension = validate_optional_text(request_opts.extension.as_deref(), "options.extension")?;
    let password_hint =
        validate_optional_text(request_opts.password_hint.as_deref(), "options.password_hint")?;

    let password = match request_opts.password.as_ref().map(super::dto::SecretString::as_str) {
        None => None,
        Some("") => return Err(BulkHashError::EmptyPassword),
        Some(pw) => {
            if pw.contains('\0') {
                return Err(BulkHashError::InvalidArgument(String::from(
                    "'options.password' must not contain NUL bytes",
                )));
            }
            Some(zeroize::Zeroizing::new(pw.to_owned()))
        }
    };

    Ok(HtmlReportOptions {
        title,
        left_label: summary.left_label.clone(),
        right_label: summary.right_label.clone(),
        is_live_comparison: summary.is_live_comparison,
        locale: request_opts
            .locale
            .unwrap_or_else(|| locale_from_app(default_locale)),
        theme: request_opts.theme,
        include_added: request_opts.include_added,
        include_modified: request_opts.include_modified,
        include_removed: request_opts.include_removed,
        include_errors: request_opts.include_errors,
        include_unchanged: request_opts.include_unchanged,
        include_hashes: request_opts.include_hashes,
        full_hashes: request_opts.full_hashes,
        include_sizes: request_opts.include_sizes,
        include_timestamps: request_opts.include_timestamps,
        include_warnings: request_opts.include_warnings,
        include_storage_summary: request_opts.include_storage_summary,
        group_by_folder: request_opts.group_by_folder,
        query,
        extension,
        max_entries_per_section: request_opts.max_entries_per_section.or(fallback_max_entries),
        password,
        password_hint,
        kdf_iterations: None,
        generated_at_utc: None,
    })
}

/// Exports a loaded [`crate::core::diff::TreeDiff`] session as a self-contained, shareable HTML
/// report (`.html`) file on disk, optionally password-encrypted with AES-256-GCM +
/// PBKDF2-HMAC-SHA256.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`] if `diff_id` is unknown,
/// [`BulkHashError::EmptyPassword`] if an empty password string was provided,
/// [`BulkHashError::InvalidArgument`] or [`BulkHashError::InvalidFileExtension`] for invalid
/// destinations, or filesystem I/O errors if writing fails.
#[tauri::command]
pub async fn export_diff_html(
    state: tauri::State<'_, AppState>,
    request: ExportDiffHtmlRequest,
) -> Result<ExportDiffHtmlResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    let ExportDiffHtmlRequest {
        diff_id,
        destination_path,
        options,
    } = request;

    let validated_dest = validate_html_destination_path(&destination_path)?;
    let (diff, summary) = state.get_diff_with_summary(diff_id)?;
    let default_locale = state.settings().locale;
    let html_options = build_html_options(&options, &summary, default_locale, None)?;
    drop(options);

    let saved_path = validated_dest.to_string_lossy().into_owned();
    let export_stats = run_blocking(move || {
        export_html_report_to_file(&diff, &html_options, &validated_dest)
    })
    .await?;

    Ok(ExportDiffHtmlResponse {
        diff_id,
        saved_path,
        stats: export_stats,
    })
}

/// Renders an in-memory standalone HTML report preview for a loaded diff session without writing
/// to disk.
///
/// When `options.max_entries_per_section` is omitted, defaults to
/// [`DEFAULT_PREVIEW_MAX_ENTRIES_PER_SECTION`] so large diffs render rapidly inside the export
/// dialog preview iframe.
///
/// # Errors
///
/// Returns [`BulkHashError::DiffNotFound`] if `diff_id` is unknown,
/// [`BulkHashError::EmptyPassword`] if an empty password string was provided, or
/// [`BulkHashError::InvalidArgument`] if text options contain NUL bytes.
#[tauri::command]
pub async fn preview_diff_html(
    state: tauri::State<'_, AppState>,
    request: PreviewDiffHtmlRequest,
) -> Result<PreviewDiffHtmlResponse, BulkHashError> {
    let PreviewDiffHtmlRequest { diff_id, options } = request;
    let (diff, summary) = state.get_diff_with_summary(diff_id)?;
    let default_locale = state.settings().locale;
    let html_options = build_html_options(
        &options,
        &summary,
        default_locale,
        Some(DEFAULT_PREVIEW_MAX_ENTRIES_PER_SECTION),
    )?;
    drop(options);

    let (html, preview_stats) =
        run_blocking(move || render_html_report(&diff, &html_options)).await?;
    let preview_truncated = preview_stats.truncated_entries > 0;

    Ok(PreviewDiffHtmlResponse {
        diff_id,
        html,
        stats: preview_stats,
        preview_truncated,
    })
}

fn build_csv_options(
    request_opts: &CsvExportRequestOptions,
    fallback_max_entries: Option<usize>,
) -> Result<CsvExportOptions, BulkHashError> {
    let query = validate_optional_text(request_opts.query.as_deref(), "options.query")?;
    let extension = validate_optional_text(request_opts.extension.as_deref(), "options.extension")?;

    Ok(CsvExportOptions {
        delimiter: request_opts.delimiter,
        include_bom: request_opts.include_bom,
        include_header: request_opts.include_header,
        sanitize_formulas: request_opts.sanitize_formulas,
        include_added: request_opts.include_added,
        include_modified: request_opts.include_modified,
        include_removed: request_opts.include_removed,
        include_errors: request_opts.include_errors,
        include_unchanged: request_opts.include_unchanged,
        include_hashes: request_opts.include_hashes,
        include_sizes: request_opts.include_sizes,
        include_timestamps: request_opts.include_timestamps,
        query,
        extension,
        max_entries: request_opts.max_entries.or(fallback_max_entries),
    })
}

/// Exports a loaded [`crate::core::diff::TreeDiff`] session as an `RFC 4180`-compliant `CSV`
/// table (`.csv`) on disk using an atomic write-and-rename strategy.
#[tauri::command]
pub async fn export_diff_csv(
    state: tauri::State<'_, AppState>,
    request: ExportDiffCsvRequest,
) -> Result<ExportDiffCsvResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    let ExportDiffCsvRequest {
        diff_id,
        destination_path,
        options,
    } = request;

    let validated_dest = validate_csv_destination_path(&destination_path)?;
    let (diff, _summary) = state.get_diff_with_summary(diff_id)?;
    let csv_options = build_csv_options(&options, None)?;

    let saved_path = validated_dest.to_string_lossy().into_owned();
    let export_stats = run_blocking(move || {
        export_diff_csv_to_file(&diff, &csv_options, &validated_dest)
    })
    .await?;

    Ok(ExportDiffCsvResponse {
        diff_id,
        saved_path,
        stats: export_stats,
    })
}

/// Renders an in-memory `CSV` preview for a loaded diff session without writing to disk.
#[tauri::command]
pub async fn preview_diff_csv(
    state: tauri::State<'_, AppState>,
    request: PreviewDiffCsvRequest,
) -> Result<PreviewDiffCsvResponse, BulkHashError> {
    let PreviewDiffCsvRequest { diff_id, options } = request;
    let (diff, _summary) = state.get_diff_with_summary(diff_id)?;
    let csv_options = build_csv_options(&options, Some(DEFAULT_PREVIEW_MAX_DATA_ENTRIES))?;

    let (csv, preview_stats) =
        run_blocking(move || render_diff_csv(&diff, &csv_options)).await?;
    let preview_truncated = preview_stats.truncated_entries > 0;

    Ok(PreviewDiffCsvResponse {
        diff_id,
        csv,
        stats: preview_stats,
        preview_truncated,
    })
}

fn build_json_options(
    request_opts: &JsonExportRequestOptions,
    summary: &LoadedDiffSummary,
    fallback_max_entries: Option<usize>,
) -> Result<JsonExportOptions, BulkHashError> {
    let query = validate_optional_text(request_opts.query.as_deref(), "options.query")?;
    let extension = validate_optional_text(request_opts.extension.as_deref(), "options.extension")?;

    Ok(JsonExportOptions {
        left_label: summary.left_label.clone(),
        right_label: summary.right_label.clone(),
        is_live_comparison: summary.is_live_comparison,
        pretty: request_opts.pretty,
        include_metadata: request_opts.include_metadata,
        include_summary: request_opts.include_summary,
        include_warnings: request_opts.include_warnings,
        include_added: request_opts.include_added,
        include_modified: request_opts.include_modified,
        include_removed: request_opts.include_removed,
        include_errors: request_opts.include_errors,
        include_unchanged: request_opts.include_unchanged,
        include_hashes: request_opts.include_hashes,
        include_sizes: request_opts.include_sizes,
        include_timestamps: request_opts.include_timestamps,
        query,
        extension,
        max_entries: request_opts.max_entries.or(fallback_max_entries),
        generated_at_utc: None,
    })
}

/// Exports a loaded [`crate::core::diff::TreeDiff`] session as a structured `JSON` dataset
/// (`.json`) on disk using an atomic write-and-rename strategy.
#[tauri::command]
pub async fn export_diff_json(
    state: tauri::State<'_, AppState>,
    request: ExportDiffJsonRequest,
) -> Result<ExportDiffJsonResponse, BulkHashError> {
    if state.is_shutting_down() {
        return Err(BulkHashError::AppShuttingDown);
    }

    let ExportDiffJsonRequest {
        diff_id,
        destination_path,
        options,
    } = request;

    let validated_dest = validate_json_destination_path(&destination_path)?;
    let (diff, summary) = state.get_diff_with_summary(diff_id)?;
    let json_options = build_json_options(&options, &summary, None)?;

    let saved_path = validated_dest.to_string_lossy().into_owned();
    let export_stats = run_blocking(move || {
        export_diff_json_to_file(&diff, &json_options, &validated_dest)
    })
    .await?;

    Ok(ExportDiffJsonResponse {
        diff_id,
        saved_path,
        stats: export_stats,
    })
}

/// Renders an in-memory `JSON` preview for a loaded diff session without writing to disk.
#[tauri::command]
pub async fn preview_diff_json(
    state: tauri::State<'_, AppState>,
    request: PreviewDiffJsonRequest,
) -> Result<PreviewDiffJsonResponse, BulkHashError> {
    let PreviewDiffJsonRequest { diff_id, options } = request;
    let (diff, summary) = state.get_diff_with_summary(diff_id)?;
    let json_options =
        build_json_options(&options, &summary, Some(DEFAULT_PREVIEW_MAX_DATA_ENTRIES))?;

    let (json, preview_stats) =
        run_blocking(move || render_diff_json(&diff, &json_options)).await?;
    let preview_truncated = preview_stats.truncated_entries > 0;

    Ok(PreviewDiffJsonResponse {
        diff_id,
        json,
        stats: preview_stats,
        preview_truncated,
    })
}
