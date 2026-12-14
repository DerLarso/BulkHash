<script lang="ts">
  import { onDestroy } from "svelte";
  import { getAppStores } from "../../stores";
  import { copyToClipboard, truncateClipboardSnippet } from "../../utils/clipboard";

  export type CopyButtonVariant = "icon" | "chip" | "button" | "pill";
  export type CopyButtonSize = "xs" | "sm";
  export type CopyButtonKind = "hash" | "name" | "folderName" | "path" | "text";

  interface Props {
    /** Exact string copied to the clipboard on click. */
    value: string;
    /** Visual presentation variant. */
    variant?: CopyButtonVariant;
    /** Compact sizing for `icon` variant (`xs` for tree rows, `sm` for headers/lists). */
    size?: CopyButtonSize;
    /** Semantic kind used for default icons, tooltips, and toast feedback. */
    kind?: CopyButtonKind;
    /** Optional custom label (used by `chip`, `button`, and `pill` variants). */
    label?: string;
    /** Optional custom label shown briefly right after copying. */
    copiedLabel?: string;
    /** Optional custom tooltip / aria-label override. */
    title?: string;
    /** Display a subtle toast notification confirming the copied value (default: `true`). */
    notify?: boolean;
    /** Stops click event bubbling when embedded inside clickable rows (default: `true`). */
    stopPropagation?: boolean;
  }

  let {
    value,
    variant = "icon",
    size = "sm",
    kind = "text",
    label,
    copiedLabel,
    title,
    notify = true,
    stopPropagation = true,
  }: Props = $props();

  const { i18n, workspace } = getAppStores();

  let copied = $state(false);
  let resetTimer: ReturnType<typeof setTimeout> | null = null;

  const defaultTooltip = $derived.by(() => {
    switch (kind) {
      case "hash":
        return i18n.t("clipboard.tooltipHash");
      case "name":
        return i18n.t("clipboard.tooltipName");
      case "folderName":
        return i18n.t("clipboard.tooltipFolderName");
      case "path":
        return i18n.t("clipboard.tooltipPath");
      default:
        return i18n.t("clipboard.tooltipText");
    }
  });

  const defaultChipLabel = $derived.by(() => {
    switch (kind) {
      case "hash":
        return i18n.t("clipboard.shortHash");
      case "name":
        return i18n.t("clipboard.shortName");
      case "folderName":
        return i18n.t("clipboard.shortName");
      case "path":
        return i18n.t("clipboard.shortPath");
      default:
        return i18n.t("clipboard.copy");
    }
  });

  const toastTitle = $derived.by(() => {
    switch (kind) {
      case "hash":
        return i18n.t("clipboard.copiedHashTitle");
      case "name":
        return i18n.t("clipboard.copiedNameTitle");
      case "folderName":
        return i18n.t("clipboard.copiedFolderNameTitle");
      case "path":
        return i18n.t("clipboard.copiedPathTitle");
      default:
        return i18n.t("clipboard.copiedTitle");
    }
  });

  const resolvedTitle = $derived(
    title ??
      (variant === "pill" && value
        ? i18n.t("clipboard.tooltipWithValue", { label: defaultTooltip, value })
        : defaultTooltip),
  );

  const resolvedLabel = $derived(
    label ?? (variant === "chip" ? defaultChipLabel : i18n.t("clipboard.copy")),
  );
  const resolvedCopiedLabel = $derived(copiedLabel ?? i18n.t("clipboard.copied"));

  async function handleClick(event: MouseEvent) {
    if (stopPropagation) {
      event.stopPropagation();
    }
    if (!value) {
      return;
    }

    const ok = await copyToClipboard(value);
    if (ok) {
      copied = true;
      if (resetTimer !== null) {
        clearTimeout(resetTimer);
      }
      resetTimer = setTimeout(() => {
        copied = false;
        resetTimer = null;
      }, 1_600);

      if (notify) {
        workspace.notify({
          tone: "success",
          title: toastTitle,
          message: truncateClipboardSnippet(value),
          durationMs: 2_200,
        });
      }
    } else if (notify) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("clipboard.errorTitle"),
        message: i18n.t("clipboard.errorMessage"),
      });
    }
  }

  onDestroy(() => {
    if (resetTimer !== null) {
      clearTimeout(resetTimer);
    }
  });
</script>

