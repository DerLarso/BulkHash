<script lang="ts">
  import { getAppStores } from "../../stores";
  import type { FileStatus, FileStatusCounts } from "../../types";
  import { Badge } from "../ui";

  type SummaryVariant = "card" | "compact";

  interface Props {
    /** File status counts from `LoadedDiffSummary.file_counts` or `DiffStatistics.files`. */
    counts: FileStatusCounts;
    /** Optional moved/renamed count once backend move detection is enabled (`null` = not tracked). */
    moved?: number | null;
    /** Layout variant: full summary card strip or compact inline pills. */
    variant?: SummaryVariant;
    /** Optional left side display label (used in `card` header). */
    leftLabel?: string | null;
    /** Optional right side display label (used in `card` header). */
    rightLabel?: string | null;
    /** Whether the diff was produced by a live folder comparison. */
    isLiveComparison?: boolean;
    /** Whether both trees are identical. */
    isIdentical?: boolean;
    /** Whether the diff was truncated by a max-depth limit. */
    truncated?: boolean;
    /** Number of compatibility/sanity warnings emitted by the diff. */
    warningCount?: number;
    /** Optional net storage size delta in bytes (`DiffStatistics.storage.net_delta_bytes`). */
    netDeltaBytes?: number | null;
    /** Optional active filter statuses (makes badges interactive when paired with `onToggleStatus`). */
    activeStatuses?: readonly FileStatus[];
    /** Optional click handler to toggle a file status filter directly from a badge. */
    onToggleStatus?: (status: FileStatus) => void;
  }

  let {
    counts,
    moved = null,
    variant = "card",
    leftLabel = null,
    rightLabel = null,
    isLiveComparison = false,
    isIdentical = false,
    truncated = false,
    warningCount = 0,
    netDeltaBytes = null,
    activeStatuses = [],
    onToggleStatus,
  }: Props = $props();

  const { i18n } = getAppStores();

  const movedAvailable = $derived(moved !== null && moved !== undefined);
  const movedValue = $derived(movedAvailable ? moved! : 0);

  const totalFiles = $derived(
    counts.added + counts.modified + counts.removed + counts.unchanged + counts.error,
  );
  const totalChanges = $derived(
    counts.added + counts.modified + counts.removed + movedValue + counts.error,
  );

  const hasHeader = $derived(
    variant === "card" && Boolean(leftLabel || rightLabel || totalFiles > 0),
  );

  const formattedDelta = $derived.by(() => {
    if (netDeltaBytes === null || netDeltaBytes === undefined) {
      return null;
    }
    if (netDeltaBytes === 0) {
      return `±${i18n.formatBytes(0)}`;
    }
    const sign = netDeltaBytes > 0 ? "+" : "−";
    return `${sign}${i18n.formatBytes(Math.abs(netDeltaBytes))}`;
  });

  const deltaTone = $derived.by<"positive" | "negative" | "zero">(() => {
    if (!netDeltaBytes) {
      return "zero";
    }
    return netDeltaBytes > 0 ? "positive" : "negative";
  });

  const distributionSegments = $derived.by(() => {
    if (totalFiles <= 0) {
      return [];
    }
    const items: Array<{ key: string; pct: number; tone: string }> = [
      { key: "added", pct: (counts.added / totalFiles) * 100, tone: "added" },
      { key: "modified", pct: (counts.modified / totalFiles) * 100, tone: "modified" },
      { key: "removed", pct: (counts.removed / totalFiles) * 100, tone: "removed" },
      { key: "moved", pct: (movedValue / totalFiles) * 100, tone: "moved" },
      { key: "error", pct: (counts.error / totalFiles) * 100, tone: "error" },
      { key: "unchanged", pct: (counts.unchanged / totalFiles) * 100, tone: "unchanged" },
    ];
    return items.filter((seg) => seg.pct > 0);
  });

  const activeSet = $derived(new Set<FileStatus>(activeStatuses));
  const isInteractive = $derived(typeof onToggleStatus === "function");

  function isPressed(status: FileStatus): boolean {
    return activeSet.has(status);
  }
</script>

