<script lang="ts">
  import { getAppStores } from "../../stores";
  import { Badge, Card, EmptyState, SectionHeader } from "../ui";

  const { i18n, workspace } = getAppStores();
</script>

<SectionHeader title={i18n.t("diff.title")} description={i18n.t("diff.description")} />

{#if workspace.loadedDiffs.length > 0}
  <Card
    title={i18n.t("diff.loadedTitle", {
      count: i18n.formatNumber(workspace.loadedDiffs.length),
    })}
    subtitle={i18n.t("diff.loadedSubtitle")}
  >
    <ul class="item-list">
      {#each workspace.loadedDiffs as diff (diff.diff_id)}
        <li class="item-row">
          <div class="item-main">
            <strong class="diff-title">
              {diff.left_label ?? diff.left_root_name} → {diff.right_label ?? diff.right_root_name}
            </strong>
            <span class="meta mono">
              {i18n.t("diff.changesSummary", {
                added: i18n.formatNumber(diff.file_counts.added),
                modified: i18n.formatNumber(diff.file_counts.modified),
                removed: i18n.formatNumber(diff.file_counts.removed),
              })}
            </span>
          </div>
          <div class="badges">
            {#if diff.is_live_comparison}
              <Badge tone="info">{i18n.t("diff.liveBadge")}</Badge>
            {/if}
            {#if diff.is_identical}
              <Badge tone="success">{i18n.t("diff.identicalBadge")}</Badge>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  </Card>
{:else}
  <EmptyState
    title={i18n.t("diff.emptyTitle")}
    description={i18n.t("diff.emptyDescription")}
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

  .diff-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .badges {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }
</style>
