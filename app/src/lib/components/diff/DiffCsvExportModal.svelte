<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import {
    buildSuggestedCsvFileName,
    exportDiffCsv,
    formatDialogError,
    formatExportError,
    isTauriRuntime,
    pickSaveExportFile,
    previewDiffCsv,
  } from "../../api";
  import { getAppStores } from "../../stores";
  import type {
    CsvDelimiter,
    CsvExportOptions,
    CsvExportStats,
    FileStatus,
    LoadedDiffSummary,
  } from "../../types";
  import { getBaseName } from "../../utils/paths";
  import { Badge, Button, Card, RevealInExplorerButton } from "../ui";
  import type { MarkdownExportFilterContext } from "./DiffMarkdownExportModal.svelte";

  interface Props {
    /** Active diff session summary to export. */
    diff: LoadedDiffSummary;
    /** Optional active filter/search context passed from `DiffFileTree`. */
    filterContext?: MarkdownExportFilterContext | null;
    /** Optional callback to return to the unified export format chooser. */
    onChangeFormat?: () => void;
    /** Close callback for the modal. */
    onClose: () => void;
  }

  let { diff, filterContext = null, onChangeFormat, onClose }: Props = $props();

  const { i18n, settings, shortcuts, workspace } = getAppStores();

  const leftName = $derived(
    getBaseName(diff.left_label?.trim() || diff.left_root_name) || diff.left_root_name,
  );
  const rightName = $derived(
    getBaseName(diff.right_label?.trim() || diff.right_root_name) || diff.right_root_name,
  );

  const hasContextFilter = $derived(
    Boolean(filterContext?.query?.trim() || filterContext?.extension?.trim()),
  );
  const contextFilterSummary = $derived.by(() => {
    const parts: string[] = [];
    if (filterContext?.query?.trim()) {
      parts.push(`"${filterContext.query.trim()}"`);
    }
    if (filterContext?.extension?.trim()) {
      parts.push(`.${filterContext.extension.trim().replace(/^\./, "")}`);
    }
    return parts.join(" · ");
  });

  function initialStatusIncluded(status: FileStatus, defaultValue: boolean): boolean {
    const active = filterContext?.statusFilter;
    if (active && active.length > 0) {
      return active.includes(status);
    }
    return defaultValue;
  }

  // Default to semicolon in German locale for seamless Excel opening, comma otherwise.
  let delimiter = $state<CsvDelimiter>(untrack(() => (i18n.locale === "de" ? "semicolon" : "comma")));
  let includeBom = $state(true);
  let includeHeader = $state(true);
  let sanitizeFormulas = $state(true);
  let includeAdded = $state(untrack(() => initialStatusIncluded("added", true)));
  let includeModified = $state(untrack(() => initialStatusIncluded("modified", true)));
  let includeRemoved = $state(untrack(() => initialStatusIncluded("removed", true)));
  let includeErrors = $state(untrack(() => initialStatusIncluded("error", true)));
  let includeUnchanged = $state(untrack(() => initialStatusIncluded("unchanged", false)));
  let includeSizes = $state(true);
  let includeHashes = $state(true);
  let includeTimestamps = $state(true);
  let applyActiveFilter = $state(untrack(() => hasContextFilter));

  let previewCsv = $state("");
  let previewStats = $state<CsvExportStats | null>(null);
  let previewTruncated = $state(false);
  let previewLoading = $state(false);
  let previewError = $state<string | null>(null);
  let copiedPreview = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  let exporting = $state(false);
  let lastSavedPath = $state<string | null>(null);
  let lastSavedStats = $state<CsvExportStats | null>(null);

  let previewDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  let previewEpoch = 0;

  const anyStatusSelected = $derived(
    includeAdded || includeModified || includeRemoved || includeErrors || includeUnchanged,
  );

  const exportOptions = $derived<CsvExportOptions>({
    delimiter,
    include_bom: includeBom,
    include_header: includeHeader,
    sanitize_formulas: sanitizeFormulas,
    include_added: includeAdded,
    include_modified: includeModified,
    include_removed: includeRemoved,
    include_errors: includeErrors,
    include_unchanged: includeUnchanged,
    include_hashes: includeHashes,
    include_sizes: includeSizes,
    include_timestamps: includeTimestamps,
    query: applyActiveFilter && filterContext?.query ? filterContext.query : null,
    extension: applyActiveFilter && filterContext?.extension ? filterContext.extension : null,
  });

  const previewOptionsKey = $derived(JSON.stringify({ diffId: diff.diff_id, ...exportOptions }));

  $effect(() => {
    void previewOptionsKey;

    const { currentDiffId, currentOptions, hasPreview } = untrack(() => ({
      currentDiffId: diff.diff_id,
      currentOptions: { ...exportOptions, max_entries: 60 },
      hasPreview: previewCsv.length > 0,
    }));

    if (!isTauriRuntime()) {
      previewCsv = "";
      previewStats = null;
      previewTruncated = false;
      previewError = null;
      previewLoading = false;
      return;
    }

    const epoch = ++previewEpoch;
    previewError = null;
    if (!hasPreview) {
      previewLoading = true;
    }

    const timer = setTimeout(() => {
      previewDebounceTimer = null;
      previewLoading = true;
      void previewDiffCsv({
        diff_id: currentDiffId,
        options: currentOptions,
      })
        .then((response) => {
          if (epoch !== previewEpoch) {
            return;
          }
          previewCsv = response.csv.replace(/^\uFEFF/, "");
          previewStats = response.stats;
          previewTruncated = response.preview_truncated;
          previewError = null;
        })
        .catch((err) => {
          if (epoch !== previewEpoch) {
            return;
          }
          previewError = formatExportError(err);
        })
        .finally(() => {
          if (epoch === previewEpoch) {
            previewLoading = false;
          }
        });
    }, 120);
    previewDebounceTimer = timer;

    return () => {
      clearTimeout(timer);
      if (previewDebounceTimer === timer) {
        previewDebounceTimer = null;
      }
    };
  });

  async function handleCopyPreview() {
    if (!previewCsv || typeof navigator === "undefined" || !navigator.clipboard) {
      return;
    }
    try {
      await navigator.clipboard.writeText(previewCsv);
      copiedPreview = true;
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
      copyTimer = setTimeout(() => {
        copiedPreview = false;
        copyTimer = null;
      }, 1800);
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.export.copyErrorTitle"),
        message: formatExportError(err),
      });
    }
  }

  async function handleSaveCsv() {
    if (exporting || !isTauriRuntime()) {
      return;
    }
    exporting = true;
    try {
      const dialogResult = await pickSaveExportFile({
        format: "csv",
        title: i18n.t("diff.csvExport.saveDialogTitle"),
        default_directory: settings.settings?.default_save_directory ?? undefined,
        default_file_name: buildSuggestedCsvFileName(
          diff.left_label ?? diff.left_root_name,
          diff.right_label ?? diff.right_root_name,
        ),
        can_create_directories: true,
      });

      if (dialogResult.cancelled || !dialogResult.path) {
        return;
      }

      const response = await exportDiffCsv({
        diff_id: diff.diff_id,
        destination_path: dialogResult.path,
        options: exportOptions,
      });

      lastSavedPath = response.saved_path;
      lastSavedStats = response.stats;

      workspace.notify({
        tone: "success",
        title: i18n.t("diff.csvExport.successTitle"),
        message: i18n.t("diff.csvExport.successMessage", {
          entries: i18n.formatNumber(response.stats.total_entries_written),
          size: i18n.formatBytes(response.stats.bytes_written),
          path: getBaseName(response.saved_path) || response.saved_path,
        }),
      });
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.csvExport.errorTitle"),
        message: formatDialogError(err),
      });
    } finally {
      exporting = false;
    }
  }

  function handleBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget && !exporting) {
      onClose();
    }
  }

  onMount(() => {
    return shortcuts.bind("action.cancel", () => {
      if (!exporting) {
        onClose();
      }
      return true;
    });
  });

  onDestroy(() => {
    previewEpoch += 1;
    if (previewDebounceTimer !== null) {
      clearTimeout(previewDebounceTimer);
    }
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="export-backdrop" onclick={handleBackdropClick}>
  <div
    class="export-modal"
    role="dialog"
    aria-modal="true"
    aria-label={i18n.t("diff.csvExport.modalAria")}
  >
    <Card
      title={i18n.t("diff.csvExport.modalTitle")}
      subtitle={`${leftName} → ${rightName}`}
    >
      {#snippet actions()}
        <div class="header-actions">
          {#if onChangeFormat}
            <Button variant="ghost" size="sm" disabled={exporting} onclick={onChangeFormat}>
              ← {i18n.t("diff.export.changeFormat")}
            </Button>
          {/if}
          <Button variant="ghost" size="sm" disabled={exporting} onclick={onClose}>
            {i18n.t("common.close")}
          </Button>
        </div>
      {/snippet}

      <div class="export-layout">
        <div class="config-column">
          <div class="field-group">
            <span class="field-label">{i18n.t("diff.csvExport.delimiterLabel")}</span>
            <div
              class="segmented is-three"
              role="radiogroup"
              aria-label={i18n.t("diff.csvExport.delimiterLabel")}
            >
              <button
                type="button"
                role="radio"
                class="seg-btn"
                class:is-active={delimiter === "semicolon"}
                aria-checked={delimiter === "semicolon"}
                onclick={() => (delimiter = "semicolon")}
              >
                {i18n.t("diff.csvExport.delimiterSemicolon")}
              </button>
              <button
                type="button"
                role="radio"
                class="seg-btn"
                class:is-active={delimiter === "comma"}
                aria-checked={delimiter === "comma"}
                onclick={() => (delimiter = "comma")}
              >
                {i18n.t("diff.csvExport.delimiterComma")}
              </button>
              <button
                type="button"
                role="radio"
                class="seg-btn"
                class:is-active={delimiter === "tab"}
                aria-checked={delimiter === "tab"}
                onclick={() => (delimiter = "tab")}
              >
                {i18n.t("diff.csvExport.delimiterTab")}
              </button>
            </div>
          </div>

          <div class="field-group">
            <span class="field-label">{i18n.t("diff.export.statusesLabel")}</span>
            <div class="status-pill-grid">
              <button
                type="button"
                class="status-pill tone-added"
                class:is-active={includeAdded}
                aria-pressed={includeAdded}
                onclick={() => (includeAdded = !includeAdded)}
              >
                <span>+ {i18n.t("diff.summary.added")}</span>
                <span class="pill-count mono">{i18n.formatNumber(diff.file_counts.added)}</span>
              </button>
              <button
                type="button"
                class="status-pill tone-modified"
                class:is-active={includeModified}
                aria-pressed={includeModified}
                onclick={() => (includeModified = !includeModified)}
              >
                <span>~ {i18n.t("diff.summary.modified")}</span>
                <span class="pill-count mono">{i18n.formatNumber(diff.file_counts.modified)}</span>
              </button>
              <button
                type="button"
                class="status-pill tone-removed"
                class:is-active={includeRemoved}
                aria-pressed={includeRemoved}
                onclick={() => (includeRemoved = !includeRemoved)}
              >
                <span>− {i18n.t("diff.summary.removed")}</span>
                <span class="pill-count mono">{i18n.formatNumber(diff.file_counts.removed)}</span>
              </button>
              <button
                type="button"
                class="status-pill tone-error"
                class:is-active={includeErrors}
                aria-pressed={includeErrors}
                onclick={() => (includeErrors = !includeErrors)}
              >
                <span>! {i18n.t("diff.summary.error")}</span>
                <span class="pill-count mono">{i18n.formatNumber(diff.file_counts.error)}</span>
              </button>
              <button
                type="button"
                class="status-pill tone-unchanged"
                class:is-active={includeUnchanged}
                aria-pressed={includeUnchanged}
                onclick={() => (includeUnchanged = !includeUnchanged)}
              >
                <span>= {i18n.t("diff.summary.unchanged")}</span>
                <span class="pill-count mono">{i18n.formatNumber(diff.file_counts.unchanged)}</span>
              </button>
            </div>
            {#if !anyStatusSelected}
              <p class="field-hint">{i18n.t("diff.csvExport.noStatusSelectedHint")}</p>
            {/if}
          </div>

          {#if hasContextFilter}
            <div class="filter-box">
              <label class="check-row">
                <input type="checkbox" bind:checked={applyActiveFilter} />
                <span class="check-body">
                  <strong>{i18n.t("diff.export.activeFilterTitle")}</strong>
                  <span class="check-hint">
                    {i18n.t("diff.export.activeFilterHint", { filter: contextFilterSummary })}
                  </span>
                </span>
              </label>
            </div>
          {/if}

          <div class="field-group">
            <span class="field-label">{i18n.t("diff.export.optionsLabel")}</span>
            <div class="checkbox-grid">
              <label class="check-row">
                <input type="checkbox" bind:checked={includeHeader} />
                <span>{i18n.t("diff.csvExport.optHeader")}</span>
              </label>
              <label class="check-row">
                <input type="checkbox" bind:checked={includeBom} />
                <span>{i18n.t("diff.csvExport.optBom")}</span>
              </label>
              <label class="check-row">
                <input type="checkbox" bind:checked={sanitizeFormulas} />
                <span>{i18n.t("diff.csvExport.optSanitizeFormulas")}</span>
              </label>
              <label class="check-row">
                <input type="checkbox" bind:checked={includeSizes} />
                <span>{i18n.t("diff.export.optSizes")}</span>
              </label>
              <label class="check-row">
                <input type="checkbox" bind:checked={includeHashes} />
                <span>{i18n.t("diff.export.optHashes")}</span>
              </label>
              <label class="check-row">
                <input type="checkbox" bind:checked={includeTimestamps} />
                <span>{i18n.t("diff.export.optTimestamps")}</span>
              </label>
            </div>
          </div>
        </div>

        <div class="preview-column">
          <div class="preview-header">
            <div class="preview-heading-row">
              <span class="field-label">{i18n.t("diff.export.previewHeading")}</span>
              {#if previewStats}
                <Badge tone="neutral">
                  {i18n.t("diff.export.previewStats", {
                    entries: i18n.formatNumber(previewStats.total_entries_written),
                    size: i18n.formatBytes(previewStats.bytes_written),
                  })}
                </Badge>
              {/if}
            </div>
            {#if previewCsv}
              <Button variant="ghost" size="sm" onclick={() => void handleCopyPreview()}>
                {copiedPreview
                  ? i18n.t("diff.export.copiedPreview")
                  : i18n.t("diff.export.copyPreview")}
              </Button>
            {/if}
          </div>

          {#if !isTauriRuntime()}
            <div class="preview-state">{i18n.t("diff.export.previewDesktopOnly")}</div>
          {:else if previewError}
            <div class="preview-state is-error" role="alert">{previewError}</div>
          {:else}
            <div class="preview-box" class:is-loading={previewLoading}>
              <pre class="preview-code mono">{previewCsv || i18n.t("diff.export.previewLoading")}</pre>
            </div>
            {#if previewTruncated && previewStats}
              <p class="preview-note">
                {i18n.t("diff.export.previewTruncated", {
                  omitted: i18n.formatNumber(previewStats.truncated_entries),
                })}
              </p>
            {/if}
          {/if}
        </div>
      </div>

      {#if lastSavedPath}
        <div class="saved-banner" role="status">
          <div class="saved-banner-info">
            <span class="saved-banner-label">{i18n.t("diff.export.savedBannerTitle")}</span>
            <code class="saved-banner-path mono" title={lastSavedPath}>{lastSavedPath}</code>
            {#if lastSavedStats}
              <span class="saved-banner-meta mono">
                {i18n.t("diff.export.previewStats", {
                  entries: i18n.formatNumber(lastSavedStats.total_entries_written),
                  size: i18n.formatBytes(lastSavedStats.bytes_written),
                })}
              </span>
            {/if}
          </div>
          <RevealInExplorerButton path={lastSavedPath} variant="button" />
        </div>
      {/if}

      <div class="modal-footer">
        <Button variant="secondary" size="sm" disabled={exporting} onclick={onClose}>
          {i18n.t("common.close")}
        </Button>
        <Button
          variant="primary"
          size="sm"
          disabled={exporting || !isTauriRuntime()}
          onclick={() => void handleSaveCsv()}
        >
          <svg
            class="btn-icon"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
            <polyline points="7 10 12 15 17 10" />
            <line x1="12" x2="12" y1="15" y2="3" />
          </svg>
          <span>
            {exporting ? i18n.t("diff.csvExport.saving") : i18n.t("diff.csvExport.saveAction")}
          </span>
        </Button>
      </div>
    </Card>
  </div>
</div>

<style>
  .export-backdrop {
    position: fixed;
    inset: var(--active-titlebar-height, 0px) 0 0 0;
    z-index: 75;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
    background-color: color-mix(in srgb, var(--bg-canvas) 58%, transparent);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    animation: export-fade-in 140ms ease;
  }

  .export-modal {
    width: 100%;
    max-width: 960px;
    max-height: calc(100vh - var(--active-titlebar-height, 0px) - var(--space-10));
    overflow-y: auto;
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-md);
    animation: export-scale-in 160ms cubic-bezier(0.2, 0, 0, 1);
  }

  .header-actions {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
  }

  .export-layout {
    display: grid;
    grid-template-columns: minmax(280px, 340px) minmax(0, 1fr);
    gap: var(--space-5);
    align-items: start;
  }

  .config-column {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .field-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .field-label {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-secondary);
    letter-spacing: 0.01em;
  }

  .field-hint {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .segmented {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 2px;
    padding: 2px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
  }

  .segmented.is-three {
    grid-template-columns: 1fr;
  }

  .seg-btn {
    padding: 5px 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
    text-align: left;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .seg-btn:hover:not(.is-active) {
    color: var(--text-primary);
  }

  .seg-btn.is-active {
    background-color: var(--bg-surface);
    color: var(--text-primary);
    font-weight: 600;
    box-shadow: var(--shadow-xs);
  }

  .status-pill-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 9px;
    border-radius: var(--radius-full);
    border: 1px solid var(--border-default);
    background-color: var(--bg-subtle);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
    opacity: 0.65;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast),
      opacity var(--transition-fast);
  }

  .status-pill:hover {
    opacity: 0.92;
  }

  .status-pill.is-active {
    opacity: 1;
    font-weight: 600;
  }

  .status-pill.tone-added.is-active {
    background-color: var(--tone-success-bg);
    border-color: var(--tone-success-border);
    color: var(--tone-success);
  }

  .status-pill.tone-modified.is-active {
    background-color: var(--tone-warning-bg);
    border-color: var(--tone-warning-border);
    color: var(--tone-warning);
  }

  .status-pill.tone-removed.is-active,
  .status-pill.tone-error.is-active {
    background-color: var(--tone-danger-bg);
    border-color: var(--tone-danger-border);
    color: var(--tone-danger);
  }

  .status-pill.tone-unchanged.is-active {
    background-color: var(--tone-neutral-bg);
    border-color: var(--tone-neutral-border);
    color: var(--tone-neutral);
  }

  .pill-count {
    font-size: 0.7rem;
    opacity: 0.85;
  }

  .filter-box {
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--accent-border);
    background-color: var(--accent-soft);
  }

  .checkbox-grid {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .check-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    font-size: var(--text-xs);
    color: var(--text-primary);
    cursor: pointer;
    user-select: none;
  }

  .check-row input[type="checkbox"] {
    margin-top: 2px;
    accent-color: var(--accent);
    flex-shrink: 0;
  }

  .check-body {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .check-hint {
    color: var(--text-secondary);
    font-size: 0.72rem;
  }

  .preview-column {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
  }

  .preview-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-height: 28px;
  }

  .preview-heading-row {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .preview-box {
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-canvas);
    max-height: 390px;
    min-height: 260px;
    overflow: auto;
    transition: opacity var(--transition-fast);
  }

  .preview-box.is-loading {
    opacity: 0.65;
  }

  .preview-code {
    margin: 0;
    padding: var(--space-3);
    font-size: 0.74rem;
    line-height: 1.5;
    color: var(--text-primary);
    white-space: pre;
    tab-size: 4;
  }

  .preview-state {
    padding: var(--space-4);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: var(--text-xs);
  }

  .preview-state.is-error {
    border-color: var(--tone-danger-border);
    background-color: var(--tone-danger-bg);
    color: var(--tone-danger);
  }

  .preview-note {
    margin: 0;
    font-size: 0.72rem;
    color: var(--text-muted);
  }

  .saved-banner {
    margin-top: var(--space-4);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--tone-success-border);
    background-color: var(--tone-success-bg);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .saved-banner-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1 1 auto;
  }

  .saved-banner-label {
    font-size: 0.72rem;
    font-weight: 600;
    color: var(--tone-success);
  }

  .saved-banner-path {
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .saved-banner-meta {
    font-size: 0.72rem;
    color: var(--text-secondary);
  }

  .modal-footer {
    margin-top: var(--space-4);
    padding-top: var(--space-3);
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
  }

  .btn-icon {
    width: 14px;
    height: 14px;
    flex-shrink: 0;
  }

  @media (max-width: 780px) {
    .export-layout {
      grid-template-columns: 1fr;
    }

    .preview-box {
      max-height: 240px;
      min-height: 160px;
    }
  }

  @keyframes export-fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes export-scale-in {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.98);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .export-backdrop,
    .export-modal {
      animation: none;
    }
  }
</style>
