<script lang="ts">
  import { onMount } from "svelte";
  import type { MetricPoint } from "../../stores";

  type ChartTone = "accent" | "success" | "info" | "warning";

  interface Props {
    /** Timestamped samples ordered oldest to newest. */
    points: ReadonlyArray<MetricPoint>;
    /** Upper bound of the Y axis (must be > 0). */
    maxValue: number;
    /** Number of seconds spanned by the X axis (default: 60). */
    windowSeconds?: number;
    /** Sampling interval between consecutive points in milliseconds (default: 500). */
    sampleIntervalMs?: number;
    /** Freezes smooth scrolling when `true`. */
    paused?: boolean;
    /** Visual color tone mapped to CSS design tokens. */
    tone?: ChartTone;
    /** Formats a numeric value for Y-axis ticks and hover inspection. */
    formatValue: (value: number) => string;
    /** Label for the right-most X-axis tick (e.g. `"Jetzt"` / `"Now"`). */
    nowLabel: string;
    /** Accessible chart description. */
    ariaLabel: string;
    /** Chart height in CSS pixels (default: 136). */
    height?: number;
  }

  // Visible plot spans 600 SVG units (= windowSeconds).
  // Extra 20 units (= 2.0s at 60s window) hold the incoming lookahead segment inside
  // the SVG layer bounds so compositor `translate3d` scrolling never clips prematurely.
  const VIEW_W = 600;
  const LOOKAHEAD_W = 20;
  const TRACK_W = VIEW_W + LOOKAHEAD_W;
  const TRACK_WIDTH_PCT = (TRACK_W / VIEW_W) * 100;
  const VIEW_H = 160;
  const PAD_TOP = 10;
  const PAD_BOTTOM = 6;
  const PLOT_H = VIEW_H - PAD_TOP - PAD_BOTTOM;
  const TARGET_FPS = 30;

  let {
    points,
    maxValue,
    windowSeconds = 60,
    sampleIntervalMs = 500,
    paused = false,
    tone = "accent",
    formatValue,
    nowLabel,
    ariaLabel,
    height = 136,
  }: Props = $props();

  const uid = $props.id();
  const gradientId = $derived(`metric-fill-${uid}`);

  const safeMax = $derived(maxValue > 0 && Number.isFinite(maxValue) ? maxValue : 1);
  const safeWindow = $derived(Math.max(1, windowSeconds));
  const safeWindowMs = $derived(safeWindow * 1_000);
  const safeIntervalMs = $derived(
    sampleIntervalMs > 0 && Number.isFinite(sampleIntervalMs) ? sampleIntervalMs : 500,
  );

  let reducedMotion = $state(false);
  let glideTrackEl = $state<HTMLDivElement | null>(null);
  let liveDotEl = $state<HTMLSpanElement | null>(null);

  let trackAnim: Animation | null = null;
  let dotAnim: Animation | null = null;

  onMount(() => {
    const mq =
      typeof window !== "undefined" && typeof window.matchMedia === "function"
        ? window.matchMedia("(prefers-reduced-motion: reduce)")
        : null;
    reducedMotion = mq?.matches ?? false;
    const onMqChange = (event: MediaQueryListEvent) => {
      reducedMotion = event.matches;
    };
    mq?.addEventListener("change", onMqChange);

    return () => {
      trackAnim?.cancel();
      dotAnim?.cancel();
      mq?.removeEventListener("change", onMqChange);
    };
  });

  const validPoints = $derived.by(() => {
    const out: Array<{ timestamp: number; value: number }> = [];
    for (const point of points) {
      if (typeof point.value === "number" && Number.isFinite(point.value)) {
        out.push({ timestamp: point.timestamp, value: point.value });
      }
    }
    return out;
  });

  function valueToY(value: number): number {
    const ratio = Math.min(1, Math.max(0, value / safeMax));
    return PAD_TOP + (1 - ratio) * PLOT_H;
  }

  /**
   * Computes static path geometry once per new sample (2 Hz) instead of every frame.
   * Between samples, a single compositor-driven CSS transform glides the layer smoothly
   * leftward with zero per-frame JavaScript or SVG path rebuilds.
   */
  const frame = $derived.by(() => {
    const len = validPoints.length;
    if (len === 0) {
      return {
        latestTs: 0,
        baseNowMs: 0,
        glideDurationMs: 0,
        glideShiftTrackPct: 0,
        plotPoints: [] as Array<{
          timestamp: number;
          value: number;
          x: number;
          y: number;
        }>,
        linePath: "",
        areaPath: "",
        startDotY: null as number | null,
        endDotY: null as number | null,
      };
    }

    const latest = validPoints[len - 1];
    const prev = len >= 2 ? validPoints[len - 2] : null;
    const rawDeltaMs = prev ? latest.timestamp - prev.timestamp : 0;
    const canGlide =
      !reducedMotion &&
      prev !== null &&
      rawDeltaMs >= 80 &&
      rawDeltaMs <= safeIntervalMs * 3;

    const baseNowMs = canGlide && prev ? prev.timestamp : latest.timestamp;
    const glideDurationMs = canGlide ? rawDeltaMs : 0;
    const shiftSvgUnits = canGlide ? (rawDeltaMs / safeWindowMs) * VIEW_W : 0;
    const clampedShiftUnits = Math.min(LOOKAHEAD_W, Math.max(0, shiftSvgUnits));
    const glideShiftTrackPct = (clampedShiftUnits / TRACK_W) * 100;

    const minVisibleTs = baseNowMs - safeWindowMs - safeIntervalMs * 2;
    const maxVisibleTs = baseNowMs + safeIntervalMs * 4;

    const plotPoints: Array<{ timestamp: number; value: number; x: number; y: number }> = [];
    for (let i = 0; i < len; i += 1) {
      const sample = validPoints[i];
      if (sample.timestamp < minVisibleTs || sample.timestamp > maxVisibleTs) {
        continue;
      }
      const ageMs = baseNowMs - sample.timestamp;
      const x = ((safeWindowMs - ageMs) / safeWindowMs) * VIEW_W;
      plotPoints.push({
        timestamp: sample.timestamp,
        value: sample.value,
        x,
        y: valueToY(sample.value),
      });
    }

    let linePath = "";
    let areaPath = "";
    const baselineY = (PAD_TOP + PLOT_H).toFixed(2);

    if (plotPoints.length === 1) {
      const p = plotPoints[0];
      const yStr = p.y.toFixed(2);
      const xStr = p.x.toFixed(2);
      linePath = `M 0.00 ${yStr} L ${xStr} ${yStr}`;
      areaPath = `M 0.00 ${baselineY} L 0.00 ${yStr} L ${xStr} ${yStr} L ${xStr} ${baselineY} Z`;
    } else if (plotPoints.length >= 2) {
      const first = plotPoints[0];
      const last = plotPoints[plotPoints.length - 1];
      const segments = plotPoints
        .map((p, idx) => `${idx === 0 && first.x <= 0 ? "M" : "L"} ${p.x.toFixed(2)} ${p.y.toFixed(2)}`)
        .join(" ");
      if (first.x > 0) {
        linePath = `M 0.00 ${first.y.toFixed(2)} ${segments}`;
        areaPath = `${linePath} L ${last.x.toFixed(2)} ${baselineY} L 0.00 ${baselineY} Z`;
      } else {
        linePath = segments;
        areaPath = `${linePath} L ${last.x.toFixed(2)} ${baselineY} L ${first.x.toFixed(2)} ${baselineY} Z`;
      }
    }

    const startDotY = canGlide && prev ? valueToY(prev.value) : valueToY(latest.value);
    const endDotY = valueToY(latest.value);

    return {
      latestTs: latest.timestamp,
      baseNowMs,
      glideDurationMs,
      glideShiftTrackPct,
      plotPoints,
      linePath,
      areaPath,
      startDotY,
      endDotY,
    };
  });

  // Start a compositor-thread CSS transform glide once per incoming sample (2 Hz).
  $effect(() => {
    const el = glideTrackEl;
    const dot = liveDotEl;
    const { latestTs, glideDurationMs, glideShiftTrackPct, startDotY, endDotY } = frame;

    trackAnim?.cancel();
    trackAnim = null;
    dotAnim?.cancel();
    dotAnim = null;

    if (!el || latestTs === 0) {
      return;
    }

    const stepCount = Math.max(1, Math.round((glideDurationMs / 1_000) * TARGET_FPS));
    const steppedEasing = `steps(${stepCount}, end)`;

    if (glideDurationMs > 0 && glideShiftTrackPct > 0 && typeof el.animate === "function") {
      trackAnim = el.animate(
        [
          { transform: "translate3d(0, 0, 0)" },
          { transform: `translate3d(-${glideShiftTrackPct.toFixed(4)}%, 0, 0)` },
        ],
        {
          duration: glideDurationMs,
          easing: steppedEasing,
          fill: "forwards",
        },
      );
      if (paused) {
        trackAnim.pause();
      }
    } else {
      el.style.transform = "translate3d(0, 0, 0)";
    }

    if (
      dot &&
      startDotY !== null &&
      endDotY !== null &&
      glideDurationMs > 0 &&
      typeof dot.animate === "function"
    ) {
      const startPx = (startDotY / VIEW_H) * height;
      const endPx = (endDotY / VIEW_H) * height;
      dotAnim = dot.animate(
        [
          { transform: `translate3d(-50%, ${(startPx - 3.5).toFixed(2)}px, 0)` },
          { transform: `translate3d(-50%, ${(endPx - 3.5).toFixed(2)}px, 0)` },
        ],
        {
          duration: glideDurationMs,
          easing: steppedEasing,
          fill: "forwards",
        },
      );
      if (paused) {
        dotAnim.pause();
      }
    } else if (dot && endDotY !== null) {
      const endPx = (endDotY / VIEW_H) * height;
      dot.style.transform = `translate3d(-50%, ${(endPx - 3.5).toFixed(2)}px, 0)`;
    }
  });

  // Pause/resume compositor animations cleanly without restarting them.
  $effect(() => {
    if (paused) {
      trackAnim?.pause();
      dotAnim?.pause();
    } else {
      if (trackAnim?.playState === "paused") {
        trackAnim.play();
      }
      if (dotAnim?.playState === "paused") {
        dotAnim.play();
      }
    }
  });

  interface HoveredReadout {
    xPct: number;
    yPct: number;
    secondsAgo: number;
    value: number;
  }

  let hovered = $state<HoveredReadout | null>(null);

  function currentGlideProgress(): number {
    if (!trackAnim || frame.glideDurationMs <= 0) {
      return 1;
    }
    const rawTime = typeof trackAnim.currentTime === "number" ? trackAnim.currentTime : 0;
    return Math.min(1, Math.max(0, rawTime / frame.glideDurationMs));
  }

  function updateHoverFromPointer(relX: number) {
    const pts = frame.plotPoints;
    if (pts.length === 0) {
      hovered = null;
      return;
    }
    const progress = currentGlideProgress();
    const shiftSvgUnits = (frame.glideShiftTrackPct / 100) * TRACK_W * progress;
    const targetX = relX * VIEW_W;
    const secondsAgo = Math.max(0, (1 - relX) * safeWindow);

    // First look for the exact curve segment crossing the cursor's X coordinate
    // so the crosshair stays locked to the cursor with zero horizontal twitch.
    for (let i = 1; i < pts.length; i += 1) {
      const leftX = pts[i - 1].x - shiftSvgUnits;
      const rightX = pts[i].x - shiftSvgUnits;
      if (targetX >= leftX && targetX <= rightX && rightX > leftX) {
        const t = (targetX - leftX) / (rightX - leftX);
        const value = pts[i - 1].value + (pts[i].value - pts[i - 1].value) * t;
        const y = pts[i - 1].y + (pts[i].y - pts[i - 1].y) * t;
        hovered = {
          xPct: relX * 100,
          yPct: (y / VIEW_H) * 100,
          secondsAgo,
          value,
        };
        return;
      }
    }

    // Fallback when hovering outside the populated curve span (e.g. during initial 60s warmup):
    // snap cleanly to the nearest visible sample.
    let nearest: (typeof pts)[number] | null = null;
    let nearestVisibleX = 0;
    let minDist = Number.POSITIVE_INFINITY;

    for (const p of pts) {
      const visibleX = p.x - shiftSvgUnits;
      if (visibleX < 0 || visibleX > VIEW_W) {
        continue;
      }
      const dist = Math.abs(visibleX - targetX);
      if (dist < minDist) {
        minDist = dist;
        nearest = p;
        nearestVisibleX = visibleX;
      }
    }

    if (!nearest) {
      hovered = null;
      return;
    }

    const renderNowMs = frame.baseNowMs + progress * frame.glideDurationMs;
    hovered = {
      xPct: (nearestVisibleX / VIEW_W) * 100,
      yPct: (nearest.y / VIEW_H) * 100,
      secondsAgo: Math.max(0, (renderNowMs - nearest.timestamp) / 1_000),
      value: nearest.value,
    };
  }

  let lastHoverRelX = $state<number | null>(null);

  // Refresh hover readout smoothly at sample cadence when the cursor stays over the plot.
  $effect(() => {
    void frame.latestTs;
    if (lastHoverRelX !== null) {
      updateHoverFromPointer(lastHoverRelX);
    }
  });

  function handlePointerMove(event: PointerEvent) {
    const target = event.currentTarget as HTMLElement;
    const rect = target.getBoundingClientRect();
    if (rect.width <= 0) {
      return;
    }
    const relX = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
    lastHoverRelX = relX;
    updateHoverFromPointer(relX);
  }

  function handlePointerLeave() {
    lastHoverRelX = null;
    hovered = null;
  }

  const hoverAnchorPercent = $derived(
    hovered ? Math.min(100, Math.max(0, hovered.xPct)) : 50,
  );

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
      <!-- Static gridlines layer (never moves or repaints) -->
      <svg
        class="grid-svg"
        viewBox="0 0 {VIEW_W} {VIEW_H}"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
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
        <line
          class="grid-line"
          x1={VIEW_W / 2}
          y1={PAD_TOP}
          x2={VIEW_W / 2}
          y2={PAD_TOP + PLOT_H}
          vector-effect="non-scaling-stroke"
        />
      </svg>

      <!-- Clipped compositor-gliding curve layer -->
      <div class="plot-clip">
        <div
          class="glide-track"
          bind:this={glideTrackEl}
          style:width="{TRACK_WIDTH_PCT.toFixed(4)}%"
        >
          <svg
            class="curve-svg"
            viewBox="0 0 {TRACK_W} {VIEW_H}"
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

            {#if frame.areaPath}
              <path d={frame.areaPath} fill="url(#{gradientId})" />
            {/if}

            {#if frame.linePath}
              <path
                d={frame.linePath}
                fill="none"
                stroke="var(--chart-color)"
                stroke-width="2"
                stroke-linejoin="round"
                stroke-linecap="round"
                vector-effect="non-scaling-stroke"
              />
            {/if}
          </svg>
        </div>
      </div>

      {#if frame.endDotY !== null}
        <span
          class="point-dot is-live"
          class:is-hidden={Boolean(hovered)}
          bind:this={liveDotEl}
          style:left="100%"
          style:top="0"
          aria-hidden="true"
        ></span>
      {/if}

      {#if hovered}
        <span
          class="crosshair-line"
          style:left="{hovered.xPct}%"
          aria-hidden="true"
        ></span>
        <span
          class="point-dot"
          style:left="{hovered.xPct}%"
          style:top="{hovered.yPct}%"
          aria-hidden="true"
        ></span>
        <div
          class="hover-pill"
          style:left="{hoverAnchorPercent}%"
          style:transform="translateX(-{hoverAnchorPercent}%)"
          aria-hidden="true"
        >
          <span class="hover-time">
            {hovered.secondsAgo < 0.25 ? nowLabel : `-${hovered.secondsAgo.toFixed(1)}s`}
          </span>
          <strong class="hover-val">{formatValue(hovered.value)}</strong>
        </div>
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

  .grid-svg {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }

  .plot-clip {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
  }

  .glide-track {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    will-change: transform;
  }

  .curve-svg {
    position: absolute;
    inset: 0;
    display: block;
    width: 100%;
    height: 100%;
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

  .crosshair-line {
    position: absolute;
    top: 6px;
    bottom: 4px;
    width: 1px;
    border-left: 1px dashed var(--border-strong);
    pointer-events: none;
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

  .point-dot.is-hidden {
    opacity: 0;
  }

  .hover-pill {
    position: absolute;
    top: 4px;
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
