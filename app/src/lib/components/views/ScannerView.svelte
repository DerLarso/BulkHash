<script lang="ts">
  import { getAppStores } from "../../stores";
  import { getBaseName } from "../../utils/paths";
  import { Badge, Button, Card, DropZone, SectionHeader } from "../ui";

  const { app, i18n, settings, workspace } = getAppStores();

  const compressionLevel = $derived(
    settings.settings?.default_compression_level ??
      app.info?.capabilities.default_compression_level ??
      6,
  );

  const threadLabel = $derived.by(() => {
    const custom = settings.settings?.default_thread_count;
    if (custom && custom > 0) {
      return i18n.formatNumber(custom);
    }
    const autoCount = app.info?.platform.default_rayon_threads ?? 1;
    return i18n.t("scanner.defaultsCard.threadsAuto", {
      count: i18n.formatNumber(autoCount),
    });
  });

  const hiddenExcluded = $derived(
    Boolean(
      settings.settings?.default_hidden_filter.exclude_dotfiles ||
        settings.settings?.default_hidden_filter.exclude_os_hidden ||
        settings.settings?.default_hidden_filter.exclude_system_files,
    ),
  );
</script>

<SectionHeader title={i18n.t("scanner.title")} description={i18n.t("scanner.description")} />

<div class="stack">
  <DropZone
    accept="scan"
    variant={workspace.stagedScanTarget || workspace.activeScans.length > 0 ? "compact" : "default"}
  />

  {#if workspace.stagedScanTarget}
    {@const target = workspace.stagedScanTarget}
    <Card
      title={i18n.t("scanner.targetCard.title")}
      subtitle={i18n.t("scanner.targetCard.subtitle")}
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
          onclick={() => workspace.clearStagedScanTarget()}
        >
          {i18n.t("scanner.targetCard.clearAction")}
        </Button>
      {/snippet}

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
          <li class="item-row">
            <div class="item-main">
              <code class="path-code">{scan.target_path}</code>
              <span class="meta mono">{scan.phase}</span>
            </div>
            <Badge tone={scan.state === "Paused" ? "warning" : "info"} dot>{scan.state}</Badge>
          </li>
        {/each}
      </ul>
    </Card>
  {/if}

  <Card
    title={i18n.t("scanner.defaultsCard.title")}
    subtitle={i18n.t("scanner.defaultsCard.subtitle")}
  >
    <dl class="kv-list">
      <div class="kv-row">
        <dt>{i18n.t("scanner.defaultsCard.compression")}</dt>
        <dd class="mono">{compressionLevel}</dd>
      </div>
      <div class="kv-row">
        <dt>{i18n.t("scanner.defaultsCard.threads")}</dt>
        <dd>{threadLabel}</dd>
      </div>
      <div class="kv-row">
        <dt>{i18n.t("scanner.defaultsCard.hiddenFiles")}</dt>
        <dd>
          <Badge tone={hiddenExcluded ? "info" : "neutral"}>
            {hiddenExcluded
              ? i18n.t("scanner.defaultsCard.hiddenExcluded")
              : i18n.t("scanner.defaultsCard.hiddenIncluded")}
          </Badge>
        </dd>
      </div>
    </dl>
  </Card>
</div>

<style>
  .stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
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
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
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
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .path-code {
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    font-size: var(--text-xs);
    color: var(--text-muted);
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
</style>
