<script lang="ts">
  import { goto } from "$app/navigation";
  import { onMount } from "svelte";
  import {
    formatDialogError,
    isTauriRuntime,
    pickScanFolder,
    pickSingleHashFile,
    type ClassifiedPathEntry,
  } from "../../api";
  import { getSectionHref } from "../../navigation";
  import { getAppStores, type DropZoneAccept } from "../../stores";
  import { getBaseName } from "../../utils/paths";
  import Button from "./Button.svelte";

  type DropZoneVariant = "default" | "compact";

  interface Props {
    accept?: DropZoneAccept;
    variant?: DropZoneVariant;
    title?: string;
    description?: string;
    disabled?: boolean;
    onDropEntries?: (entries: ClassifiedPathEntry[]) => void | Promise<void>;
  }

  let {
    accept = "any",
    variant = "default",
    title,
    description,
    disabled = false,
    onDropEntries,
  }: Props = $props();

  const { dragDrop, i18n, settings, workspace } = getAppStores();

  const zoneId = `dropzone-${Math.random().toString(36).slice(2, 10)}`;
  let zoneElement = $state<HTMLElement | null>(null);
  let pickingFolder = $state(false);
  let pickingFile = $state(false);

  const isWindowDragging = $derived(dragDrop.isDragging && !disabled);
  const isHovered = $derived(isWindowDragging && dragDrop.hoveredZoneId === zoneId);
  const hoverVerdict = $derived(
    isHovered ? dragDrop.evaluateAcceptance(accept) : "idle",
  );
  const isRejected = $derived(hoverVerdict === "reject");
  const isRedirect = $derived(hoverVerdict === "redirect");

  const defaultTitle = $derived.by(() => {
    if (title) {
      return title;
    }
    if (accept === "scan") {
      return i18n.t("dropzone.scan.title");
    }
    if (accept === "snapshot") {
      return i18n.t("dropzone.snapshot.title");
    }
    return i18n.t("dropzone.any.title");
  });

  const defaultDescription = $derived.by(() => {
    if (description) {
      return description;
    }
    if (accept === "scan") {
      return i18n.t("dropzone.scan.description");
    }
    if (accept === "snapshot") {
      return i18n.t("dropzone.snapshot.description");
    }
    return i18n.t("dropzone.any.description");
  });

  const activeHeadline = $derived.by(() => {
    if (!isHovered) {
      return defaultTitle;
    }
    const summary = dragDrop.hoverSummary;
    if (isRejected) {
      return i18n.t("dropzone.hover.onlySnapshots");
    }
    if (isRedirect) {
      return summary.primaryName
        ? i18n.t("dropzone.hover.openSnapshotNamed", { name: summary.primaryName })
        : i18n.t("dropzone.hover.openSnapshot");
    }
    if (summary.snapshotCount > 0 && summary.directoryCount === 0 && summary.fileCount === 0) {
      if (summary.snapshotCount > 1) {
        return i18n.t("dropzone.hover.openSnapshotsCount", {
          count: i18n.formatNumber(summary.snapshotCount),
        });
      }
      return summary.primaryName
        ? i18n.t("dropzone.hover.openSnapshotNamed", { name: summary.primaryName })
        : i18n.t("dropzone.hover.openSnapshot");
    }
    if (summary.directoryCount > 0) {
      return summary.primaryName
        ? i18n.t("dropzone.hover.scanFolderNamed", { name: summary.primaryName })
        : i18n.t("dropzone.hover.scanFolder");
    }
    if (summary.fileCount > 0) {
      return summary.primaryName
        ? i18n.t("dropzone.hover.scanFileNamed", { name: summary.primaryName })
        : i18n.t("dropzone.hover.scanFile");
    }
    return i18n.t("dropzone.hover.release");
  });

  const activeSubline = $derived.by(() => {
    if (!isHovered) {
      return defaultDescription;
    }
    if (isRejected) {
      return i18n.t("dropzone.hover.onlySnapshotsHint");
    }
    if (isRedirect) {
      return i18n.t("dropzone.hover.redirectExplorerHint");
    }
    return i18n.t("dropzone.hover.releaseHint");
  });

  async function handleBrowseFolder() {
    if (pickingFolder || disabled) {
      return;
    }
    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("dropzone.previewTitle"),
        message: i18n.t("dropzone.previewMessage"),
      });
      return;
    }

    pickingFolder = true;
    try {
      const picked = await pickScanFolder(
        settings.settings?.default_scan_directory ?? undefined,
        i18n.t("dialogs.pickScanFolder"),
      );
      if (!picked) {
        return;
      }
      workspace.setStagedScanTarget(picked, "directory");
      workspace.notify({
        tone: "success",
        title: i18n.t("dropzone.stagedFolderTitle"),
        message: getBaseName(picked),
      });
      await goto(getSectionHref("scanner"));
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("dropzone.browseErrorTitle"),
        message: formatDialogError(err),
      });
    } finally {
      pickingFolder = false;
    }
  }

  async function handleBrowseFile() {
    if (pickingFile || disabled) {
      return;
    }
    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("dropzone.previewTitle"),
        message: i18n.t("dropzone.previewMessage"),
      });
      return;
    }

    pickingFile = true;
    try {
      const picked = await pickSingleHashFile(
        settings.settings?.default_scan_directory ?? undefined,
        i18n.t("dialogs.pickSingleHashFile"),
      );
      if (!picked) {
        return;
      }
      workspace.setStagedScanTarget(picked, "file");
      workspace.notify({
        tone: "success",
        title: i18n.t("dropzone.stagedFileTitle"),
        message: getBaseName(picked),
      });
      await goto(getSectionHref("scanner"));
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("dropzone.browseErrorTitle"),
        message: formatDialogError(err),
      });
    } finally {
      pickingFile = false;
    }
  }

  async function handleBrowseSnapshot() {
    if (disabled) {
      return;
    }
    await workspace.openSnapshot();
  }

  onMount(() => {
    return dragDrop.registerZone({
      id: zoneId,
      accept,
      disabled: () => disabled,
      getElement: () => zoneElement,
      onDrop: onDropEntries,
    });
  });
