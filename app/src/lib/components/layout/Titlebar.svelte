<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { isTauriRuntime } from "../../api";
  import { isMacPlatform } from "../../shortcuts";
  import { getAppStores } from "../../stores";

  const { app, i18n } = getAppStores();

  const isMac = $derived(isMacPlatform(app.info?.platform.os));

  let isMaximized = $state(false);
  let isFocused = $state(true);

  async function syncMaximizedState() {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      isMaximized = await getCurrentWindow().isMaximized();
    } catch {
      // Ignore if window state cannot be queried.
    }
  }

  onMount(() => {
    if (!isTauriRuntime()) {
      return;
    }

    const win = getCurrentWindow();
    let active = true;
    const unlisteners: Array<() => void> = [];

    void syncMaximizedState();

    void (async () => {
      try {
        const unlistenResize = await win.onResized(() => {
          void syncMaximizedState();
        });
        if (active) {
          unlisteners.push(unlistenResize);
        } else {
          unlistenResize();
        }
      } catch {
        // Ignore if resize events are unavailable.
      }

      try {
        const unlistenFocus = await win.onFocusChanged(({ payload }) => {
          isFocused = payload;
        });
        if (active) {
          unlisteners.push(unlistenFocus);
        } else {
          unlistenFocus();
        }
      } catch {
        // Ignore if focus events are unavailable.
      }
    })();

    return () => {
      active = false;
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  });

  function handleMouseDown(event: MouseEvent) {
    if (event.button !== 0 || !isTauriRuntime()) {
      return;
    }

    const target = event.target as HTMLElement | null;
    if (target?.closest("button, a, input, select, textarea, [data-no-drag]")) {
      return;
    }

    const win = getCurrentWindow();
    if (event.detail === 2) {
      void win.toggleMaximize();
    } else if (event.detail === 1) {
      void win.startDragging();
    }
  }

  function handleMinimize() {
    if (!isTauriRuntime()) {
      return;
    }
    void getCurrentWindow().minimize();
  }

  function handleToggleMaximize() {
    if (!isTauriRuntime()) {
      return;
    }
    void getCurrentWindow().toggleMaximize();
  }

  function handleClose() {
    if (!isTauriRuntime()) {
      return;
    }
    void getCurrentWindow().close();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<header
  class="titlebar"
  class:is-unfocused={!isFocused}
  class:is-mac={isMac}
  onmousedown={handleMouseDown}
>
  <div class="titlebar-left">
    {#if isMac}
      <div class="mac-controls" data-no-drag>
        <button
          type="button"
          class="mac-dot mac-close"
          aria-label={i18n.t("titlebar.close")}
          title={i18n.t("titlebar.close")}
          onclick={handleClose}
        >
          <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
            <path d="M3.5 3.5 8.5 8.5M8.5 3.5l-5 5" />
          </svg>
        </button>
        <button
          type="button"
          class="mac-dot mac-minimize"
          aria-label={i18n.t("titlebar.minimize")}
          title={i18n.t("titlebar.minimize")}
          onclick={handleMinimize}
        >
          <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
            <path d="M3 6h6" />
          </svg>
        </button>
        <button
          type="button"
          class="mac-dot mac-maximize"
          aria-label={isMaximized ? i18n.t("titlebar.restore") : i18n.t("titlebar.maximize")}
          title={isMaximized ? i18n.t("titlebar.restore") : i18n.t("titlebar.maximize")}
          onclick={handleToggleMaximize}
        >
          <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" aria-hidden="true">
            <path d="M3.5 6h5M6 3.5v5" />
          </svg>
        </button>
      </div>
    {:else}
      <span class="titlebar-brand" aria-hidden="true">
        <span class="brand-badge">#</span>
      </span>
    {/if}
  </div>

  <div class="titlebar-center">
    {#if isMac}
      <span class="brand-badge brand-badge-sm" aria-hidden="true">#</span>
    {/if}
    <span class="titlebar-title">{app.appName}</span>
  </div>

  <div class="titlebar-right">
    {#if !isMac}
      <div class="window-controls" data-no-drag>
        <button
          type="button"
          class="win-btn"
          aria-label={i18n.t("titlebar.minimize")}
          title={i18n.t("titlebar.minimize")}
          onclick={handleMinimize}
        >
          <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" aria-hidden="true">
            <path d="M2.5 6.5h7" />
          </svg>
        </button>

        <button
          type="button"
          class="win-btn"
          aria-label={isMaximized ? i18n.t("titlebar.restore") : i18n.t("titlebar.maximize")}
          title={isMaximized ? i18n.t("titlebar.restore") : i18n.t("titlebar.maximize")}
          onclick={handleToggleMaximize}
        >
          {#if isMaximized}
            <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" aria-hidden="true">
              <rect x="2.25" y="3.75" width="6" height="6" rx="1" />
              <path d="M4.25 3.75V2.75a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H8.25" />
            </svg>
          {:else}
            <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linejoin="round" aria-hidden="true">
              <rect x="2.5" y="2.5" width="7" height="7" rx="1" />
            </svg>
          {/if}
        </button>

        <button
          type="button"
          class="win-btn win-btn-close"
          aria-label={i18n.t("titlebar.close")}
          title={i18n.t("titlebar.close")}
          onclick={handleClose}
        >
          <svg viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" aria-hidden="true">
            <path d="M3 3l6 6M9 3 3 9" />
          </svg>
        </button>
      </div>
    {/if}
  </div>
</header>

<style>
  .titlebar {
    height: var(--titlebar-height, 38px);
    width: 100%;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    background-color: var(--bg-surface);
    border-bottom: 1px solid var(--border-subtle);
    color: var(--text-primary);
    user-select: none;
    -webkit-user-select: none;
    flex-shrink: 0;
  }

  .titlebar-left {
    display: flex;
    align-items: center;
    height: 100%;
    padding-left: var(--space-3);
    min-width: 0;
  }

  .titlebar-brand {
    display: inline-flex;
    align-items: center;
    pointer-events: none;
  }

  .brand-badge {
    width: 20px;
    height: 20px;
    border-radius: 5px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-family: var(--font-mono);
    font-size: 0.72rem;
    font-weight: 700;
    line-height: 1;
    background-color: var(--accent);
    color: var(--text-inverse);
    flex-shrink: 0;
    transition: opacity var(--transition-fast);
  }

  .brand-badge-sm {
    width: 18px;
    height: 18px;
    font-size: 0.68rem;
  }

  .titlebar-center {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    min-width: 0;
    padding: 0 var(--space-3);
    pointer-events: none;
  }

  .titlebar-title {
    font-size: var(--text-sm);
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    transition: color var(--transition-fast);
  }

  .titlebar.is-unfocused .titlebar-title {
    color: var(--text-muted);
  }

  .titlebar.is-unfocused .brand-badge {
    opacity: 0.65;
  }

  .titlebar-right {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    height: 100%;
    min-width: 0;
  }

  /* Windows & Linux window controls */
  .window-controls {
    display: inline-flex;
    align-items: stretch;
    height: 100%;
  }

  .win-btn {
    width: 42px;
    height: 100%;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .win-btn svg {
    width: 12px;
    height: 12px;
    display: block;
  }

  .win-btn:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .win-btn:active {
    background-color: var(--bg-active);
  }

  .win-btn-close:hover {
    background-color: #dc2626;
    color: #ffffff;
  }

  .win-btn-close:active {
    background-color: #b91c1c;
    color: #ffffff;
  }

  .titlebar.is-unfocused .win-btn:not(:hover) {
    color: var(--text-muted);
  }

  /* macOS traffic-light controls */
  .mac-controls {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .mac-dot {
    width: 12px;
    height: 12px;
    padding: 0;
    border-radius: var(--radius-full);
    border: 1px solid rgba(0, 0, 0, 0.14);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: rgba(0, 0, 0, 0.65);
    transition: opacity var(--transition-fast), filter var(--transition-fast);
  }

  .mac-dot svg {
    width: 8px;
    height: 8px;
    opacity: 0;
    transition: opacity var(--transition-fast);
  }

  .mac-controls:hover .mac-dot svg {
    opacity: 1;
  }

  .mac-close {
    background-color: #ff5f57;
  }

  .mac-minimize {
    background-color: #febc2e;
  }

  .mac-maximize {
    background-color: #28c840;
  }

  .titlebar.is-unfocused .mac-controls:not(:hover) .mac-dot {
    background-color: var(--border-strong);
    border-color: transparent;
  }

  .win-btn:focus-visible,
  .mac-dot:focus-visible {
    outline: none;
    box-shadow: inset 0 0 0 2px var(--accent);
  }
</style>
