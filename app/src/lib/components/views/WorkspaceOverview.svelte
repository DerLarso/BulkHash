<script lang="ts">
  import type { NotificationPermissionState, OpenedPathKind } from "../../api";
  import { getAppStores } from "../../stores";
  import { Badge, Button, Card, EmptyState, SectionHeader } from "../ui";

  const { app, i18n, settings, theme, workspace } = getAppStores();

  let refreshing = $state(false);

  const activeAlgorithm = $derived(
    settings.settings?.default_algorithm ?? app.info?.capabilities.default_algorithm ?? "Blake3",
  );

  const activeThemeLabel = $derived.by(() => {
    const resolvedLabel = i18n.t(theme.resolved === "dark" ? "theme.dark" : "theme.light");
    if (theme.mode === "system") {
      return i18n.t("theme.systemResolved", { resolved: resolvedLabel });
    }
    return resolvedLabel;
  });

  function formatPermission(permission: NotificationPermissionState): string {
    switch (permission) {
      case "granted":
        return i18n.t("common.permission.granted");
      case "denied":
        return i18n.t("common.permission.denied");
      case "prompt":
        return i18n.t("common.permission.prompt");
      case "prompt_with_rationale":
        return i18n.t("common.permission.prompt_with_rationale");
      case "unknown":
        return i18n.t("common.permission.unknown");
    }
  }

  function formatPathKind(kind: OpenedPathKind): string {
    switch (kind) {
      case "snapshot":
        return i18n.t("common.pathKind.snapshot");
      case "directory":
        return i18n.t("common.pathKind.directory");
      case "file":
        return i18n.t("common.pathKind.file");
    }
  }

  async function handleRefresh() {
    if (refreshing) {
      return;
    }
    refreshing = true;
    try {
      const updated = await app.refreshStatus();
      if (updated) {
        workspace.notify({
          tone: "success",
          title: i18n.t("overview.refreshToastTitle"),
          message: i18n.t("overview.refreshToastMessage", {
            snapshots: i18n.formatNumber(updated.loaded_snapshot_count),
            diffs: i18n.formatNumber(updated.loaded_diff_count),
          }),
        });
      }
    } finally {
      refreshing = false;
    }
  }
</script>

<SectionHeader
  title={i18n.t("overview.title")}
  description={i18n.t("overview.description")}
