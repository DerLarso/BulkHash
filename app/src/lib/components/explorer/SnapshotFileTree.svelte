<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { formatSnapshotError, getSnapshotDirectory, isTauriRuntime } from "../../api";
  import { getAppStores } from "../../stores";
  import {
    isErroredFileEntry,
    isHashedFileEntry,
    type HashAlgorithm,
    type SnapshotDirectoryView,
    type SnapshotFileRow,
    type SnapshotSubdirectoryRow,
  } from "../../types";
  import { formatAlgorithmName, isAbsoluteDiskPath, joinFullPath } from "../../utils/paths";
  import { Badge, Button, Card, CopyButton, RevealInExplorerButton } from "../ui";
  import FileTypeIcon from "./FileTypeIcon.svelte";

  interface Props {
    snapshotId: number;
    snapshotName: string;
    algorithm?: HashAlgorithm | null;
    errorCount?: number;
    onClose?: () => void;
  }

  let { snapshotId, snapshotName, algorithm = null, errorCount, onClose }: Props = $props();

  const { app, i18n, workspace } = getAppStores();

  const ROW_HEIGHT = 34;
  const OVERSCAN = 14;
  const INDENT_PX = 18;

  type TreeRow =
    | {
        kind: "dir";
        key: string;
        depth: number;
        parentPath: string;
        subdir: SnapshotSubdirectoryRow;
        expanded: boolean;
        loading: boolean;
        errorTone: "default" | "warning" | "danger";
      }
    | {
        kind: "file";
        key: string;
        depth: number;
        parentPath: string;
        file: SnapshotFileRow;
        errored: boolean;
      }
    | {
        kind: "loading";
        key: string;
        depth: number;
        parentPath: string;
      }
    | {
        kind: "empty";
        key: string;
        depth: number;
        parentPath: string;
      }
    | {
        kind: "error";
        key: string;
        depth: number;
        parentPath: string;
        message: string;
      };

  let dirCache = $state.raw<Record<string, SnapshotDirectoryView>>({});
  let expandedPaths = $state<Set<string>>(new Set());
  let loadingPaths = $state<Set<string>>(new Set());
  let errorPaths = $state<Record<string, string>>({});
  let selectedKey = $state<string | null>(null);
  let onlyErrors = $state(false);

  let viewportEl = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let viewportHeight = $state(440);

  let loadEpoch = 0;
  let loadedSnapshotId: number | null = null;
  let pendingScrollRestore: number | null = null;

  function persistTreeState(
    targetId: number,
    patch: Partial<{
      dirCache: Record<string, SnapshotDirectoryView>;
      expandedPaths: string[];
      selectedKey: string | null;
      onlyErrors: boolean;
      scrollTop: number;
    }>,
  ) {
    workspace.updateExplorerTreeState(targetId, patch);
  }

  // Hydrate persisted tree state (or fetch root once) whenever the active snapshot ID actually changes.
  $effect(() => {
    const id = snapshotId;
    if (id === loadedSnapshotId) {
      return;
    }
    loadedSnapshotId = id;
    untrack(() => {
      loadEpoch += 1;
      loadingPaths = new Set();
      errorPaths = {};

      const saved = workspace.explorerTreeStates[id];
      if (saved) {
        dirCache = saved.dirCache;
        expandedPaths = new Set(saved.expandedPaths);
        selectedKey = saved.selectedKey;
        onlyErrors = saved.onlyErrors;
        scrollTop = saved.scrollTop;
        pendingScrollRestore = saved.scrollTop;
      } else {
        dirCache = {};
        expandedPaths = new Set();
        selectedKey = null;
        onlyErrors = false;
        scrollTop = 0;
        pendingScrollRestore = 0;
      }

      if (viewportEl && pendingScrollRestore !== null) {
        viewportEl.scrollTop = pendingScrollRestore;
        pendingScrollRestore = null;
      }

      if (!saved?.dirCache[""] && isTauriRuntime()) {
        void fetchDirectory(id, "", loadEpoch);
      }
    });
  });

  // Restore saved scrollTop once the virtualized viewport element mounts.
  $effect(() => {
    const el = viewportEl;
    if (el && pendingScrollRestore !== null) {
      el.scrollTop = pendingScrollRestore;
      pendingScrollRestore = null;
    }
  });

  async function fetchDirectory(targetSnapshotId: number, relativePath: string, epoch: number) {
    if (loadingPaths.has(relativePath)) {
      return;
    }

    const nextLoading = new Set(loadingPaths);
    nextLoading.add(relativePath);
    loadingPaths = nextLoading;

    if (errorPaths[relativePath]) {
      const nextErrors = { ...errorPaths };
      delete nextErrors[relativePath];
      errorPaths = nextErrors;
    }

    try {
      const view = await getSnapshotDirectory({
        snapshot_id: targetSnapshotId,
        relative_path: relativePath,
      });
      if (epoch !== loadEpoch || targetSnapshotId !== snapshotId) {
        return;
      }
      const nextCache = { ...dirCache, [relativePath]: view };
      dirCache = nextCache;
      persistTreeState(targetSnapshotId, { dirCache: nextCache });
    } catch (err) {
      if (epoch !== loadEpoch || targetSnapshotId !== snapshotId) {
        return;
      }
      errorPaths = { ...errorPaths, [relativePath]: formatSnapshotError(err) };
    } finally {
      if (epoch === loadEpoch && targetSnapshotId === snapshotId) {
        const after = new Set(loadingPaths);
        after.delete(relativePath);
        loadingPaths = after;
      }
    }
  }

  function toggleDirectory(relativePath: string) {
    const next = new Set(expandedPaths);
    if (next.has(relativePath)) {
      next.delete(relativePath);
      expandedPaths = next;
      persistTreeState(snapshotId, { expandedPaths: Array.from(next) });
      return;
    }

    next.add(relativePath);
    expandedPaths = next;
    persistTreeState(snapshotId, { expandedPaths: Array.from(next) });

    if (!dirCache[relativePath] && isTauriRuntime()) {
      void fetchDirectory(snapshotId, relativePath, loadEpoch);
    }
  }

  function collapseAll() {
    if (expandedPaths.size === 0) {
      return;
    }
    expandedPaths = new Set();
    scrollTop = 0;
    if (viewportEl) {
      viewportEl.scrollTop = 0;
    }
    persistTreeState(snapshotId, { expandedPaths: [], scrollTop: 0 });
  }

  function toggleErrorsOnly() {
    onlyErrors = !onlyErrors;
    scrollTop = 0;
    if (viewportEl) {
      viewportEl.scrollTop = 0;
    }
    persistTreeState(snapshotId, { onlyErrors, scrollTop: 0 });
  }

  function selectRowKey(key: string) {
    selectedKey = key;
    persistTreeState(snapshotId, { selectedKey: key });
  }

  function getDirErrorTone(subdir: SnapshotSubdirectoryRow): "default" | "warning" | "danger" {
    if (subdir.error_count <= 0) {
      return "default";
    }
    if (subdir.total_file_count > 0 && subdir.error_count >= subdir.total_file_count) {
      return "danger";
    }
    return "warning";
  }

  const rootView = $derived<SnapshotDirectoryView | null>(dirCache[""] ?? null);
  const rootDiskPath = $derived(isAbsoluteDiskPath(rootView?.name) ? rootView!.name.trim() : null);
  const rootLoading = $derived(loadingPaths.has("") && !rootView);
  const rootError = $derived<string | null>(errorPaths[""] ?? null);

  const computedRootErrorCount = $derived.by(() => {
    if (typeof errorCount === "number") {
      return errorCount;
    }
    if (!rootView) {
      return 0;
    }
    let count = 0;
    for (const file of rootView.files) {
      if (isErroredFileEntry(file.entry)) {
        count += 1;
      }
    }
    for (const sub of rootView.sub_directories) {
      count += sub.error_count;
    }
    return count;
  });

  const computedRootFileCount = $derived.by(() => {
    if (!rootView) {
      return 0;
    }
    let count = rootView.files.length;
    for (const sub of rootView.sub_directories) {
      count += sub.total_file_count;
    }
    return count;
  });

  // Flat projection of all currently visible tree rows for O(viewport) virtual scrolling.
  const visibleRows = $derived.by<TreeRow[]>(() => {
    const root = dirCache[""];
    if (!root) {
      return [];
    }

    const rows: TreeRow[] = [];

    function appendDirectoryContents(view: SnapshotDirectoryView, depth: number) {
      let emitted = 0;

      for (const subdir of view.sub_directories) {
        if (onlyErrors && subdir.error_count <= 0) {
          continue;
        }
        const expanded = expandedPaths.has(subdir.relative_path);
        const loading = loadingPaths.has(subdir.relative_path);
        rows.push({
          kind: "dir",
          key: `dir:${subdir.relative_path}`,
          depth,
          parentPath: view.relative_path,
          subdir,
          expanded,
          loading,
          errorTone: getDirErrorTone(subdir),
        });
        emitted += 1;

        if (expanded) {
          const childView = dirCache[subdir.relative_path];
          const childErr = errorPaths[subdir.relative_path];
          if (childView) {
            appendDirectoryContents(childView, depth + 1);
          } else if (loading) {
            rows.push({
              kind: "loading",
              key: `loading:${subdir.relative_path}`,
              depth: depth + 1,
              parentPath: subdir.relative_path,
            });
          } else if (childErr) {
            rows.push({
              kind: "error",
              key: `error:${subdir.relative_path}`,
              depth: depth + 1,
              parentPath: subdir.relative_path,
              message: childErr,
            });
          }
        }
      }

      for (const file of view.files) {
        const errored = isErroredFileEntry(file.entry);
        if (onlyErrors && !errored) {
          continue;
        }
        rows.push({
          kind: "file",
          key: `file:${file.relative_path}`,
          depth,
          parentPath: view.relative_path,
          file,
          errored,
        });
        emitted += 1;
      }

      if (emitted === 0 && depth > 0) {
        rows.push({
          kind: "empty",
          key: `empty:${view.relative_path}`,
          depth,
          parentPath: view.relative_path,
        });
      }
    }

    appendDirectoryContents(root, 0);
    return rows;
  });

  // Virtual window slice calculations
  const totalHeight = $derived(visibleRows.length * ROW_HEIGHT);
  const startIndex = $derived(Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN));
  const endIndex = $derived(
    Math.min(
      visibleRows.length,
      Math.ceil((scrollTop + Math.max(viewportHeight, 360)) / ROW_HEIGHT) + OVERSCAN,
    ),
  );
  const offsetY = $derived(startIndex * ROW_HEIGHT);
  const windowedRows = $derived(visibleRows.slice(startIndex, endIndex));

  const selectedRow = $derived.by<TreeRow | null>(() => {
    if (!selectedKey) {
      return null;
    }
    return visibleRows.find((r) => r.key === selectedKey) ?? null;
  });

  const algorithmLabel = $derived(
    algorithm
      ? formatAlgorithmName(algorithm, app.info?.capabilities.supported_algorithms)
      : "",
  );

  const SCROLL_PERSIST_DEBOUNCE_MS = 150;
  let scrollPersistTimer: ReturnType<typeof setTimeout> | null = null;
  let pendingScrollPersist: { id: number; scrollTop: number } | null = null;

  function flushScrollPersist() {
    if (scrollPersistTimer !== null) {
      clearTimeout(scrollPersistTimer);
      scrollPersistTimer = null;
    }
    if (pendingScrollPersist !== null) {
      const { id, scrollTop: top } = pendingScrollPersist;
      pendingScrollPersist = null;
      if (workspace.loadedSnapshots.some((s) => s.snapshot_id === id)) {
        persistTreeState(id, { scrollTop: top });
      }
    }
  }

  function scheduleScrollPersist(targetId: number, top: number) {
    if (pendingScrollPersist !== null && pendingScrollPersist.id !== targetId) {
      flushScrollPersist();
    }
    pendingScrollPersist = { id: targetId, scrollTop: top };
    if (scrollPersistTimer !== null) {
      clearTimeout(scrollPersistTimer);
    }
    scrollPersistTimer = setTimeout(() => {
      flushScrollPersist();
    }, SCROLL_PERSIST_DEBOUNCE_MS);
  }

  onDestroy(() => {
    flushScrollPersist();
  });

  function handleScroll(event: Event) {
    const target = event.currentTarget as HTMLDivElement;
    scrollTop = target.scrollTop;
    scheduleScrollPersist(snapshotId, scrollTop);
  }

  function ensureRowVisible(index: number) {
    if (!viewportEl || index < 0) {
      return;
    }
    const rowTop = index * ROW_HEIGHT;
    const rowBottom = rowTop + ROW_HEIGHT;
    const viewTop = viewportEl.scrollTop;
    const viewBottom = viewTop + viewportEl.clientHeight;
    if (rowTop < viewTop) {
      viewportEl.scrollTop = rowTop;
    } else if (rowBottom > viewBottom) {
      viewportEl.scrollTop = rowBottom - viewportEl.clientHeight;
    }
  }

  function handleTreeKeydown(event: KeyboardEvent) {
    if (visibleRows.length === 0) {
      return;
    }

    const currentIndex = selectedKey
      ? visibleRows.findIndex((row) => row.key === selectedKey)
      : -1;

    if (event.key === "ArrowDown") {
      event.preventDefault();
      const nextIndex = Math.min(visibleRows.length - 1, currentIndex + 1);
      selectRowKey(visibleRows[nextIndex].key);
      ensureRowVisible(nextIndex);
      return;
    }

    if (event.key === "ArrowUp") {
      event.preventDefault();
      const prevIndex = currentIndex <= 0 ? 0 : currentIndex - 1;
      selectRowKey(visibleRows[prevIndex].key);
      ensureRowVisible(prevIndex);
      return;
    }

    if (currentIndex < 0) {
      return;
    }

    const current = visibleRows[currentIndex];

    if (event.key === "ArrowRight") {
      event.preventDefault();
      if (current.kind === "dir") {
        if (!current.expanded) {
          toggleDirectory(current.subdir.relative_path);
        } else if (currentIndex + 1 < visibleRows.length) {
          const nextRow = visibleRows[currentIndex + 1];
          if (nextRow.depth > current.depth) {
            selectRowKey(nextRow.key);
            ensureRowVisible(currentIndex + 1);
          }
        }
      }
      return;
    }

    if (event.key === "ArrowLeft") {
      event.preventDefault();
      if (current.kind === "dir" && current.expanded) {
        toggleDirectory(current.subdir.relative_path);
      } else if (current.parentPath) {
        const parentKey = `dir:${current.parentPath}`;
        const parentIndex = visibleRows.findIndex((r) => r.key === parentKey);
        if (parentIndex >= 0) {
          selectRowKey(parentKey);
          ensureRowVisible(parentIndex);
        }
      }
      return;
    }

    if (event.key === "Enter" || event.key === " ") {
      if (current.kind === "dir") {
        event.preventDefault();
        toggleDirectory(current.subdir.relative_path);
      }
    }
  }

  function formatShortHash(hash: string): string {
    if (hash.length <= 16) {
      return hash;
    }
    return `${hash.slice(0, 8)}…${hash.slice(-6)}`;
  }
