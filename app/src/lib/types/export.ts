/** Supported diff export formats offered by the unified Export flow. */
export type DiffExportFormat = "markdown" | "html" | "csv" | "json";

/** Language used for headings, labels, and tables inside exported Markdown changelogs. */
export type MarkdownExportLocale = "en" | "de";

/** Formatting and filtering options for Markdown changelog rendering & export. */
export interface MarkdownChangelogOptions {
  /** Optional custom top-level heading (`# <title>`). */
  title?: string | null;
  /** Optional output language (`"en"` | `"de"`); defaults to active backend app locale. */
  locale?: MarkdownExportLocale | null;
  /** Include added files (default: `true`). */
  include_added?: boolean;
  /** Include modified files (default: `true`). */
  include_modified?: boolean;
  /** Include removed files (default: `true`). */
  include_removed?: boolean;
  /** Include errored files (default: `true`). */
  include_errors?: boolean;
  /** Include unchanged files (default: `false`). */
  include_unchanged?: boolean;
  /** Include file hash columns (default: `true`). */
  include_hashes?: boolean;
  /** Render full hashes instead of compact 12-char prefixes (default: `false`). */
  full_hashes?: boolean;
  /** Include file size and size delta columns (default: `true`). */
  include_sizes?: boolean;
  /** Include UTC modification timestamp columns (default: `false`). */
  include_timestamps?: boolean;
  /** Include comparison warnings section when warnings exist (default: `true`). */
  include_warnings?: boolean;
  /** Include storage impact summary table (default: `true`). */
  include_storage_summary?: boolean;
  /** Sub-group entries inside each status section by parent directory (default: `false`). */
  group_by_folder?: boolean;
  /** Optional case-insensitive path/filename substring filter. */
  query?: string | null;
  /** Optional case-insensitive extension filter (with or without leading dot). */
  extension?: string | null;
  /** Optional row cap per status section (used by preview). */
  max_entries_per_section?: number | null;
}

/** Summary counts returned after rendering or writing a Markdown changelog. */
export interface MarkdownExportStats {
  total_entries_written: number;
  added_written: number;
  modified_written: number;
  removed_written: number;
  error_written: number;
  unchanged_written: number;
  truncated_entries: number;
  warnings_written: number;
  bytes_written: number;
}

/** Request payload for `export_diff_markdown`. */
export interface ExportDiffMarkdownRequest {
  diff_id: number;
  destination_path: string;
  options?: MarkdownChangelogOptions;
}

/** Response payload returned by `export_diff_markdown`. */
export interface ExportDiffMarkdownResponse {
  diff_id: number;
  saved_path: string;
  stats: MarkdownExportStats;
}

/** Request payload for `preview_diff_markdown`. */
export interface PreviewDiffMarkdownRequest {
  diff_id: number;
  options?: MarkdownChangelogOptions;
}

/** Response payload returned by `preview_diff_markdown`. */
export interface PreviewDiffMarkdownResponse {
  diff_id: number;
  markdown: string;
  stats: MarkdownExportStats;
  preview_truncated: boolean;
}

/** Initial color theme embedded into a standalone HTML report. */
export type HtmlReportTheme = "system" | "light" | "dark";

/** Formatting, filtering, theme, and optional password-encryption options for HTML reports. */
export interface HtmlReportOptions {
  /** Optional custom document title. */
  title?: string | null;
  /** Optional output language (`"en"` | `"de"`); defaults to active backend app locale. */
  locale?: MarkdownExportLocale | null;
  /** Initial color theme (`"system"` | `"light"` | `"dark"`). */
  theme?: HtmlReportTheme;
  /** Include added files (default: `true`). */
  include_added?: boolean;
  /** Include modified files (default: `true`). */
  include_modified?: boolean;
  /** Include removed files (default: `true`). */
  include_removed?: boolean;
  /** Include errored files (default: `true`). */
  include_errors?: boolean;
  /** Include unchanged files (default: `false`). */
  include_unchanged?: boolean;
  /** Include file hash columns (default: `true`). */
  include_hashes?: boolean;
  /** Default to displaying full hashes instead of compact 12-char prefixes (default: `false`). */
  full_hashes?: boolean;
  /** Include file size and size delta columns (default: `true`). */
  include_sizes?: boolean;
  /** Include UTC modification timestamp columns (default: `false`). */
  include_timestamps?: boolean;
  /** Include comparison warnings section when warnings exist (default: `true`). */
  include_warnings?: boolean;
  /** Include storage impact summary card (default: `true`). */
  include_storage_summary?: boolean;
  /** Default file view mode to grouped by parent directory (default: `false`). */
  group_by_folder?: boolean;
  /** Optional case-insensitive path/filename substring filter. */
  query?: string | null;
  /** Optional case-insensitive extension filter (with or without leading dot). */
  extension?: string | null;
  /** Optional row cap per status section (used by preview). */
  max_entries_per_section?: number | null;
  /** Optional password for AES-256-GCM + PBKDF2-HMAC-SHA256 client-side encryption. */
  password?: string | null;
  /** Optional unencrypted public hint displayed on the password unlock screen. */
  password_hint?: string | null;
}

/** Summary counts and encryption status returned after rendering or writing an HTML report. */
export interface HtmlExportStats {
  total_entries_written: number;
  added_written: number;
  modified_written: number;
  removed_written: number;
  error_written: number;
  unchanged_written: number;
  truncated_entries: number;
  warnings_written: number;
  bytes_written: number;
  encrypted: boolean;
}

/** Request payload for `export_diff_html`. */
export interface ExportDiffHtmlRequest {
  diff_id: number;
  destination_path: string;
  options?: HtmlReportOptions;
}

