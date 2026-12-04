<script lang="ts">
  import { goto } from "$app/navigation";
  import {
    cancelScan,
    formatScanError,
    hashSingleFile,
    isBulkHashIpcError,
    isTauriRuntime,
    scanDirectory,
    togglePauseScan,
  } from "../../api";
  import type { TranslationKey } from "../../i18n";
  import { getSectionHref } from "../../navigation";
  import { getAppStores, type ScanValidationCode } from "../../stores";
  import { formatAlgorithmName, getBaseName } from "../../utils/paths";
  import ScanConfigurator from "../scanner/ScanConfigurator.svelte";
  import { Badge, Button, Card, DropZone, SectionHeader } from "../ui";

  const { app, i18n, scanConfig, settings, workspace } = getAppStores();

  let busyJobIds = $state<Record<number, boolean>>({});
  let copiedHash = $state(false);
  let copyResetTimer: ReturnType<typeof setTimeout> | null = null;

  const target = $derived(workspace.stagedScanTarget);
  const isSingleFileMode = $derived(target?.kind === "file");
  const defaultRayonThreads = $derived(
    Math.max(1, app.info?.platform.default_rayon_threads ?? 4),
  );

  const validationIssues = $derived<ScanValidationCode[]>(
    isSingleFileMode
      ? scanConfig.validateSingleFileScan(target?.path ?? null)
      : scanConfig.validateDirectoryScan(target?.path ?? null),
  );
  const primaryValidationIssue = $derived(validationIssues[0] ?? null);
  const canStart = $derived(
    Boolean(target) && !scanConfig.isSubmitting && validationIssues.length === 0,
  );

  $effect(() => {
    scanConfig.hydrateFromDefaults(settings.settings, defaultRayonThreads);
  });

  $effect(() => {
    return () => {
      if (copyResetTimer !== null) {
        clearTimeout(copyResetTimer);
      }
    };
  });

  function formatAlgo(algo: Parameters<typeof formatAlgorithmName>[0]): string {
    return formatAlgorithmName(algo, app.info?.capabilities.supported_algorithms);
  }

  function validationMessage(code: ScanValidationCode): string {
    return i18n.t(`scanner.validation.${code}` as TranslationKey);
  }

  async function handleStartScan() {
    const currentTarget = workspace.stagedScanTarget;
    if (!currentTarget || scanConfig.isSubmitting || validationIssues.length > 0) {
      return;
    }

    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("scanner.toast.previewTitle"),
        message: i18n.t("scanner.toast.previewMessage"),
      });
      return;
    }

    scanConfig.lastError = null;
    scanConfig.isSubmitting = true;

    try {
      if (currentTarget.kind === "file") {
        const request = scanConfig.buildSingleFileRequest(currentTarget.path);
        const response = await hashSingleFile(request);
        scanConfig.lastSingleFileResult = response;
        scanConfig.lastDirectoryResult = null;
        await app.refreshStatus();

        if (response.verified === false) {
          workspace.notify({
            tone: "warning",
            title: i18n.t("scanner.toast.singleFileMismatchTitle"),
            message: getBaseName(response.file.path),
          });
        } else {
          workspace.notify({
            tone: "success",
            title: i18n.t("scanner.toast.singleFileCompleteTitle"),
            message: getBaseName(response.file.path),
          });
        }
      } else {
        const request = scanConfig.buildDirectoryRequest(currentTarget.path);
        const response = await scanDirectory(request);
        scanConfig.lastDirectoryResult = response;
        scanConfig.lastSingleFileResult = null;
        scanConfig.clearPasswords();

        if (response.snapshot_id != null) {
          workspace.selectSnapshot(response.snapshot_id);
        }
        await Promise.all([app.refreshStatus(), settings.reload()]);

        workspace.notify({
          tone: "success",
          title: i18n.t("scanner.toast.scanCompleteTitle"),
          message: i18n.t("scanner.toast.scanCompleteMessage", {
            name: response.root_name || getBaseName(currentTarget.path),
            files: i18n.formatNumber(response.hashed_file_count),
          }),
        });
      }
    } catch (err) {
      await app.refreshStatus();
      if (isBulkHashIpcError(err) && err.kind === "ScanCancelled") {
        workspace.notify({
          tone: "neutral",
          title: i18n.t("scanner.toast.scanCancelledTitle"),
          message: i18n.t("scanner.toast.scanCancelledMessage"),
        });
        return;
      }

      const formatted = formatScanError(err);
      scanConfig.lastError = formatted;
      workspace.notify({
        tone: "danger",
        title: i18n.t("scanner.toast.scanFailedTitle"),
        message: formatted,
      });
    } finally {
      scanConfig.isSubmitting = false;
    }
  }

  async function handleTogglePause(jobId: number) {
    if (busyJobIds[jobId]) {
      return;
    }
    busyJobIds = { ...busyJobIds, [jobId]: true };
    try {
      await togglePauseScan(jobId);
      await app.refreshStatus();
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("scanner.active.controlErrorTitle"),
        message: formatScanError(err),
      });
    } finally {
      const next = { ...busyJobIds };
      delete next[jobId];
      busyJobIds = next;
    }
  }

  async function handleCancelJob(jobId: number) {
    if (busyJobIds[jobId]) {
      return;
    }
    busyJobIds = { ...busyJobIds, [jobId]: true };
    try {
      await cancelScan(jobId);
      await app.refreshStatus();
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("scanner.active.controlErrorTitle"),
        message: formatScanError(err),
      });
    } finally {
      const next = { ...busyJobIds };
      delete next[jobId];
      busyJobIds = next;
    }
  }

  async function handleCopyDigest(hash: string) {
    if (typeof navigator === "undefined" || !navigator.clipboard) {
      return;
    }
    try {
      await navigator.clipboard.writeText(hash);
      copiedHash = true;
      if (copyResetTimer !== null) {
        clearTimeout(copyResetTimer);
      }
      copyResetTimer = setTimeout(() => {
        copiedHash = false;
        copyResetTimer = null;
      }, 2_000);
    } catch {
      // Clipboard access unavailable.
    }
  }

  async function handleOpenResultInExplorer(snapshotId: number) {
    workspace.selectSnapshot(snapshotId);
    await goto(getSectionHref("explorer"));
  }
