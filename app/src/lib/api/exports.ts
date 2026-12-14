import type {
  ExportDiffCsvRequest,
  ExportDiffCsvResponse,
  ExportDiffHtmlRequest,
  ExportDiffHtmlResponse,
  ExportDiffJsonRequest,
  ExportDiffJsonResponse,
  ExportDiffMarkdownRequest,
  ExportDiffMarkdownResponse,
  PreviewDiffCsvRequest,
  PreviewDiffCsvResponse,
  PreviewDiffHtmlRequest,
  PreviewDiffHtmlResponse,
  PreviewDiffJsonRequest,
  PreviewDiffJsonResponse,
  PreviewDiffMarkdownRequest,
  PreviewDiffMarkdownResponse,
} from "../types/export";
import { getBaseName } from "../utils/paths";
import { formatIpcError, invokeIpc } from "./client";

/** Formats an export IPC or runtime error into a clean user-facing message. */
export function formatExportError(err: unknown): string {
  return formatIpcError(err);
}

/** Exports a loaded diff session as a formatted GitHub-Flavored Markdown (`.md`) file on disk. */
export async function exportDiffMarkdown(
  request: ExportDiffMarkdownRequest,
): Promise<ExportDiffMarkdownResponse> {
  return invokeIpc<ExportDiffMarkdownResponse>("export_diff_markdown", { request });
}

/** Renders an in-memory Markdown changelog preview for a loaded diff session. */
export async function previewDiffMarkdown(
  request: PreviewDiffMarkdownRequest,
): Promise<PreviewDiffMarkdownResponse> {
  return invokeIpc<PreviewDiffMarkdownResponse>("preview_diff_markdown", { request });
}

/** Exports a loaded diff session as a standalone, optionally password-encrypted `.html` report. */
export async function exportDiffHtml(
  request: ExportDiffHtmlRequest,
): Promise<ExportDiffHtmlResponse> {
  return invokeIpc<ExportDiffHtmlResponse>("export_diff_html", { request });
}

/** Renders an in-memory standalone HTML report preview for a loaded diff session. */
export async function previewDiffHtml(
  request: PreviewDiffHtmlRequest,
): Promise<PreviewDiffHtmlResponse> {
  return invokeIpc<PreviewDiffHtmlResponse>("preview_diff_html", { request });
}

/** Exports a loaded diff session as an RFC 4180 CSV table (`.csv`) on disk. */
export async function exportDiffCsv(
  request: ExportDiffCsvRequest,
): Promise<ExportDiffCsvResponse> {
  return invokeIpc<ExportDiffCsvResponse>("export_diff_csv", { request });
}

/** Renders an in-memory CSV table preview for a loaded diff session. */
export async function previewDiffCsv(
  request: PreviewDiffCsvRequest,
): Promise<PreviewDiffCsvResponse> {
  return invokeIpc<PreviewDiffCsvResponse>("preview_diff_csv", { request });
}

/** Exports a loaded diff session as a structured JSON dataset (`.json`) on disk. */
export async function exportDiffJson(
  request: ExportDiffJsonRequest,
): Promise<ExportDiffJsonResponse> {
  return invokeIpc<ExportDiffJsonResponse>("export_diff_json", { request });
}

/** Renders an in-memory JSON dataset preview for a loaded diff session. */
export async function previewDiffJson(
  request: PreviewDiffJsonRequest,
): Promise<PreviewDiffJsonResponse> {
  return invokeIpc<PreviewDiffJsonResponse>("preview_diff_json", { request });
}

function sanitizeSlugSegment(raw: string): string {
  const base = getBaseName(raw).replace(/\.hashed$/i, "");
  return base
    .replace(/[^a-zA-Z0-9._-]+/g, "-")
    .replace(/-{2,}/g, "-")
    .replace(/^[._-]+|[._-]+$/g, "")
    .slice(0, 40);
}

/**
 * Builds a clean, cross-platform default filename for saving a Markdown changelog
 * (e.g. `changelog-app-v1-to-app-v2-2026-12-14.md`).
 */
export function buildSuggestedMarkdownFileName(
  leftLabel?: string | null,
  rightLabel?: string | null,
): string {
  const leftSlug = leftLabel ? sanitizeSlugSegment(leftLabel) : "";
  const rightSlug = rightLabel ? sanitizeSlugSegment(rightLabel) : "";
  const today = new Date().toISOString().slice(0, 10);

  if (leftSlug && rightSlug && leftSlug !== rightSlug) {
    return `changelog-${leftSlug}-to-${rightSlug}-${today}.md`;
  }
  const single = rightSlug || leftSlug;
  if (single) {
    return `changelog-${single}-${today}.md`;
  }
  return `changelog-${today}.md`;
}

/**
 * Builds a clean, cross-platform default filename for saving a standalone HTML diff report
 * (e.g. `report-app-v1-to-app-v2-2026-12-14.html`).
 */
export function buildSuggestedHtmlFileName(
  leftLabel?: string | null,
  rightLabel?: string | null,
): string {
  const leftSlug = leftLabel ? sanitizeSlugSegment(leftLabel) : "";
  const rightSlug = rightLabel ? sanitizeSlugSegment(rightLabel) : "";
  const today = new Date().toISOString().slice(0, 10);

  if (leftSlug && rightSlug && leftSlug !== rightSlug) {
    return `report-${leftSlug}-to-${rightSlug}-${today}.html`;
  }
  const single = rightSlug || leftSlug;
  if (single) {
    return `report-${single}-${today}.html`;
  }
  return `report-${today}.html`;
}

function buildSuggestedExportFileName(
  prefix: string,
  extension: string,
  leftLabel?: string | null,
  rightLabel?: string | null,
): string {
  const leftSlug = leftLabel ? sanitizeSlugSegment(leftLabel) : "";
  const rightSlug = rightLabel ? sanitizeSlugSegment(rightLabel) : "";
  const today = new Date().toISOString().slice(0, 10);

  if (leftSlug && rightSlug && leftSlug !== rightSlug) {
    return `${prefix}-${leftSlug}-to-${rightSlug}-${today}.${extension}`;
  }
  const single = rightSlug || leftSlug;
  if (single) {
    return `${prefix}-${single}-${today}.${extension}`;
  }
  return `${prefix}-${today}.${extension}`;
}

/**
 * Builds a clean, cross-platform default filename for saving a CSV diff table
 * (e.g. `diff-app-v1-to-app-v2-2026-12-14.csv`).
 */
export function buildSuggestedCsvFileName(
  leftLabel?: string | null,
  rightLabel?: string | null,
): string {
  return buildSuggestedExportFileName("diff", "csv", leftLabel, rightLabel);
}

/**
 * Builds a clean, cross-platform default filename for saving a JSON diff dataset
 * (e.g. `diff-app-v1-to-app-v2-2026-12-14.json`).
 */
export function buildSuggestedJsonFileName(
  leftLabel?: string | null,
  rightLabel?: string | null,
): string {
  return buildSuggestedExportFileName("diff", "json", leftLabel, rightLabel);
}
