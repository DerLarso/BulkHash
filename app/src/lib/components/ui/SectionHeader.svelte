<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    title: string;
    description?: string;
    actions?: Snippet;
  }

  let { title, description, actions }: Props = $props();
</script>

<header class="section-header">
  <div class="section-copy">
    <h1 class="section-title">{title}</h1>
    {#if description}
      <p class="section-description">{description}</p>
    {/if}
  </div>
  {#if actions}
    <div class="section-actions">
      {@render actions()}
    </div>
  {/if}
</header>

<style>
  .section-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }

  .section-copy {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .section-title {
    font-size: var(--text-xl);
    font-weight: 650;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    line-height: 1.25;
  }

  .section-description {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .section-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }
</style>