/** Response payload returned by `export_diff_html`. */
export interface ExportDiffHtmlResponse {
  diff_id: number;
  saved_path: string;
  stats: HtmlExportStats;
}

/** Request payload for `preview_diff_html`. */
export interface PreviewDiffHtmlRequest {
  diff_id: number;
  options?: HtmlReportOptions;
}

/** Response payload returned by `preview_diff_html`. */
export interface PreviewDiffHtmlResponse {
  diff_id: number;
  html: string;
  stats: HtmlExportStats;
  preview_truncated: boolean;
}

/** Field delimiter supported by CSV diff exports. */
export type CsvDelimiter = "comma" | "semicolon" | "tab";

/** Formatting, Excel compatibility, and filtering options for CSV exports. */
export interface CsvExportOptions {
  /** Column separator (`"comma"` | `"semicolon"` | `"tab"`). */
  delimiter?: CsvDelimiter;
  /** Prepend a UTF-8 BOM for Microsoft Excel compatibility (default: `true`). */
  include_bom?: boolean;
  /** Emit column header row (default: `true`). */
  include_header?: boolean;
  /** Neutralize spreadsheet formula triggers in text cells (default: `true`). */
  sanitize_formulas?: boolean;
  /** Include added files (default: `true`). */
  include_added?: boolean;
  /** Include modified files (default: `true`). */
  include_modified?: boolean;
  /** Include removed files (default: `true`). */
  include_removed?: boolean;
  /** Include errored files (default: `true`). */
  include_errors?: boolean;
  /** Include unchanged files (default: `false`). */
  include_unchanged?: boolean;
  /** Include hash columns (default: `true`). */
  include_hashes?: boolean;
  /** Include file size & delta columns (default: `true`). */
  include_sizes?: boolean;
  /** Include UTC modification timestamp columns (default: `true`). */
  include_timestamps?: boolean;
  /** Optional case-insensitive path/filename substring filter. */
  query?: string | null;
  /** Optional case-insensitive extension filter (with or without leading dot). */
  extension?: string | null;
  /** Optional total row cap (used by preview). */
  max_entries?: number | null;
}

/** Summary counts returned after rendering or writing a CSV diff export. */
export interface CsvExportStats {
  total_entries_written: number;
  added_written: number;
  modified_written: number;
  removed_written: number;
  error_written: number;
  unchanged_written: number;
  truncated_entries: number;
  bytes_written: number;
}

/** Request payload for `export_diff_csv`. */
export interface ExportDiffCsvRequest {
  diff_id: number;
  destination_path: string;
  options?: CsvExportOptions;
}

/** Response payload returned by `export_diff_csv`. */
export interface ExportDiffCsvResponse {
  diff_id: number;
  saved_path: string;
  stats: CsvExportStats;
}

/** Request payload for `preview_diff_csv`. */
export interface PreviewDiffCsvRequest {
  diff_id: number;
  options?: CsvExportOptions;
}

/** Response payload returned by `preview_diff_csv`. */
export interface PreviewDiffCsvResponse {
  diff_id: number;
  csv: string;
  stats: CsvExportStats;
  preview_truncated: boolean;
}

/** Formatting and filtering options for structured JSON diff exports. */
export interface JsonExportOptions {
  /** Pretty-print indented JSON (`true`, default) or emit compact single-line JSON (`false`). */
  pretty?: boolean;
  /** Include top-level `metadata` object (default: `true`). */
  include_metadata?: boolean;
  /** Include top-level `summary` counts and storage impact object (default: `true`). */
  include_summary?: boolean;
  /** Include comparison `warnings` array (default: `true`). */
  include_warnings?: boolean;
  /** Include added files (default: `true`). */
  include_added?: boolean;
  /** Include modified files (default: `true`). */
  include_modified?: boolean;
  /** Include removed files (default: `true`). */
  include_removed?: boolean;
  /** Include errored files (default: `true`). */
  include_errors?: boolean;
  /** Include unchanged files (default: `false`). */
  include_unchanged?: boolean;
  /** Include file hashes (default: `true`). */
  include_hashes?: boolean;
  /** Include file sizes & deltas (default: `true`). */
  include_sizes?: boolean;
  /** Include UTC modification timestamps (default: `true`). */
  include_timestamps?: boolean;
  /** Optional case-insensitive path/filename substring filter. */
  query?: string | null;
  /** Optional case-insensitive extension filter (with or without leading dot). */
  extension?: string | null;
  /** Optional total entry cap (used by preview). */
  max_entries?: number | null;
}

/** Summary counts returned after rendering or writing a JSON diff export. */
export interface JsonExportStats {
  total_entries_written: number;
  added_written: number;
  modified_written: number;
  removed_written: number;
  error_written: number;
  unchanged_written: number;
  truncated_entries: number;
  warnings_written: number;
  bytes_written: number;
}

/** Request payload for `export_diff_json`. */
export interface ExportDiffJsonRequest {
  diff_id: number;
  destination_path: string;
  options?: JsonExportOptions;
}

/** Response payload returned by `export_diff_json`. */
export interface ExportDiffJsonResponse {
  diff_id: number;
  saved_path: string;
  stats: JsonExportStats;
}

/** Request payload for `preview_diff_json`. */
export interface PreviewDiffJsonRequest {
  diff_id: number;
  options?: JsonExportOptions;
}

/** Response payload returned by `preview_diff_json`. */
export interface PreviewDiffJsonResponse {
  diff_id: number;
  json: string;
  stats: JsonExportStats;
  preview_truncated: boolean;
}
