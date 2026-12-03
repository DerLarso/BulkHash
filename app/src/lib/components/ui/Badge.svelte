<script lang="ts">
  import type { Snippet } from "svelte";
  import type { SemanticTone } from "../../types/ui";

  interface Props {
    tone?: SemanticTone;
    dot?: boolean;
    children?: Snippet;
  }

  let { tone = "neutral", dot = false, children }: Props = $props();
</script>

<span class="badge tone-{tone}">
  {#if dot}
    <span class="dot" aria-hidden="true"></span>
  {/if}
  {#if children}
    {@render children()}
  {/if}
</span>

<style>
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 8px;
    border-radius: var(--radius-full);
    border: 1px solid transparent;
    font-size: var(--text-xs);
    font-weight: 500;
    line-height: 1.4;
    white-space: nowrap;
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-full);
    background-color: currentColor;
    flex-shrink: 0;
  }

  .tone-neutral {
    color: var(--tone-neutral);
    background-color: var(--tone-neutral-bg);
    border-color: var(--tone-neutral-border);
  }

  .tone-info {
    color: var(--tone-info);
    background-color: var(--tone-info-bg);
    border-color: var(--tone-info-border);
  }

  .tone-success {
    color: var(--tone-success);
    background-color: var(--tone-success-bg);
    border-color: var(--tone-success-border);
  }

  .tone-warning {
    color: var(--tone-warning);
    background-color: var(--tone-warning-bg);
    border-color: var(--tone-warning-border);
  }

  .tone-danger {
    color: var(--tone-danger);
    background-color: var(--tone-danger-bg);
    border-color: var(--tone-danger-border);
  }
</style>
