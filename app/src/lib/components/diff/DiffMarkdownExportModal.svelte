<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import {
    buildSuggestedMarkdownFileName,
    exportDiffMarkdown,
    formatDialogError,
    formatExportError,
    isTauriRuntime,
    pickSaveExportFile,
    previewDiffMarkdown,
  } from "../../api";
  import { getAppStores } from "../../stores";
  import type {
    FileStatus,
    LoadedDiffSummary,
    MarkdownChangelogOptions,
    MarkdownExportLocale,
    MarkdownExportStats,
  } from "../../types";
  import { copyToClipboard } from "../../utils/clipboard";
  import { getBaseName } from "../../utils/paths";
  import { Badge, Button } from "../ui";
  import DiffExportModalShell from "./DiffExportModalShell.svelte";
  import DiffExportStatusPills from "./DiffExportStatusPills.svelte";

  export interface MarkdownExportFilterContext {
    statusFilter?: FileStatus[];
    query?: string | null;
    extension?: string | null;
  }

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

  const { i18n, settings, workspace } = getAppStores();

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

  let customTitle = $state("");
  let exportLocale = $state<MarkdownExportLocale>(
    untrack(() => (i18n.locale === "de" ? "de" : "en")),
  );
  let includeAdded = $state(untrack(() => initialStatusIncluded("added", true)));
  let includeModified = $state(untrack(() => initialStatusIncluded("modified", true)));
  let includeRemoved = $state(untrack(() => initialStatusIncluded("removed", true)));
  let includeErrors = $state(untrack(() => initialStatusIncluded("error", true)));
  let includeUnchanged = $state(untrack(() => initialStatusIncluded("unchanged", false)));
  let includeStorageSummary = $state(true);
  let includeWarnings = $state(untrack(() => diff.warning_count > 0));
  let includeSizes = $state(true);
  let includeHashes = $state(true);
  let fullHashes = $state(false);
  let includeTimestamps = $state(false);
  let groupByFolder = $state(false);
  let applyActiveFilter = $state(untrack(() => hasContextFilter));

  let previewMarkdown = $state("");
  let previewStats = $state<MarkdownExportStats | null>(null);
  let previewTruncated = $state(false);
  let previewLoading = $state(false);
  let previewError = $state<string | null>(null);
  let copiedPreview = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  let exporting = $state(false);
  let lastSavedPath = $state<string | null>(null);
  let lastSavedStats = $state<MarkdownExportStats | null>(null);

  let previewDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  let previewEpoch = 0;

  const anyStatusSelected = $derived(
    includeAdded || includeModified || includeRemoved || includeErrors || includeUnchanged,
  );

  const exportOptions = $derived<MarkdownChangelogOptions>({
    title: customTitle.trim() ? customTitle.trim() : null,
    locale: exportLocale,
    include_added: includeAdded,
    include_modified: includeModified,
    include_removed: includeRemoved,
    include_errors: includeErrors,
    include_unchanged: includeUnchanged,
    include_hashes: includeHashes,
    full_hashes: includeHashes && fullHashes,
    include_sizes: includeSizes,
    include_timestamps: includeTimestamps,
    include_warnings: includeWarnings && diff.warning_count > 0,
    include_storage_summary: includeStorageSummary,
    group_by_folder: groupByFolder,
    query: applyActiveFilter && filterContext?.query ? filterContext.query : null,
    extension: applyActiveFilter && filterContext?.extension ? filterContext.extension : null,
  });

  const previewOptionsKey = $derived(JSON.stringify({ diffId: diff.diff_id, ...exportOptions }));

  // Keep live Markdown preview in sync with current configuration.
  $effect(() => {
    // Subscribe only to the serialized primitive key so background status polls
    // or new `diff`/`exportOptions` object references with identical values
    // never re-trigger the live preview.
    void previewOptionsKey;

    const { currentDiffId, currentOptions, hasPreview } = untrack(() => ({
      currentDiffId: diff.diff_id,
      currentOptions: { ...exportOptions, max_entries_per_section: 30 },
      hasPreview: previewMarkdown.length > 0,
    }));

    if (!isTauriRuntime()) {
      previewMarkdown = "";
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
      void previewDiffMarkdown({
        diff_id: currentDiffId,
        options: currentOptions,
      })
        .then((response) => {
          if (epoch !== previewEpoch) {
            return;
          }
          previewMarkdown = response.markdown;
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
    if (!previewMarkdown) {
      return;
    }
    const ok = await copyToClipboard(previewMarkdown);
    if (!ok) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.export.copyErrorTitle"),
        message: i18n.t("diff.export.copyErrorMessage"),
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

  async function handleSaveMarkdown() {
    if (exporting || !isTauriRuntime()) {
      return;
    }
    exporting = true;
    try {
      const dialogResult = await pickSaveExportFile({
        format: "markdown",
        title: i18n.t("diff.export.saveDialogTitle"),
        default_directory: settings.settings?.default_save_directory ?? undefined,
        default_file_name: buildSuggestedMarkdownFileName(
          diff.left_label ?? diff.left_root_name,
          diff.right_label ?? diff.right_root_name,
        ),
        can_create_directories: true,
      });

      if (dialogResult.cancelled || !dialogResult.path) {
        return;
      }

      const response = await exportDiffMarkdown({
        diff_id: diff.diff_id,
        destination_path: dialogResult.path,
        options: exportOptions,
      });

      lastSavedPath = response.saved_path;
      lastSavedStats = response.stats;

      workspace.notify({
        tone: "success",
        title: i18n.t("diff.export.successTitle"),
        message: i18n.t("diff.export.successMessage", {
          entries: i18n.formatNumber(response.stats.total_entries_written),
          size: i18n.formatBytes(response.stats.bytes_written),
          path: getBaseName(response.saved_path) || response.saved_path,
        }),
      });
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.export.errorTitle"),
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
  ariaLabel={i18n.t("diff.export.modalAria")}
  title={i18n.t("diff.export.modalTitle")}
  subtitle={`${leftName} → ${rightName}`}
  {exporting}
  saveLabel={exporting ? i18n.t("diff.export.saving") : i18n.t("diff.export.saveAction")}
  {lastSavedPath}
  lastSavedMeta={lastSavedStats
    ? i18n.t("diff.export.previewStats", {
        entries: i18n.formatNumber(lastSavedStats.total_entries_written),
        size: i18n.formatBytes(lastSavedStats.bytes_written),
      })
    : null}
  {onClose}
  {onChangeFormat}
  onSave={() => void handleSaveMarkdown()}
>
  {#snippet config()}
    <div class="field-group">
      <label class="field-label" for="md-export-title">
        {i18n.t("diff.export.titleLabel")}
      </label>
      <input
        id="md-export-title"
        type="text"
        class="text-input"
        bind:value={customTitle}
        placeholder={i18n.t("diff.export.titlePlaceholder", {
          left: leftName,
          right: rightName,
        })}
        autocomplete="off"
      />
    </div>

    <div class="field-group">
      <span class="field-label">{i18n.t("diff.export.languageLabel")}</span>
      <div class="segmented" role="radiogroup" aria-label={i18n.t("diff.export.languageLabel")}>
        <button
          type="button"
          role="radio"
          class="seg-btn"
          class:is-active={exportLocale === "de"}
          aria-checked={exportLocale === "de"}
          onclick={() => (exportLocale = "de")}
        >
          {i18n.t("diff.export.languageDe")}
        </button>
        <button
          type="button"
          role="radio"
          class="seg-btn"
          class:is-active={exportLocale === "en"}
          aria-checked={exportLocale === "en"}
          onclick={() => (exportLocale = "en")}
        >
          {i18n.t("diff.export.languageEn")}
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
        <p class="field-hint">{i18n.t("diff.export.noStatusSelectedHint")}</p>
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
          <input type="checkbox" bind:checked={includeStorageSummary} />
          <span>{i18n.t("diff.export.optStorageSummary")}</span>
        </label>
        <label class="check-row" class:is-disabled={diff.warning_count === 0}>
          <input
            type="checkbox"
            bind:checked={includeWarnings}
            disabled={diff.warning_count === 0}
          />
          <span>
            {i18n.t("diff.export.optWarnings", {
              count: i18n.formatNumber(diff.warning_count),
            })}
          </span>
        </label>
        <label class="check-row">
          <input type="checkbox" bind:checked={includeSizes} />
          <span>{i18n.t("diff.export.optSizes")}</span>
        </label>
        <label class="check-row">
          <input type="checkbox" bind:checked={includeHashes} />
          <span>{i18n.t("diff.export.optHashes")}</span>
        </label>
        <label class="check-row is-indented" class:is-disabled={!includeHashes}>
          <input type="checkbox" bind:checked={fullHashes} disabled={!includeHashes} />
          <span>{i18n.t("diff.export.optFullHashes")}</span>
        </label>
        <label class="check-row">
          <input type="checkbox" bind:checked={includeTimestamps} />
          <span>{i18n.t("diff.export.optTimestamps")}</span>
        </label>
        <label class="check-row">
          <input type="checkbox" bind:checked={groupByFolder} />
          <span>{i18n.t("diff.export.optGroupByFolder")}</span>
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
      {#if previewMarkdown}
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
        <pre class="preview-code mono">{previewMarkdown || i18n.t("diff.export.previewLoading")}</pre>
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

  .text-input {
    width: 100%;
    padding: 7px 10px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-primary);
    font-size: var(--text-sm);
    transition:
      border-color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .text-input:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }

  .segmented {
    display: inline-grid;
    grid-template-columns: 1fr 1fr;
    gap: 2px;
    padding: 2px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
  }

  .seg-btn {
    padding: 5px 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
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

  .check-row.is-indented {
    padding-left: 20px;
  }

  .check-row.is-disabled {
    opacity: 0.5;
    cursor: not-allowed;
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
    tab-size: 2;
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