{#if variant === "compact"}
  <div class="compact-strip" aria-label={i18n.t("diff.summary.ariaLabel")}>
    <span class="mini-pill tone-added" class:is-zero={counts.added === 0} title={i18n.t("diff.summary.added")}>
      <span class="mini-sym" aria-hidden="true">+</span>{i18n.formatNumber(counts.added)}
    </span>
    <span class="mini-pill tone-modified" class:is-zero={counts.modified === 0} title={i18n.t("diff.summary.modified")}>
      <span class="mini-sym" aria-hidden="true">~</span>{i18n.formatNumber(counts.modified)}
    </span>
    <span class="mini-pill tone-removed" class:is-zero={counts.removed === 0} title={i18n.t("diff.summary.removed")}>
      <span class="mini-sym" aria-hidden="true">−</span>{i18n.formatNumber(counts.removed)}
    </span>
    {#if movedAvailable && movedValue > 0}
      <span class="mini-pill tone-moved" title={i18n.t("diff.summary.moved")}>
        <span class="mini-sym" aria-hidden="true">→</span>{i18n.formatNumber(movedValue)}
      </span>
    {/if}
    <span class="mini-pill tone-unchanged" class:is-zero={counts.unchanged === 0} title={i18n.t("diff.summary.unchanged")}>
      <span class="mini-sym" aria-hidden="true">=</span>{i18n.formatNumber(counts.unchanged)}
    </span>
    {#if counts.error > 0}
      <span class="mini-pill tone-error" title={i18n.t("diff.summary.error")}>
        <span class="mini-sym" aria-hidden="true">!</span>{i18n.formatNumber(counts.error)}
      </span>
    {/if}
  </div>
{:else}
  <section class="summary-card" aria-label={i18n.t("diff.summary.ariaLabel")}>
    {#if hasHeader}
      <header class="summary-header">
        <div class="summary-heading">
          {#if leftLabel || rightLabel}
            <h2
              class="summary-title"
              title={`${leftLabel ?? ""} → ${rightLabel ?? ""}`}
            >
              <span>{leftLabel ?? "—"}</span>
              <span class="title-arrow" aria-hidden="true">→</span>
              <span>{rightLabel ?? "—"}</span>
            </h2>
          {/if}
          <div class="summary-meta">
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
              <span class="delta-chip delta-{deltaTone} mono">{formattedDelta}</span>
            {/if}
          </div>
        </div>

        <div class="header-tags">
          {#if isLiveComparison}
            <Badge tone="info" dot>{i18n.t("diff.liveBadge")}</Badge>
          {/if}
          {#if isIdentical}
            <Badge tone="success">{i18n.t("diff.identicalBadge")}</Badge>
          {/if}
          {#if truncated}
            <Badge tone="warning">{i18n.t("diff.summary.truncated")}</Badge>
          {/if}
          {#if warningCount > 0}
            <Badge tone="warning">
              {i18n.t("diff.summary.warningsCount", {
                count: i18n.formatNumber(warningCount),
              })}
            </Badge>
          {/if}
        </div>
      </header>
    {/if}

    <div class="badges-grid">
      <!-- + Added (Green) -->
      {#if isInteractive}
        <button
          type="button"
          class="stat-badge tone-added is-interactive"
          class:is-zero={counts.added === 0}
          class:is-active={isPressed("added")}
          aria-pressed={isPressed("added")}
          onclick={() => onToggleStatus?.("added")}
        >
          <span class="stat-symbol" aria-hidden="true">+</span>
          <span class="stat-content">
            <span class="stat-count">{i18n.formatNumber(counts.added)}</span>
            <span class="stat-label">{i18n.t("diff.summary.added")}</span>
          </span>
        </button>
      {:else}
        <div class="stat-badge tone-added" class:is-zero={counts.added === 0}>
          <span class="stat-symbol" aria-hidden="true">+</span>
          <span class="stat-content">
            <span class="stat-count">{i18n.formatNumber(counts.added)}</span>
            <span class="stat-label">{i18n.t("diff.summary.added")}</span>
          </span>
        </div>
      {/if}

      <!-- ~ Modified (Yellow/Amber) -->
      {#if isInteractive}
        <button
          type="button"
          class="stat-badge tone-modified is-interactive"
          class:is-zero={counts.modified === 0}
          class:is-active={isPressed("modified")}
          aria-pressed={isPressed("modified")}
          onclick={() => onToggleStatus?.("modified")}
        >
          <span class="stat-symbol" aria-hidden="true">~</span>
          <span class="stat-content">
            <span class="stat-count">{i18n.formatNumber(counts.modified)}</span>
            <span class="stat-label">{i18n.t("diff.summary.modified")}</span>
          </span>
        </button>
      {:else}
        <div class="stat-badge tone-modified" class:is-zero={counts.modified === 0}>
          <span class="stat-symbol" aria-hidden="true">~</span>
          <span class="stat-content">
            <span class="stat-count">{i18n.formatNumber(counts.modified)}</span>
            <span class="stat-label">{i18n.t("diff.summary.modified")}</span>
          </span>
        </div>
      {/if}

      <!-- - Removed (Red) -->
      {#if isInteractive}
        <button
          type="button"
          class="stat-badge tone-removed is-interactive"
          class:is-zero={counts.removed === 0}
          class:is-active={isPressed("removed")}
          aria-pressed={isPressed("removed")}
          onclick={() => onToggleStatus?.("removed")}
        >
          <span class="stat-symbol" aria-hidden="true">−</span>
          <span class="stat-content">
            <span class="stat-count">{i18n.formatNumber(counts.removed)}</span>
            <span class="stat-label">{i18n.t("diff.summary.removed")}</span>
          </span>
        </button>
      {:else}
        <div class="stat-badge tone-removed" class:is-zero={counts.removed === 0}>
          <span class="stat-symbol" aria-hidden="true">−</span>
          <span class="stat-content">
            <span class="stat-count">{i18n.formatNumber(counts.removed)}</span>
            <span class="stat-label">{i18n.t("diff.summary.removed")}</span>
          </span>
        </div>
      {/if}

      <!-- -> Moved (Blue) -->
      <div
        class="stat-badge tone-moved"
        class:is-zero={movedValue === 0}
        class:is-muted={!movedAvailable}
        title={!movedAvailable ? i18n.t("diff.summary.movedUnavailable") : undefined}
      >
        <span class="stat-symbol" aria-hidden="true">→</span>
        <span class="stat-content">
          <span class="stat-count">{i18n.formatNumber(movedValue)}</span>
          <span class="stat-label">{i18n.t("diff.summary.moved")}</span>
        </span>
      </div>

      <!-- = Unchanged (Gray) -->
      {#if isInteractive}
        <button
          type="button"
          class="stat-badge tone-unchanged is-interactive"
          class:is-zero={counts.unchanged === 0}
          class:is-active={isPressed("unchanged")}
          aria-pressed={isPressed("unchanged")}
          onclick={() => onToggleStatus?.("unchanged")}
        >
          <span class="stat-symbol" aria-hidden="true">=</span>
          <span class="stat-content">
            <span class="stat-count">{i18n.formatNumber(counts.unchanged)}</span>
            <span class="stat-label">{i18n.t("diff.summary.unchanged")}</span>
          </span>
        </button>
      {:else}
        <div class="stat-badge tone-unchanged" class:is-zero={counts.unchanged === 0}>
          <span class="stat-symbol" aria-hidden="true">=</span>
          <span class="stat-content">
            <span class="stat-count">{i18n.formatNumber(counts.unchanged)}</span>
            <span class="stat-label">{i18n.t("diff.summary.unchanged")}</span>
          </span>
        </div>
      {/if}

      <!-- ! Errors (shown whenever scan/hash errors exist) -->
      {#if counts.error > 0}
        {#if isInteractive}
          <button
            type="button"
            class="stat-badge tone-error is-interactive"
            class:is-active={isPressed("error")}
            aria-pressed={isPressed("error")}
            onclick={() => onToggleStatus?.("error")}
          >
            <span class="stat-symbol" aria-hidden="true">!</span>
            <span class="stat-content">
              <span class="stat-count">{i18n.formatNumber(counts.error)}</span>
              <span class="stat-label">{i18n.t("diff.summary.error")}</span>
            </span>
          </button>
        {:else}
          <div class="stat-badge tone-error">
            <span class="stat-symbol" aria-hidden="true">!</span>
            <span class="stat-content">
              <span class="stat-count">{i18n.formatNumber(counts.error)}</span>
              <span class="stat-label">{i18n.t("diff.summary.error")}</span>
            </span>
          </div>
        {/if}
      {/if}
    </div>

    {#if distributionSegments.length > 0}
      <div class="distribution-track" aria-hidden="true">
        {#each distributionSegments as seg (seg.key)}
          <span
            class="distribution-seg seg-{seg.tone}"
            style:width={`${seg.pct}%`}
          ></span>
        {/each}
      </div>
    {/if}
  </section>
{/if}

<style>
  /* ---- Card Variant ---- */
  .summary-card {
    background-color: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-xs);
    padding: var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .summary-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-3);
  }

  .summary-heading {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .summary-title {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    font-size: var(--text-md);
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .title-arrow {
    color: var(--text-muted);
    font-weight: 400;
  }

  .summary-meta {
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

  .delta-positive {
    color: var(--tone-success);
  }

  .delta-negative {
    color: var(--tone-danger);
  }

  .delta-zero {
    color: var(--text-muted);
  }

  .header-tags {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  /* ---- Stat Badge Grid ---- */
  .badges-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(132px, 1fr));
    gap: var(--space-2);
  }

  .stat-badge {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid transparent;
    text-align: left;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      transform var(--transition-fast),
      opacity var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .stat-badge.is-interactive:hover {
    transform: translateY(-1px);
    box-shadow: var(--shadow-xs);
  }

  .stat-badge.is-active {
    box-shadow: var(--focus-ring);
  }

  .stat-badge.is-zero {
    opacity: 0.62;
  }

  .stat-badge.is-muted {
    opacity: 0.48;
  }

  .stat-symbol {
    width: 28px;
    height: 28px;
    border-radius: var(--radius-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-family: var(--font-mono);
    font-size: var(--text-md);
    font-weight: 700;
    line-height: 1;
    flex-shrink: 0;
    background-color: color-mix(in srgb, currentColor 12%, transparent);
  }

  .stat-content {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .stat-count {
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    font-size: var(--text-md);
    font-weight: 700;
    line-height: 1.15;
    color: var(--text-primary);
  }

  .stat-label {
    font-size: var(--text-xs);
    font-weight: 500;
    line-height: 1.2;
    color: currentColor;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* ---- Semantic Tones ---- */
  .tone-added {
    color: var(--tone-success);
    background-color: var(--tone-success-bg);
    border-color: var(--tone-success-border);
  }

  .tone-modified {
    color: var(--tone-warning);
    background-color: var(--tone-warning-bg);
    border-color: var(--tone-warning-border);
  }

  .tone-removed {
    color: var(--tone-danger);
    background-color: var(--tone-danger-bg);
    border-color: var(--tone-danger-border);
  }

  .tone-moved {
    color: var(--tone-info);
    background-color: var(--tone-info-bg);
    border-color: var(--tone-info-border);
  }

  .tone-unchanged {
    color: var(--tone-neutral);
    background-color: var(--tone-neutral-bg);
    border-color: var(--tone-neutral-border);
  }

  .tone-error {
    color: var(--tone-danger);
    background-color: color-mix(in srgb, var(--tone-danger-bg) 85%, var(--bg-surface));
    border-color: var(--tone-danger);
  }

  /* ---- Proportional Distribution Bar ---- */
  .distribution-track {
    display: flex;
    width: 100%;
    height: 5px;
    border-radius: var(--radius-full);
    overflow: hidden;
    background-color: var(--bg-subtle);
    gap: 1px;
  }

  .distribution-seg {
    height: 100%;
    min-width: 3px;
    transition: width var(--transition-base);
  }

  .seg-added {
    background-color: var(--tone-success);
  }

  .seg-modified {
    background-color: var(--tone-warning);
  }

  .seg-removed {
    background-color: var(--tone-danger);
  }

  .seg-moved {
    background-color: var(--tone-info);
  }

  .seg-error {
    background-color: var(--tone-danger);
  }

  .seg-unchanged {
    background-color: var(--border-strong);
  }

  /* ---- Compact Inline Variant ---- */
  .compact-strip {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
  }

  .mini-pill {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 1px 7px;
    border-radius: var(--radius-full);
    border: 1px solid transparent;
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
    font-size: 0.72rem;
    font-weight: 600;
    line-height: 1.4;
    white-space: nowrap;
  }

  .mini-pill.is-zero {
    opacity: 0.52;
  }

  .mini-sym {
    font-weight: 700;
  }

  @media (prefers-reduced-motion: reduce) {
    .stat-badge,
    .distribution-seg {
      transition: none;
    }

    .stat-badge.is-interactive:hover {
      transform: none;
    }
  }
</style>
