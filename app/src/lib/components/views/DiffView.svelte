<script lang="ts">
  import { onMount } from "svelte";
  import {
    closeDiff,
    formatDiffError,
    getDiffStatistics,
    isTauriRuntime,
    type DiffViewMode,
  } from "../../api";
  import { getAppStores } from "../../stores";
  import type { DiffStatistics, FileStatus } from "../../types";
  import { getBaseName } from "../../utils/paths";
  import {
    DiffFileTree,
    DiffHtmlExportModal,
    DiffMarkdownExportModal,
    DiffSummaryBadges,
    SnapshotSelectorBar,
    type MarkdownExportFilterContext,
  } from "../diff";
  import { Badge, Button, Card, EmptyState, SectionHeader } from "../ui";

  const { app, i18n, settings, shortcuts, workspace } = getAppStores();

  let closingDiffId = $state<number | null>(null);
  let statsCache = $state<Record<number, DiffStatistics>>({});
  let modalViewMode = $state<DiffViewMode>("unified");
  let modalInspectorOpen = $state(false);
  let exportDiffId = $state<number | null>(null);
  let exportFilterContext = $state<MarkdownExportFilterContext | null>(null);
  let htmlExportDiffId = $state<number | null>(null);
  let htmlExportFilterContext = $state<MarkdownExportFilterContext | null>(null);
  let statsRequestSeq = 0;

  const activeDiffId = $derived(
    workspace.selectedDiffId ?? workspace.loadedDiffs[0]?.diff_id ?? null,
  );

  const viewingDiffId = $derived(workspace.diffViewingId);

  const viewingDiff = $derived(
    viewingDiffId !== null
      ? (workspace.loadedDiffs.find((diff) => diff.diff_id === viewingDiffId) ?? null)
      : null,
  );

  const exportingDiff = $derived(
    exportDiffId !== null
      ? (workspace.loadedDiffs.find((diff) => diff.diff_id === exportDiffId) ?? null)
      : null,
  );

  const htmlExportingDiff = $derived(
    htmlExportDiffId !== null
      ? (workspace.loadedDiffs.find((diff) => diff.diff_id === htmlExportDiffId) ?? null)
      : null,
  );

  // Keep a loaded diff selected whenever at least one diff session exists.
  $effect(() => {
    if (workspace.selectedDiffId === null && workspace.loadedDiffs.length > 0) {
      workspace.selectDiff(workspace.loadedDiffs[0].diff_id);
    }
  });

  // Clean up cached statistics when diffs are closed.
  $effect(() => {
    const activeIds = new Set(workspace.loadedDiffs.map((diff) => diff.diff_id));
    const cachedIds = Object.keys(statsCache).map(Number);
    if (cachedIds.some((id) => !activeIds.has(id))) {
      const next: Record<number, DiffStatistics> = {};
      for (const id of cachedIds) {
        if (activeIds.has(id)) {
          next[id] = statsCache[id];
        }
      }
      statsCache = next;
    }
  });

  // Load storage delta statistics for loaded diff sessions that aren't cached yet.
  $effect(() => {
    if (!isTauriRuntime()) {
      return;
    }
    const missingIds = workspace.loadedDiffs
      .map((diff) => diff.diff_id)
      .filter((id) => !statsCache[id]);
    if (missingIds.length === 0) {
      return;
    }
    const requestId = ++statsRequestSeq;
    for (const diffId of missingIds) {
      void getDiffStatistics({ diff_id: diffId })
        .then((stats) => {
          if (requestId !== statsRequestSeq) {
            return;
          }
          statsCache = { ...statsCache, [diffId]: stats };
        })
        .catch(() => {
          // Non-fatal: summary badges still render accurately from LoadedDiffSummary.
        });
    }
  });

  function formatNetDelta(netDeltaBytes: number | null | undefined): string | null {
    if (netDeltaBytes === null || netDeltaBytes === undefined) {
      return null;
    }
    if (netDeltaBytes === 0) {
      return `±${i18n.formatBytes(0)}`;
    }
    const sign = netDeltaBytes > 0 ? "+" : "−";
    return `${sign}${i18n.formatBytes(Math.abs(netDeltaBytes))}`;
  }

  function formatSideLabel(label: string | null | undefined, fallback: string): string {
    const raw = label?.trim();
    if (!raw) {
      return fallback;
    }
    return getBaseName(raw) || fallback;
  }

  function openDiffTree(diffId: number) {
    workspace.setDiffViewing(diffId);
  }

  function openDiffTreeWithStatus(diffId: number, status: FileStatus) {
    workspace.updateDiffTreeState(diffId, {
      statusFilter: [status],
      scrollTop: 0,
    });
    if (status === "unchanged" && settings.settings?.diff_hide_unchanged && isTauriRuntime()) {
      void settings.patch({ diff_hide_unchanged: false });
    }
    workspace.setDiffViewing(diffId);
  }

  function openMarkdownExport(diffId: number, context: MarkdownExportFilterContext | null = null) {
    htmlExportDiffId = null;
    htmlExportFilterContext = null;
    exportFilterContext = context;
    exportDiffId = diffId;
  }

  function closeMarkdownExport() {
    exportDiffId = null;
    exportFilterContext = null;
  }

  function openHtmlExport(diffId: number, context: MarkdownExportFilterContext | null = null) {
    exportDiffId = null;
    exportFilterContext = null;
    htmlExportFilterContext = context;
    htmlExportDiffId = diffId;
  }

  function closeHtmlExport() {
    htmlExportDiffId = null;
    htmlExportFilterContext = null;
  }

  function closeDiffTreeModal() {
    modalInspectorOpen = false;
    workspace.setDiffViewing(null);
  }

  function handleTreeBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget) {
      closeDiffTreeModal();
    }
  }

  async function handleCloseDiff(diffId: number) {
    if (closingDiffId !== null || !isTauriRuntime()) {
      return;
    }
    closingDiffId = diffId;
    try {
      await closeDiff(diffId);
      if (exportDiffId === diffId) {
        closeMarkdownExport();
      }
      if (htmlExportDiffId === diffId) {
        closeHtmlExport();
      }
      const nextCache = { ...statsCache };
      delete nextCache[diffId];
      statsCache = nextCache;
      workspace.clearDiffTreeState(diffId);
      await app.refreshStatus();
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.closeErrorTitle"),
        message: formatDiffError(err),
      });
    } finally {
      closingDiffId = null;
    }
  }

  onMount(() => {
    return shortcuts.bind("action.cancel", () => {
      if (exportDiffId !== null || htmlExportDiffId !== null) {
        return false;
      }
      if (workspace.diffViewingId !== null) {
        closeDiffTreeModal();
        return;
      }
      return false;
    });
  });
