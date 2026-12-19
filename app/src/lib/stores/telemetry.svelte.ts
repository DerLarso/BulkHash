import type { AppStatus, ScanProgressEvent } from "../types";
import { isTerminalScanPhase } from "../types";

/** Number of seconds retained in the rolling telemetry window. */
export const TELEMETRY_WINDOW_SECONDS = 60;

/** Sampling cadence in milliseconds (`0.5s` -> 122 buffered points for smooth `-60s..0s` glide). */
export const TELEMETRY_SAMPLE_INTERVAL_MS = 500;

/** Reduced polling cadence when idle (no active scan and Monitor view is not open). */
export const TELEMETRY_IDLE_INTERVAL_MS = 3_000;

/**
 * Maximum number of points stored in the 60-second rolling buffer
 * (+2 extra points cover the 1-interval smooth lookahead and left-edge clip).
 */
export const TELEMETRY_MAX_SAMPLES =
  Math.round((TELEMETRY_WINDOW_SECONDS * 1_000) / TELEMETRY_SAMPLE_INTERVAL_MS) + 2;

/** Single timestamped metric point consumed by `MetricChart`. */
export interface MetricPoint {
  timestamp: number;
  value: number | null;
}

/** Single point-in-time resource telemetry sample for the BulkHash process. */
export interface TelemetrySample {
  timestamp: number;
  cpuPercent: number | null;
  memoryBytes: number | null;
  readBytesPerSecond: number | null;
}

/** Aggregated current, peak, and average summary for a numeric metric series. */
export interface MetricSummary {
  current: number | null;
  peak: number | null;
  average: number | null;
}

/** Computes current, peak, and average over non-null values in a numeric array. */
export function summarizeMetricSeries(values: ReadonlyArray<number | null>): MetricSummary {
  let current: number | null = null;
  let peak: number | null = null;
  let sum = 0;
  let count = 0;

  for (const value of values) {
    if (typeof value === "number" && Number.isFinite(value) && value >= 0) {
      current = value;
      peak = peak === null ? value : Math.max(peak, value);
      sum += value;
      count += 1;
    }
  }

  return {
    current,
    peak,
    average: count > 0 ? sum / count : null,
  };
}

/** Computes a clean rounded upper chart bound above `value` with a sensible minimum floor. */
export function computeNiceCeiling(peak: number | null, minFloor: number): number {
  const target = Math.max(minFloor, (peak ?? 0) * 1.25);
  if (target <= 0 || !Number.isFinite(target)) {
    return minFloor;
  }
  const magnitude = 10 ** Math.floor(Math.log10(target));
  const normalized = target / magnitude;
  let step: number;
  if (normalized <= 1) {
    step = 1;
  } else if (normalized <= 1.5) {
    step = 1.5;
  } else if (normalized <= 2) {
    step = 2;
  } else if (normalized <= 2.5) {
    step = 2.5;
  } else if (normalized <= 5) {
    step = 5;
  } else {
    step = 10;
  }
  return step * magnitude;
}

/** Computes a clean binary (MiB/GiB-aligned) ceiling in bytes for memory or throughput charts. */
export function computeNiceByteCeiling(peakBytes: number | null, minFloorBytes: number): number {
  const target = Math.max(minFloorBytes, (peakBytes ?? 0) * 1.25);
  const mib = 1024 * 1024;
  const gib = 1024 * mib;
  if (target >= gib) {
    return computeNiceCeiling(target / gib, 1) * gib;
  }
  if (target >= mib) {
    return computeNiceCeiling(target / mib, 1) * mib;
  }
  const kib = 1024;
  if (target >= kib) {
    return computeNiceCeiling(target / kib, 1) * kib;
  }
  return computeNiceCeiling(target, Math.max(1, minFloorBytes));
}

/**
 * Reactive 60-second rolling telemetry store tracking BulkHash process CPU %,
 * RAM usage, and storage read throughput.
 */
export class TelemetryStore {
  samples = $state.raw<TelemetrySample[]>([]);
  paused = $state(false);

