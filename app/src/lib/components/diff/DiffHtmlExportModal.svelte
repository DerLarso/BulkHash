<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import {
    buildSuggestedHtmlFileName,
    exportDiffHtml,
    formatDialogError,
    formatExportError,
    isTauriRuntime,
    pickSaveExportFile,
    previewDiffHtml,
  } from "../../api";
  import { getAppStores } from "../../stores";
  import type {
    FileStatus,
    HtmlExportStats,
    HtmlReportOptions,
    HtmlReportTheme,
    LoadedDiffSummary,
    MarkdownExportLocale,
  } from "../../types";
  import { getBaseName } from "../../utils/paths";
  import { Badge } from "../ui";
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
  let exportLocale = $state<MarkdownExportLocale>(i18n.locale === "de" ? "de" : "en");
  let reportTheme = $state<HtmlReportTheme>(
    untrack(() => {
      const configured = settings.settings?.theme;
      if (configured === "light" || configured === "dark") {
        return configured;
      }
      return "system";
    }),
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

  // Optional AES-256-GCM password encryption state
  let encryptReport = $state(false);
  let password = $state("");
  let confirmPassword = $state("");
  let passwordHint = $state("");
  let showPassword = $state(false);

  let previewHtml = $state("");
  let previewStats = $state<HtmlExportStats | null>(null);
  let previewTruncated = $state(false);
  let previewLoading = $state(false);
  let previewError = $state<string | null>(null);

  let exporting = $state(false);
  let lastSavedPath = $state<string | null>(null);
  let lastSavedStats = $state<HtmlExportStats | null>(null);

  let previewDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  let previewEpoch = 0;

  const anyStatusSelected = $derived(
    includeAdded || includeModified || includeRemoved || includeErrors || includeUnchanged,
  );

  const passwordStrength = $derived.by((): "weak" | "medium" | "strong" | null => {
    if (!encryptReport || !password) {
      return null;
    }
    let score = 0;
    if (password.length >= 8) score += 1;
    if (password.length >= 14) score += 1;
    if (/[a-z]/.test(password) && /[A-Z]/.test(password)) score += 1;
    if (/\d/.test(password)) score += 1;
    if (/[^a-zA-Z0-9]/.test(password)) score += 1;
    if (score >= 4) return "strong";
    if (score >= 2) return "medium";
    return "weak";
  });

  const passwordValidationError = $derived.by((): string | null => {
    if (!encryptReport) {
      return null;
    }
    if (!password) {
      return i18n.t("diff.htmlExport.passwordEmpty");
    }
    if (password !== confirmPassword) {
      return i18n.t("diff.htmlExport.passwordMismatch");
    }
    return null;
  });

  const canExport = $derived(
    !exporting && isTauriRuntime() && (!encryptReport || passwordValidationError === null),
  );

  const baseReportOptions = $derived<HtmlReportOptions>({
    title: customTitle.trim() ? customTitle.trim() : null,
    locale: exportLocale,
    theme: reportTheme,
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

  // Intentionally excludes password fields so typing credentials never re-renders the preview.
  const previewOptionsKey = $derived(
    JSON.stringify({ diffId: diff.diff_id, ...baseReportOptions }),
  );

  // Keep live interactive HTML preview synced strictly with configuration changes.
  $effect(() => {
    void previewOptionsKey;

    const { currentDiffId, currentOptions, hasPreview } = untrack(() => ({
      currentDiffId: diff.diff_id,
      currentOptions: { ...baseReportOptions, max_entries_per_section: 40 },
      hasPreview: previewHtml.length > 0,
    }));

    if (!isTauriRuntime()) {
      previewHtml = "";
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
      void previewDiffHtml({
        diff_id: currentDiffId,
        options: currentOptions,
      })
        .then((response) => {
          if (epoch !== previewEpoch) {
            return;
          }
          previewHtml = response.html;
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
    }, 140);
    previewDebounceTimer = timer;

    return () => {
      clearTimeout(timer);
      if (previewDebounceTimer === timer) {
        previewDebounceTimer = null;
      }
    };
  });

  async function handleSaveHtml() {
    if (!canExport) {
      return;
    }
    exporting = true;
    try {
      const dialogResult = await pickSaveExportFile({
        format: "html",
        title: i18n.t("diff.htmlExport.saveDialogTitle"),
        default_directory: settings.settings?.default_save_directory ?? undefined,
        default_file_name: buildSuggestedHtmlFileName(
          diff.left_label ?? diff.left_root_name,
          diff.right_label ?? diff.right_root_name,
        ),
        can_create_directories: true,
      });

      if (dialogResult.cancelled || !dialogResult.path) {
        return;
      }

      const finalOptions: HtmlReportOptions = {
        ...baseReportOptions,
        password: encryptReport ? password : null,
        password_hint: encryptReport && passwordHint.trim() ? passwordHint.trim() : null,
      };

      const response = await exportDiffHtml({
        diff_id: diff.diff_id,
        destination_path: dialogResult.path,
        options: finalOptions,
      });

      lastSavedPath = response.saved_path;
      lastSavedStats = response.stats;

      workspace.notify({
        tone: "success",
        title: response.stats.encrypted
          ? i18n.t("diff.htmlExport.successEncryptedTitle")
          : i18n.t("diff.htmlExport.successTitle"),
        message: i18n.t("diff.htmlExport.successMessage", {
          entries: i18n.formatNumber(response.stats.total_entries_written),
          size: i18n.formatBytes(response.stats.bytes_written),
          path: getBaseName(response.saved_path) || response.saved_path,
        }),
      });
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.htmlExport.errorTitle"),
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
  });
</script>

<DiffExportModalShell
  ariaLabel={i18n.t("diff.htmlExport.modalAria")}
  title={i18n.t("diff.htmlExport.modalTitle")}
  subtitle={`${leftName} → ${rightName}`}
  {exporting}
  saveDisabled={!canExport}
  saveIcon={encryptReport ? "lock" : "download"}
  saveLabel={exporting
    ? encryptReport
      ? i18n.t("diff.htmlExport.savingEncrypted")
      : i18n.t("diff.htmlExport.saving")
    : encryptReport
      ? i18n.t("diff.htmlExport.saveEncryptedAction")
      : i18n.t("diff.htmlExport.saveAction")}
  {lastSavedPath}
  lastSavedTitleSuffix={lastSavedStats?.encrypted
    ? i18n.t("diff.htmlExport.encryptedBadge")
    : null}
  lastSavedMeta={lastSavedStats
    ? i18n.t("diff.export.previewStats", {
        entries: i18n.formatNumber(lastSavedStats.total_entries_written),
        size: i18n.formatBytes(lastSavedStats.bytes_written),
      })
    : null}
  maxWidth={1120}
  {onClose}
  {onChangeFormat}
  onSave={() => void handleSaveHtml()}
>
  {#snippet config()}
    <div class="field-group">
            <label class="field-label" for="html-export-title">
              {i18n.t("diff.export.titleLabel")}
            </label>
            <input
              id="html-export-title"
              type="text"
              class="text-input"
              bind:value={customTitle}
              placeholder={i18n.t("diff.htmlExport.titlePlaceholder", {
                left: leftName,
                right: rightName,
              })}
              autocomplete="off"
            />
          </div>

          <div class="inline-pair">
            <div class="field-group">
              <span class="field-label">{i18n.t("diff.htmlExport.languageLabel")}</span>
              <div
                class="segmented cols-2"
                role="radiogroup"
                aria-label={i18n.t("diff.htmlExport.languageLabel")}
              >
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
              <span class="field-label">{i18n.t("diff.htmlExport.themeLabel")}</span>
              <div
                class="segmented cols-3"
                role="radiogroup"
                aria-label={i18n.t("diff.htmlExport.themeLabel")}
              >
                <button
                  type="button"
                  role="radio"
                  class="seg-btn"
                  class:is-active={reportTheme === "system"}
                  aria-checked={reportTheme === "system"}
                  onclick={() => (reportTheme = "system")}
                >
                  {i18n.t("diff.htmlExport.themeSystem")}
                </button>
                <button
                  type="button"
                  role="radio"
                  class="seg-btn"
                  class:is-active={reportTheme === "light"}
                  aria-checked={reportTheme === "light"}
                  onclick={() => (reportTheme = "light")}
                >
                  {i18n.t("diff.htmlExport.themeLight")}
                </button>
                <button
                  type="button"
                  role="radio"
                  class="seg-btn"
                  class:is-active={reportTheme === "dark"}
                  aria-checked={reportTheme === "dark"}
                  onclick={() => (reportTheme = "dark")}
                >
                  {i18n.t("diff.htmlExport.themeDark")}
                </button>
              </div>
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
                <span>{i18n.t("diff.htmlExport.optGroupByFolder")}</span>
              </label>
            </div>
          </div>

          <div class="encryption-box" class:is-enabled={encryptReport}>
            <div class="encryption-header">
              <label class="check-row">
                <input type="checkbox" bind:checked={encryptReport} />
                <span class="check-body">
                  <strong class="enc-title">
                    <svg
                      class="lock-icon"
                      viewBox="0 0 24 24"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="2"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                      aria-hidden="true"
                    >
                      <rect x="3" y="11" width="18" height="11" rx="2" ry="2" />
                      <path d="M7 11V7a5 5 0 0 1 10 0v4" />
                    </svg>
                    {i18n.t("diff.htmlExport.encryptToggle")}
                  </strong>
                  <span class="check-hint">{i18n.t("diff.htmlExport.encryptHint")}</span>
                </span>
              </label>
            </div>

            {#if encryptReport}
              <div class="encryption-fields">
                <div class="field-group">
                  <div class="pw-label-row">
                    <label class="field-label" for="html-export-password">
                      {i18n.t("diff.htmlExport.passwordLabel")}
                    </label>
                    {#if passwordStrength}
                      <span class="strength-pill is-{passwordStrength}">
                        {passwordStrength === "strong"
                          ? i18n.t("diff.htmlExport.strengthStrong")
                          : passwordStrength === "medium"
                            ? i18n.t("diff.htmlExport.strengthMedium")
                            : i18n.t("diff.htmlExport.strengthWeak")}
                      </span>
                    {/if}
                  </div>
                  <div class="pw-input-wrap">
                    <input
                      id="html-export-password"
                      type={showPassword ? "text" : "password"}
                      class="text-input has-toggle"
                      bind:value={password}
                      placeholder={i18n.t("diff.htmlExport.passwordPlaceholder")}
                      autocomplete="new-password"
                    />
                    <button
                      type="button"
                      class="pw-toggle-btn"
                      onclick={() => (showPassword = !showPassword)}
                    >
                      {showPassword
                        ? i18n.t("diff.htmlExport.hidePassword")
                        : i18n.t("diff.htmlExport.showPassword")}
                    </button>
                  </div>
                </div>

                <div class="field-group">
                  <label class="field-label" for="html-export-password-confirm">
                    {i18n.t("diff.htmlExport.passwordConfirmLabel")}
                  </label>
                  <input
                    id="html-export-password-confirm"
                    type={showPassword ? "text" : "password"}
                    class="text-input"
                    bind:value={confirmPassword}
                    placeholder={i18n.t("diff.htmlExport.passwordConfirmPlaceholder")}
                    autocomplete="new-password"
                  />
                </div>

                <div class="field-group">
                  <label class="field-label" for="html-export-password-hint">
                    {i18n.t("diff.htmlExport.passwordHintLabel")}
                  </label>
                  <input
                    id="html-export-password-hint"
                    type="text"
                    class="text-input"
                    bind:value={passwordHint}
                    placeholder={i18n.t("diff.htmlExport.passwordHintPlaceholder")}
                    autocomplete="off"
                  />
                </div>

                {#if passwordValidationError && (password.length > 0 || confirmPassword.length > 0)}
                  <p class="pw-error" role="alert">{passwordValidationError}</p>
                {/if}
              </div>
            {/if}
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
              {#if encryptReport}
                <Badge tone="success">{i18n.t("diff.htmlExport.encryptedBadge")}</Badge>
              {/if}
            </div>
          </div>

          {#if encryptReport}
            <div class="preview-enc-notice" role="note">
              {i18n.t("diff.htmlExport.encryptedPreviewNotice")}
            </div>
          {/if}

          {#if !isTauriRuntime()}
            <div class="preview-state">{i18n.t("diff.export.previewDesktopOnly")}</div>
          {:else if previewError}
            <div class="preview-state is-error" role="alert">{previewError}</div>
          {:else}
            <div class="preview-frame-wrap" class:is-loading={previewLoading}>
              {#if previewHtml}
                <iframe
                  class="preview-frame"
                  title={i18n.t("diff.htmlExport.previewTitle")}
                  sandbox="allow-scripts"
                  srcdoc={previewHtml}
                ></iframe>
              {:else}
                <div class="preview-placeholder">{i18n.t("diff.export.previewLoading")}</div>
              {/if}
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
  .inline-pair {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-3);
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

  .text-input.has-toggle {
    padding-right: 76px;
  }

  .text-input:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }

  .segmented {
    display: inline-grid;
    gap: 2px;
    padding: 2px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
  }

  .segmented.cols-2 {
    grid-template-columns: repeat(2, 1fr);
  }

  .segmented.cols-3 {
    grid-template-columns: repeat(3, 1fr);
  }

  .seg-btn {
    padding: 5px 8px;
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
    line-height: 1.4;
  }

  .encryption-box {
    padding: var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background-color: var(--bg-subtle);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    transition:
      border-color var(--transition-fast),
      background-color var(--transition-fast);
  }

  .encryption-box.is-enabled {
    border-color: var(--tone-success-border);
    background-color: color-mix(in srgb, var(--tone-success-bg) 55%, var(--bg-surface));
  }

  .enc-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .lock-icon {
    width: 13px;
    height: 13px;
    flex-shrink: 0;
  }

  .encryption-fields {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding-top: var(--space-2);
    border-top: 1px solid var(--border-subtle);
  }

  .pw-label-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .strength-pill {
    font-size: 0.68rem;
    font-weight: 700;
    padding: 1px 7px;
    border-radius: var(--radius-full);
  }

  .strength-pill.is-weak {
    background-color: var(--tone-danger-bg);
    color: var(--tone-danger);
  }

  .strength-pill.is-medium {
    background-color: var(--tone-warning-bg);
    color: var(--tone-warning);
  }

  .strength-pill.is-strong {
    background-color: var(--tone-success-bg);
    color: var(--tone-success);
  }

  .pw-input-wrap {
    position: relative;
  }

  .pw-toggle-btn {
    position: absolute;
    right: 6px;
    top: 50%;
    transform: translateY(-50%);
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: 0.72rem;
    font-weight: 600;
    padding: 3px 6px;
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  .pw-toggle-btn:hover {
    color: var(--text-primary);
    background-color: var(--bg-hover);
  }

  .pw-error {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--tone-danger);
    font-weight: 500;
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

  .preview-enc-notice {
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--tone-success-border);
    background-color: var(--tone-success-bg);
    color: var(--tone-success);
    font-size: 0.74rem;
    line-height: 1.4;
  }

  .preview-frame-wrap {
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-canvas);
    overflow: hidden;
    height: 520px;
    transition: opacity var(--transition-fast);
  }

  .preview-frame-wrap.is-loading {
    opacity: 0.65;
  }

  .preview-frame {
    width: 100%;
    height: 100%;
    border: none;
    display: block;
    background: transparent;
  }

  .preview-placeholder {
    padding: var(--space-4);
    font-size: var(--text-xs);
    color: var(--text-muted);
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

  @media (max-width: 860px) {
    .preview-frame-wrap {
      height: 360px;
    }
  }
</style>