</script>

<SectionHeader title={i18n.t("diff.title")} description={i18n.t("diff.description")} />

<div class="diff-stack">
  <SnapshotSelectorBar
    onCompared={(diffId, response) => {
      statsCache = { ...statsCache, [diffId]: response.statistics };
    }}
  />

  {#if workspace.loadedDiffs.length > 0}
    <Card
      title={i18n.t("diff.loadedTitle", {
        count: i18n.formatNumber(workspace.loadedDiffs.length),
      })}
      subtitle={i18n.t("diff.loadedSubtitle")}
    >
      <ul class="item-list">
        {#each workspace.loadedDiffs as diff (diff.diff_id)}
          {@const selected = activeDiffId === diff.diff_id}
          {@const leftName = formatSideLabel(diff.left_label, diff.left_root_name)}
          {@const rightName = formatSideLabel(diff.right_label, diff.right_root_name)}
          {@const stats = statsCache[diff.diff_id] ?? null}
          {@const counts = stats?.files ?? diff.file_counts}
          {@const totalFiles =
            counts.added + counts.modified + counts.removed + counts.unchanged + counts.error}
          {@const totalChanges =
            counts.added + counts.modified + counts.removed + counts.error}
          {@const netDelta = stats?.storage.net_delta_bytes ?? null}
          {@const formattedDelta = formatNetDelta(netDelta)}
          <li class="item-row" class:is-selected={selected}>
            <div class="item-top">
              <button
                type="button"
                class="item-select"
                onclick={() => workspace.selectDiff(diff.diff_id)}
              >
                <span class="item-main">
                  <strong
                    class="diff-title"
                    title={`${diff.left_label ?? diff.left_root_name} → ${diff.right_label ?? diff.right_root_name}`}
                  >
                    {leftName} → {rightName}
                  </strong>
                  <span class="item-meta">
                    <span>
                      {i18n.t("diff.summary.totalFiles", {
                        count: i18n.formatNumber(totalFiles),
                      })}
                    </span>
                    <span aria-hidden="true">·</span>
                    <span>
                      {totalChanges > 0
                        ? i18n.t("diff.summary.totalChanges", {
                            count: i18n.formatNumber(totalChanges),
                          })
                        : i18n.t("diff.summary.noChanges")}
                    </span>
                    {#if formattedDelta}
                      <span aria-hidden="true">·</span>
                      <span
                        class="delta-chip mono"
                        class:is-positive={netDelta !== null && netDelta > 0}
                        class:is-negative={netDelta !== null && netDelta < 0}
                      >
                        {formattedDelta}
                      </span>
                    {/if}
                  </span>
                </span>
              </button>

              <div class="row-actions">
                <div class="badges">
                  {#if diff.is_live_comparison}
                    <Badge tone="info" dot>{i18n.t("diff.liveBadge")}</Badge>
                  {/if}
                  {#if diff.is_identical}
                    <Badge tone="success">{i18n.t("diff.identicalBadge")}</Badge>
                  {/if}
                  {#if diff.truncated}
                    <Badge tone="warning">{i18n.t("diff.summary.truncated")}</Badge>
                  {/if}
                  {#if diff.warning_count > 0}
                    <Badge tone="warning">
                      {i18n.t("diff.summary.warningsCount", {
                        count: i18n.formatNumber(diff.warning_count),
                      })}
                    </Badge>
                  {/if}
                </div>

                <Button
                  variant="secondary"
                  size="sm"
                  title={i18n.t("diff.export.triggerTitle")}
                  aria-label={`${i18n.t("diff.export.triggerLabel")} (${leftName} → ${rightName})`}
                  onclick={() => openMarkdownExport(diff.diff_id)}
                >
                  <svg
                    class="view-icon"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.9"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                  >
                    <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                    <polyline points="14 2 14 8 20 8" />
                    <path d="M12 18v-6" />
                    <path d="m9.5 15.5 2.5 2.5 2.5-2.5" />
                  </svg>
                  <span>{i18n.t("diff.export.triggerLabel")}</span>
                </Button>

                <Button
                  variant="secondary"
                  size="sm"
                  title={i18n.t("diff.htmlExport.triggerTitle")}
                  aria-label={`${i18n.t("diff.htmlExport.triggerLabel")} (${leftName} → ${rightName})`}
                  onclick={() => openHtmlExport(diff.diff_id)}
                >
                  <svg
                    class="view-icon"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.9"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                  >
                    <circle cx="12" cy="12" r="10" />
                    <line x1="2" x2="22" y1="12" y2="12" />
                    <path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z" />
                  </svg>
                  <span>{i18n.t("diff.htmlExport.triggerLabel")}</span>
                </Button>

                <Button
                  variant="secondary"
                  size="sm"
                  aria-label={`${i18n.t("diff.viewAction")} (${leftName} → ${rightName})`}
                  onclick={() => openDiffTree(diff.diff_id)}
                >
                  <svg
                    class="view-icon"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.9"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                  >
                    <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z" />
                    <circle cx="12" cy="12" r="3" />
                  </svg>
                  <span>{i18n.t("diff.viewAction")}</span>
                </Button>

                <button
                  type="button"
                  class="close-btn"
                  title={i18n.t("diff.closeDiff")}
                  aria-label={`${i18n.t("diff.closeDiff")} (${leftName} → ${rightName})`}
                  disabled={closingDiffId !== null}
                  onclick={() => void handleCloseDiff(diff.diff_id)}
                >
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                    <line x1="18" x2="6" y1="6" y2="18" />
                    <line x1="6" x2="18" y1="6" y2="18" />
                  </svg>
                </button>
              </div>
            </div>

            <DiffSummaryBadges
              variant="embedded"
              {counts}
              activeStatuses={workspace.diffTreeStates[diff.diff_id]?.statusFilter ?? []}
              onToggleStatus={(status) => openDiffTreeWithStatus(diff.diff_id, status)}
            />
          </li>
        {/each}
      </ul>
    </Card>
  {:else}
    <EmptyState
      title={i18n.t("diff.emptyTitle")}
      description={i18n.t("diff.emptyDescription")}
    />
  {/if}
</div>

{#if viewingDiff && viewingDiffId !== null}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-backdrop" onclick={handleTreeBackdropClick}>
    <div
      class="modal-container is-wide"
      class:is-split={modalViewMode === "side_by_side"}
      class:is-inspected={modalInspectorOpen}
      role="dialog"
      aria-modal="true"
      aria-label={i18n.t("diff.tree.ariaLabel")}
    >
      <DiffFileTree
        diffId={viewingDiffId}
        rootName={viewingDiff.right_root_name || viewingDiff.left_root_name}
        leftRootPath={viewingDiff.left_root_name}
        rightRootPath={viewingDiff.is_live_comparison && viewingDiff.right_label
          ? viewingDiff.right_label
          : viewingDiff.right_root_name}
        leftLabel={formatSideLabel(viewingDiff.left_label, viewingDiff.left_root_name)}
        rightLabel={formatSideLabel(viewingDiff.right_label, viewingDiff.right_root_name)}
        onViewModeChange={(mode) => (modalViewMode = mode)}
        onInspectorOpenChange={(open) => (modalInspectorOpen = open)}
        onExportMarkdown={(ctx) => openMarkdownExport(viewingDiffId, ctx)}
        onExportHtml={(ctx) => openHtmlExport(viewingDiffId, ctx)}
        onClose={closeDiffTreeModal}
      />
    </div>
  </div>
{/if}

{#if exportingDiff}
  <DiffMarkdownExportModal
    diff={exportingDiff}
    filterContext={exportFilterContext}
    onClose={closeMarkdownExport}
  />
{/if}

{#if htmlExportingDiff}
  <DiffHtmlExportModal
    diff={htmlExportingDiff}
    filterContext={htmlExportFilterContext}
    onClose={closeHtmlExport}
  />
{/if}

<style>
  .diff-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .item-list {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .item-row {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast);
  }

  .item-row:hover {
    background-color: var(--bg-hover);
  }

  .item-row.is-selected {
    background-color: var(--accent-soft);
    border-color: var(--accent-border);
  }

  .item-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .item-select {
    flex: 1 1 auto;
    min-width: 0;
    padding: 0;
    border: none;
    background: transparent;
    text-align: left;
  }

  .item-select:focus-visible {
    box-shadow: none;
  }

  .item-main {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .diff-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .item-meta {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .delta-chip {
    font-weight: 600;
  }

  .delta-chip.is-positive {
    color: var(--tone-success);
  }

  .delta-chip.is-negative {
    color: var(--tone-danger);
  }

  .row-actions {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .badges {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .view-icon {
    width: 14px;
    height: 14px;
    flex-shrink: 0;
  }

  .close-btn {
    width: 30px;
    height: 30px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast),
      opacity var(--transition-fast);
  }

  .close-btn:hover:not(:disabled) {
    background-color: var(--tone-danger-bg);
    border-color: var(--tone-danger-border);
    color: var(--tone-danger);
  }

  .close-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .close-btn svg {
    width: 14px;
    height: 14px;
  }

  .modal-backdrop {
    position: fixed;
    inset: var(--active-titlebar-height, 0px) 0 0 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
    background-color: color-mix(in srgb, var(--bg-canvas) 54%, transparent);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    animation: modal-fade-in 150ms ease;
  }

  .modal-container {
    width: 100%;
    max-width: 680px;
    max-height: calc(100vh - var(--active-titlebar-height, 0px) - var(--space-10));
    overflow-y: auto;
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-md);
    animation: modal-scale-in 170ms cubic-bezier(0.2, 0, 0, 1);
  }

  .modal-container.is-wide {
    max-width: 960px;
    transition: max-width var(--transition-base);
  }

  .modal-container.is-inspected {
    max-width: min(1220px, calc(100vw - var(--space-8)));
  }

  .modal-container.is-split {
    max-width: min(1240px, calc(100vw - var(--space-8)));
  }

  .modal-container.is-split.is-inspected {
    max-width: min(1440px, calc(100vw - var(--space-8)));
  }

  @keyframes modal-fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes modal-scale-in {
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
    .modal-backdrop,
    .modal-container {
      animation: none;
    }
  }
</style>
