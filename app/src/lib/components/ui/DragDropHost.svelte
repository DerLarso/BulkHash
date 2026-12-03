<script lang="ts">
  import { goto } from "$app/navigation";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import type { UnlistenFn } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import {
    classifyPaths,
    formatIpcError,
    hasSnapshotExtension,
    isTauriRuntime,
    loadSnapshot,
    type ClassifiedPathEntry,
  } from "../../api";
  import { getSectionHref } from "../../navigation";
  import { getAppStores, type DropZoneAccept } from "../../stores";
  import { getBaseName } from "../../utils/paths";

  const { app, dragDrop, i18n, settings, workspace } = getAppStores();

  const showFloatingOverlay = $derived(
    dragDrop.isDragging && dragDrop.hoveredZoneId === null,
  );

  const overlayCopy = $derived.by(() => {
    const summary = dragDrop.hoverSummary;
    if (summary.snapshotCount > 0 && summary.directoryCount === 0 && summary.fileCount === 0) {
      if (summary.snapshotCount > 1) {
        return {
          title: i18n.t("dropzone.hover.openSnapshotsCount", {
            count: i18n.formatNumber(summary.snapshotCount),
          }),
          subtitle: i18n.t("dropzone.overlay.snapshotHint"),
          kind: "snapshot" as const,
        };
      }
      return {
        title: summary.primaryName
          ? i18n.t("dropzone.hover.openSnapshotNamed", { name: summary.primaryName })
          : i18n.t("dropzone.hover.openSnapshot"),
        subtitle: i18n.t("dropzone.overlay.snapshotHint"),
        kind: "snapshot" as const,
      };
    }

    if (summary.directoryCount > 0) {
      return {
        title: summary.primaryName
          ? i18n.t("dropzone.hover.scanFolderNamed", { name: summary.primaryName })
          : i18n.t("dropzone.hover.scanFolder"),
        subtitle: i18n.t("dropzone.overlay.scanHint"),
        kind: "scan" as const,
      };
    }

    if (summary.fileCount > 0) {
      return {
        title: summary.primaryName
          ? i18n.t("dropzone.hover.scanFileNamed", { name: summary.primaryName })
          : i18n.t("dropzone.hover.scanFile"),
        subtitle: i18n.t("dropzone.overlay.scanHint"),
        kind: "scan" as const,
      };
    }

    return {
      title: i18n.t("dropzone.overlay.title"),
      subtitle: i18n.t("dropzone.overlay.subtitle"),
      kind: "any" as const,
    };
  });

  async function openDroppedSnapshots(snapshots: ClassifiedPathEntry[]): Promise<void> {
    if (snapshots.length === 0) {
      return;
    }

    const [first, ...rest] = snapshots;
    await workspace.openSnapshot(first.path);

    if (rest.length === 0) {
      return;
    }

    let extraLoaded = 0;
    for (const entry of rest.slice(0, 8)) {
      if (workspace.findLoadedSnapshotByPath(entry.path)) {
        continue;
      }
      try {
        await loadSnapshot({ path: entry.path, include_tree: false });
        extraLoaded += 1;
      } catch {
        // Encrypted or unreadable secondary snapshots can be opened individually from Recent list.
      }
    }

    if (extraLoaded > 0) {
      await Promise.all([app.refreshStatus(), settings.reload()]);
      workspace.notify({
        tone: "info",
        title: i18n.t("dropzone.multiSnapshotsTitle"),
        message: i18n.t("dropzone.multiSnapshotsMessage", {
          count: i18n.formatNumber(extraLoaded),
        }),
      });
    }
  }

  async function stageScanEntry(entry: ClassifiedPathEntry): Promise<void> {
    const kind = entry.kind === "directory" ? "directory" : "file";
    workspace.setStagedScanTarget(entry.path, kind);
    workspace.notify({
      tone: "success",
      title:
        kind === "directory"
          ? i18n.t("dropzone.stagedFolderTitle")
          : i18n.t("dropzone.stagedFileTitle"),
      message: getBaseName(entry.path),
    });
    await goto(getSectionHref("scanner"));
  }

  async function routeDroppedEntries(
    entries: ClassifiedPathEntry[],
    policy: DropZoneAccept,
  ): Promise<void> {
    const existing = entries.filter((entry) => entry.exists);
    if (existing.length === 0) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("dropzone.missingPathTitle"),
        message: i18n.t("dropzone.missingPathMessage"),
      });
      return;
    }

    const snapshots = existing.filter((entry) => entry.is_snapshot || entry.kind === "snapshot");
    const directories = existing.filter((entry) => entry.kind === "directory");
    const regularFiles = existing.filter(
      (entry) => entry.kind === "file" && !entry.is_snapshot,
    );

    if (policy === "snapshot") {
      if (snapshots.length === 0) {
        workspace.notify({
          tone: "warning",
          title: i18n.t("dropzone.onlySnapshotsTitle"),
          message: i18n.t("dropzone.onlySnapshotsMessage"),
        });
        return;
      }
      await openDroppedSnapshots(snapshots);
      return;
    }

    if (policy === "scan") {
      const scanTarget = directories[0] ?? regularFiles[0];
      if (scanTarget) {
        await stageScanEntry(scanTarget);
        return;
      }
      if (snapshots.length > 0) {
        await openDroppedSnapshots(snapshots);
      }
      return;
    }

    // policy === "any" (Start Dashboard or Global window overlay)
    const scanTarget = directories[0] ?? regularFiles[0];
    if (snapshots.length > 0 && !scanTarget) {
      await openDroppedSnapshots(snapshots);
      return;
    }
    if (scanTarget && snapshots.length === 0) {
      await stageScanEntry(scanTarget);
      return;
    }
    if (scanTarget && snapshots.length > 0) {
      workspace.setStagedScanTarget(
        scanTarget.path,
        scanTarget.kind === "directory" ? "directory" : "file",
      );
      await openDroppedSnapshots(snapshots);
    }
  }

  async function handleNativeDrop(
    paths: string[],
    position: { x: number; y: number },
  ): Promise<void> {
    const targetZoneId =
      dragDrop.resolveZoneFromPhysicalPosition(position.x, position.y) ??
      dragDrop.hoveredZoneId;
    const targetZone = dragDrop.getZone(targetZoneId);
    dragDrop.endDrag();

    if (paths.length === 0) {
      return;
    }

    dragDrop.isProcessingDrop = true;
    try {
      let classified: ClassifiedPathEntry[];
      try {
        classified = await classifyPaths(paths);
      } catch (err) {
        // Fallback classification by extension if IPC fails unexpectedly.
        classified = paths.map((raw) => {
          const isSnap = hasSnapshotExtension(raw);
          return {
            path: raw,
            kind: isSnap ? "snapshot" : "directory",
            is_snapshot: isSnap,
            exists: true,
          };
        });
        workspace.notify({
          tone: "warning",
          title: i18n.t("dropzone.classifyErrorTitle"),
          message: formatIpcError(err),
        });
      }

      if (targetZone?.onDrop) {
        await targetZone.onDrop(classified);
        return;
      }

      await routeDroppedEntries(classified, targetZone?.accept ?? "any");
    } finally {
      dragDrop.isProcessingDrop = false;
    }
  }

  onMount(() => {
    let unlistenNative: UnlistenFn | null = null;
    let disposed = false;
    let browserDragDepth = 0;

    if (isTauriRuntime()) {
      void getCurrentWebview()
        .onDragDropEvent((event) => {
          if (disposed) {
            return;
          }
          const payload = event.payload;
          if (payload.type === "enter") {
            const token = dragDrop.beginNativeDrag(payload.paths, payload.position);
            if (payload.paths.length > 0) {
              void classifyPaths(payload.paths)
                .then((entries) => {
                  dragDrop.applyHoverClassification(token, entries);
                })
                .catch(() => {
                  // Ignore transient hover classification errors; drop will re-classify.
                });
            }
          } else if (payload.type === "over") {
            dragDrop.updateNativePosition(payload.position);
          } else if (payload.type === "leave") {
            dragDrop.endDrag();
          } else if (payload.type === "drop") {
            void handleNativeDrop(payload.paths, payload.position);
          }
        })
        .then((unlisten) => {
          if (disposed) {
            unlisten();
          } else {
            unlistenNative = unlisten;
          }
        })
        .catch(() => {
          // Ignore listener registration errors in non-standard WebView contexts.
        });
    }

    const isFileDrag = (event: DragEvent): boolean =>
      Boolean(event.dataTransfer?.types && Array.from(event.dataTransfer.types).includes("Files"));

    const onWindowDragEnter = (event: DragEvent) => {
      if (!isFileDrag(event)) {
        return;
      }
      event.preventDefault();
      if (isTauriRuntime()) {
        return;
      }
      browserDragDepth += 1;
      if (browserDragDepth === 1) {
        dragDrop.beginBrowserDrag({ x: event.clientX, y: event.clientY });
      }
    };

    const onWindowDragOver = (event: DragEvent) => {
      if (!isFileDrag(event)) {
        return;
      }
      event.preventDefault();
      if (event.dataTransfer) {
        event.dataTransfer.dropEffect = "copy";
      }
      if (!isTauriRuntime()) {
        dragDrop.updateBrowserPosition({ x: event.clientX, y: event.clientY });
      }
    };

    const onWindowDragLeave = (event: DragEvent) => {
      if (isTauriRuntime()) {
        return;
      }
      browserDragDepth = Math.max(0, browserDragDepth - 1);
      if (browserDragDepth === 0 || event.relatedTarget === null) {
        browserDragDepth = 0;
        dragDrop.endDrag();
      }
    };

    const onWindowDrop = (event: DragEvent) => {
      if (!isFileDrag(event)) {
        return;
      }
      event.preventDefault();
      if (isTauriRuntime()) {
        return;
      }
      browserDragDepth = 0;
      dragDrop.endDrag();
      workspace.notify({
        tone: "info",
        title: i18n.t("dropzone.previewTitle"),
        message: i18n.t("dropzone.previewMessage"),
      });
    };

    window.addEventListener("dragenter", onWindowDragEnter);
    window.addEventListener("dragover", onWindowDragOver);
    window.addEventListener("dragleave", onWindowDragLeave);
    window.addEventListener("drop", onWindowDrop);

    return () => {
      disposed = true;
      unlistenNative?.();
      dragDrop.endDrag();
      window.removeEventListener("dragenter", onWindowDragEnter);
      window.removeEventListener("dragover", onWindowDragOver);
      window.removeEventListener("dragleave", onWindowDragLeave);
      window.removeEventListener("drop", onWindowDrop);
    };
  });