<button
  type="button"
  class="copy-btn variant-{variant} size-{size}"
  class:is-copied={copied}
  class:mono={variant === "pill"}
  title={resolvedTitle}
  aria-label={resolvedTitle}
  disabled={!value}
  onclick={(event) => void handleClick(event)}
>
  {#if copied}
    <svg
      class="copy-icon"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="2.2"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <polyline points="20 6 9 17 4 12" />
    </svg>
  {:else if kind === "name" || kind === "folderName"}
    <svg
      class="copy-icon"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.9"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
      <polyline points="14 2 14 8 20 8" />
      <line x1="8" x2="16" y1="13" y2="13" />
      <line x1="8" x2="13" y1="17" y2="17" />
    </svg>
  {:else if kind === "path"}
    <svg
      class="copy-icon"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.9"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <rect width="14" height="14" x="8" y="8" rx="2" ry="2" />
      <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />
    </svg>
  {:else if kind === "hash"}
    <svg
      class="copy-icon"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.9"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <line x1="4" x2="20" y1="9" y2="9" />
      <line x1="4" x2="20" y1="15" y2="15" />
      <line x1="10" x2="8" y1="3" y2="21" />
      <line x1="16" x2="14" y1="3" y2="21" />
    </svg>
  {:else}
    <svg
      class="copy-icon"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      stroke-width="1.9"
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden="true"
    >
      <rect width="14" height="14" x="8" y="8" rx="2" ry="2" />
      <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" />
    </svg>
  {/if}

  {#if variant === "pill"}
    <span class="pill-text">{copied ? resolvedCopiedLabel : resolvedLabel}</span>
  {:else if variant !== "icon"}
    <span>{copied ? resolvedCopiedLabel : resolvedLabel}</span>
  {/if}
</button>

<style>
  .copy-btn {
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

  .copy-btn:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .copy-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  /* Icon-only compact trigger */
  .copy-btn.variant-icon.size-sm {
    width: 30px;
    height: 30px;
    padding: 0;
    border-radius: var(--radius-md);
  }

  .copy-btn.variant-icon.size-xs {
    width: 24px;
    height: 24px;
    padding: 0;
    border-radius: var(--radius-sm);
  }

  .copy-btn.variant-icon:hover:not(:disabled) {
    background-color: var(--bg-hover);
    border-color: var(--border-subtle);
    color: var(--text-primary);
  }

  .copy-btn.variant-icon .copy-icon {
    width: 14px;
    height: 14px;
  }

  .copy-btn.variant-icon.size-xs .copy-icon {
    width: 13px;
    height: 13px;
  }

  /* Compact chip trigger (matches RevealInExplorerButton & inspector rows) */
  .copy-btn.variant-chip {
    padding: 2px 7px;
    border-color: var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 0.68rem;
  }

  .copy-btn.variant-chip:hover:not(:disabled) {
    background-color: var(--bg-hover);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .copy-btn.variant-chip .copy-icon {
    width: 12px;
    height: 12px;
  }

  /* Secondary action button (matches Button size="sm") */
  .copy-btn.variant-button {
    height: 30px;
    padding: 0 var(--space-3);
    border-radius: var(--radius-md);
    border-color: var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-primary);
    font-size: var(--text-xs);
  }

  .copy-btn.variant-button:hover:not(:disabled) {
    background-color: var(--bg-hover);
    border-color: var(--border-strong);
  }

  .copy-btn.variant-button .copy-icon {
    width: 14px;
    height: 14px;
  }

  /* Clickable inline monospace hash pill for tree rows & selection bars */
  .copy-btn.variant-pill {
    padding: 1px 6px;
    gap: 4px;
    border-radius: var(--radius-sm);
    border-color: transparent;
    background-color: transparent;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 400;
  }

  .copy-btn.variant-pill .copy-icon {
    width: 11px;
    height: 11px;
    opacity: 0.55;
    transition: opacity var(--transition-fast);
  }

  .copy-btn.variant-pill:hover:not(:disabled) {
    background-color: var(--bg-surface);
    border-color: var(--border-default);
    color: var(--text-primary);
  }

  .copy-btn.variant-pill:hover:not(:disabled) .copy-icon {
    opacity: 1;
  }

  /* Success feedback state across all variants */
  .copy-btn.is-copied,
  .copy-btn.is-copied:hover {
    background-color: var(--tone-success-bg);
    border-color: var(--tone-success-border);
    color: var(--tone-success);
  }

  .copy-btn.is-copied .copy-icon {
    opacity: 1;
  }
</style>
