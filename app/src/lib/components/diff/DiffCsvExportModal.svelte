<script lang="ts">
  import { onDestroy, untrack } from "svelte";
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
  import { copyToClipboard } from "../../utils/clipboard";
  import { getBaseName } from "../../utils/paths";
  import { Badge, Button } from "../ui";
  import DiffExportModalShell from "./DiffExportModalShell.svelte";
  import DiffExportStatusPills from "./DiffExportStatusPills.svelte";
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
    if (!previewCsv) {
      return;
    }
    const ok = await copyToClipboard(previewCsv);
    if (!ok) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.export.copyErrorTitle"),
        message: i18n.t("diff.export.copyErrorTitle"),
      });
      return;
    }
    copiedPreview = true;
    if (copyTimer !== null) {
      clearTimeout(copyTimer);
    }
    copyTimer = setTimeout(() => {
      copiedPreview = false;
      copyTimer = null;
    }, 1800);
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

<DiffExportModalShell
  ariaLabel={i18n.t("diff.csvExport.modalAria")}
  title={i18n.t("diff.csvExport.modalTitle")}
  subtitle={`${leftName} → ${rightName}`}
  {exporting}
  saveLabel={exporting ? i18n.t("diff.csvExport.saving") : i18n.t("diff.csvExport.saveAction")}
  {lastSavedPath}
  lastSavedMeta={lastSavedStats
    ? i18n.t("diff.export.previewStats", {
        entries: i18n.formatNumber(lastSavedStats.total_entries_written),
        size: i18n.formatBytes(lastSavedStats.bytes_written),
      })
    : null}
  {onClose}
  {onChangeFormat}
  onSave={() => void handleSaveCsv()}
>
  {#snippet config()}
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
      <DiffExportStatusPills
        counts={diff.file_counts}
        bind:includeAdded
        bind:includeModified
        bind:includeRemoved
        bind:includeErrors
        bind:includeUnchanged
      />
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
  {/snippet}

  {#snippet preview()}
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
  {/snippet}
</DiffExportModalShell>

<style>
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

  @media (max-width: 780px) {
    .preview-box {
      max-height: 240px;
      min-height: 160px;
    }
  }
</style>