</script>

<div
  bind:this={zoneElement}
  class="dropzone variant-{variant}"
  class:is-window-dragging={isWindowDragging && !isHovered}
  class:is-hovered={isHovered && !isRejected}
  class:is-redirect={isHovered && isRedirect}
  class:is-rejected={isHovered && isRejected}
  class:is-disabled={disabled}
  role="region"
  aria-label={defaultTitle}
>
  <div class="dropzone-main">
    <span class="dropzone-icon" aria-hidden="true">
      {#if isRejected}
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
          <circle cx="12" cy="12" r="9" />
          <path d="M12 8v4" />
          <path d="M12 16h.01" />
        </svg>
      {:else if accept === "snapshot" || isRedirect}
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
          <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
          <polyline points="14 2 14 8 20 8" />
          <path d="M12 18v-6" />
          <path d="m9 15 3-3 3 3" />
        </svg>
      {:else}
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
          <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
          <polyline points="17 8 12 3 7 8" />
          <line x1="12" x2="12" y1="3" y2="15" />
        </svg>
      {/if}
    </span>

    <div class="dropzone-copy">
      <p class="dropzone-title">{activeHeadline}</p>
      <p class="dropzone-desc">{activeSubline}</p>
    </div>
  </div>

  <div class="dropzone-actions">
    {#if accept === "any"}
      <Button
        variant="secondary"
        size="sm"
        loading={pickingFolder}
        disabled={disabled || pickingFolder}
        onclick={() => void handleBrowseFolder()}
      >
        {i18n.t("dropzone.actions.chooseFolder")}
      </Button>
      <Button
        variant="secondary"
        size="sm"
        loading={workspace.openingSnapshotPath !== null}
        disabled={disabled || workspace.openingSnapshotPath !== null}
        onclick={() => void handleBrowseSnapshot()}
      >
        {i18n.t("dropzone.actions.chooseSnapshot")}
      </Button>
    {:else if accept === "scan"}
      <Button
        variant="primary"
        size="sm"
        loading={pickingFolder}
        disabled={disabled || pickingFolder || pickingFile}
        onclick={() => void handleBrowseFolder()}
      >
        {i18n.t("dropzone.actions.chooseFolder")}
      </Button>
      <Button
        variant="secondary"
        size="sm"
        loading={pickingFile}
        disabled={disabled || pickingFolder || pickingFile}
        onclick={() => void handleBrowseFile()}
      >
        {i18n.t("dropzone.actions.chooseFile")}
      </Button>
    {:else}
      <Button
        variant="primary"
        size="sm"
        loading={workspace.openingSnapshotPath !== null}
        disabled={disabled || workspace.openingSnapshotPath !== null}
        onclick={() => void handleBrowseSnapshot()}
      >
        {i18n.t("dropzone.actions.chooseSnapshot")}
      </Button>
    {/if}
  </div>
</div>

<style>
  .dropzone {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    border-radius: var(--radius-lg);
    border: 1.5px dashed var(--border-default);
    background-color: var(--bg-surface);
    transition:
      border-color var(--transition-base),
      background-color var(--transition-base),
      box-shadow var(--transition-base),
      transform var(--transition-fast);
  }

  .dropzone.variant-default {
    flex-direction: column;
    justify-content: center;
    text-align: center;
    padding: var(--space-8) var(--space-6);
  }

  .dropzone.variant-compact {
    flex-wrap: wrap;
    padding: var(--space-3) var(--space-4);
  }

  .dropzone:hover:not(.is-disabled) {
    border-color: var(--border-strong);
  }

  .dropzone.is-window-dragging {
    border-color: var(--accent-border);
    background-color: color-mix(in srgb, var(--accent-soft) 35%, var(--bg-surface));
  }

  .dropzone.is-hovered {
    border-style: solid;
    border-color: var(--accent);
    background-color: color-mix(in srgb, var(--accent-soft) 70%, var(--bg-glass));
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
    box-shadow: var(--shadow-sm);
    transform: scale(1.005);
  }

  .dropzone.is-redirect {
    border-color: var(--tone-info);
    background-color: color-mix(in srgb, var(--tone-info-bg) 82%, var(--bg-glass));
  }

  .dropzone.is-rejected {
    border-style: solid;
    border-color: var(--tone-warning);
    background-color: color-mix(in srgb, var(--tone-warning-bg) 82%, var(--bg-glass));
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
  }

  .dropzone.is-disabled {
    opacity: 0.6;
    pointer-events: none;
  }

  .dropzone-main {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
  }

  .dropzone.variant-default .dropzone-main {
    flex-direction: column;
  }

  .dropzone.variant-compact .dropzone-main {
    flex: 1 1 260px;
  }

  .dropzone-icon {
    width: 40px;
    height: 40px;
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast),
      transform var(--transition-fast);
  }

  .dropzone.variant-default .dropzone-icon {
    width: 46px;
    height: 46px;
  }

  .dropzone.variant-compact .dropzone-icon {
    width: 36px;
    height: 36px;
  }

  .dropzone.is-hovered .dropzone-icon {
    background-color: var(--accent);
    color: var(--text-inverse);
    transform: translateY(-1px);
  }

  .dropzone.is-redirect .dropzone-icon {
    background-color: var(--tone-info);
    color: var(--text-inverse);
  }

  .dropzone.is-rejected .dropzone-icon {
    background-color: var(--tone-warning-bg);
    color: var(--tone-warning);
  }

  .dropzone-icon svg {
    width: 19px;
    height: 19px;
  }

  .dropzone.variant-default .dropzone-icon svg {
    width: 21px;
    height: 21px;
  }

  .dropzone-copy {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .dropzone-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
  }

  .dropzone.variant-default .dropzone-title {
    font-size: var(--text-md);
  }

  .dropzone.is-rejected .dropzone-title {
    color: var(--tone-warning);
  }

  .dropzone-desc {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .dropzone.variant-default .dropzone-desc {
    max-width: 48ch;
  }

  .dropzone-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .dropzone.variant-default .dropzone-actions {
    justify-content: center;
  }

  @media (prefers-reduced-motion: reduce) {
    .dropzone,
    .dropzone-icon {
      transition: none;
    }

    .dropzone.is-hovered,
    .dropzone.is-hovered .dropzone-icon {
      transform: none;
    }
  }
</style>
