<script lang="ts">
  import type { Snippet } from "svelte";

  type ContainerWidth = "narrow" | "default" | "wide" | "full";

  interface Props {
    width?: ContainerWidth;
    children?: Snippet;
  }

  let { width = "default", children }: Props = $props();
</script>

<div class="view-container width-{width}">
  {#if children}
    {@render children()}
  {/if}
</div>

<style>
  .view-container {
    width: 100%;
    margin: 0 auto;
    padding: var(--space-6) var(--space-6) var(--space-10);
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
