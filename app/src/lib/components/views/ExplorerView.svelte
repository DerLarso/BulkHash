<script lang="ts">
  import { getAppStores } from "../../stores";
  import { Badge, Card, EmptyState, SectionHeader } from "../ui";

  const { i18n, workspace } = getAppStores();
</script>

<SectionHeader title={i18n.t("explorer.title")} description={i18n.t("explorer.description")} />

{#if workspace.loadedSnapshots.length > 0}
  <Card
    title={i18n.t("explorer.loadedTitle", {
      count: i18n.formatNumber(workspace.loadedSnapshots.length),
    })}
    subtitle={i18n.t("explorer.loadedSubtitle")}
  >
    <ul class="item-list">
      {#each workspace.loadedSnapshots as snap (snap.snapshot_id)}
        <li class="item-row">
          <div class="item-main">
            <code class="path-code">{snap.source_path ?? `#${snap.snapshot_id}`}</code>
            <span class="meta">
              {i18n.t("explorer.filesCount", { count: i18n.formatNumber(snap.files_hashed) })}
              {#if snap.algorithm}
                · <span class="mono">{snap.algorithm}</span>
              {/if}
              · <span class="mono">v{snap.version}</span>
            </span>
          </div>
          <Badge tone={snap.encrypted ? "info" : "neutral"}>
            {snap.encrypted
              ? i18n.t("explorer.encryptedBadge")
              : i18n.t("explorer.unencryptedBadge")}
          </Badge>
        </li>
      {/each}
    </ul>
  </Card>
{:else}
  <EmptyState
    title={i18n.t("explorer.emptyTitle")}
    description={i18n.t("explorer.emptyDescription")}
  />
{/if}

<style>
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
</style>
