<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    titlebar?: Snippet;
    sidebar?: Snippet;
    topbar?: Snippet;
    statusbar?: Snippet;
    children?: Snippet;
  }

  let { titlebar, sidebar, topbar, statusbar, children }: Props = $props();
</script>

<div class={["app-frame", { "has-titlebar": Boolean(titlebar) }]}>
  {#if titlebar}
    <div class="shell-titlebar">
      {@render titlebar()}
    </div>
  {/if}

  <div class={["app-shell", { "has-sidebar": Boolean(sidebar) }]}>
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

      <main class={["shell-main", { "has-statusbar": Boolean(statusbar) }]}>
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
</div>

<style>
  .app-frame {
    --active-titlebar-height: 0px;
    display: flex;
    flex-direction: column;
    height: 100vh;
    width: 100vw;
    overflow: hidden;
    background-color: var(--bg-canvas);
    color: var(--text-primary);
  }

  .app-frame.has-titlebar {
    --active-titlebar-height: var(--titlebar-height);
  }

  .shell-titlebar {
    position: relative;
    flex-shrink: 0;
    z-index: 120;
  }

  .app-shell {
    flex: 1 1 auto;
    min-height: 0;
    width: 100%;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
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
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .shell-topbar {
    position: sticky;
    top: 0;
    z-index: 30;
    flex-shrink: 0;
    border-bottom: 1px solid var(--border-glass);
    background-color: var(--bg-glass);
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
  }

  .shell-main {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    overscroll-behavior: none;
  }

  .shell-main.has-statusbar {
    padding-bottom: calc(var(--statusbar-height) + var(--space-3));
  }

  .shell-statusbar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 30;
    background-color: var(--bg-glass);
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
    border-top: 1px solid var(--border-glass);
    box-shadow: var(--shadow-glass-up);
  }

  .shell-statusbar::before {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    bottom: 100%;
    height: 18px;
    pointer-events: none;
    background: linear-gradient(
      to bottom,
      transparent,
      color-mix(in srgb, var(--bg-canvas) 45%, transparent)
    );
  }
</style>
