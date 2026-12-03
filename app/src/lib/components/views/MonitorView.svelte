<script lang="ts">
  import {
    TELEMETRY_SAMPLE_INTERVAL_MS,
    TELEMETRY_WINDOW_SECONDS,
    computeNiceByteCeiling,
    getAppStores,
  } from "../../stores";
  import { Badge, Button, Card, EmptyState, MetricChart, SectionHeader } from "../ui";

  const MIN_RAM_CEILING_BYTES = 64 * 1024 * 1024;
  const MIN_READ_CEILING_BPS = 10 * 1024 * 1024;

  const { app, i18n, telemetry } = getAppStores();

  function formatCpuPercent(value: number): string {
    const num = i18n.formatNumber(value, {
      minimumFractionDigits: value >= 10 || value === 0 ? 0 : 1,
      maximumFractionDigits: value >= 10 || value === 0 ? 0 : 1,
    });
    return i18n.t("statusbar.cpuPercent", { percent: num });
  }

  function formatCpuDetail(value: number | null): string {
    if (value === null) {
      return i18n.t("statusbar.cpuUnavailable");
    }
    const num = i18n.formatNumber(value, {
      minimumFractionDigits: value >= 10 ? 0 : 1,
      maximumFractionDigits: value >= 10 ? 0 : 1,
    });
    return i18n.t("statusbar.cpuPercent", { percent: num });
  }

  function formatRamDetail(value: number | null): string {
    return value !== null ? i18n.formatBytes(value) : i18n.t("statusbar.ramUnavailable");
  }

  function formatReadDetail(value: number | null): string {
    return value !== null
      ? i18n.formatBytesPerSecond(value)
      : i18n.t("statusbar.readUnavailable");
  }

  const ramCeiling = $derived(
    computeNiceByteCeiling(telemetry.memorySummary.peak, MIN_RAM_CEILING_BYTES),
  );

  const readCeiling = $derived(
    computeNiceByteCeiling(telemetry.readSpeedSummary.peak, MIN_READ_CEILING_BPS),
  );

  const logicalCores = $derived(app.info?.platform.available_parallelism ?? null);
  const nowLabel = $derived(i18n.t("monitor.now"));
</script>

<SectionHeader
  title={i18n.t("monitor.title")}
  description={i18n.t("monitor.description", { seconds: TELEMETRY_WINDOW_SECONDS })}
