<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { isTauriRuntime } from "../../api";
  import { getAppStores } from "../../stores";
  import { Button, Card, RevealInExplorerButton } from "../ui";

  interface Props {
    ariaLabel: string;
    title: string;
    subtitle: string;
    exporting: boolean;
    saveDisabled?: boolean;
    saveLabel: string;
    saveIcon?: "download" | "lock";
    lastSavedPath: string | null;
    lastSavedTitleSuffix?: string | null;
    lastSavedMeta?: string | null;
    maxWidth?: number;
    onClose: () => void;
    onChangeFormat?: () => void;
    onSave: () => void;
    config: Snippet;
    preview: Snippet;
  }

  let {
    ariaLabel,
    title,
    subtitle,
    exporting,
    saveDisabled = false,
    saveLabel,
    saveIcon = "download",
    lastSavedPath,
    lastSavedTitleSuffix = null,
    lastSavedMeta = null,
    maxWidth = 960,
    onClose,
    onChangeFormat,
    onSave,
    config,
    preview,
  }: Props = $props();

  const { i18n, shortcuts } = getAppStores();

  function handleBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget && !exporting) {
      onClose();
    }
  }

  onMount(() => {
    return shortcuts.bind("action.cancel", () => {
      if (!exporting) {
        onClose();
      }
      return true;
    });
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="export-backdrop" onclick={handleBackdropClick}>
  <div
    class="export-modal"
    style={`max-width: ${maxWidth}px`}
    role="dialog"
    aria-modal="true"
    aria-label={ariaLabel}
  >
    <Card {title} {subtitle}>
      {#snippet actions()}
        <div class="header-actions">
          {#if onChangeFormat}
            <Button variant="ghost" size="sm" disabled={exporting} onclick={onChangeFormat}>
              ← {i18n.t("diff.export.changeFormat")}
            </Button>
          {/if}
          <Button variant="ghost" size="sm" disabled={exporting} onclick={onClose}>
            {i18n.t("common.close")}
          </Button>
        </div>
      {/snippet}

      <div class="export-layout">
        <div class="config-column">
          {@render config()}
        </div>
        <div class="preview-column">
          {@render preview()}
        </div>
      </div>

      {#if lastSavedPath}
        <div class="saved-banner" role="status">
          <div class="saved-banner-info">
            <span class="saved-banner-label">
              {i18n.t("diff.export.savedBannerTitle")}
              {#if lastSavedTitleSuffix}
                · {lastSavedTitleSuffix}
              {/if}
            </span>
            <code class="saved-banner-path mono" title={lastSavedPath}>{lastSavedPath}</code>
            {#if lastSavedMeta}
              <span class="saved-banner-meta mono">{lastSavedMeta}</span>
            {/if}
          </div>
          <RevealInExplorerButton path={lastSavedPath} variant="button" />
        </div>
      {/if}

      <div class="modal-footer">
        <Button variant="secondary" size="sm" disabled={exporting} onclick={onClose}>
          {i18n.t("common.close")}
        </Button>
        <Button
          variant="primary"
          size="sm"
          disabled={exporting || saveDisabled || !isTauriRuntime()}
          onclick={onSave}
        >
          {#if saveIcon === "lock"}
            <svg
              class="btn-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <rect x="3" y="11" width="18" height="11" rx="2" ry="2" />
              <path d="M7 11V7a5 5 0 0 1 10 0v4" />
            </svg>
          {:else}
            <svg
              class="btn-icon"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              stroke-linecap="round"
              stroke-linejoin="round"
              aria-hidden="true"
            >
              <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
              <polyline points="7 10 12 15 17 10" />
              <line x1="12" x2="12" y1="15" y2="3" />
            </svg>
          {/if}
          <span>{saveLabel}</span>
        </Button>
      </div>
    </Card>
  </div>
</div>

<style>
  .export-backdrop {
    position: fixed;
    inset: var(--active-titlebar-height, 0px) 0 0 0;
    z-index: 75;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
    background-color: color-mix(in srgb, var(--bg-canvas) 58%, transparent);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    animation: export-fade-in 140ms ease;
  }

  .export-modal {
    width: 100%;
    max-height: calc(100vh - var(--active-titlebar-height, 0px) - var(--space-10));
    overflow-y: auto;
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-md);
    animation: export-scale-in 160ms cubic-bezier(0.2, 0, 0, 1);
  }

  .header-actions {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
  }

  .export-layout {
    display: grid;
    grid-template-columns: minmax(280px, 340px) minmax(0, 1fr);
    gap: var(--space-5);
    align-items: start;
  }

  .config-column {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .preview-column {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
  }

  .saved-banner {
    margin-top: var(--space-4);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--tone-success-border);
    background-color: var(--tone-success-bg);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .saved-banner-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1 1 auto;
  }

  .saved-banner-label {
    font-size: 0.72rem;
    font-weight: 600;
    color: var(--tone-success);
  }

  .saved-banner-path {
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .saved-banner-meta {
    font-size: 0.72rem;
    color: var(--text-secondary);
  }

  .modal-footer {
    margin-top: var(--space-4);
    padding-top: var(--space-3);
    border-top: 1px solid var(--border-subtle);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
  }

  .btn-icon {
    width: 14px;
    height: 14px;
    flex-shrink: 0;
  }

  @media (max-width: 780px) {
    .export-layout {
      grid-template-columns: 1fr;
    }
  }

  @keyframes export-fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes export-scale-in {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.98);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .export-backdrop,
    .export-modal {
      animation: none;
    }
  }
</style>
