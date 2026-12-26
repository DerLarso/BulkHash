<script lang="ts">
  import { onMount } from "svelte";
  import {
    closeSnapshot,
    formatSnapshotError,
    getSnapshotDetails,
    isTauriRuntime,
    pickSaveSnapshotFile,
    saveSnapshot,
  } from "../../api";
  import { getAppStores } from "../../stores";
  import type { SnapshotDetailsResponse } from "../../types";
  import { formatAlgorithmName, getBaseName } from "../../utils/paths";
  import { SnapshotFileTree } from "../explorer";
  import {
    Button,
    Card,
    DropZone,
    RevealInExplorerButton,
    SectionHeader,
    SnapshotMetadataCard,
  } from "../ui";

  const { app, i18n, settings, shortcuts, workspace } = getAppStores();

  let detailsCache = $state<Record<number, SnapshotDetailsResponse>>({});
  let infoSnapshotId = $state<number | null>(null);
  let loadingSnapshotId = $state<number | null>(null);
  let detailsError = $state<string | null>(null);
  let closingSnapshotId = $state<number | null>(null);
  let savingSnapshotId = $state<number | null>(null);
  let savingMode = $state<"default" | "pick" | null>(null);

  const defaultSaveDir = $derived(settings.settings?.default_save_directory?.trim() || null);

  let detailsRequestSeq = 0;

  const activeSnapshotId = $derived(
    workspace.selectedSnapshotId ?? workspace.loadedSnapshots[0]?.snapshot_id ?? null,
  );

  const viewingSnapshotId = $derived(workspace.explorerViewingSnapshotId);

  const viewingSnapshot = $derived(
    viewingSnapshotId !== null
      ? (workspace.loadedSnapshots.find((snap) => snap.snapshot_id === viewingSnapshotId) ?? null)
      : null,
  );

  const viewingSnapshotName = $derived.by(() => {
    if (!viewingSnapshot) {
      return "";
    }
    return viewingSnapshot.source_path
      ? getBaseName(viewingSnapshot.source_path)
      : (detailsCache[viewingSnapshot.snapshot_id]?.root_name ?? `#${viewingSnapshot.snapshot_id}`);
  });

  const infoDetails = $derived<SnapshotDetailsResponse | null>(
    infoSnapshotId !== null ? (detailsCache[infoSnapshotId] ?? null) : null,
  );

  // Keep a snapshot selected whenever at least one is loaded.
  $effect(() => {
    if (workspace.selectedSnapshotId === null && workspace.loadedSnapshots.length > 0) {
      workspace.selectSnapshot(workspace.loadedSnapshots[0].snapshot_id);
    }
  });

  // Drop cached details (and close modal if needed) when snapshots are removed.
  $effect(() => {
    const activeIds = new Set(workspace.loadedSnapshots.map((snap) => snap.snapshot_id));
    if (infoSnapshotId !== null && !activeIds.has(infoSnapshotId)) {
      infoSnapshotId = null;
    }
    const cachedIds = Object.keys(detailsCache).map(Number);
    if (cachedIds.some((id) => !activeIds.has(id))) {
      const next: Record<number, SnapshotDetailsResponse> = {};
      for (const id of cachedIds) {
        if (activeIds.has(id)) {
          next[id] = detailsCache[id];
        }
      }
      detailsCache = next;
    }
  });

  function openSnapshotTree(snapshotId: number) {
    infoSnapshotId = null;
    detailsError = null;
    workspace.setExplorerViewingSnapshot(snapshotId);
  }

  function closeTreeModal() {
    workspace.setExplorerViewingSnapshot(null);
  }

  function openSnapshotInfo(snapshotId: number) {
    workspace.setExplorerViewingSnapshot(null);
    workspace.selectSnapshot(snapshotId);
    infoSnapshotId = snapshotId;
    detailsError = null;

    if (!isTauriRuntime() || detailsCache[snapshotId]) {
      loadingSnapshotId = null;
      return;
    }

    const requestId = ++detailsRequestSeq;
    loadingSnapshotId = snapshotId;

    void getSnapshotDetails(snapshotId)
      .then((details) => {
        if (requestId !== detailsRequestSeq) {
          return;
        }
        detailsCache = { ...detailsCache, [snapshotId]: details };
        loadingSnapshotId = null;
      })
      .catch((err) => {
        if (requestId !== detailsRequestSeq) {
          return;
        }
        loadingSnapshotId = null;
        detailsError = formatSnapshotError(err);
      });
  }

  function closeInfoModal() {
    infoSnapshotId = null;
    detailsError = null;
  }

  function handleBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget) {
      closeInfoModal();
    }
  }

  function handleTreeBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget) {
      closeTreeModal();
    }
  }

  async function handleSaveSnapshot(snapshotId: number, mode: "default" | "pick") {
    if (savingSnapshotId !== null || !isTauriRuntime()) {
      return;
    }

    let folderPath: string | null = null;
    let destinationPath: string | null = null;

    if (mode === "default") {
      folderPath = defaultSaveDir;
      if (!folderPath) {
        return;
      }
    } else {
      const rootName = detailsCache[snapshotId]?.root_name?.trim() || `snapshot-${snapshotId}`;
      const sanitizedBase = rootName.replace(/[<>:"/\\|?*]+/g, "_").trim() || "snapshot";
      const result = await pickSaveSnapshotFile({
        title: i18n.t("explorer.saveAsAction"),
        default_directory: defaultSaveDir ?? undefined,
        default_file_name: `${sanitizedBase}.hashed`,
        can_create_directories: true,
      });
      if (result.cancelled || !result.path) {
        return;
      }
      destinationPath = result.path;
    }

    savingSnapshotId = snapshotId;
    savingMode = mode;
    try {
      const response = await saveSnapshot({
        snapshot_id: snapshotId,
        folder_path: folderPath,
        destination_path: destinationPath,
        update_source_path: true,
      });
      const nextCache = { ...detailsCache };
      delete nextCache[snapshotId];
      detailsCache = nextCache;
      await app.refreshStatus();
      workspace.notify({
        tone: "success",
        title: i18n.t("explorer.saveSuccessTitle"),
        message: i18n.t("explorer.saveSuccessMessage", { path: response.saved_path }),
      });
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("explorer.saveErrorTitle"),
        message: formatSnapshotError(err),
      });
    } finally {
      savingSnapshotId = null;
      savingMode = null;
    }
  }

  async function handleCloseSnapshot(snapshotId: number) {
    if (closingSnapshotId !== null || !isTauriRuntime()) {
      return;
    }
    closingSnapshotId = snapshotId;
    try {
      await closeSnapshot(snapshotId);
      const nextCache = { ...detailsCache };
      delete nextCache[snapshotId];
      detailsCache = nextCache;
      if (infoSnapshotId === snapshotId) {
        infoSnapshotId = null;
      }
      workspace.clearExplorerTreeState(snapshotId);
      await app.refreshStatus();
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("explorer.closeErrorTitle"),
        message: formatSnapshotError(err),
      });
    } finally {
      closingSnapshotId = null;
    }
  }

  onMount(() => {
    return shortcuts.bind("action.cancel", () => {
      if (infoSnapshotId !== null) {
        closeInfoModal();
        return;
      }
      if (workspace.explorerViewingSnapshotId !== null) {
        closeTreeModal();
        return;
      }
      return false;
    });
  });
