<script lang="ts">
  import { getAppStores } from "../../stores";
  import { Badge, Card, EmptyState, SectionHeader } from "../ui";

  const { app, i18n, settings, workspace } = getAppStores();

  const activeAlgorithm = $derived(
    settings.settings?.default_algorithm ?? app.info?.capabilities.default_algorithm ?? "Blake3",
  );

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
              <span class="meta mono">{scan.algorithm} · {scan.phase}</span>
            </div>
            <Badge tone={scan.state === "Paused" ? "warning" : "info"} dot>{scan.state}</Badge>
          </li>
        {/each}
      </ul>
    </Card>
  {:else}
    <EmptyState
      title={i18n.t("scanner.emptyTitle")}
      description={i18n.t("scanner.emptyDescription")}
    />
  {/if}

  <Card
    title={i18n.t("scanner.defaultsCard.title")}
    subtitle={i18n.t("scanner.defaultsCard.subtitle")}
  >
    <dl class="kv-list">
      <div class="kv-row">
        <dt>{i18n.t("scanner.defaultsCard.algorithm")}</dt>
        <dd class="mono">{activeAlgorithm}</dd>
      </div>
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
