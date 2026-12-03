<script lang="ts">
  type ChartTone = "accent" | "success" | "info" | "warning";

  interface Props {
    /** Ordered samples from oldest to newest. */
    values: ReadonlyArray<number | null>;
    /** Upper bound of the Y axis (must be > 0). */
    maxValue: number;
    /** Number of seconds spanned by the X axis (default: 60). */
    windowSeconds?: number;
    /** Sampling interval between consecutive points in milliseconds (default: 1000). */
    sampleIntervalMs?: number;
    /** Visual color tone mapped to CSS design tokens. */
    tone?: ChartTone;
    /** Formats a numeric value for Y-axis ticks and hover inspection. */
    formatValue: (value: number) => string;
    /** Label for the right-most X-axis tick (e.g. `"Jetzt"` / `"Now"`). */
    nowLabel: string;
    /** Accessible chart description. */
    ariaLabel: string;
    /** Chart height in CSS pixels (default: 148). */
    height?: number;
  }

  const VIEW_W = 600;
  const VIEW_H = 160;
  const PAD_TOP = 10;
  const PAD_BOTTOM = 6;
  const PLOT_H = VIEW_H - PAD_TOP - PAD_BOTTOM;

  let {
    values,
    maxValue,
    windowSeconds = 60,
    sampleIntervalMs = 1_000,
    tone = "accent",
    formatValue,
    nowLabel,
    ariaLabel,
    height = 148,
  }: Props = $props();

  const uid = $props.id();
  const gradientId = $derived(`metric-fill-${uid}`);

  const safeMax = $derived(maxValue > 0 && Number.isFinite(maxValue) ? maxValue : 1);
  const safeWindow = $derived(Math.max(1, windowSeconds));
  const safeStepSecs = $derived(
    sampleIntervalMs > 0 && Number.isFinite(sampleIntervalMs) ? sampleIntervalMs / 1_000 : 1,
  );

  interface PlotPoint {
    index: number;
    secondsAgo: number;
    value: number;
    x: number;
    y: number;
  }

  const points = $derived.by<PlotPoint[]>(() => {
    const len = values.length;
    if (len === 0) {
      return [];
    }
    const result: PlotPoint[] = [];
    for (let i = 0; i < len; i += 1) {
      const val = values[i];
      if (typeof val !== "number" || !Number.isFinite(val)) {
        continue;
      }
      const secondsAgo = (len - 1 - i) * safeStepSecs;
      if (secondsAgo > safeWindow + 0.001) {
        continue;
      }
      const x = (Math.max(0, safeWindow - secondsAgo) / safeWindow) * VIEW_W;
      const ratio = Math.min(1, Math.max(0, val / safeMax));
      const y = PAD_TOP + (1 - ratio) * PLOT_H;
      result.push({ index: i, secondsAgo, value: val, x, y });
    }
    return result;
  });

  const linePath = $derived.by(() => {
    if (points.length === 0) {
      return "";
    }
    if (points.length === 1) {
      const p = points[0];
      return `M ${Math.max(0, p.x - 4).toFixed(2)} ${p.y.toFixed(2)} L ${p.x.toFixed(2)} ${p.y.toFixed(2)}`;
    }
    return points
      .map((p, idx) => `${idx === 0 ? "M" : "L"} ${p.x.toFixed(2)} ${p.y.toFixed(2)}`)
      .join(" ");
  });

  const areaPath = $derived.by(() => {
    if (points.length === 0) {
      return "";
    }
    const baselineY = (PAD_TOP + PLOT_H).toFixed(2);
    if (points.length === 1) {
      const p = points[0];
      const leftX = Math.max(0, p.x - 4).toFixed(2);
      return `M ${leftX} ${baselineY} L ${leftX} ${p.y.toFixed(2)} L ${p.x.toFixed(2)} ${p.y.toFixed(2)} L ${p.x.toFixed(2)} ${baselineY} Z`;
    }
    const first = points[0];
    const last = points[points.length - 1];
    return `${linePath} L ${last.x.toFixed(2)} ${baselineY} L ${first.x.toFixed(2)} ${baselineY} Z`;
  });

  const latestPoint = $derived(points.length > 0 ? points[points.length - 1] : null);

  let hoverIndex = $state<number | null>(null);

  const hoveredPoint = $derived.by<PlotPoint | null>(() => {
    if (hoverIndex === null || points.length === 0) {
      return null;
    }
    return points.find((p) => p.index === hoverIndex) ?? null;
  });

  const hoverAnchorPercent = $derived(
    hoveredPoint ? Math.min(86, Math.max(14, (hoveredPoint.x / VIEW_W) * 100)) : 50,
  );

  function handlePointerMove(event: PointerEvent) {
    if (points.length === 0) {
      hoverIndex = null;
      return;
    }
    const target = event.currentTarget as HTMLElement;
    const rect = target.getBoundingClientRect();
    if (rect.width <= 0) {
      return;
    }
    const relX = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width)) * VIEW_W;
    let nearest = points[0];
    let minDist = Math.abs(nearest.x - relX);
    for (let i = 1; i < points.length; i += 1) {
      const dist = Math.abs(points[i].x - relX);
      if (dist < minDist) {
        minDist = dist;
        nearest = points[i];
      }
    }
    hoverIndex = nearest.index;
  }

  function handlePointerLeave() {
    hoverIndex = null;
  }

  const midValue = $derived(safeMax / 2);
