<script lang="ts">
  import type { Snippet } from "svelte";

  type CardPadding = "none" | "sm" | "md" | "lg";

  interface Props {
    title?: string;
    subtitle?: string;
    padding?: CardPadding;
    fill?: boolean;
    actions?: Snippet;
    children?: Snippet;
  }

  let { title, subtitle, padding = "md", fill = false, actions, children }: Props = $props();

  const hasHeader = $derived(Boolean(title || subtitle || actions));
</script>

<section class={[`card pad-${padding}`, { "is-fill": fill }]}>
  {#if hasHeader}
    <header class="card-header">
      <div class="card-heading">
        {#if title}
          <h2 class="card-title">{title}</h2>
        {/if}
        {#if subtitle}
          <p class="card-subtitle">{subtitle}</p>
        {/if}
      </div>
      {#if actions}
        <div class="card-actions">
          {@render actions()}
        </div>
      {/if}
    </header>
  {/if}

  {#if children}
    <div class="card-body">
      {@render children()}
    </div>
  {/if}
</section>

<style>
  .card {
    background-color: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-xs);
  }

  .card.is-fill {
    flex: 1 1 auto;
    display: flex;
    flex-direction: column;
  }

  .card.is-fill .card-body {
    flex: 1 1 auto;
    display: flex;
    flex-direction: column;
  }

  .pad-none {
    padding: 0;
  }

  .pad-sm {
    padding: var(--space-3);
  }

  .pad-md {
    padding: var(--space-5);
  }

  .pad-lg {
    padding: var(--space-6);
  }

  .card-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-4);
  }

  .card-heading {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .card-title {
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
  }

  .card-subtitle {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .card-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .card-body {
    min-width: 0;
  }
</style>
