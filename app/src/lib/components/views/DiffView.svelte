<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import {
    closeDiff,
    formatDiffError,
    getDiffStatistics,
    isTauriRuntime,
    pickSaveSnapshotFile,
    saveLiveDiffSnapshot,
    type DiffViewMode,
  } from "../../api";
  import { getAppStores } from "../../stores";
  import type { DiffExportFormat, DiffStatistics, FileStatus } from "../../types";
  import { getBaseName } from "../../utils/paths";
  import {
    DiffCsvExportModal,
    DiffExportChooserModal,
    DiffFileTree,
    DiffHtmlExportModal,
    DiffJsonExportModal,
    DiffMarkdownExportModal,
    DiffSummaryBadges,
    SnapshotSelectorBar,
    type MarkdownExportFilterContext,
  } from "../diff";
  import { Badge, Button, Card, EmptyState, SectionHeader } from "../ui";

  const { app, i18n, settings, shortcuts, workspace } = getAppStores();

  type ExportModalStep = "choose" | DiffExportFormat;

  let closingDiffId = $state<number | null>(null);
  let savingDiffId = $state<number | null>(null);
  let savingDiffMode = $state<"default" | "pick" | null>(null);
  let statsCache = $state<Record<number, DiffStatistics>>({});

  const defaultSaveDir = $derived(settings.settings?.default_save_directory?.trim() || null);
  let modalViewMode = $state<DiffViewMode>("unified");
  let modalInspectorOpen = $state(false);
  let exportDiffId = $state<number | null>(null);
  let exportStep = $state<ExportModalStep>("choose");
  let exportFilterContext = $state<MarkdownExportFilterContext | null>(null);
  const statsInFlight = new Set<number>();
  let destroyed = false;
  onDestroy(() => {
    destroyed = true;
  });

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
    const cached = untrack(() => statsCache);
    const missingIds = workspace.loadedDiffs
      .map((diff) => diff.diff_id)
      .filter((id) => !cached[id] && !statsInFlight.has(id));
    if (missingIds.length === 0) {
      return;
    }
    for (const diffId of missingIds) {
      statsInFlight.add(diffId);
      void getDiffStatistics({ diff_id: diffId })
        .then((stats) => {
          if (destroyed || !workspace.loadedDiffs.some((d) => d.diff_id === diffId)) {
            return;
          }
          statsCache = { ...statsCache, [diffId]: stats };
        })
        .catch(() => {
          // Non-fatal: summary badges still render accurately from LoadedDiffSummary.
        })
        .finally(() => {
          statsInFlight.delete(diffId);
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

  function openExportFlow(diffId: number, context: MarkdownExportFilterContext | null = null) {
    exportFilterContext = context;
    exportStep = "choose";
    exportDiffId = diffId;
  }

  function closeExportFlow() {
    exportDiffId = null;
    exportStep = "choose";
    exportFilterContext = null;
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

  async function handleSaveLiveSnapshot(
    diffId: number,
    suggestedName: string,
    mode: "default" | "pick",
  ) {
    if (savingDiffId !== null || !isTauriRuntime()) {
      return;
    }

    let folderPath: string | null = null;
    let destinationPath: string | null = null;

    if (mode === "default") {
      folderPath = defaultSaveDir;
      if (!folderPath) {
        return;
      }
    } else {
      const sanitizedBase = suggestedName.replace(/[<>:"/\\|?*]+/g, "_").trim() || "snapshot";
      const result = await pickSaveSnapshotFile({
        title: i18n.t("diff.saveLiveAsAction"),
        default_directory: defaultSaveDir ?? undefined,
        default_file_name: `${sanitizedBase}.hashed`,
        can_create_directories: true,
      });
      if (result.cancelled || !result.path) {
        return;
      }
      destinationPath = result.path;
    }

    savingDiffId = diffId;
    savingDiffMode = mode;
    try {
      const response = await saveLiveDiffSnapshot({
        diff_id: diffId,
        folder_path: folderPath,
        destination_path: destinationPath,
      });
      workspace.notify({
        tone: "success",
        title: i18n.t("diff.saveLiveSuccessTitle"),
        message: i18n.t("diff.saveLiveSuccessMessage", { path: response.saved_path }),
      });
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.saveLiveErrorTitle"),
        message: formatDiffError(err),
      });
    } finally {
      savingDiffId = null;
      savingDiffMode = null;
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
        closeExportFlow();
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
      if (exportDiffId !== null) {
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
      fill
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

                {#if diff.is_live_comparison && diff.has_live_snapshot}
                  {#if defaultSaveDir}
                    <Button
                      variant="primary"
                      size="sm"
                      title={defaultSaveDir}
                      loading={savingDiffId === diff.diff_id && savingDiffMode === "default"}
                      disabled={savingDiffId !== null}
                      onclick={() => void handleSaveLiveSnapshot(diff.diff_id, rightName, "default")}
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
                        <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z" />
                        <polyline points="17 21 17 13 7 13 7 21" />
                        <polyline points="7 3 7 8 15 8" />
                      </svg>
                      <span>{i18n.t("diff.saveLiveAction")}</span>
                    </Button>

                    <Button
                      variant="secondary"
                      size="sm"
                      loading={savingDiffId === diff.diff_id && savingDiffMode === "pick"}
                      disabled={savingDiffId !== null}
                      onclick={() => void handleSaveLiveSnapshot(diff.diff_id, rightName, "pick")}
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
                        <path d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2Z" />
                      </svg>
                      <span>{i18n.t("diff.saveLiveAsAction")}</span>
                    </Button>
                  {:else}
                    <Button
                      variant="primary"
                      size="sm"
                      loading={savingDiffId === diff.diff_id && savingDiffMode === "pick"}
                      disabled={savingDiffId !== null}
                      onclick={() => void handleSaveLiveSnapshot(diff.diff_id, rightName, "pick")}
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
                        <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z" />
                        <polyline points="17 21 17 13 7 13 7 21" />
                        <polyline points="7 3 7 8 15 8" />
                      </svg>
                      <span>{i18n.t("diff.saveLiveAsAction")}</span>
                    </Button>
                  {/if}
                {/if}

                <Button
                  variant="secondary"
                  size="sm"
                  title={i18n.t("diff.exportChooser.triggerTitle")}
                  aria-label={`${i18n.t("diff.exportChooser.triggerLabel")} (${leftName} → ${rightName})`}
                  onclick={() => openExportFlow(diff.diff_id)}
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
                    <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
                    <polyline points="7 10 12 15 17 10" />
                    <line x1="12" x2="12" y1="15" y2="3" />
                  </svg>
                  <span>{i18n.t("diff.exportChooser.triggerLabel")}</span>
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
        onExport={(ctx) => openExportFlow(viewingDiffId, ctx)}
        onClose={closeDiffTreeModal}
      />
    </div>
  </div>
{/if}

{#if exportingDiff}
  {#if exportStep === "choose"}
    <DiffExportChooserModal
      diff={exportingDiff}
      filterContext={exportFilterContext}
      onSelectFormat={(format) => (exportStep = format)}
      onClose={closeExportFlow}
    />
  {:else if exportStep === "markdown"}
    <DiffMarkdownExportModal
      diff={exportingDiff}
      filterContext={exportFilterContext}
      onChangeFormat={() => (exportStep = "choose")}
      onClose={closeExportFlow}
    />
  {:else if exportStep === "html"}
    <DiffHtmlExportModal
      diff={exportingDiff}
      filterContext={exportFilterContext}
      onChangeFormat={() => (exportStep = "choose")}
      onClose={closeExportFlow}
    />
  {:else if exportStep === "csv"}
    <DiffCsvExportModal
      diff={exportingDiff}
      filterContext={exportFilterContext}
      onChangeFormat={() => (exportStep = "choose")}
      onClose={closeExportFlow}
    />
  {:else if exportStep === "json"}
    <DiffJsonExportModal
      diff={exportingDiff}
      filterContext={exportFilterContext}
      onChangeFormat={() => (exportStep = "choose")}
      onClose={closeExportFlow}
    />
  {/if}
{/if}

<style>
  .diff-stack {
    flex: 1 1 auto;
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
    max-width: min(1680px, calc(100vw - var(--space-8)));
    transition: max-width var(--transition-base);
  }

  .modal-container.is-inspected {
    max-width: min(1880px, calc(100vw - var(--space-8)));
  }

  .modal-container.is-split {
    max-width: min(2100px, calc(100vw - var(--space-8)));
  }

  .modal-container.is-split.is-inspected {
    max-width: min(2300px, calc(100vw - var(--space-8)));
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
