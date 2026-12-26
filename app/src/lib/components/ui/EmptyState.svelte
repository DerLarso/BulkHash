<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    description?: string;
    tone?: "neutral" | "error";
    compact?: boolean;
    icon?: Snippet;
    actions?: Snippet;
  }

  let { title, description, tone = "neutral", compact = false, icon, actions }: Props = $props();
</script>

<div
  class="empty-state"
  class:is-error={tone === "error"}
  class:is-compact={compact}
  role={tone === "error" ? "alert" : undefined}
>
  {#if icon}
    <div class="empty-icon" aria-hidden="true">
      {@render icon()}
    </div>
  {/if}
  <h3 class="empty-title">{title}</h3>
  {#if description}
    <p class="empty-description">{description}</p>
  {/if}
  {#if actions}
    <div class="empty-actions">
      {@render actions()}
    </div>
  {/if}
</div>

<style>
  .empty-state {
    flex: 1 1 auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    gap: var(--space-2);
    padding: var(--space-8) var(--space-6);
    border-radius: var(--radius-lg);
    border: 1px dashed var(--border-default);
    background-color: var(--bg-surface);
  }

  .empty-state.is-compact {
    padding: var(--space-5);
  }

  .empty-state.is-error {
    border-style: solid;
    border-color: var(--tone-danger-border);
    background-color: var(--tone-danger-bg);
  }

  .empty-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    margin-bottom: var(--space-1);
  }

  .empty-state.is-error .empty-icon {
    background-color: transparent;
    color: var(--tone-danger);
  }

  .empty-title {
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
  }

  .empty-state.is-error .empty-title {
    color: var(--tone-danger);
  }

  .empty-description {
    max-width: 46ch;
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .empty-actions {
    margin-top: var(--space-3);
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
  }

  .empty-state.is-compact .empty-actions {
    margin-top: var(--space-2);
  }
</style>
