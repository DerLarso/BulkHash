<script lang="ts">
  import { formatDiffError, getDiffFileDetail, isTauriRuntime } from "../../api";
  import { getAppStores } from "../../stores";
  import {
    isErroredFileEntry,
    isHashedFileEntry,
    type DiffFileDetailResponse,
    type DiffFileEntry,
    type FileEntry,
    type FileStatus,
  } from "../../types";
  import { isAbsoluteDiskPath } from "../../utils/paths";
  import { FileTypeIcon } from "../explorer";
  import { Badge, RevealInExplorerButton } from "../ui";

  interface Props {
    /** Active backend diff session ID. */
    diffId: number;
    /** Currently selected file entry from the tree or search list. */
    entry: DiffFileEntry;
    /** Optional display label for the left ("Before") side. */
    leftLabel?: string | null;
    /** Optional display label for the right ("After") side. */
    rightLabel?: string | null;
    /** Optional absolute root directory path for the left ("Before") side on disk. */
    leftRootPath?: string | null;
    /** Optional absolute root directory path for the right ("After") side on disk. */
    rightRootPath?: string | null;
    /** Optional close handler to hide the inspector sidebar. */
    onClose?: () => void;
  }

  let {
    diffId,
    entry,
    leftLabel = null,
    rightLabel = null,
    leftRootPath = null,
    rightRootPath = null,
    onClose,
  }: Props = $props();

  const { i18n } = getAppStores();

  let detail = $state<DiffFileDetailResponse | null>(null);
  let loading = $state(false);
  let loadError = $state<string | null>(null);

  let copiedField = $state<"path" | "leftHash" | "rightHash" | null>(null);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;
  let requestSeq = 0;

  $effect(() => {
    return () => {
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
    };
  });

  // Fetch rich backend detail whenever the selected file or diff session changes.
  $effect(() => {
    const id = diffId;
    const relativePath = entry.relative_path;

    if (!isTauriRuntime()) {
      detail = null;
      loading = false;
      loadError = null;
      return;
    }

    const seq = ++requestSeq;
    loading = true;
    loadError = null;
    detail = null;

    void getDiffFileDetail({ diff_id: id, relative_path: relativePath })
      .then((response) => {
        if (seq !== requestSeq) {
          return;
        }
        detail = response;
      })
      .catch((err) => {
        if (seq !== requestSeq) {
          return;
        }
        loadError = formatDiffError(err);
      })
      .finally(() => {
        if (seq === requestSeq) {
          loading = false;
        }
      });
  });

  const activeEntry = $derived<DiffFileEntry>(detail?.entry ?? entry);
  const leftEntry = $derived<FileEntry | null>(activeEntry.left ?? null);
  const rightEntry = $derived<FileEntry | null>(activeEntry.right ?? null);

  const normalizedLeftRoot = $derived(isAbsoluteDiskPath(leftRootPath) ? leftRootPath!.trim() : null);
  const normalizedRightRoot = $derived(
    isAbsoluteDiskPath(rightRootPath) ? rightRootPath!.trim() : null,
  );
  const primaryRevealRoot = $derived.by<string | null>(() => {
    if (activeEntry.presence === "only_left") {
      return normalizedLeftRoot ?? normalizedRightRoot;
    }
    return normalizedRightRoot ?? normalizedLeftRoot;
  });

  const leftSize = $derived<number | null>(leftEntry?.size ?? null);
  const rightSize = $derived<number | null>(rightEntry?.size ?? null);

  const sizeDelta = $derived.by<number | null>(() => {
    if (detail?.size_delta !== undefined) {
      return detail.size_delta;
    }
    if (leftSize !== null && rightSize !== null) {
      return rightSize - leftSize;
    }
    if (leftSize === null && rightSize !== null && activeEntry.presence === "only_right") {
      return rightSize;
    }
    if (leftSize !== null && rightSize === null && activeEntry.presence === "only_left") {
      return -leftSize;
    }
    return null;
  });

  const sizeDeltaPercent = $derived.by<string | null>(() => {
    if (sizeDelta === null || sizeDelta === 0 || leftSize === null || leftSize <= 0 || rightSize === null) {
      return null;
    }
    const pct = (sizeDelta / leftSize) * 100;
    const sign = pct > 0 ? "+" : "−";
    const formatted = i18n.formatNumber(Math.abs(pct), {
      maximumFractionDigits: Math.abs(pct) >= 100 ? 0 : 1,
    });
    return `${sign}${formatted}%`;
  });

  const hashesEqual = $derived.by<boolean | null>(() => {
    if (detail?.hashes_equal !== undefined) {
      return detail.hashes_equal;
    }
    if (leftEntry && rightEntry && isHashedFileEntry(leftEntry) && isHashedFileEntry(rightEntry)) {
      return leftEntry.hash === rightEntry.hash;
    }
    return null;
  });

  const modifiedChanged = $derived.by<boolean | null>(() => {
    if (detail?.modified_changed !== undefined) {
      return detail.modified_changed;
    }
    if (leftEntry?.modified_utc && rightEntry?.modified_utc) {
      return leftEntry.modified_utc !== rightEntry.modified_utc;
    }
    return null;
  });

  const timestampDeltaText = $derived.by<string | null>(() => {
    const leftIso = leftEntry?.modified_utc;
    const rightIso = rightEntry?.modified_utc;
    if (!leftIso || !rightIso) {
      return null;
    }
    const leftMs = Date.parse(leftIso);
    const rightMs = Date.parse(rightIso);
    if (!Number.isFinite(leftMs) || !Number.isFinite(rightMs)) {
      return null;
    }
    const diffMs = rightMs - leftMs;
    if (diffMs === 0) {
      return i18n.t("diff.inspector.unchangedValue");
    }
    const sign = diffMs > 0 ? "+" : "−";
    const absMs = Math.abs(diffMs);
    if (absMs < 1_000) {
      return `${sign}${i18n.formatDurationMs(absMs)}`;
    }
    const totalSeconds = Math.floor(absMs / 1_000);
    if (totalSeconds >= 86_400) {
      const days = Math.floor(totalSeconds / 86_400);
      const hours = Math.floor((totalSeconds % 86_400) / 3_600);
      return hours > 0
        ? `${sign}${i18n.t("diff.inspector.deltaDaysHours", {
            days: i18n.formatNumber(days),
            hours: i18n.formatNumber(hours),
          })}`
        : `${sign}${i18n.t("diff.inspector.deltaDays", {
            days: i18n.formatNumber(days),
          })}`;
    }
    return `${sign}${i18n.formatDurationSeconds(totalSeconds)}`;
  });

  const silentContentChange = $derived(
    Boolean(
      detail?.status_detail.kind === "modified" &&
        detail.status_detail.content_changed &&
        detail.status_detail.modified_changed === false,
    ),
  );

  const isMetadataOnly = $derived(
    detail?.status_detail.kind === "modified"
      ? !detail.status_detail.content_changed
      : activeEntry.outcome === "metadata_changed",
  );

  function statusBadgeTone(status: FileStatus): "success" | "warning" | "danger" | "neutral" {
    switch (status) {
      case "added":
        return "success";
      case "modified":
        return "warning";
      case "removed":
      case "error":
        return "danger";
      default:
        return "neutral";
    }
  }

  function statusIconTone(status: FileStatus): "success" | "warning" | "danger" | "muted" {
    switch (status) {
      case "added":
        return "success";
      case "modified":
        return "warning";
      case "removed":
      case "error":
        return "danger";
      default:
        return "muted";
    }
  }

  function statusLabel(status: FileStatus): string {
    switch (status) {
      case "added":
        return i18n.t("diff.summary.added");
      case "modified":
        return i18n.t("diff.summary.modified");
      case "removed":
        return i18n.t("diff.summary.removed");
      case "error":
        return i18n.t("diff.summary.error");
      default:
        return i18n.t("diff.summary.unchanged");
    }
  }

  function formatDeltaBytes(delta: number): string {
    if (delta === 0) {
      return `±${i18n.formatBytes(0)}`;
    }
    const sign = delta > 0 ? "+" : "−";
    return `${sign}${i18n.formatBytes(Math.abs(delta))}`;
  }

  function formatTimestamp(iso: string | null | undefined): string | null {
    if (!iso) {
      return null;
    }
    return i18n.formatDateTime(iso, {
      dateStyle: "medium",
      timeStyle: "medium",
    });
  }

  async function copyValue(field: "path" | "leftHash" | "rightHash", value: string) {
    if (!value || typeof navigator === "undefined" || !navigator.clipboard) {
      return;
    }
    try {
      await navigator.clipboard.writeText(value);
      copiedField = field;
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
      copyTimer = setTimeout(() => {
        copiedField = null;
        copyTimer = null;
      }, 1_600);
    } catch {
      // Clipboard unavailable.
    }
  }
