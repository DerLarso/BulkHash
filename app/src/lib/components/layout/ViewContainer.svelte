<script lang="ts">
  import type { Snippet } from "svelte";

  type ContainerWidth = "narrow" | "default" | "wide" | "full";

  interface Props {
    width?: ContainerWidth;
    children?: Snippet;
  }

  let { width = "full", children }: Props = $props();
</script>

<div class="view-container width-{width}">
  {#if children}
    {@render children()}
  {/if}
</div>

<style>
  .view-container {
    width: 100%;
    min-height: 100%;
    display: flex;
    flex-direction: column;
    margin: 0 auto;
    padding: var(--space-5) clamp(var(--space-5), 2vw, var(--space-8));
  }

  .width-narrow {
    max-width: 760px;
  }

  .width-default {
    max-width: 1040px;
  }

  .width-wide {
    max-width: 1320px;
  }

  .width-full {
    max-width: none;
  }
</style>