</script>

{#if showFloatingOverlay}
  <div class="global-drop-overlay" aria-live="polite">
    <div class="global-drop-card tone-{overlayCopy.kind}">
      <span class="overlay-icon" aria-hidden="true">
        {#if overlayCopy.kind === "snapshot"}
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
            <polyline points="14 2 14 8 20 8" />
            <path d="M12 18v-6" />
            <path d="m9 15 3-3 3 3" />
          </svg>
        {:else if overlayCopy.kind === "scan"}
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <path d="M3 7V5a2 2 0 0 1 2-2h2" />
            <path d="M17 3h2a2 2 0 0 1 2 2v2" />
            <path d="M21 17v2a2 2 0 0 1-2 2h-2" />
            <path d="M7 21H5a2 2 0 0 1-2-2v-2" />
            <path d="M7 12h10" />
          </svg>
        {:else}
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
            <polyline points="17 8 12 3 7 8" />
            <line x1="12" x2="12" y1="3" y2="15" />
          </svg>
        {/if}
      </span>
      <div class="overlay-copy">
        <p class="overlay-title">{overlayCopy.title}</p>
        <p class="overlay-subtitle">{overlayCopy.subtitle}</p>
      </div>
    </div>
  </div>
{/if}

<style>
  .global-drop-overlay {
    position: fixed;
    inset: 0;
    z-index: 55;
    pointer-events: none;
    display: flex;
    align-items: flex-end;
    justify-content: center;
    padding: var(--space-8) var(--space-5);
    background: radial-gradient(
      circle at 50% 85%,
      color-mix(in srgb, var(--accent-soft) 55%, transparent),
      transparent 65%
    );
    animation: drop-overlay-in 140ms ease;
  }

  .global-drop-card {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    max-width: 480px;
    padding: var(--space-4) var(--space-5);
    border-radius: var(--radius-lg);
    border: 1.5px solid var(--accent-border);
    background-color: var(--bg-glass-elevated);
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
    box-shadow: var(--shadow-md);
    animation: drop-card-in 160ms cubic-bezier(0.2, 0, 0, 1);
  }

  .global-drop-card.tone-snapshot {
    border-color: var(--tone-info-border);
  }

  .overlay-icon {
    width: 40px;
    height: 40px;
    border-radius: var(--radius-md);
    background-color: var(--accent-soft);
    color: var(--accent-text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .global-drop-card.tone-snapshot .overlay-icon {
    background-color: var(--tone-info-bg);
    color: var(--tone-info);
  }

  .overlay-icon svg {
    width: 19px;
    height: 19px;
  }

  .overlay-copy {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .overlay-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .overlay-subtitle {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  @keyframes drop-overlay-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes drop-card-in {
    from {
      opacity: 0;
      transform: translateY(10px) scale(0.98);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .global-drop-overlay,
    .global-drop-card {
      animation: none;
    }
  }
</style>
