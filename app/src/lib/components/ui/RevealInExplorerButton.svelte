<script lang="ts">
  import { formatDialogError, isTauriRuntime, revealInFileManager } from "../../api";
  import { getAppStores } from "../../stores";

  type RevealVariant = "icon" | "chip" | "button";
  type RevealIconSize = "xs" | "sm";

  interface Props {
    /** Absolute filesystem path (or root base path when `relativePath` is supplied). */
    path: string;
    /** Optional `/`-separated relative path inside `path`. */
    relativePath?: string | null;
    /** Visual presentation variant. */
    variant?: RevealVariant;
    /** Compact sizing for `icon` variant (`xs` for tree rows, `sm` for list/card rows). */
    size?: RevealIconSize;
    /** Optional custom button text (used by `chip` and `button` variants). */
    label?: string;
    /** Optional custom tooltip / aria-label override. */
    title?: string;
    /** Stops click event bubbling when embedded inside clickable rows (default: `true`). */
    stopPropagation?: boolean;
  }

  let {
    path,
    relativePath = null,
    variant = "icon",
    size = "sm",
    label,
    title,
    stopPropagation = true,
  }: Props = $props();

  const { i18n, workspace } = getAppStores();

  let busy = $state(false);

  const resolvedTitle = $derived(title ?? i18n.t("reveal.tooltip"));
  const resolvedLabel = $derived(
    label ?? (variant === "chip" ? i18n.t("reveal.shortLabel") : i18n.t("reveal.label")),
  );

  async function handleClick(event: MouseEvent) {
    if (stopPropagation) {
      event.stopPropagation();
    }
    if (busy || !path.trim()) {
      return;
    }
    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("reveal.desktopOnlyTitle"),
        message: i18n.t("reveal.desktopOnlyMessage"),
      });
      return;
    }

    busy = true;
    try {
      const result = await revealInFileManager({
        path,
        relative_path: relativePath ?? undefined,
      });
      if (result.fallback_to_parent) {
        workspace.notify({
          tone: "info",
          title: i18n.t("reveal.parentOpenedTitle"),
          message: i18n.t("reveal.parentOpenedMessage", { path: result.revealed_path }),
        });
      }
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("reveal.errorTitle"),
        message: formatDialogError(err),
      });
    } finally {
      busy = false;
    }
  }
</script>

<button
  type="button"
  class="reveal-btn variant-{variant} size-{size}"
  title={resolvedTitle}
  aria-label={resolvedTitle}
  disabled={busy}
  onclick={(event) => void handleClick(event)}
>
  <svg
    class="reveal-icon"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.9"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path d="M20 20a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 4H4a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2Z" />
    <path d="M12 11h5v5" />
    <path d="m11 17 6-6" />
  </svg>
  {#if variant !== "icon"}
    <span>{resolvedLabel}</span>
  {/if}
</button>

<style>
  .reveal-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    background: transparent;
    color: var(--text-muted);
    font-weight: 500;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: pointer;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast),
      opacity var(--transition-fast);
  }

  .reveal-btn:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .reveal-btn:disabled {
    opacity: 0.45;
    cursor: wait;
  }

  /* Icon-only compact trigger */
  .reveal-btn.variant-icon.size-sm {
    width: 30px;
    height: 30px;
    padding: 0;
    border-radius: var(--radius-md);
  }

  .reveal-btn.variant-icon.size-xs {
    width: 24px;
    height: 24px;
    padding: 0;
    border-radius: var(--radius-sm);
  }

  .reveal-btn.variant-icon:hover:not(:disabled) {
    background-color: var(--bg-hover);
    border-color: var(--border-subtle);
    color: var(--text-primary);
  }

  .reveal-btn.variant-icon .reveal-icon {
    width: 14px;
    height: 14px;
  }

  .reveal-btn.variant-icon.size-xs .reveal-icon {
    width: 13px;
    height: 13px;
  }

  /* Compact chip trigger (matches inspector & metadata path rows) */
  .reveal-btn.variant-chip {
    padding: 2px 7px;
    border-color: var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 0.68rem;
  }

  .reveal-btn.variant-chip:hover:not(:disabled) {
    background-color: var(--bg-hover);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .reveal-btn.variant-chip .reveal-icon {
    width: 12px;
    height: 12px;
  }

  /* Secondary action button (matches Button size="sm") */
  .reveal-btn.variant-button {
    height: 30px;
    padding: 0 var(--space-3);
    border-radius: var(--radius-md);
    border-color: var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-primary);
    font-size: var(--text-xs);
  }

  .reveal-btn.variant-button:hover:not(:disabled) {
    background-color: var(--bg-hover);
    border-color: var(--border-strong);
  }

  .reveal-btn.variant-button .reveal-icon {
    width: 14px;
    height: 14px;
  }
</style>