</script>

<Card
  title={i18n.t("explorer.tree.title", { name: rootView?.name || snapshotName })}
  subtitle={rootView
    ? i18n.t("explorer.tree.subtitle", {
        files: i18n.formatNumber(computedRootFileCount),
        rows: i18n.formatNumber(visibleRows.length),
      })
    : i18n.t("explorer.tree.loadingRoot")}
>
  {#snippet actions()}
    <div class="tree-toolbar-actions">
      {#if computedRootErrorCount > 0}
        <button
          type="button"
          class={["filter-chip", { "is-active": onlyErrors }]}
          aria-pressed={onlyErrors}
          onclick={toggleErrorsOnly}
        >
          <span class="chip-dot" aria-hidden="true"></span>
          <span>
            {i18n.t("explorer.tree.errorsFilter", {
              count: i18n.formatNumber(computedRootErrorCount),
            })}
          </span>
        </button>
      {/if}

      <Button
        variant="ghost"
        size="sm"
        disabled={expandedPaths.size === 0}
        onclick={collapseAll}
      >
        {i18n.t("explorer.tree.collapseAll")}
      </Button>

      {#if onClose}
        <Button variant="ghost" size="sm" onclick={onClose}>
          {i18n.t("common.close")}
        </Button>
      {/if}
    </div>
  {/snippet}

  {#if computedRootErrorCount > 0}
    <div class="error-legend" role="note">
      <span class="legend-item">
        <span class="legend-swatch is-danger" aria-hidden="true"></span>
        <span>{i18n.t("explorer.tree.legendUnhashedFile")}</span>
      </span>
      <span class="legend-item">
        <span class="legend-swatch is-warning" aria-hidden="true"></span>
        <span>{i18n.t("explorer.tree.legendFolderWithErrors")}</span>
      </span>
    </div>
  {/if}

  {#if !isTauriRuntime()}
    <p class="tree-status-note">{i18n.t("explorer.tree.desktopOnly")}</p>
  {:else if rootLoading}
    <p class="tree-status-note">{i18n.t("explorer.tree.loadingRoot")}</p>
  {:else if rootError}
    <div class="tree-error-box" role="alert">
      <span>{rootError}</span>
      <Button
        variant="secondary"
        size="sm"
        onclick={() => void fetchDirectory(snapshotId, "", loadEpoch)}
      >
        {i18n.t("explorer.tree.retry")}
      </Button>
    </div>
  {:else if visibleRows.length === 0}
    <p class="tree-status-note">
      {onlyErrors ? i18n.t("explorer.tree.noErrorsFound") : i18n.t("explorer.tree.emptyRoot")}
    </p>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      bind:this={viewportEl}
      bind:clientHeight={viewportHeight}
      class="tree-viewport"
      role="tree"
      tabindex="0"
      aria-label={i18n.t("explorer.tree.ariaLabel")}
      onscroll={handleScroll}
      onkeydown={handleTreeKeydown}
    >
      <div class="tree-spacer" style:height="{totalHeight}px">
        <div class="tree-window" style:transform="translateY({offsetY}px)">
          {#each windowedRows as row (row.key)}
            {const isSelected = $derived(selectedKey === row.key)}
            {#if row.kind === "dir"}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div
                role="treeitem"
                tabindex="-1"
                aria-expanded={row.expanded}
                aria-level={row.depth + 1}
                aria-selected={isSelected}
                class={["tree-row is-dir", { "is-selected": isSelected, "has-errors-partial": row.errorTone === "warning", "has-errors-all": row.errorTone === "danger" }]}
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{10 + row.depth * INDENT_PX}px"
                onclick={() => {
                  selectRowKey(row.key);
                  toggleDirectory(row.subdir.relative_path);
                }}
              >
                <span class={["chevron", { "is-open": row.expanded }]} aria-hidden="true">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
                    <polyline points="9 18 15 12 9 6" />
                  </svg>
                </span>

                <FileTypeIcon
                  kind="folder"
                  name={row.subdir.name}
                  expanded={row.expanded}
                  tone={row.errorTone}
                />

                <span class="row-name" title={row.subdir.relative_path}>
                  {row.subdir.name}
                </span>

                <span class="row-meta">
                  {#if row.subdir.error_count > 0}
                    <Badge tone={row.errorTone === "danger" ? "danger" : "warning"}>
                      {i18n.t("explorer.tree.errorBadge", {
                        count: i18n.formatNumber(row.subdir.error_count),
                      })}
                    </Badge>
                  {/if}
                  <span class="meta-dim mono">
                    {i18n.t(
                      row.subdir.total_file_count === 1
                        ? "explorer.tree.dirCountsOne"
                        : "explorer.tree.dirCounts",
                      {
                        count: i18n.formatNumber(row.subdir.total_file_count),
                      },
                    )}
                  </span>
                  <span class="meta-size mono">
                    {i18n.formatBytes(row.subdir.total_size)}
                  </span>
                  <span class="row-reveal">
                    <CopyButton
                      value={row.subdir.name}
                      kind="folderName"
                      variant="icon"
                      size="xs"
                    />
                    <CopyButton
                      value={joinFullPath(rootDiskPath, row.subdir.relative_path)}
                      kind="path"
                      variant="icon"
                      size="xs"
                    />
                    {#if rootDiskPath}
                      <RevealInExplorerButton
                        path={rootDiskPath}
                        relativePath={row.subdir.relative_path}
                        variant="icon"
                        size="xs"
                      />
                    {/if}
                  </span>
                </span>
              </div>
            {:else if row.kind === "file"}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div
                role="treeitem"
                tabindex="-1"
                aria-level={row.depth + 1}
                aria-selected={isSelected}
                class={["tree-row is-file", { "is-selected": isSelected, "is-errored": row.errored }]}
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{10 + row.depth * INDENT_PX}px"
                onclick={() => {
                  selectRowKey(row.key);
                }}
              >
                <span class="chevron-spacer" aria-hidden="true"></span>

                <FileTypeIcon
                  kind="file"
                  name={row.file.name}
                  tone={row.errored ? "danger" : "default"}
                />

                <span class="row-name" title={row.file.relative_path}>
                  {row.file.name}
                </span>

                <span class="row-meta">
                  {#if isErroredFileEntry(row.file.entry)}
                    <Badge tone="danger">{i18n.t("explorer.tree.notHashedBadge")}</Badge>
                    <span class="error-preview" title={row.file.entry.error}>
                      {row.file.entry.error}
                    </span>
                  {:else if isHashedFileEntry(row.file.entry)}
                    <span class="hash-preview">
                      <CopyButton
                        value={row.file.entry.hash}
                        kind="hash"
                        variant="pill"
                        label={formatShortHash(row.file.entry.hash)}
                      />
                    </span>
                  {/if}
                  {#if row.file.entry.size != null}
                    <span class="meta-size mono">
                      {i18n.formatBytes(row.file.entry.size)}
                    </span>
                  {/if}
                  <span class="row-reveal">
                    <CopyButton
                      value={row.file.name}
                      kind="name"
                      variant="icon"
                      size="xs"
                    />
                    <CopyButton
                      value={joinFullPath(rootDiskPath, row.file.relative_path)}
                      kind="path"
                      variant="icon"
                      size="xs"
                    />
                    {#if rootDiskPath}
                      <RevealInExplorerButton
                        path={rootDiskPath}
                        relativePath={row.file.relative_path}
                        variant="icon"
                        size="xs"
                      />
                    {/if}
                  </span>
                </span>
              </div>
            {:else if row.kind === "loading"}
              <div
                class="tree-row is-placeholder"
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{28 + row.depth * INDENT_PX}px"
              >
                <span class="placeholder-text">{i18n.t("explorer.tree.loadingDir")}</span>
              </div>
            {:else if row.kind === "empty"}
              <div
                class="tree-row is-placeholder"
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{28 + row.depth * INDENT_PX}px"
              >
                <span class="placeholder-text">{i18n.t("explorer.tree.emptyDir")}</span>
              </div>
            {:else if row.kind === "error"}
              <div
                class="tree-row is-placeholder is-load-error"
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{28 + row.depth * INDENT_PX}px"
              >
                <span class="placeholder-text" title={row.message}>{row.message}</span>
                <button
                  type="button"
                  class="retry-link"
                  onclick={() => void fetchDirectory(snapshotId, row.parentPath, loadEpoch)}
                >
                  {i18n.t("explorer.tree.retry")}
                </button>
              </div>
            {/if}
          {/each}
        </div>
      </div>
    </div>

    {#if selectedRow && (selectedRow.kind === "file" || selectedRow.kind === "dir")}
      <div class={["inspector-bar", { "is-danger": selectedRow.kind === "file" && selectedRow.errored }]}>
        {#if selectedRow.kind === "file"}
          <div class="inspector-head">
            <code class="inspector-path selectable" title={selectedRow.file.relative_path}>
              {selectedRow.file.relative_path}
            </code>
            <div class="inspector-pills">
              {#if selectedRow.file.entry.size != null}
                <span class="inspector-meta mono">
                  {i18n.formatBytes(selectedRow.file.entry.size)}
                </span>
              {/if}
              {#if selectedRow.file.entry.modified_utc}
                <span class="inspector-meta">
                  {i18n.formatDateTime(selectedRow.file.entry.modified_utc, {
                    dateStyle: "medium",
                    timeStyle: "short",
                  })}
                </span>
              {/if}
              <CopyButton value={selectedRow.file.name} kind="name" variant="chip" />
              <CopyButton
                value={joinFullPath(rootDiskPath, selectedRow.file.relative_path)}
                kind="path"
                variant="chip"
              />
              {#if rootDiskPath}
                <RevealInExplorerButton
                  path={rootDiskPath}
                  relativePath={selectedRow.file.relative_path}
                  variant="chip"
                />
              {/if}
            </div>
          </div>

          {#if isErroredFileEntry(selectedRow.file.entry)}
            <div class="inspector-error" role="alert">
              <span class="inspector-error-label">{i18n.t("explorer.tree.errorReasonLabel")}:</span>
              <span class="selectable">{selectedRow.file.entry.error}</span>
            </div>
          {:else if isHashedFileEntry(selectedRow.file.entry)}
            <div class="inspector-hash-row">
              <span class="inspector-hash-label">
                {algorithmLabel || i18n.t("explorer.tree.hashLabel")}
              </span>
              <code class="inspector-hash selectable" title={selectedRow.file.entry.hash}>
                {selectedRow.file.entry.hash}
              </code>
              <CopyButton
                value={selectedRow.file.entry.hash}
                kind="hash"
                variant="button"
                label={i18n.t("scanner.result.copyHash")}
              />
            </div>
          {/if}
        {:else if selectedRow.kind === "dir"}
          <div class="inspector-head">
            <code class="inspector-path selectable" title={selectedRow.subdir.relative_path}>
              {selectedRow.subdir.relative_path}/
            </code>
            <div class="inspector-pills">
              <span class="inspector-meta mono">
                {i18n.t("explorer.tree.dirSummary", {
                  files: i18n.formatNumber(selectedRow.subdir.total_file_count),
                  folders: i18n.formatNumber(selectedRow.subdir.direct_subdir_count),
                })}
              </span>
              <span class="inspector-meta mono">
                {i18n.formatBytes(selectedRow.subdir.total_size)}
              </span>
              {#if selectedRow.subdir.error_count > 0}
                <Badge tone={selectedRow.errorTone === "danger" ? "danger" : "warning"}>
                  {i18n.t("explorer.tree.errorBadge", {
                    count: i18n.formatNumber(selectedRow.subdir.error_count),
                  })}
                </Badge>
              {/if}
              <CopyButton value={selectedRow.subdir.name} kind="folderName" variant="chip" />
              <CopyButton
                value={joinFullPath(rootDiskPath, selectedRow.subdir.relative_path)}
                kind="path"
                variant="chip"
              />
              {#if rootDiskPath}
                <RevealInExplorerButton
                  path={rootDiskPath}
                  relativePath={selectedRow.subdir.relative_path}
                  variant="chip"
                />
              {/if}
            </div>
          </div>
        {/if}
      </div>
    {/if}
  {/if}
</Card>

<style>
  .tree-toolbar-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .filter-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border-radius: var(--radius-full);
    border: 1px solid var(--tone-danger-border);
    background-color: var(--tone-danger-bg);
    color: var(--tone-danger);
    font-size: var(--text-xs);
    font-weight: 600;
    cursor: pointer;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .filter-chip:hover {
    filter: brightness(0.97);
  }

  .filter-chip.is-active {
    background-color: var(--tone-danger);
    border-color: var(--tone-danger);
    color: var(--text-inverse);
  }

  .chip-dot {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-full);
    background-color: currentColor;
  }

  .error-legend {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-4);
    margin-bottom: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .legend-item {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .legend-swatch {
    width: 10px;
    height: 10px;
    border-radius: 3px;
    flex-shrink: 0;
  }

  .legend-swatch.is-danger {
    background-color: var(--tone-danger);
  }

  .legend-swatch.is-warning {
    background-color: var(--tone-warning);
  }

  .tree-viewport {
    position: relative;
    height: min(68vh, 820px);
    min-height: 280px;
    overflow-y: auto;
    overflow-x: hidden;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background-color: var(--bg-canvas);
    outline: none;
  }

  .tree-viewport:focus-visible {
    border-color: var(--accent-border);
    box-shadow: var(--focus-ring);
  }

  .tree-spacer {
    position: relative;
    width: 100%;
  }

  .tree-window {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    will-change: transform;
  }

  .tree-row {
    width: 100%;
    padding-right: var(--space-3);
    border: none;
    border-bottom: 1px solid transparent;
    background: transparent;
    display: flex;
    align-items: center;
    gap: 7px;
    text-align: left;
    color: var(--text-primary);
    font-size: var(--text-sm);
    cursor: pointer;
    transition: background-color 80ms ease;
  }

  .tree-row:hover {
    background-color: var(--bg-hover);
  }

  .tree-row.is-selected {
    background-color: var(--accent-soft);
  }

  .row-reveal {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    transition: opacity var(--transition-fast);
  }

  .tree-row:hover .row-reveal,
  .tree-row:focus-within .row-reveal,
  .tree-row.is-selected .row-reveal {
    opacity: 1;
  }

  /* Color-coding for folders with partial errors */
  .tree-row.has-errors-partial {
    background-color: var(--tone-warning-bg);
    box-shadow: inset 3px 0 0 var(--tone-warning);
  }

  .tree-row.has-errors-partial:hover {
    filter: brightness(0.97);
  }

  .tree-row.has-errors-partial .row-name {
    color: var(--tone-warning);
  }

  /* Color-coding for folders where all files failed or individual errored files */
  .tree-row.has-errors-all,
  .tree-row.is-errored {
    background-color: var(--tone-danger-bg);
    box-shadow: inset 3px 0 0 var(--tone-danger);
  }

  .tree-row.has-errors-all:hover,
  .tree-row.is-errored:hover {
    filter: brightness(0.97);
  }

  .tree-row.has-errors-all .row-name,
  .tree-row.is-errored .row-name {
    color: var(--tone-danger);
  }

  .tree-row.is-selected.has-errors-partial,
  .tree-row.is-selected.has-errors-all,
  .tree-row.is-selected.is-errored {
    outline: 1px solid var(--accent-border);
    outline-offset: -1px;
  }

  .tree-row.is-placeholder {
    cursor: default;
    color: var(--text-muted);
    font-size: var(--text-xs);
  }

  .tree-row.is-placeholder:hover {
    background: transparent;
  }

  .tree-row.is-load-error {
    color: var(--tone-danger);
    justify-content: space-between;
  }

  .chevron,
  .chevron-spacer {
    width: 16px;
    height: 16px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .chevron svg {
    width: 13px;
    height: 13px;
    transition: transform var(--transition-fast);
  }

  .chevron.is-open svg {
    transform: rotate(90deg);
  }

  .row-name {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }

  .tree-row.is-file .row-name {
    font-weight: 400;
  }

  .row-meta {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
    max-width: 55%;
  }

  .meta-dim {
    font-size: var(--text-xs);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .meta-size {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    min-width: 68px;
    text-align: right;
    white-space: nowrap;
  }

  .hash-preview {
    font-size: var(--text-xs);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .error-preview {
    font-size: var(--text-xs);
    color: var(--tone-danger);
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .placeholder-text {
    font-style: italic;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .retry-link {
    border: none;
    background: transparent;
    color: var(--accent-text);
    font-size: var(--text-xs);
    font-weight: 600;
    cursor: pointer;
    padding: 2px 6px;
    border-radius: var(--radius-sm);
  }

  .retry-link:hover {
    background-color: var(--accent-soft);
  }

  .tree-status-note {
    font-size: var(--text-sm);
    color: var(--text-muted);
    padding: var(--space-4) 0;
  }

  .tree-error-box {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--tone-danger-border);
    background-color: var(--tone-danger-bg);
    color: var(--tone-danger);
    font-size: var(--text-sm);
  }

  .inspector-bar {
    margin-top: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .inspector-bar.is-danger {
    border-color: var(--tone-danger-border);
    background-color: var(--tone-danger-bg);
  }

  .inspector-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .inspector-path {
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    color: var(--text-primary);
    word-break: break-all;
  }

  .inspector-pills {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-shrink: 0;
  }

  .inspector-meta {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .inspector-hash-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .inspector-hash-label {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .inspector-hash {
    flex: 1 1 auto;
    min-width: 0;
    font-family: var(--font-mono);
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .inspector-error {
    font-size: var(--text-xs);
    color: var(--tone-danger);
    display: flex;
    align-items: baseline;
    gap: 6px;
    flex-wrap: wrap;
  }

  .inspector-error-label {
    font-weight: 600;
  }
</style>