</script>

<SectionHeader title={i18n.t("explorer.title")} description={i18n.t("explorer.description")} />

<div class="explorer-stack">
  <DropZone
    accept="snapshot"
    variant={workspace.loadedSnapshots.length > 0 ? "compact" : "default"}
  />

  {#if workspace.loadedSnapshots.length > 0}
    <Card
      title={i18n.t("explorer.loadedTitle", {
        count: i18n.formatNumber(workspace.loadedSnapshots.length),
      })}
      subtitle={i18n.t("explorer.loadedSubtitle")}
      fill
    >
      <ul class="item-list">
        {#each workspace.loadedSnapshots as snap (snap.snapshot_id)}
          {const selected = $derived(activeSnapshotId === snap.snapshot_id)}
          {const displayName = $derived(snap.source_path
            ? getBaseName(snap.source_path)
            : (detailsCache[snap.snapshot_id]?.root_name ?? `#${snap.snapshot_id}`))}
          <li class={["item-row", { "is-selected": selected }]}>
            <button
              type="button"
              class="item-select"
              onclick={() => workspace.selectSnapshot(snap.snapshot_id)}
            >
              <span class="item-main">
                <span class="snap-name">{displayName}</span>
                <span class="meta">
                  {i18n.t("explorer.filesCount", { count: i18n.formatNumber(snap.files_hashed) })}
                  {#if snap.algorithm}
                    · <span class="mono">
                      {formatAlgorithmName(snap.algorithm, app.info?.capabilities.supported_algorithms)}
                    </span>
                  {/if}
                  · <span class="mono">v{snap.version}</span>
                </span>
              </span>
            </button>

            <div class="row-actions">
              {#if snap.source_path}
                <RevealInExplorerButton path={snap.source_path} variant="icon" />
              {:else if defaultSaveDir}
                <Button
                  variant="primary"
                  size="sm"
                  title={defaultSaveDir}
                  loading={savingSnapshotId === snap.snapshot_id && savingMode === "default"}
                  disabled={savingSnapshotId !== null}
                  onclick={() => void handleSaveSnapshot(snap.snapshot_id, "default")}
                >
                  <svg
                    class="info-icon"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.9"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                  >
                    <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z" />
                    <polyline points="17 21 17 13 7 13 7 21" />
                    <polyline points="7 3 7 8 15 8" />
                  </svg>
                  <span>{i18n.t("explorer.saveAction")}</span>
                </Button>

                <Button
                  variant="secondary"
                  size="sm"
                  loading={savingSnapshotId === snap.snapshot_id && savingMode === "pick"}
                  disabled={savingSnapshotId !== null}
                  onclick={() => void handleSaveSnapshot(snap.snapshot_id, "pick")}
                >
                  <svg
                    class="info-icon"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.9"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                  >
                    <path d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2Z" />
                  </svg>
                  <span>{i18n.t("explorer.saveAsAction")}</span>
                </Button>
              {:else}
                <Button
                  variant="primary"
                  size="sm"
                  loading={savingSnapshotId === snap.snapshot_id && savingMode === "pick"}
                  disabled={savingSnapshotId !== null}
                  onclick={() => void handleSaveSnapshot(snap.snapshot_id, "pick")}
                >
                  <svg
                    class="info-icon"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="1.9"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                    aria-hidden="true"
                  >
                    <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z" />
                    <polyline points="17 21 17 13 7 13 7 21" />
                    <polyline points="7 3 7 8 15 8" />
                  </svg>
                  <span>{i18n.t("explorer.saveAsAction")}</span>
                </Button>
              {/if}

              <Button
                variant="secondary"
                size="sm"
                aria-label={`${i18n.t("explorer.viewAction")} (${displayName})`}
                onclick={() => openSnapshotTree(snap.snapshot_id)}
              >
                <svg
                  class="info-icon"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.9"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7Z" />
                  <circle cx="12" cy="12" r="3" />
                </svg>
                <span>{i18n.t("explorer.viewAction")}</span>
              </Button>

              <Button
                variant="secondary"
                size="sm"
                aria-label={`${i18n.t("explorer.infoAction")} (${displayName})`}
                onclick={() => openSnapshotInfo(snap.snapshot_id)}
              >
                <svg
                  class="info-icon"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.9"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <circle cx="12" cy="12" r="9" />
                  <path d="M12 16v-4" />
                  <path d="M12 8h.01" />
                </svg>
                <span>{i18n.t("explorer.infoAction")}</span>
              </Button>

              <button
                type="button"
                class="unload-btn"
                title={i18n.t("explorer.closeSnapshot")}
                aria-label={`${i18n.t("explorer.closeSnapshot")} (${displayName})`}
                disabled={closingSnapshotId !== null}
                onclick={() => void handleCloseSnapshot(snap.snapshot_id)}
              >
                <svg
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <line x1="18" x2="6" y1="6" y2="18" />
                  <line x1="6" x2="18" y1="6" y2="18" />
                </svg>
              </button>
            </div>
          </li>
        {/each}
      </ul>
    </Card>
  {/if}
</div>

{#if viewingSnapshot && viewingSnapshotId !== null}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-backdrop" onclick={handleTreeBackdropClick}>
    <div
      class="modal-container is-wide"
      role="dialog"
      aria-modal="true"
      aria-label={i18n.t("explorer.tree.ariaLabel")}
    >
      <SnapshotFileTree
        snapshotId={viewingSnapshotId}
        snapshotName={viewingSnapshotName}
        algorithm={viewingSnapshot.algorithm}
        errorCount={detailsCache[viewingSnapshotId]?.error_count}
        onClose={closeTreeModal}
      />
    </div>
  </div>
{/if}

{#if infoSnapshotId !== null}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-backdrop" onclick={handleBackdropClick}>
    <div
      class="modal-container"
      role="dialog"
      aria-modal="true"
      aria-label={i18n.t("explorer.infoDialogLabel")}
    >
      {#if infoDetails}
        <SnapshotMetadataCard
          rootName={infoDetails.root_name}
          meta={infoDetails.meta}
          treeHash={infoDetails.summary.tree_hash}
          fileCount={infoDetails.file_count}
          hashedFileCount={infoDetails.hashed_file_count}
          errorCount={infoDetails.error_count}
          totalSize={infoDetails.total_size}
          archivePath={infoDetails.summary.source_path}
          encrypted={infoDetails.summary.encrypted}
        >
          {#snippet actions()}
            <Button variant="ghost" size="sm" onclick={closeInfoModal}>
              {i18n.t("common.close")}
            </Button>
          {/snippet}
        </SnapshotMetadataCard>
      {:else if loadingSnapshotId !== null}
        <Card title={i18n.t("explorer.infoDialogLabel")}>
          {#snippet actions()}
            <Button variant="ghost" size="sm" onclick={closeInfoModal}>
              {i18n.t("common.close")}
            </Button>
          {/snippet}
          <p class="status-note">{i18n.t("explorer.detailsLoading")}</p>
        </Card>
      {:else if detailsError}
        <Card title={i18n.t("explorer.detailsErrorTitle")}>
          {#snippet actions()}
            <Button variant="ghost" size="sm" onclick={closeInfoModal}>
              {i18n.t("common.close")}
            </Button>
          {/snippet}
          <p class="error-note" role="alert">{detailsError}</p>
        </Card>
      {/if}
    </div>
  </div>
{/if}

<style>
  .explorer-stack {
    flex: 1 1 auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .item-list {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .item-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid transparent;
    background-color: var(--bg-subtle);
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast);
  }

  .item-row:hover {
    background-color: var(--bg-hover);
  }

  .item-row.is-selected {
    border-color: var(--accent-border);
    background-color: var(--accent-soft);
  }

  .item-select {
    flex: 1 1 auto;
    min-width: 0;
    padding: var(--space-1) 0;
    border: none;
    background: transparent;
    text-align: left;
  }

  .item-select:focus-visible {
    box-shadow: none;
  }

  .item-main {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .snap-name {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .row-actions {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    flex-shrink: 0;
  }

  .info-icon {
    width: 14px;
    height: 14px;
    flex-shrink: 0;
  }

  .unload-btn {
    width: 30px;
    height: 30px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast),
      opacity var(--transition-fast);
  }

  .unload-btn:hover:not(:disabled) {
    background-color: var(--tone-danger-bg);
    border-color: var(--tone-danger-border);
    color: var(--tone-danger);
  }

  .unload-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .unload-btn svg {
    width: 14px;
    height: 14px;
  }

  .modal-backdrop {
    position: fixed;
    inset: var(--active-titlebar-height, 0px) 0 0 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
    background-color: color-mix(in srgb, var(--bg-canvas) 54%, transparent);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    animation: modal-fade-in 150ms ease;
  }

  .modal-container {
    width: 100%;
    max-width: 680px;
    max-height: calc(100vh - var(--active-titlebar-height, 0px) - var(--space-10));
    overflow-y: auto;
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-md);
    animation: modal-scale-in 170ms cubic-bezier(0.2, 0, 0, 1);
  }

  .modal-container.is-wide {
    max-width: min(1880px, calc(100vw - var(--space-8)));
  }

  .status-note {
    font-size: var(--text-sm);
    color: var(--text-muted);
  }

  .error-note {
    font-size: var(--text-xs);
    color: var(--tone-danger);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    background-color: var(--tone-danger-bg);
    border: 1px solid var(--tone-danger-border);
  }

  @keyframes modal-fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes modal-scale-in {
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
    .modal-backdrop,
    .modal-container {
      animation: none;
    }
  }
</style>