>
  {#snippet actions()}
    <Badge tone={telemetry.paused ? "warning" : "success"} dot>
      {telemetry.paused ? i18n.t("monitor.statusPaused") : i18n.t("monitor.statusLive")}
    </Badge>
    <Button
      variant="secondary"
      size="sm"
      onclick={() => telemetry.togglePaused()}
    >
      {telemetry.paused ? i18n.t("monitor.resume") : i18n.t("monitor.pause")}
    </Button>
    <Button
      variant="ghost"
      size="sm"
      disabled={telemetry.samples.length === 0}
      onclick={() => telemetry.clear()}
    >
      {i18n.t("monitor.reset")}
    </Button>
  {/snippet}
</SectionHeader>

{#if app.isBrowserPreview}
  <EmptyState
    title={i18n.t("monitor.previewTitle")}
    description={i18n.t("monitor.previewDescription")}
  />
{:else}
  <div class="monitor-stack">
    <Card
      title={i18n.t("monitor.cpu.title")}
      subtitle={logicalCores !== null
        ? i18n.t("monitor.cpu.subtitleCores", { cores: i18n.formatNumber(logicalCores) })
        : i18n.t("monitor.cpu.subtitle")}
    >
      {#snippet actions()}
        <strong class="live-value tone-accent">
          {formatCpuDetail(telemetry.cpuSummary.current)}
        </strong>
      {/snippet}

      <div class="stat-strip">
        <span class="stat-chip">
          <span class="stat-key">{i18n.t("monitor.peak")}</span>
          <span class="stat-val">{formatCpuDetail(telemetry.cpuSummary.peak)}</span>
        </span>
        <span class="stat-chip">
          <span class="stat-key">{i18n.t("monitor.average")}</span>
          <span class="stat-val">{formatCpuDetail(telemetry.cpuSummary.average)}</span>
        </span>
      </div>

      <MetricChart
        points={telemetry.cpuPoints}
        maxValue={100}
        windowSeconds={TELEMETRY_WINDOW_SECONDS}
        sampleIntervalMs={TELEMETRY_SAMPLE_INTERVAL_MS}
        paused={telemetry.paused}
        tone="accent"
        formatValue={formatCpuPercent}
        {nowLabel}
        ariaLabel={i18n.t("monitor.cpu.ariaLabel")}
        height={136}
      />
    </Card>

    <Card
      title={i18n.t("monitor.ram.title")}
      subtitle={i18n.t("monitor.ram.subtitle")}
    >
      {#snippet actions()}
        <strong class="live-value tone-success">
          {formatRamDetail(telemetry.memorySummary.current)}
        </strong>
      {/snippet}

      <div class="stat-strip">
        <span class="stat-chip">
          <span class="stat-key">{i18n.t("monitor.peak")}</span>
          <span class="stat-val">{formatRamDetail(telemetry.memorySummary.peak)}</span>
        </span>
        <span class="stat-chip">
          <span class="stat-key">{i18n.t("monitor.average")}</span>
          <span class="stat-val">{formatRamDetail(telemetry.memorySummary.average)}</span>
        </span>
      </div>

      <MetricChart
        points={telemetry.memoryPoints}
        maxValue={ramCeiling}
        windowSeconds={TELEMETRY_WINDOW_SECONDS}
        sampleIntervalMs={TELEMETRY_SAMPLE_INTERVAL_MS}
        paused={telemetry.paused}
        tone="success"
        formatValue={(v) => i18n.formatBytes(v)}
        {nowLabel}
        ariaLabel={i18n.t("monitor.ram.ariaLabel")}
        height={136}
      />
    </Card>

    <Card
      title={i18n.t("monitor.read.title")}
      subtitle={i18n.t("monitor.read.subtitle")}
    >
      {#snippet actions()}
        <strong class="live-value tone-info">
          {formatReadDetail(telemetry.readSpeedSummary.current)}
        </strong>
      {/snippet}

      <div class="stat-strip">
        <span class="stat-chip">
          <span class="stat-key">{i18n.t("monitor.peak")}</span>
          <span class="stat-val">{formatReadDetail(telemetry.readSpeedSummary.peak)}</span>
        </span>
        <span class="stat-chip">
          <span class="stat-key">{i18n.t("monitor.average")}</span>
          <span class="stat-val">{formatReadDetail(telemetry.readSpeedSummary.average)}</span>
        </span>
      </div>

      <MetricChart
        points={telemetry.readSpeedPoints}
        maxValue={readCeiling}
        windowSeconds={TELEMETRY_WINDOW_SECONDS}
        sampleIntervalMs={TELEMETRY_SAMPLE_INTERVAL_MS}
        paused={telemetry.paused}
        tone="info"
        formatValue={(v) => i18n.formatBytesPerSecond(v)}
        {nowLabel}
        ariaLabel={i18n.t("monitor.read.ariaLabel")}
        height={136}
      />
    </Card>
  </div>
{/if}

<style>
  .monitor-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .live-value {
    font-size: var(--text-lg);
    font-weight: 650;
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
    line-height: 1.1;
  }

  .tone-accent {
    color: var(--accent-text);
  }

  .tone-success {
    color: var(--tone-success);
  }

  .tone-info {
    color: var(--tone-info);
  }

  .stat-strip {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin-bottom: var(--space-4);
  }

  .stat-chip {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    padding: 3px 9px;
    border-radius: var(--radius-sm);
    background-color: var(--bg-subtle);
    font-size: var(--text-xs);
    font-variant-numeric: tabular-nums;
  }

  .stat-key {
    color: var(--text-muted);
    font-weight: 500;
  }

  .stat-val {
    color: var(--text-primary);
    font-weight: 600;
  }
</style>