</script>

<SectionHeader title={i18n.t("scanner.title")} description={i18n.t("scanner.description")} />

<div class="stack">
  <DropZone
    accept="scan"
    variant={target || workspace.activeScans.length > 0 ? "compact" : "default"}
    disabled={scanConfig.isSubmitting}
  />

  {#if target}
    <Card
      title={i18n.t("scanner.targetCard.title")}
      subtitle={target.kind === "directory"
        ? i18n.t("scanner.targetCard.directoryModeHint")
        : i18n.t("scanner.targetCard.fileModeHint")}
    >
      {#snippet actions()}
        <Badge tone="info">
          {target.kind === "directory"
            ? i18n.t("common.pathKind.directory")
            : i18n.t("common.pathKind.file")}
        </Badge>
        <Button
          variant="ghost"
          size="sm"
          disabled={scanConfig.isSubmitting}
          onclick={() => {
            workspace.clearStagedScanTarget();
            scanConfig.lastError = null;
          }}
        >
          {i18n.t("scanner.targetCard.clearAction")}
        </Button>
      {/snippet}

      <div class="target-body">
        <div class="target-row">
          <span class="target-icon" aria-hidden="true">
            {#if target.kind === "directory"}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2Z" />
              </svg>
            {:else}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
                <polyline points="14 2 14 8 20 8" />
              </svg>
            {/if}
          </span>
          <div class="item-main">
            <span class="target-name">{getBaseName(target.path)}</span>
            <code class="path-code" title={target.path}>{target.path}</code>
          </div>
          <Button
            variant="primary"
            size="md"
            loading={scanConfig.isSubmitting}
            disabled={!canStart}
            onclick={() => void handleStartScan()}
          >
            {#if scanConfig.isSubmitting}
              {i18n.t("scanner.actions.scanning")}
            {:else if isSingleFileMode}
              {i18n.t("scanner.actions.startSingleFileHash")}
            {:else}
              {i18n.t("scanner.actions.startDirectoryScan")}
            {/if}
          </Button>
        </div>

        {#if scanConfig.lastError}
          <p class="banner banner-error" role="alert">{scanConfig.lastError}</p>
        {:else if primaryValidationIssue}
          <p class="banner banner-hint">{validationMessage(primaryValidationIssue)}</p>
        {/if}
      </div>
    </Card>
  {/if}

  {#if workspace.activeScans.length > 0}
    <Card
      title={i18n.t("scanner.activeTitle", {
        count: i18n.formatNumber(workspace.activeScans.length),
      })}
      subtitle={i18n.t("scanner.activeSubtitle")}
    >
      <ul class="item-list">
        {#each workspace.activeScans as scan (scan.job_id)}
          {@const progress = workspace.scanProgress[scan.job_id]}
          {@const jobBusy = Boolean(busyJobIds[scan.job_id])}
          {@const percent = progress ? Math.max(0, Math.min(100, Math.round(progress.percent))) : null}
          {@const isIndeterminate = percent === null || Boolean(progress?.indeterminate)}
          {@const isPaused = scan.state === "Paused"}
          {@const etaText =
            !isPaused &&
            progress?.eta_seconds != null &&
            Number.isFinite(progress.eta_seconds) &&
            progress.eta_seconds >= 0
              ? i18n.formatDurationSeconds(progress.eta_seconds)
              : ""}
          <li class="active-scan-row">
            <div class="active-scan-top">
              <div class="item-main">
                <div class="active-heading">
                  <span class="target-name">{getBaseName(scan.target_path)}</span>
                  <Badge tone="neutral">{formatAlgo(scan.algorithm)}</Badge>
                  <Badge tone={scan.state === "Paused" ? "warning" : "info"} dot>
                    {scan.state}
                  </Badge>
                </div>
                <code class="path-code" title={scan.target_path}>{scan.target_path}</code>
              </div>

              <div class="active-controls">
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={jobBusy}
                  onclick={() => void handleTogglePause(scan.job_id)}
                >
                  {scan.state === "Paused"
                    ? i18n.t("scanner.active.resume")
                    : i18n.t("scanner.active.pause")}
                </Button>
                <Button
                  variant="danger"
                  size="sm"
                  disabled={jobBusy}
                  onclick={() => void handleCancelJob(scan.job_id)}
                >
                  {i18n.t("scanner.active.cancel")}
                </Button>
              </div>
            </div>

            <div
              class="progress-track"
              role="progressbar"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={isIndeterminate ? undefined : percent}
            >
              <div
                class="progress-fill"
                class:is-indeterminate={isIndeterminate}
                class:is-paused={isPaused}
                style:width={isIndeterminate ? undefined : `${percent}%`}
              ></div>
            </div>

            <div class="active-progress-meta mono">
              <span>{progress?.phase ?? scan.phase}</span>
              {#if progress && progress.bytes_per_second > 0}
                <span>{i18n.formatBytesPerSecond(progress.bytes_per_second)}</span>
              {/if}
              {#if etaText}
                <span>{i18n.t("scanner.active.etaRemaining", { eta: etaText })}</span>
              {/if}
              {#if !isIndeterminate}
                <span class="progress-percent">{percent}%</span>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
    </Card>
  {/if}

  {#if scanConfig.lastDirectoryResult}
    {@const res = scanConfig.lastDirectoryResult}
    <Card
      title={i18n.t("scanner.result.directoryTitle")}
      subtitle={i18n.t("scanner.result.directorySubtitle", {
        name: res.root_name,
        algorithm: formatAlgo(res.meta.algorithm),
      })}
    >
      {#snippet actions()}
        {#if res.snapshot_id != null}
          <Button
            variant="primary"
            size="sm"
            onclick={() => void handleOpenResultInExplorer(res.snapshot_id!)}
          >
            {i18n.t("scanner.result.openExplorer")}
          </Button>
        {/if}
        <Button
          variant="ghost"
          size="sm"
          onclick={() => {
            scanConfig.lastDirectoryResult = null;
          }}
        >
          {i18n.t("scanner.result.dismiss")}
        </Button>
      {/snippet}

      <div class="result-grid">
        <div class="result-stat">
          <span class="result-label">{i18n.t("scanner.result.filesHashed")}</span>
          <span class="result-value mono">
            {i18n.formatNumber(res.hashed_file_count)} / {i18n.formatNumber(res.file_count)}
          </span>
        </div>
        <div class="result-stat">
          <span class="result-label">{i18n.t("scanner.result.totalSize")}</span>
          <span class="result-value mono">{i18n.formatBytes(res.total_size)}</span>
        </div>
        <div class="result-stat">
          <span class="result-label">{i18n.t("scanner.result.skipped")}</span>
          <span class="result-value mono">
            {i18n.formatNumber(res.ignored_count + res.hidden_skipped_count)}
          </span>
        </div>
        <div class="result-stat">
          <span class="result-label">{i18n.t("scanner.result.errors")}</span>
          <span class="result-value mono" class:is-danger={res.error_count > 0}>
            {i18n.formatNumber(res.error_count)}
          </span>
        </div>
      </div>

      <dl class="kv-list result-kv">
        {#if res.saved_path}
          <div class="kv-row">
            <dt>{i18n.t("scanner.result.savedPath")}</dt>
            <dd class="path-dd">
              <code class="path-code" title={res.saved_path}>{res.saved_path}</code>
            </dd>
          </div>
        {/if}
        <div class="kv-row">
          <dt>{i18n.t("scanner.result.treeHash")}</dt>
          <dd class="hash-dd">
            <code class="hash-code">{res.tree_hash}</code>
            <Button
              variant="ghost"
              size="sm"
              onclick={() => void handleCopyDigest(res.tree_hash)}
            >
              {copiedHash ? i18n.t("scanner.result.copied") : i18n.t("scanner.result.copyHash")}
            </Button>
          </dd>
        </div>
      </dl>
    </Card>
  {:else if scanConfig.lastSingleFileResult}
    {@const res = scanConfig.lastSingleFileResult}
    <Card
      title={i18n.t("scanner.result.singleFileTitle")}
      subtitle={i18n.t("scanner.result.singleFileSubtitle", {
        name: getBaseName(res.file.path),
        algorithm: formatAlgo(res.file.algorithm),
      })}
    >
      {#snippet actions()}
        {#if res.verified === true}
          <Badge tone="success" dot>{i18n.t("scanner.result.verifiedMatch")}</Badge>
        {:else if res.verified === false}
          <Badge tone="danger" dot>{i18n.t("scanner.result.verifiedMismatch")}</Badge>
        {/if}
        <Button
          variant="ghost"
          size="sm"
          onclick={() => {
            scanConfig.lastSingleFileResult = null;
          }}
        >
          {i18n.t("scanner.result.dismiss")}
        </Button>
      {/snippet}

      <dl class="kv-list">
        <div class="kv-row">
          <dt>{i18n.t("scanner.result.totalSize")}</dt>
          <dd class="mono">{i18n.formatBytes(res.file.file_size)}</dd>
        </div>
        <div class="kv-row">
          <dt>{i18n.t("scanner.result.fileHash")}</dt>
          <dd class="hash-dd">
            <code class="hash-code">{res.file.hash}</code>
            <Button
              variant="secondary"
              size="sm"
              onclick={() => void handleCopyDigest(res.file.hash)}
            >
              {copiedHash ? i18n.t("scanner.result.copied") : i18n.t("scanner.result.copyHash")}
            </Button>
          </dd>
        </div>
      </dl>
    </Card>
  {/if}

  <ScanConfigurator />
</div>

<style>
  .stack {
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

  .target-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .target-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
  }

  .target-icon {
    width: 36px;
    height: 36px;
    border-radius: var(--radius-md);
    background-color: var(--accent-soft);
    color: var(--accent-text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .target-icon svg {
    width: 18px;
    height: 18px;
  }

  .target-name {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .item-main {
    min-width: 0;
    flex: 1 1 auto;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .path-code {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .banner {
    font-size: var(--text-xs);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    line-height: 1.4;
  }

  .banner-hint {
    color: var(--text-secondary);
    background-color: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .banner-error {
    color: var(--tone-danger);
    background-color: var(--tone-danger-bg);
    border: 1px solid var(--tone-danger-border);
  }

  .active-scan-row {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
  }

  .active-scan-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-3);
  }

  .active-heading {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .active-controls {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .progress-track {
    position: relative;
    width: 100%;
    height: 6px;
    border-radius: var(--radius-full);
    background-color: var(--bg-active);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    border-radius: var(--radius-full);
    background-color: var(--accent);
    transition:
      width 160ms ease-out,
      background-color var(--transition-fast);
  }

  .progress-fill.is-paused {
    background-color: var(--tone-warning);
  }

  .progress-fill.is-indeterminate {
    position: absolute;
    inset-block: 0;
    width: 34%;
    animation: scan-indeterminate 1.25s ease-in-out infinite;
  }

  .progress-fill.is-indeterminate.is-paused {
    animation-play-state: paused;
  }

  @keyframes scan-indeterminate {
    0% {
      transform: translateX(-100%);
    }
    100% {
      transform: translateX(300%);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .progress-fill {
      transition: none;
    }

    .progress-fill.is-indeterminate {
      width: 100%;
      opacity: 0.45;
      animation: none;
    }
  }

  .active-progress-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-3);
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .progress-percent {
    margin-left: auto;
    color: var(--text-secondary);
    font-weight: 600;
  }

  .result-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
    gap: var(--space-2);
    margin-bottom: var(--space-3);
  }

  .result-stat {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
  }

  .result-label {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .result-value {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .result-value.is-danger {
    color: var(--tone-danger);
  }

  .kv-list {
    margin: 0;
    display: flex;
    flex-direction: column;
  }

  .result-kv {
    border-top: 1px solid var(--border-subtle);
    padding-top: var(--space-2);
  }

  .kv-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-2) 0;
    border-bottom: 1px solid var(--border-subtle);
    font-size: var(--text-sm);
  }

  .kv-row:last-child {
    border-bottom: none;
  }

  .kv-row dt {
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .kv-row dd {
    margin: 0;
    min-width: 0;
    font-weight: 500;
    color: var(--text-primary);
    text-align: right;
  }

  .path-dd {
    overflow: hidden;
  }

  .hash-dd {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
    overflow: hidden;
  }

  .hash-code {
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