</script>

<div class="chart-root tone-{tone}">
  <div class="chart-stage" style:height="{height}px">
    <div class="y-ticks" aria-hidden="true">
      <span class="y-tick">{formatValue(safeMax)}</span>
      <span class="y-tick">{formatValue(midValue)}</span>
      <span class="y-tick">{formatValue(0)}</span>
    </div>

    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="plot-area"
      onpointermove={handlePointerMove}
      onpointerleave={handlePointerLeave}
    >
      <svg
        class="chart-svg"
        viewBox="0 0 {VIEW_W} {VIEW_H}"
        preserveAspectRatio="none"
        role="img"
        aria-label={ariaLabel}
      >
        <defs>
          <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stop-color="var(--chart-color)" stop-opacity="0.26" />
            <stop offset="100%" stop-color="var(--chart-color)" stop-opacity="0.01" />
          </linearGradient>
        </defs>

        <!-- Horizontal reference gridlines -->
        <line
          class="grid-line"
          x1="0"
          y1={PAD_TOP}
          x2={VIEW_W}
          y2={PAD_TOP}
          vector-effect="non-scaling-stroke"
        />
        <line
          class="grid-line"
          x1="0"
          y1={PAD_TOP + PLOT_H / 2}
          x2={VIEW_W}
          y2={PAD_TOP + PLOT_H / 2}
          vector-effect="non-scaling-stroke"
        />
        <line
          class="grid-line grid-base"
          x1="0"
          y1={PAD_TOP + PLOT_H}
          x2={VIEW_W}
          y2={PAD_TOP + PLOT_H}
          vector-effect="non-scaling-stroke"
        />

        <!-- Vertical mid-window guide (-30s) -->
        <line
          class="grid-line"
          x1={VIEW_W / 2}
          y1={PAD_TOP}
          x2={VIEW_W / 2}
          y2={PAD_TOP + PLOT_H}
          vector-effect="non-scaling-stroke"
        />

        {#if areaPath}
          <path class="area-path" d={areaPath} fill="url(#{gradientId})" />
        {/if}

        {#if linePath}
          <path
            class="line-path"
            d={linePath}
            fill="none"
            stroke="var(--chart-color)"
            stroke-width="2"
            stroke-linejoin="round"
            stroke-linecap="round"
            vector-effect="non-scaling-stroke"
          />
        {/if}

        {#if hoveredPoint}
          <line
            class="crosshair"
            x1={hoveredPoint.x}
            y1={PAD_TOP}
            x2={hoveredPoint.x}
            y2={PAD_TOP + PLOT_H}
            vector-effect="non-scaling-stroke"
          />
        {/if}
      </svg>

      {#if hoveredPoint}
        <span
          class="point-dot"
          style:left="{(hoveredPoint.x / VIEW_W) * 100}%"
          style:top="{(hoveredPoint.y / VIEW_H) * 100}%"
          aria-hidden="true"
        ></span>
        <div
          class="hover-pill"
          style:left="{hoverAnchorPercent}%"
          aria-hidden="true"
        >
          <span class="hover-time">
            {hoveredPoint.secondsAgo === 0
              ? nowLabel
              : `-${Number(hoveredPoint.secondsAgo.toFixed(1))}s`}
          </span>
          <strong class="hover-val">{formatValue(hoveredPoint.value)}</strong>
        </div>
      {:else if latestPoint}
        <span
          class="point-dot is-live"
          style:left="{(latestPoint.x / VIEW_W) * 100}%"
          style:top="{(latestPoint.y / VIEW_H) * 100}%"
          aria-hidden="true"
        ></span>
      {/if}
    </div>
  </div>

  <div class="x-ticks" aria-hidden="true">
    <span>-{safeWindow}s</span>
    <span>-{Math.round(safeWindow / 2)}s</span>
    <span>{nowLabel}</span>
  </div>
</div>

<style>
  .chart-root {
    --chart-color: var(--accent);
    --chart-y-width: 68px;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    user-select: none;
    -webkit-user-select: none;
  }

  .tone-accent {
    --chart-color: var(--accent);
  }

  .tone-success {
    --chart-color: var(--tone-success);
  }

  .tone-info {
    --chart-color: var(--tone-info);
  }

  .tone-warning {
    --chart-color: var(--tone-warning);
  }

  .chart-stage {
    position: relative;
    display: grid;
    grid-template-columns: var(--chart-y-width) minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    gap: var(--space-3);
    align-items: stretch;
  }

  .y-ticks {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: 4px 0 2px;
    min-width: 0;
    text-align: right;
    font-size: 0.6875rem;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    line-height: 1;
    white-space: nowrap;
  }

  .plot-area {
    position: relative;
    min-width: 0;
    min-height: 0;
    height: 100%;
    border-radius: var(--radius-sm);
    cursor: crosshair;
  }

  .chart-svg {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    height: 100%;
    overflow: visible;
  }

  .grid-line {
    stroke: var(--border-subtle);
    stroke-width: 1;
    stroke-dasharray: 3 4;
  }

  .grid-base {
    stroke-dasharray: none;
    stroke: var(--border-default);
  }

  .crosshair {
    stroke: var(--border-strong);
    stroke-width: 1;
    stroke-dasharray: 3 3;
  }

  .point-dot {
    position: absolute;
    width: 8px;
    height: 8px;
    border-radius: var(--radius-full);
    background-color: var(--chart-color);
    border: 2px solid var(--bg-surface);
    transform: translate(-50%, -50%);
    pointer-events: none;
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--chart-color) 28%, transparent);
  }

  .point-dot.is-live {
    width: 7px;
    height: 7px;
  }

  .hover-pill {
    position: absolute;
    top: 4px;
    transform: translateX(-50%);
    pointer-events: none;
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    padding: 3px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-glass);
    background-color: var(--bg-glass-elevated);
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
    box-shadow: var(--shadow-sm);
    font-size: 0.6875rem;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .hover-time {
    color: var(--text-muted);
  }

  .hover-val {
    color: var(--text-primary);
    font-weight: 600;
  }

  .x-ticks {
    display: flex;
    justify-content: space-between;
    padding-left: calc(var(--chart-y-width) + var(--space-3));
    font-size: 0.6875rem;
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
    line-height: 1;
  }
</style>