>
  {#snippet actions()}
    {#if app.isReady}
      <Button variant="secondary" size="sm" loading={refreshing} onclick={handleRefresh}>
        {i18n.t("overview.refreshStatus")}
      </Button>
    {:else if app.connection === "error"}
      <Button variant="primary" size="sm" onclick={() => void app.bootstrap()}>
        {i18n.t("common.reconnect")}
      </Button>
    {/if}
  {/snippet}
</SectionHeader>

{#if app.isLoading}
  <EmptyState
    title={i18n.t("overview.connectingTitle")}
    description={i18n.t("overview.connectingDescription")}
  />
{:else if app.connection === "error"}
  <EmptyState
    tone="error"
    title={i18n.t("overview.errorTitle")}
    description={app.error ?? i18n.t("overview.errorFallback")}
  >
    {#snippet actions()}
      <Button variant="primary" onclick={() => void app.bootstrap()}>
        {i18n.t("common.retry")}
      </Button>
    {/snippet}
  </EmptyState>
{:else if app.isBrowserPreview}
  <EmptyState
    title={i18n.t("overview.previewTitle")}
    description={i18n.t("overview.previewDescription")}
  />
{:else if app.info && app.status}
  <div class="metrics-grid">
    <div class="metric-tile">
      <span class="metric-label">{i18n.t("overview.metric.backend")}</span>
      <div class="metric-value-row">
        <strong class="metric-value">
          {app.status.initialized && app.pingResult === "pong"
            ? i18n.t("overview.metric.backendReady")
            : i18n.t("overview.metric.backendInitializing")}
        </strong>
        <Badge tone="success" dot>IPC</Badge>
      </div>
    </div>

    <div class="metric-tile">
      <span class="metric-label">{i18n.t("overview.metric.defaultAlgorithm")}</span>
      <strong class="metric-value mono">{activeAlgorithm}</strong>
    </div>

    <div class="metric-tile">
      <span class="metric-label">{i18n.t("overview.metric.cpuThreads")}</span>
      <strong class="metric-value">
        {i18n.formatNumber(app.info.platform.default_rayon_threads)}
        <span class="metric-sub">
          / {i18n.formatNumber(app.info.platform.available_parallelism)}
        </span>
      </strong>
    </div>

    <div class="metric-tile">
      <span class="metric-label">{i18n.t("overview.metric.activeSession")}</span>
      <strong class="metric-value">
        {i18n.formatNumber(workspace.loadedSnapshots.length)}
        <span class="metric-sub">
          {i18n.t("overview.metric.sessionDetail", {
            diffs: i18n.formatNumber(workspace.loadedDiffs.length),
          })}
        </span>
      </strong>
    </div>
  </div>

  <div class="details-grid">
    <Card
      title={i18n.t("overview.runtimeCard.title")}
      subtitle={i18n.t("overview.runtimeCard.subtitle")}
    >
      <dl class="kv-list">
        <div class="kv-row">
          <dt>{i18n.t("overview.runtimeCard.platform")}</dt>
          <dd class="mono">{app.info.platform.os} ({app.info.platform.arch})</dd>
        </div>
        <div class="kv-row">
          <dt>{i18n.t("overview.runtimeCard.archiveFormat")}</dt>
          <dd class="mono">
            {i18n.t("overview.runtimeCard.archiveVersion", {
              ext: app.info.capabilities.file_extension,
              current: app.info.capabilities.current_version,
              min: app.info.capabilities.min_supported_version,
            })}
          </dd>
        </div>
        <div class="kv-row">
          <dt>{i18n.t("overview.runtimeCard.encryption")}</dt>
          <dd>
            <Badge tone={app.info.capabilities.supports_encryption ? "info" : "neutral"}>
              {app.info.capabilities.supports_encryption
                ? i18n.t("overview.runtimeCard.encryptionAvailable")
                : i18n.t("overview.runtimeCard.encryptionDisabled")}
            </Badge>
          </dd>
        </div>
        {#if app.fileAssociation}
          <div class="kv-row">
            <dt>{i18n.t("overview.runtimeCard.fileAssociation")}</dt>
            <dd>
              <Badge tone={app.fileAssociation.registered ? "success" : "warning"} dot>
                {app.fileAssociation.registered
                  ? i18n.t("overview.runtimeCard.registered")
                  : i18n.t("overview.runtimeCard.notRegistered")}
              </Badge>
            </dd>
          </div>
        {/if}
      </dl>

      <div class="algo-block">
        <span class="block-label">{i18n.t("overview.runtimeCard.supportedAlgorithms")}</span>
        <div class="badge-list">
          {#each app.info.capabilities.supported_algorithms as algo (algo.id)}
            <Badge tone={algo.id === activeAlgorithm ? "info" : "neutral"}>
              {algo.name}
            </Badge>
          {/each}
        </div>
      </div>
    </Card>

    <Card
      title={i18n.t("overview.stateCard.title")}
      subtitle={i18n.t("overview.stateCard.subtitle")}
    >
      <dl class="kv-list">
        <div class="kv-row">
          <dt>{i18n.t("overview.stateCard.language")}</dt>
          <dd>{i18n.meta.nativeName}</dd>
        </div>
        <div class="kv-row">
          <dt>{i18n.t("overview.stateCard.theme")}</dt>
          <dd>{activeThemeLabel}</dd>
        </div>
        <div class="kv-row">
          <dt>{i18n.t("overview.stateCard.configuration")}</dt>
          <dd>
            <Badge tone={settings.persisted ? "success" : "neutral"}>
              {settings.persisted
                ? i18n.t("overview.stateCard.configPersisted")
                : i18n.t("overview.stateCard.configMemory")}
            </Badge>
          </dd>
        </div>
        <div class="kv-row">
          <dt>{i18n.t("overview.stateCard.activeScans")}</dt>
          <dd>{i18n.formatNumber(workspace.activeScans.length)}</dd>
        </div>
        <div class="kv-row">
          <dt>{i18n.t("overview.stateCard.recentFiles")}</dt>
          <dd>
            {i18n.t("common.entriesCount", {
              count: i18n.formatNumber(settings.recentFiles.length),
            })}
          </dd>
        </div>
        <div class="kv-row">
          <dt>{i18n.t("overview.stateCard.notifications")}</dt>
          <dd>
            {#if settings.notificationPermission}
              <Badge tone={settings.notificationPermission.granted ? "success" : "neutral"}>
                {formatPermission(settings.notificationPermission.permission)}
              </Badge>
            {:else}
              <span class="muted">{i18n.t("common.unknown")}</span>
            {/if}
          </dd>
        </div>
      </dl>

      {#if app.openedFiles.length > 0}
        <div class="opened-block">
          <span class="block-label">
            {i18n.t("overview.stateCard.openedFiles", {
              count: i18n.formatNumber(app.openedFiles.length),
            })}
          </span>
          <ul class="path-list">
            {#each app.openedFiles as entry (entry.source + ":" + entry.path)}
              <li>
                <code class="path-code">{entry.path}</code>
                <Badge tone="neutral">{formatPathKind(entry.kind)}</Badge>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </Card>
  </div>
{/if}

<style>
  .metrics-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }

  .metric-tile {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-4) var(--space-5);
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
    box-shadow: var(--shadow-xs);
  }

  .metric-label {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-muted);
  }

  .metric-value-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .metric-value {
    font-size: var(--text-lg);
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.015em;
  }

  .metric-sub {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-muted);
  }

  .details-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
    gap: var(--space-4);
  }

  .kv-list {
    margin: 0;
    display: flex;
    flex-direction: column;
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
  }

  .kv-row dd {
    margin: 0;
    font-weight: 500;
    color: var(--text-primary);
    text-align: right;
  }

  .algo-block,
  .opened-block {
    margin-top: var(--space-4);
    padding-top: var(--space-4);
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .block-label {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-muted);
  }

  .badge-list {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .path-list {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .path-list li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    background-color: var(--bg-subtle);
  }

  .path-code {
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .muted {
    color: var(--text-muted);
  }
</style>
