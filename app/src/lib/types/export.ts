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
