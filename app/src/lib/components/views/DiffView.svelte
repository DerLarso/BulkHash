<script lang="ts">
  import { closeDiff, formatDiffError, getDiffStatistics, isTauriRuntime } from "../../api";
  import { getAppStores } from "../../stores";
  import type { DiffStatistics } from "../../types";
  import { getBaseName } from "../../utils/paths";
  import { DiffSummaryBadges, SnapshotSelectorBar } from "../diff";
  import { Badge, Card, EmptyState, SectionHeader } from "../ui";

  const { app, i18n, workspace } = getAppStores();

  let closingDiffId = $state<number | null>(null);
  let statsCache = $state<Record<number, DiffStatistics>>({});
  let statsRequestSeq = 0;

  const activeDiffId = $derived(
    workspace.selectedDiffId ?? workspace.loadedDiffs[0]?.diff_id ?? null,
  );

  const activeDiff = $derived(
    activeDiffId !== null
      ? (workspace.loadedDiffs.find((diff) => diff.diff_id === activeDiffId) ?? null)
      : null,
  );

  const activeStats = $derived<DiffStatistics | null>(
    activeDiffId !== null ? (statsCache[activeDiffId] ?? null) : null,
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

  // Load storage delta statistics for the currently active diff session.
  $effect(() => {
    const diffId = activeDiffId;
    if (diffId === null || !isTauriRuntime() || statsCache[diffId]) {
      return;
    }
    const requestId = ++statsRequestSeq;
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
  });

  function formatSideLabel(label: string | null | undefined, fallback: string): string {
    const raw = label?.trim();
    if (!raw) {
      return fallback;
    }
    return getBaseName(raw) || fallback;
  }

  async function handleCloseDiff(diffId: number) {
    if (closingDiffId !== null || !isTauriRuntime()) {
      return;
    }
    closingDiffId = diffId;
    try {
      await closeDiff(diffId);
      const nextCache = { ...statsCache };
      delete nextCache[diffId];
      statsCache = nextCache;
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
</script>

<SectionHeader title={i18n.t("diff.title")} description={i18n.t("diff.description")} />

<div class="diff-stack">
  <SnapshotSelectorBar
    onCompared={(diffId, response) => {
      statsCache = { ...statsCache, [diffId]: response.statistics };
    }}
  />

  {#if activeDiff}
    <DiffSummaryBadges
      counts={activeStats?.files ?? activeDiff.file_counts}
      leftLabel={formatSideLabel(activeDiff.left_label, activeDiff.left_root_name)}
      rightLabel={formatSideLabel(activeDiff.right_label, activeDiff.right_root_name)}
      isLiveComparison={activeDiff.is_live_comparison}
      isIdentical={activeDiff.is_identical}
      truncated={activeDiff.truncated}
      warningCount={activeDiff.warning_count}
      netDeltaBytes={activeStats?.storage.net_delta_bytes ?? null}
    />
  {/if}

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
          <li class="item-row" class:is-selected={selected}>
            <button
              type="button"
              class="item-select"
              onclick={() => workspace.selectDiff(diff.diff_id)}
            >
              <span class="item-main">
                <strong class="diff-title" title={`${diff.left_label ?? diff.left_root_name} → ${diff.right_label ?? diff.right_root_name}`}>
                  {leftName} → {rightName}
                </strong>
                <DiffSummaryBadges variant="compact" counts={diff.file_counts} />
              </span>
            </button>
            <div class="row-actions">
              <div class="badges">
                {#if diff.is_live_comparison}
                  <Badge tone="info">{i18n.t("diff.liveBadge")}</Badge>
                {/if}
                {#if diff.is_identical}
                  <Badge tone="success">{i18n.t("diff.identicalBadge")}</Badge>
                {/if}
              </div>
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
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid transparent;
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

  .item-select {
    flex: 1 1 auto;
    min-width: 0;
    padding: var(--space-1) 0;
    border: none;
    background: transparent;
    text-align: left;
  }

  .item-main {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .diff-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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

  .close-btn {
    width: 28px;
    height: 28px;
    padding: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .close-btn:hover:not(:disabled) {
    background-color: var(--bg-active);
    color: var(--text-primary);
  }

  .close-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .close-btn svg {
    width: 14px;
    height: 14px;
  }
</style>