  readonly cpuSeries = $derived(this.samples.map((sample) => sample.cpuPercent));
  readonly memorySeries = $derived(this.samples.map((sample) => sample.memoryBytes));
  readonly readSpeedSeries = $derived(this.samples.map((sample) => sample.readBytesPerSecond));

  readonly cpuPoints = $derived<MetricPoint[]>(
    this.samples.map((sample) => ({ timestamp: sample.timestamp, value: sample.cpuPercent })),
  );
  readonly memoryPoints = $derived<MetricPoint[]>(
    this.samples.map((sample) => ({ timestamp: sample.timestamp, value: sample.memoryBytes })),
  );
  readonly readSpeedPoints = $derived<MetricPoint[]>(
    this.samples.map((sample) => ({
      timestamp: sample.timestamp,
      value: sample.readBytesPerSecond,
    })),
  );

  readonly cpuSummary = $derived(summarizeMetricSeries(this.cpuSeries));
  readonly memorySummary = $derived(summarizeMetricSeries(this.memorySeries));
  readonly readSpeedSummary = $derived(summarizeMetricSeries(this.readSpeedSeries));

  /** Records a new sample derived from `AppStatus` and any active scan progress events. */
  recordFromStatus(
    status: AppStatus,
    scanProgress: Record<number, ScanProgressEvent>,
    timestamp = Date.now(),
  ): void {
    if (this.paused) {
      return;
    }

    const activeHashing = Object.values(scanProgress).find(
      (event) =>
        !isTerminalScanPhase(event.phase) &&
        event.state === "Running" &&
        event.phase === "hashing" &&
        Number.isFinite(event.bytes_per_second),
    );

    const cpuPercent =
      typeof status.cpu_usage_percent === "number" &&
      Number.isFinite(status.cpu_usage_percent) &&
      status.cpu_usage_percent >= 0
        ? status.cpu_usage_percent
        : null;

    const memoryBytes =
      typeof status.memory_usage_bytes === "number" &&
      Number.isFinite(status.memory_usage_bytes) &&
      status.memory_usage_bytes >= 0
        ? status.memory_usage_bytes
        : null;

    const readBytesPerSecond = activeHashing
      ? Math.max(0, activeHashing.bytes_per_second)
      : typeof status.read_bytes_per_second === "number" &&
          Number.isFinite(status.read_bytes_per_second) &&
          status.read_bytes_per_second >= 0
        ? status.read_bytes_per_second
        : null;

    this.pushSample({
      timestamp,
      cpuPercent,
      memoryBytes,
      readBytesPerSecond,
    });
  }

  /** Appends a raw sample and trims the buffer by time so the full 60-second window is always retained. */
  pushSample(sample: TelemetrySample): void {
    const minSpacingMs = TELEMETRY_SAMPLE_INTERVAL_MS * 0.4;
    const retainWindowMs = TELEMETRY_WINDOW_SECONDS * 1_000 + TELEMETRY_SAMPLE_INTERVAL_MS * 4;
    const hardCap = TELEMETRY_MAX_SAMPLES * 2;

    const next = [...this.samples];
    const last = next[next.length - 1];
    if (last && sample.timestamp - last.timestamp < minSpacingMs) {
      // Coalesce rapid ad-hoc status refreshes without shrinking the rolling time window.
      next[next.length - 1] = {
        ...sample,
        timestamp: last.timestamp,
      };
    } else {
      next.push(sample);
    }

    const cutoffTs = sample.timestamp - retainWindowMs;
    let firstKeepIdx = 0;
    while (firstKeepIdx < next.length - 2 && next[firstKeepIdx + 1].timestamp < cutoffTs) {
      firstKeepIdx += 1;
    }
    if (firstKeepIdx > 0) {
      next.splice(0, firstKeepIdx);
    }
    if (next.length > hardCap) {
      next.splice(0, next.length - hardCap);
    }
    this.samples = next;
  }

  setPaused(paused: boolean): void {
    this.paused = paused;
  }

  togglePaused(): void {
    this.paused = !this.paused;
  }

  clear(): void {
    this.samples = [];
  }
}
