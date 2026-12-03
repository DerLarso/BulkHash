<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    sidebar?: Snippet;
    topbar?: Snippet;
    statusbar?: Snippet;
    children?: Snippet;
  }

  let { sidebar, topbar, statusbar, children }: Props = $props();
</script>

<div class="app-shell" class:has-sidebar={Boolean(sidebar)}>
  {#if sidebar}
    <aside class="shell-sidebar">
      {@render sidebar()}
    </aside>
  {/if}

  <div class="shell-column">
    {#if topbar}
      <header class="shell-topbar">
        {@render topbar()}
      </header>
    {/if}

    <main class="shell-main">
      {#if children}
        {@render children()}
      {/if}
    </main>

    {#if statusbar}
      <footer class="shell-statusbar">
        {@render statusbar()}
      </footer>
    {/if}
  </div>
</div>

<style>
  .app-shell {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    height: 100vh;
    width: 100vw;
    overflow: hidden;
    background-color: var(--bg-canvas);
    color: var(--text-primary);
  }

  .app-shell.has-sidebar {
    grid-template-columns: auto minmax(0, 1fr);
  }

  .shell-sidebar {
    min-height: 0;
    border-right: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
  }

  .shell-column {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .shell-topbar {
    flex-shrink: 0;
    border-bottom: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
  }

  .shell-main {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
  }

  .shell-statusbar {
    flex-shrink: 0;
    border-top: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
  }
</style>