</script>

<aside class="inspector-panel status-{activeEntry.status}" aria-label={i18n.t("diff.inspector.ariaLabel")}>
  <header class="inspector-header">
    <div class="header-top">
      <div class="file-title-group">
        <FileTypeIcon
          kind="file"
          name={activeEntry.name}
          tone={statusIconTone(activeEntry.status)}
        />
        <h3 class="file-name" title={activeEntry.name}>{activeEntry.name}</h3>
      </div>

      {#if onClose}
        <button
          type="button"
          class="inspector-close-btn"
          title={i18n.t("diff.inspector.close")}
          aria-label={i18n.t("diff.inspector.close")}
          onclick={onClose}
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <line x1="18" x2="6" y1="6" y2="18" />
            <line x1="6" x2="18" y1="6" y2="18" />
          </svg>
        </button>
      {/if}
    </div>

    <div class="path-row">
      <code class="file-path selectable mono" title={activeEntry.relative_path}>
        {activeEntry.relative_path}
      </code>
      {#if primaryRevealRoot}
        <RevealInExplorerButton
          path={primaryRevealRoot}
          relativePath={activeEntry.relative_path}
          variant="chip"
        />
      {/if}
      <button
        type="button"
        class="copy-chip"
        class:is-copied={copiedField === "path"}
        title={i18n.t("diff.inspector.copyPath")}
        aria-label={i18n.t("diff.inspector.copyPath")}
        onclick={() => void copyValue("path", activeEntry.relative_path)}
      >
        {copiedField === "path" ? i18n.t("diff.inspector.copied") : i18n.t("diff.inspector.copy")}
      </button>
    </div>

    <div class="status-tags">
      <Badge tone={statusBadgeTone(activeEntry.status)} dot>
        {statusLabel(activeEntry.status)}
      </Badge>
      {#if isMetadataOnly}
        <Badge tone="warning">{i18n.t("diff.inspector.metadataOnly")}</Badge>
      {:else if activeEntry.status === "modified"}
        <Badge tone="warning">{i18n.t("diff.inspector.contentChanged")}</Badge>
      {/if}
      {#if activeEntry.type_conflict}
        <Badge tone="danger">{i18n.t("diff.tree.typeConflictBadge")}</Badge>
      {/if}
      {#if activeEntry.name_case_differs}
        <Badge tone="info">{i18n.t("diff.tree.caseDiffBadge")}</Badge>
      {/if}
    </div>

    {#if activeEntry.left_name && activeEntry.left_name !== activeEntry.name}
      <p class="case-diff-note mono">
        {activeEntry.left_name} → {activeEntry.name}
      </p>
    {/if}
  </header>

  <div class="inspector-body">
    {#if loadError}
      <div class="inspector-notice is-error" role="alert">
        {loadError}
      </div>
    {/if}

    {#if silentContentChange}
      <div class="inspector-notice is-warning" role="note">
        {i18n.t("diff.inspector.silentChangeWarning")}
      </div>
    {/if}

    <!-- Hash Comparison -->
    <section class="inspector-section" aria-labelledby="inspector-hash-heading">
      <div class="section-head">
        <h4 id="inspector-hash-heading" class="section-title">
          {i18n.t("diff.inspector.hashesTitle")}
        </h4>
        {#if loading && !detail}
          <span class="mini-spinner" aria-hidden="true"></span>
        {:else if hashesEqual === true}
          <Badge tone="success">{i18n.t("diff.inspector.hashesEqual")}</Badge>
        {:else if hashesEqual === false}
          <Badge tone="warning">{i18n.t("diff.inspector.hashesDiffer")}</Badge>
        {/if}
      </div>

      <div class="compare-stack">
        <!-- Before / Old Hash -->
        <div class="side-card is-before" class:is-absent={!leftEntry}>
          <div class="side-card-head">
            <span class="side-tag">
              <span class="side-dot is-before" aria-hidden="true"></span>
              <span>{i18n.t("diff.inspector.oldLabel")}</span>
              {#if leftLabel}
                <span class="side-source" title={leftLabel}>· {leftLabel}</span>
              {/if}
            </span>
            {#if leftEntry}
              <span class="side-actions">
                {#if normalizedLeftRoot}
                  <RevealInExplorerButton
                    path={normalizedLeftRoot}
                    relativePath={activeEntry.relative_path}
                    variant="icon"
                    size="xs"
                  />
                {/if}
                {#if isHashedFileEntry(leftEntry)}
                  <button
                    type="button"
                    class="copy-chip"
                    class:is-copied={copiedField === "leftHash"}
                    onclick={() => void copyValue("leftHash", leftEntry.hash)}
                  >
                    {copiedField === "leftHash"
                      ? i18n.t("diff.inspector.copied")
                      : i18n.t("diff.inspector.copy")}
                  </button>
                {/if}
              </span>
            {/if}
          </div>

          {#if !leftEntry}
            <p class="absent-note">{i18n.t("diff.inspector.notPresent")}</p>
          {:else if isErroredFileEntry(leftEntry)}
            <p class="error-box selectable">{leftEntry.error}</p>
          {:else}
            <code class="hash-value selectable mono">{leftEntry.hash}</code>
          {/if}
        </div>

        <!-- After / New Hash -->
        <div class="side-card is-after" class:is-absent={!rightEntry}>
          <div class="side-card-head">
            <span class="side-tag">
              <span class="side-dot is-after" aria-hidden="true"></span>
              <span>{i18n.t("diff.inspector.newLabel")}</span>
              {#if rightLabel}
                <span class="side-source" title={rightLabel}>· {rightLabel}</span>
              {/if}
            </span>
            {#if rightEntry}
              <span class="side-actions">
                {#if normalizedRightRoot}
                  <RevealInExplorerButton
                    path={normalizedRightRoot}
                    relativePath={activeEntry.relative_path}
                    variant="icon"
                    size="xs"
                  />
                {/if}
                {#if isHashedFileEntry(rightEntry)}
                  <button
                    type="button"
                    class="copy-chip"
                    class:is-copied={copiedField === "rightHash"}
                    onclick={() => void copyValue("rightHash", rightEntry.hash)}
                  >
                    {copiedField === "rightHash"
                      ? i18n.t("diff.inspector.copied")
                      : i18n.t("diff.inspector.copy")}
                  </button>
                {/if}
              </span>
            {/if}
          </div>

          {#if !rightEntry}
            <p class="absent-note">{i18n.t("diff.inspector.notPresent")}</p>
          {:else if isErroredFileEntry(rightEntry)}
            <p class="error-box selectable">{rightEntry.error}</p>
          {:else}
            <code class="hash-value selectable mono">{rightEntry.hash}</code>
          {/if}
        </div>
      </div>
    </section>

    <!-- Size & Size Delta -->
    <section class="inspector-section" aria-labelledby="inspector-size-heading">
      <div class="section-head">
        <h4 id="inspector-size-heading" class="section-title">
          {i18n.t("diff.inspector.sizeTitle")}
        </h4>
        {#if sizeDelta !== null}
          <span
            class="delta-pill mono"
            class:is-positive={sizeDelta > 0}
            class:is-negative={sizeDelta < 0}
            title={i18n.t("diff.inspector.bytesExact", {
              bytes: i18n.formatNumber(sizeDelta),
            })}
          >
            {formatDeltaBytes(sizeDelta)}
            {#if sizeDeltaPercent}
              <span class="delta-pct">({sizeDeltaPercent})</span>
            {/if}
          </span>
        {/if}
      </div>

      <dl class="metric-grid">
        <div class="metric-cell">
          <dt>{i18n.t("diff.tree.beforeLabel")}</dt>
          <dd
            class="mono"
            title={leftSize !== null
              ? i18n.t("diff.inspector.bytesExact", { bytes: i18n.formatNumber(leftSize) })
              : undefined}
          >
            {#if !leftEntry}
              <span class="muted">—</span>
            {:else if leftSize !== null}
              {i18n.formatBytes(leftSize)}
            {:else}
              <span class="muted">{i18n.t("diff.inspector.unavailable")}</span>
            {/if}
          </dd>
        </div>

        <div class="metric-cell">
          <dt>{i18n.t("diff.tree.afterLabel")}</dt>
          <dd
            class="mono"
            title={rightSize !== null
              ? i18n.t("diff.inspector.bytesExact", { bytes: i18n.formatNumber(rightSize) })
              : undefined}
          >
            {#if !rightEntry}
              <span class="muted">—</span>
            {:else if rightSize !== null}
              {i18n.formatBytes(rightSize)}
            {:else}
              <span class="muted">{i18n.t("diff.inspector.unavailable")}</span>
            {/if}
          </dd>
        </div>
      </dl>
    </section>

    <!-- Timestamps -->
    <section class="inspector-section" aria-labelledby="inspector-time-heading">
      <div class="section-head">
        <h4 id="inspector-time-heading" class="section-title">
          {i18n.t("diff.inspector.timestampsTitle")}
        </h4>
        {#if timestampDeltaText}
          <span
            class="delta-pill mono"
            class:is-changed={modifiedChanged === true}
          >
            {timestampDeltaText}
          </span>
        {/if}
      </div>

      <dl class="timestamp-list">
        <div class="timestamp-row">
          <dt>{i18n.t("diff.tree.beforeLabel")}</dt>
          <dd class="mono" title={leftEntry?.modified_utc ?? undefined}>
            {#if !leftEntry}
              <span class="muted">—</span>
            {:else if leftEntry.modified_utc}
              {formatTimestamp(leftEntry.modified_utc)}
            {:else}
              <span class="muted">{i18n.t("diff.inspector.unavailable")}</span>
            {/if}
          </dd>
        </div>

        <div class="timestamp-row">
          <dt>{i18n.t("diff.tree.afterLabel")}</dt>
          <dd class="mono" title={rightEntry?.modified_utc ?? undefined}>
            {#if !rightEntry}
              <span class="muted">—</span>
            {:else if rightEntry.modified_utc}
              {formatTimestamp(rightEntry.modified_utc)}
            {:else}
              <span class="muted">{i18n.t("diff.inspector.unavailable")}</span>
            {/if}
          </dd>
        </div>
      </dl>
    </section>
  </div>
</aside>

<style>
  .inspector-panel {
    display: flex;
    flex-direction: column;
    min-width: 0;
    height: 100%;
    max-height: min(56vh, 520px);
    border: 1px solid var(--border-subtle);
    border-top: 3px solid var(--border-strong);
    border-radius: var(--radius-md);
    background-color: var(--bg-surface);
    overflow: hidden;
  }

  .inspector-panel.status-added {
    border-top-color: var(--tone-success);
  }

  .inspector-panel.status-modified {
    border-top-color: var(--tone-warning);
  }

  .inspector-panel.status-removed,
  .inspector-panel.status-error {
    border-top-color: var(--tone-danger);
  }

  .inspector-header {
    padding: var(--space-3);
    border-bottom: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex-shrink: 0;
  }

  .header-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .file-title-group {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .file-name {
    margin: 0;
    min-width: 0;
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .inspector-close-btn {
    width: 24px;
    height: 24px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    cursor: pointer;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .inspector-close-btn:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .inspector-close-btn:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .inspector-close-btn svg {
    width: 14px;
    height: 14px;
  }

  .path-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }

  .file-path {
    flex: 1 1 auto;
    min-width: 0;
    font-size: 0.72rem;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .status-tags {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .case-diff-note {
    margin: 0;
    font-size: 0.7rem;
    color: var(--tone-info);
    word-break: break-all;
  }

  .inspector-body {
    flex: 1 1 auto;
    overflow-y: auto;
    padding: var(--space-3);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .inspector-notice {
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    font-size: var(--text-xs);
    line-height: 1.4;
  }

  .inspector-notice.is-error {
    background-color: var(--tone-danger-bg);
    border: 1px solid var(--tone-danger-border);
    color: var(--tone-danger);
  }

  .inspector-notice.is-warning {
    background-color: var(--tone-warning-bg);
    border: 1px solid var(--tone-warning-border);
    color: var(--tone-warning);
  }

  .inspector-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-bottom: var(--space-3);
    border-bottom: 1px solid var(--border-subtle);
  }

  .inspector-section:last-child {
    padding-bottom: 0;
    border-bottom: none;
  }

  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .section-title {
    margin: 0;
    font-size: 0.72rem;
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    color: var(--text-muted);
  }

  .compare-stack {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .side-card {
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .side-card.is-absent {
    opacity: 0.65;
  }

  .side-card-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .side-actions {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
  }

  .side-tag {
    min-width: 0;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.72rem;
    font-weight: 600;
    color: var(--text-secondary);
  }

  .side-source {
    font-weight: 400;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .side-dot {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-full);
    flex-shrink: 0;
  }

  .side-dot.is-before {
    background-color: var(--tone-info);
  }

  .side-dot.is-after {
    background-color: var(--accent);
  }

  .hash-value {
    font-size: 0.72rem;
    line-height: 1.45;
    color: var(--text-primary);
    word-break: break-all;
    background-color: var(--bg-canvas);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-sm);
    padding: 5px 7px;
  }

  .absent-note {
    margin: 0;
    font-size: var(--text-xs);
    font-style: italic;
    color: var(--text-muted);
  }

  .error-box {
    margin: 0;
    padding: 6px 8px;
    border-radius: var(--radius-sm);
    background-color: var(--tone-danger-bg);
    border: 1px solid var(--tone-danger-border);
    color: var(--tone-danger);
    font-size: var(--text-xs);
    word-break: break-word;
  }

  .copy-chip {
    padding: 2px 7px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 0.68rem;
    font-weight: 500;
    flex-shrink: 0;
    cursor: pointer;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast);
  }

  .copy-chip:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .copy-chip.is-copied {
    background-color: var(--tone-success-bg);
    border-color: var(--tone-success-border);
    color: var(--tone-success);
  }

  .delta-pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1px 7px;
    border-radius: var(--radius-full);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: 0.72rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .delta-pill.is-positive {
    background-color: var(--tone-success-bg);
    color: var(--tone-success);
  }

  .delta-pill.is-negative {
    background-color: var(--tone-danger-bg);
    color: var(--tone-danger);
  }

  .delta-pill.is-changed {
    background-color: var(--tone-warning-bg);
    color: var(--tone-warning);
  }

  .delta-pct {
    font-weight: 500;
    opacity: 0.85;
  }

  .metric-grid {
    margin: 0;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .metric-cell {
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .metric-cell dt {
    font-size: 0.7rem;
    color: var(--text-muted);
  }

  .metric-cell dd {
    margin: 0;
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    font-variant-numeric: tabular-nums;
  }

  .timestamp-list {
    margin: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .timestamp-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2);
    padding: 6px 9px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
  }

  .timestamp-row dt {
    font-size: 0.72rem;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .timestamp-row dd {
    margin: 0;
    font-size: 0.74rem;
    color: var(--text-primary);
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .muted {
    color: var(--text-muted);
    font-weight: 400;
  }

  .mini-spinner {
    width: 13px;
    height: 13px;
    border-radius: var(--radius-full);
    border: 2px solid var(--border-strong);
    border-right-color: var(--accent);
    animation: inspector-spin 0.7s linear infinite;
    flex-shrink: 0;
  }

  @keyframes inspector-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
