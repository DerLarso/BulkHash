<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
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
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="export-backdrop" onclick={handleBackdropClick}>
  <div
    class="export-modal"
    role="dialog"
    aria-modal="true"
    aria-label={i18n.t("diff.htmlExport.modalAria")}
  >
    <Card
      title={i18n.t("diff.htmlExport.modalTitle")}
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
        </div>
      </div>

      {#if lastSavedPath}
        <div class="saved-banner" role="status">
          <div class="saved-banner-info">
            <span class="saved-banner-label">
              {i18n.t("diff.export.savedBannerTitle")}
              {#if lastSavedStats?.encrypted}
                · {i18n.t("diff.htmlExport.encryptedBadge")}
              {/if}
            </span>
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
          disabled={!canExport}
          onclick={() => void handleSaveHtml()}
        >
          {#if encryptReport}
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
              <rect x="3" y="11" width="18" height="11" rx="2" ry="2" />
              <path d="M7 11V7a5 5 0 0 1 10 0v4" />
            </svg>
          {:else}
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
          {/if}
          <span>
            {#if exporting}
              {encryptReport
                ? i18n.t("diff.htmlExport.savingEncrypted")
                : i18n.t("diff.htmlExport.saving")}
            {:else}
              {encryptReport
                ? i18n.t("diff.htmlExport.saveEncryptedAction")
                : i18n.t("diff.htmlExport.saveAction")}
            {/if}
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
    max-width: 1120px;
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
    grid-template-columns: minmax(300px, 370px) minmax(0, 1fr);
    gap: var(--space-5);
    align-items: start;
  }

  .config-column {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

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

  .status-pill.tone-removed.is-active {
    background-color: var(--tone-danger-bg);
    border-color: var(--tone-danger-border);
    color: var(--tone-danger);
  }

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

  @media (max-width: 860px) {
    .export-layout {
      grid-template-columns: 1fr;
    }

    .preview-frame-wrap {
      height: 360px;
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
