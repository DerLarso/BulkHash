import type {
  ExportDiffHtmlRequest,
  ExportDiffHtmlResponse,
  ExportDiffMarkdownRequest,
  ExportDiffMarkdownResponse,
  PreviewDiffHtmlRequest,
  PreviewDiffHtmlResponse,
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
