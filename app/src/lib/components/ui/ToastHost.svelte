<script lang="ts">
  import { getAppStores } from "../../stores";

  const { i18n, workspace } = getAppStores();
</script>

{#if workspace.toasts.length > 0}
  <aside class="toast-host" aria-label={i18n.t("toast.regionLabel")} aria-live="polite">
    {#each workspace.toasts as toast (toast.id)}
      <div class="toast tone-{toast.tone}" role="status">
        <div class="toast-content">
          <strong class="toast-title">{toast.title}</strong>
          {#if toast.message}
            <p class="toast-message">{toast.message}</p>
          {/if}
        </div>
        <button
          type="button"
          class="toast-close"
          aria-label={i18n.t("toast.dismiss")}
          onclick={() => workspace.dismissToast(toast.id)}
        >
          ×
        </button>
      </div>
    {/each}
  </aside>
{/if}

<style>
  .toast-host {
    position: fixed;
    right: var(--space-5);
    bottom: var(--space-5);
    z-index: 100;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: min(360px, calc(100vw - 2 * var(--space-5)));
    pointer-events: none;
  }

  .toast {
    pointer-events: auto;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-glass);
    background-color: var(--bg-glass-elevated);
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
    box-shadow: var(--shadow-md);
    border-left-width: 3px;
  }

  .tone-neutral {
    border-left-color: var(--border-strong);
  }

  .tone-info {
    border-left-color: var(--tone-info);
  }

  .tone-success {
    border-left-color: var(--tone-success);
  }

  .tone-warning {
    border-left-color: var(--tone-warning);
  }

  .tone-danger {
    border-left-color: var(--tone-danger);
  }

  .toast-content {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .toast-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .toast-message {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    word-break: break-word;
  }

  .toast-close {
    flex-shrink: 0;
    width: 24px;
    height: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font-size: 1rem;
    line-height: 1;
    transition: background-color var(--transition-fast), color var(--transition-fast);
  }

  .toast-close:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }
</style>
