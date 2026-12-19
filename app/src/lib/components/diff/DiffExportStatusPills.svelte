<script lang="ts">
  import { getAppStores } from "../../stores";
  import type { FileStatusCounts } from "../../types";

  interface Props {
    counts: FileStatusCounts;
    includeAdded: boolean;
    includeModified: boolean;
    includeRemoved: boolean;
    includeErrors: boolean;
    includeUnchanged: boolean;
  }

  let {
    counts,
    includeAdded = $bindable(),
    includeModified = $bindable(),
    includeRemoved = $bindable(),
    includeErrors = $bindable(),
    includeUnchanged = $bindable(),
  }: Props = $props();

  const { i18n } = getAppStores();
</script>

<div class="status-pill-grid">
  <button
    type="button"
    class="status-pill tone-added"
    class:is-active={includeAdded}
    aria-pressed={includeAdded}
    onclick={() => (includeAdded = !includeAdded)}
  >
    <span>+ {i18n.t("diff.summary.added")}</span>
    <span class="pill-count mono">{i18n.formatNumber(counts.added)}</span>
  </button>
  <button
    type="button"
    class="status-pill tone-modified"
    class:is-active={includeModified}
    aria-pressed={includeModified}
    onclick={() => (includeModified = !includeModified)}
  >
    <span>~ {i18n.t("diff.summary.modified")}</span>
    <span class="pill-count mono">{i18n.formatNumber(counts.modified)}</span>
  </button>
  <button
    type="button"
    class="status-pill tone-removed"
    class:is-active={includeRemoved}
    aria-pressed={includeRemoved}
    onclick={() => (includeRemoved = !includeRemoved)}
  >
    <span>− {i18n.t("diff.summary.removed")}</span>
    <span class="pill-count mono">{i18n.formatNumber(counts.removed)}</span>
  </button>
  <button
    type="button"
    class="status-pill tone-error"
    class:is-active={includeErrors}
    aria-pressed={includeErrors}
    onclick={() => (includeErrors = !includeErrors)}
  >
    <span>! {i18n.t("diff.summary.error")}</span>
    <span class="pill-count mono">{i18n.formatNumber(counts.error)}</span>
  </button>
  <button
    type="button"
    class="status-pill tone-unchanged"
    class:is-active={includeUnchanged}
    aria-pressed={includeUnchanged}
    onclick={() => (includeUnchanged = !includeUnchanged)}
  >
    <span>= {i18n.t("diff.summary.unchanged")}</span>
    <span class="pill-count mono">{i18n.formatNumber(counts.unchanged)}</span>
  </button>
</div>

<style>
  .status-pill-grid {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .status-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 9px;
    border-radius: var(--radius-full);
    border: 1px solid var(--border-default);
    background-color: var(--bg-subtle);
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
    opacity: 0.65;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast),
      opacity var(--transition-fast);
  }

  .status-pill:hover {
    opacity: 0.92;
  }

  .status-pill.is-active {
    opacity: 1;
    font-weight: 600;
  }

  .status-pill.tone-added.is-active {
    background-color: var(--tone-success-bg);
    border-color: var(--tone-success-border);
    color: var(--tone-success);
  }

  .status-pill.tone-modified.is-active {
    background-color: var(--tone-warning-bg);
    border-color: var(--tone-warning-border);
    color: var(--tone-warning);
  }

  .status-pill.tone-removed.is-active,
  .status-pill.tone-error.is-active {
    background-color: var(--tone-danger-bg);
    border-color: var(--tone-danger-border);
    color: var(--tone-danger);
  }

  .status-pill.tone-unchanged.is-active {
    background-color: var(--tone-neutral-bg);
    border-color: var(--tone-neutral-border);
    color: var(--tone-neutral);
  }

  .pill-count {
    font-size: 0.7rem;
    opacity: 0.85;
  }
</style>
