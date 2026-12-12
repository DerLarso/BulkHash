<script lang="ts">
  import { untrack } from "svelte";
  import { formatDiffError, getDiffDirectory, isTauriRuntime } from "../../api";
  import { getAppStores } from "../../stores";
  import {
    isErroredFileEntry,
    isHashedFileEntry,
    type DiffDirectoryView,
    type DiffFileEntry,
    type DiffSubdirectoryRow,
    type FileEntry,
    type FileStatus,
    type FolderStatus,
  } from "../../types";
  import { FileTypeIcon } from "../explorer";
  import { Badge, Button, Card } from "../ui";

  interface Props {
    /** Active backend diff session ID. */
    diffId: number;
    /** Optional root folder display name. */
    rootName?: string | null;
    /** Optional callback invoked whenever a file row is selected. */
    onSelectFile?: (entry: DiffFileEntry) => void;
    /** Optional close callback when rendered inside a modal. */
    onClose?: () => void;
  }

  type RowTone = "added" | "modified" | "removed" | "moved" | "unchanged" | "error";

  type TreeRow =
    | {
        kind: "dir";
        key: string;
        depth: number;
        parentPath: string;
        subdir: DiffSubdirectoryRow;
        expanded: boolean;
        loading: boolean;
        tone: RowTone;
      }
    | {
        kind: "file";
        key: string;
        depth: number;
        parentPath: string;
        file: DiffFileEntry;
        tone: RowTone;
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

  let { diffId, rootName = null, onSelectFile, onClose }: Props = $props();

  const { i18n, workspace } = getAppStores();

  const ROW_HEIGHT = 34;
  const OVERSCAN = 14;
  const INDENT_PX = 18;

  let dirCache = $state<Record<string, DiffDirectoryView>>({});
  let expandedPaths = $state<Set<string>>(new Set());
  let loadingPaths = $state<Set<string>>(new Set());
  let errorPaths = $state<Record<string, string>>({});
  let selectedKey = $state<string | null>(null);

  let viewportEl = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let viewportHeight = $state(440);

  let loadEpoch = 0;
  let loadedDiffId: number | null = null;
  let pendingScrollRestore: number | null = null;

  function persistTreeState(
    targetId: number,
    patch: Partial<{
      dirCache: Record<string, DiffDirectoryView>;
      expandedPaths: string[];
      selectedKey: string | null;
      scrollTop: number;
    }>,
  ) {
    workspace.updateDiffTreeState(targetId, patch);
  }

  // Hydrate persisted tree state (or fetch root once) whenever the active diff ID changes.
  $effect(() => {
    const id = diffId;
    if (id === loadedDiffId) {
      return;
    }
    loadedDiffId = id;
    untrack(() => {
      loadEpoch += 1;
      loadingPaths = new Set();
      errorPaths = {};

      const saved = workspace.diffTreeStates[id];
      if (saved) {
        dirCache = saved.dirCache;
        expandedPaths = new Set(saved.expandedPaths);
        selectedKey = saved.selectedKey;
        scrollTop = saved.scrollTop;
        pendingScrollRestore = saved.scrollTop;
      } else {
        dirCache = {};
        expandedPaths = new Set();
        selectedKey = null;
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

  async function fetchDirectory(targetDiffId: number, relativePath: string, epoch: number) {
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
      const view = await getDiffDirectory({
        diff_id: targetDiffId,
        relative_path: relativePath,
      });
      if (epoch !== loadEpoch || targetDiffId !== diffId) {
        return;
      }
      const nextCache = { ...dirCache, [relativePath]: view };
      dirCache = nextCache;
      persistTreeState(targetDiffId, { dirCache: nextCache });
    } catch (err) {
      if (epoch !== loadEpoch || targetDiffId !== diffId) {
        return;
      }
      errorPaths = { ...errorPaths, [relativePath]: formatDiffError(err) };
    } finally {
      if (epoch === loadEpoch && targetDiffId === diffId) {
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
      persistTreeState(diffId, { expandedPaths: Array.from(next) });
      return;
    }

    next.add(relativePath);
    expandedPaths = next;
    persistTreeState(diffId, { expandedPaths: Array.from(next) });

    if (!dirCache[relativePath] && isTauriRuntime()) {
      void fetchDirectory(diffId, relativePath, loadEpoch);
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
    persistTreeState(diffId, { expandedPaths: [], scrollTop: 0 });
  }

  function selectRow(row: TreeRow) {
    selectedKey = row.key;
    persistTreeState(diffId, { selectedKey: row.key });
    if (row.kind === "file") {
      onSelectFile?.(row.file);
    }
  }

  function statusToTone(status: FileStatus | FolderStatus): RowTone {
    switch (status) {
      case "added":
        return "added";
      case "modified":
        return "modified";
      case "removed":
        return "removed";
      case "error":
        return "error";
      default:
        return "unchanged";
    }
  }

  function toneToIconTone(tone: RowTone): "default" | "success" | "warning" | "danger" | "info" | "muted" {
    switch (tone) {
      case "added":
        return "success";
      case "modified":
        return "warning";
      case "removed":
      case "error":
        return "danger";
      case "moved":
        return "info";
      case "unchanged":
        return "muted";
    }
  }

  function toneLabel(tone: RowTone): string {
    switch (tone) {
      case "added":
        return i18n.t("diff.summary.added");
      case "modified":
        return i18n.t("diff.summary.modified");
      case "removed":
        return i18n.t("diff.summary.removed");
      case "moved":
        return i18n.t("diff.summary.moved");
      case "error":
        return i18n.t("diff.summary.error");
      case "unchanged":
        return i18n.t("diff.summary.unchanged");
    }
  }

  function formatShortHash(hash: string): string {
    if (hash.length <= 16) {
      return hash;
    }
    return `${hash.slice(0, 8)}…${hash.slice(-6)}`;
  }

  function getEntrySize(entry: FileEntry | null | undefined): number | null {
    return entry?.size ?? null;
  }

  function formatFileSizeSummary(file: DiffFileEntry): string | null {
    const leftSize = getEntrySize(file.left);
    const rightSize = getEntrySize(file.right);
    if (file.status === "modified" && leftSize !== null && rightSize !== null && leftSize !== rightSize) {
      const delta = rightSize - leftSize;
      const sign = delta > 0 ? "+" : "−";
      return `${i18n.formatBytes(rightSize)} (${sign}${i18n.formatBytes(Math.abs(delta))})`;
    }
    const primary = rightSize ?? leftSize;
    return primary !== null ? i18n.formatBytes(primary) : null;
  }

  const rootView = $derived(dirCache[""] ?? null);
  const rootLoading = $derived(loadingPaths.has(""));
  const rootError = $derived(errorPaths[""] ?? null);

  const visibleRows = $derived.by<TreeRow[]>(() => {
    const root = dirCache[""];
    if (!root) {
      return [];
    }

    const rows: TreeRow[] = [];

    const appendChildren = (view: DiffDirectoryView, depth: number) => {
      for (const subdir of view.sub_directories) {
        const isExpanded = expandedPaths.has(subdir.relative_path);
        const isLoading = loadingPaths.has(subdir.relative_path);

        rows.push({
          kind: "dir",
          key: `dir:${subdir.relative_path}`,
          depth,
          parentPath: view.relative_path,
          subdir,
          expanded: isExpanded,
          loading: isLoading,
          tone: statusToTone(subdir.status),
        });

        if (isExpanded) {
          const childView = dirCache[subdir.relative_path];
          const childError = errorPaths[subdir.relative_path];
          if (childView) {
            const beforeLen = rows.length;
            appendChildren(childView, depth + 1);
            if (rows.length === beforeLen) {
              rows.push({
                kind: "empty",
                key: `empty:${subdir.relative_path}`,
                depth: depth + 1,
                parentPath: subdir.relative_path,
              });
            }
          } else if (childError) {
            rows.push({
              kind: "error",
              key: `err:${subdir.relative_path}`,
              depth: depth + 1,
              parentPath: subdir.relative_path,
              message: childError,
            });
          } else {
            rows.push({
              kind: "loading",
              key: `load:${subdir.relative_path}`,
              depth: depth + 1,
              parentPath: subdir.relative_path,
            });
          }
        }
      }

      for (const file of view.files) {
        rows.push({
          kind: "file",
          key: `file:${file.relative_path}`,
          depth,
          parentPath: view.relative_path,
          file,
          tone: statusToTone(file.status),
        });
      }
    };

    appendChildren(root, 0);
    return rows;
  });

  const totalHeight = $derived(visibleRows.length * ROW_HEIGHT);
  const startIndex = $derived(Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN));
  const endIndex = $derived(
    Math.min(
      visibleRows.length,
      Math.ceil((scrollTop + Math.max(viewportHeight, ROW_HEIGHT)) / ROW_HEIGHT) + OVERSCAN,
    ),
  );
  const offsetY = $derived(startIndex * ROW_HEIGHT);
  const windowedRows = $derived(visibleRows.slice(startIndex, endIndex));

  const selectedRow = $derived<TreeRow | null>(
    selectedKey ? (visibleRows.find((row) => row.key === selectedKey) ?? null) : null,
  );

  const resolvedTitle = $derived(
    rootView?.name?.trim() || rootName?.trim() || i18n.t("diff.tree.title"),
  );

  function handleScroll(event: Event) {
    const nextScrollTop = (event.currentTarget as HTMLDivElement).scrollTop;
    scrollTop = nextScrollTop;
    persistTreeState(diffId, { scrollTop: nextScrollTop });
  }

  function ensureRowVisible(index: number) {
    if (!viewportEl) {
      return;
    }
    const rowTop = index * ROW_HEIGHT;
    const rowBottom = rowTop + ROW_HEIGHT;
    if (rowTop < viewportEl.scrollTop) {
      viewportEl.scrollTop = rowTop;
      scrollTop = rowTop;
    } else if (rowBottom > viewportEl.scrollTop + viewportEl.clientHeight) {
      const nextTop = Math.max(0, rowBottom - viewportEl.clientHeight);
      viewportEl.scrollTop = nextTop;
      scrollTop = nextTop;
    }
  }

  function handleTreeKeydown(event: KeyboardEvent) {
    if (visibleRows.length === 0) {
      return;
    }

    const currentIdx = selectedKey ? visibleRows.findIndex((row) => row.key === selectedKey) : -1;

    if (event.key === "ArrowDown") {
      event.preventDefault();
      const nextIdx = currentIdx < 0 ? 0 : Math.min(visibleRows.length - 1, currentIdx + 1);
      selectRow(visibleRows[nextIdx]);
      ensureRowVisible(nextIdx);
      return;
    }

    if (event.key === "ArrowUp") {
      event.preventDefault();
      const nextIdx = currentIdx < 0 ? visibleRows.length - 1 : Math.max(0, currentIdx - 1);
      selectRow(visibleRows[nextIdx]);
      ensureRowVisible(nextIdx);
      return;
    }

    if (event.key === "Home") {
      event.preventDefault();
      selectRow(visibleRows[0]);
      ensureRowVisible(0);
      return;
    }

    if (event.key === "End") {
      event.preventDefault();
      const last = visibleRows.length - 1;
      selectRow(visibleRows[last]);
      ensureRowVisible(last);
      return;
    }

    if (currentIdx < 0) {
      return;
    }
    const current = visibleRows[currentIdx];

    if (event.key === "ArrowRight") {
      event.preventDefault();
      if (current.kind === "dir") {
        if (!current.expanded) {
          toggleDirectory(current.subdir.relative_path);
        } else if (currentIdx + 1 < visibleRows.length && visibleRows[currentIdx + 1].depth > current.depth) {
          selectRow(visibleRows[currentIdx + 1]);
          ensureRowVisible(currentIdx + 1);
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
        const parentIdx = visibleRows.findIndex((row) => row.key === parentKey);
        if (parentIdx >= 0) {
          selectRow(visibleRows[parentIdx]);
          ensureRowVisible(parentIdx);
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
</script>

<Card
  title={resolvedTitle}
  subtitle={i18n.t("diff.tree.subtitle", {
    rows: i18n.formatNumber(visibleRows.length),
    expanded: i18n.formatNumber(expandedPaths.size),
  })}
>
  {#snippet actions()}
    <div class="header-actions">
      <div class="color-legend" aria-hidden="true">
        <span class="legend-item tone-added"><span class="legend-dot"></span>{i18n.t("diff.summary.added")}</span>
        <span class="legend-item tone-modified"><span class="legend-dot"></span>{i18n.t("diff.summary.modified")}</span>
        <span class="legend-item tone-removed"><span class="legend-dot"></span>{i18n.t("diff.summary.removed")}</span>
        <span class="legend-item tone-unchanged"><span class="legend-dot"></span>{i18n.t("diff.summary.unchanged")}</span>
      </div>

      {#if expandedPaths.size > 0}
        <Button variant="ghost" size="sm" onclick={collapseAll}>
          {i18n.t("diff.tree.collapseAll")}
        </Button>
      {/if}

      {#if onClose}
        <Button variant="ghost" size="sm" onclick={onClose}>
          {i18n.t("common.close")}
        </Button>
      {/if}
    </div>
  {/snippet}

  {#if !isTauriRuntime()}
    <div class="tree-notice" role="note">
      <p>{i18n.t("diff.tree.previewNotice")}</p>
    </div>
  {:else if rootLoading && !rootView}
    <div class="tree-notice">
      <span class="mini-spinner" aria-hidden="true"></span>
      <span>{i18n.t("diff.tree.loadingRoot")}</span>
    </div>
  {:else if rootError && !rootView}
    <div class="tree-notice is-error" role="alert">
      <span>{rootError}</span>
      <Button
        variant="secondary"
        size="sm"
        onclick={() => void fetchDirectory(diffId, "", loadEpoch)}
      >
        {i18n.t("diff.tree.retry")}
      </Button>
    </div>
  {:else if visibleRows.length === 0}
    <p class="tree-status-note">{i18n.t("diff.tree.emptyRoot")}</p>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      bind:this={viewportEl}
      bind:clientHeight={viewportHeight}
      class="tree-viewport"
      role="tree"
      tabindex="0"
      aria-label={i18n.t("diff.tree.ariaLabel")}
      onscroll={handleScroll}
      onkeydown={handleTreeKeydown}
    >
      <div class="tree-spacer" style:height="{totalHeight}px">
        <div class="tree-window" style:transform="translateY({offsetY}px)">
          {#each windowedRows as row (row.key)}
            {@const isSelected = selectedKey === row.key}
            {#if row.kind === "dir"}
              {@const dirFiles = row.subdir.status_summary.files}
              <button
                type="button"
                role="treeitem"
                tabindex="-1"
                aria-expanded={row.expanded}
                aria-level={row.depth + 1}
                aria-selected={isSelected}
                class="tree-row is-dir status-{row.tone}"
                class:is-selected={isSelected}
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{10 + row.depth * INDENT_PX}px"
                onclick={() => {
                  selectRow(row);
                  toggleDirectory(row.subdir.relative_path);
                }}
              >
                <span class="chevron" class:is-open={row.expanded} aria-hidden="true">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
                    <polyline points="9 18 15 12 9 6" />
                  </svg>
                </span>

                <FileTypeIcon
                  kind="folder"
                  name={row.subdir.name}
                  expanded={row.expanded}
                  tone={toneToIconTone(row.tone)}
                />

                <span
                  class="row-name"
                  class:is-removed={row.tone === "removed"}
                  title={row.subdir.relative_path}
                >
                  {row.subdir.name}
                </span>

                <span class="row-meta">
                  {#if row.subdir.type_conflict}
                    <Badge tone="danger">{i18n.t("diff.tree.typeConflictBadge")}</Badge>
                  {/if}
                  {#if row.subdir.name_case_differs}
                    <Badge tone="info">{i18n.t("diff.tree.caseDiffBadge")}</Badge>
                  {/if}

                  <span class="dir-deltas mono">
                    {#if dirFiles.added > 0}
                      <span class="delta-pill tone-added">+{i18n.formatNumber(dirFiles.added)}</span>
                    {/if}
                    {#if dirFiles.modified > 0}
                      <span class="delta-pill tone-modified">~{i18n.formatNumber(dirFiles.modified)}</span>
                    {/if}
                    {#if dirFiles.removed > 0}
                      <span class="delta-pill tone-removed">−{i18n.formatNumber(dirFiles.removed)}</span>
                    {/if}
                    {#if dirFiles.error > 0}
                      <span class="delta-pill tone-error">!{i18n.formatNumber(dirFiles.error)}</span>
                    {/if}
                  </span>
                </span>
              </button>
            {:else if row.kind === "file"}
              {@const sizeText = formatFileSizeSummary(row.file)}
              {@const rightEntry = row.file.right}
              {@const leftEntry = row.file.left}
              {@const previewEntry = rightEntry ?? leftEntry}
              <button
                type="button"
                role="treeitem"
                tabindex="-1"
                aria-level={row.depth + 1}
                aria-selected={isSelected}
                class="tree-row is-file status-{row.tone}"
                class:is-selected={isSelected}
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{10 + row.depth * INDENT_PX}px"
                onclick={() => selectRow(row)}
              >
                <span class="chevron-spacer" aria-hidden="true"></span>

                <FileTypeIcon
                  kind="file"
                  name={row.file.name}
                  tone={toneToIconTone(row.tone)}
                />

                <span
                  class="row-name"
                  class:is-removed={row.tone === "removed"}
                  title={row.file.relative_path}
                >
                  {row.file.name}
                </span>

                <span class="row-meta">
                  {#if row.file.type_conflict}
                    <Badge tone="danger">{i18n.t("diff.tree.typeConflictBadge")}</Badge>
                  {/if}
                  {#if row.file.name_case_differs}
                    <Badge tone="info">{i18n.t("diff.tree.caseDiffBadge")}</Badge>
                  {/if}
                  {#if row.file.outcome === "metadata_changed"}
                    <Badge tone="warning">{i18n.t("diff.tree.metadataOnlyBadge")}</Badge>
                  {/if}

                  {#if previewEntry && isErroredFileEntry(previewEntry)}
                    <span class="error-preview" title={previewEntry.error}>
                      {previewEntry.error}
                    </span>
                  {:else if previewEntry && isHashedFileEntry(previewEntry)}
                    <span class="hash-preview mono" title={previewEntry.hash}>
                      {formatShortHash(previewEntry.hash)}
                    </span>
                  {/if}

                  {#if sizeText}
                    <span class="meta-size mono">{sizeText}</span>
                  {/if}
                </span>
              </button>
            {:else if row.kind === "loading"}
              <div
                class="tree-row is-placeholder"
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{28 + row.depth * INDENT_PX}px"
              >
                <span class="placeholder-text">{i18n.t("diff.tree.loadingDir")}</span>
              </div>
            {:else if row.kind === "empty"}
              <div
                class="tree-row is-placeholder"
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{28 + row.depth * INDENT_PX}px"
              >
                <span class="placeholder-text">{i18n.t("diff.tree.emptyDir")}</span>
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
                  onclick={() => void fetchDirectory(diffId, row.parentPath, loadEpoch)}
                >
                  {i18n.t("diff.tree.retry")}
                </button>
              </div>
            {/if}
          {/each}
        </div>
      </div>
    </div>

    {#if selectedRow && (selectedRow.kind === "file" || selectedRow.kind === "dir")}
      <div class="selection-bar status-{selectedRow.tone}">
        {#if selectedRow.kind === "file"}
          <div class="selection-head">
            <code class="selection-path selectable" title={selectedRow.file.relative_path}>
              {selectedRow.file.relative_path}
            </code>
            <Badge
              tone={selectedRow.tone === "added"
                ? "success"
                : selectedRow.tone === "modified"
                  ? "warning"
                  : selectedRow.tone === "removed" || selectedRow.tone === "error"
                    ? "danger"
                    : selectedRow.tone === "moved"
                      ? "info"
                      : "neutral"}
            >
              {toneLabel(selectedRow.tone)}
            </Badge>
          </div>
          <div class="selection-details mono">
            {#if selectedRow.file.left}
              <span class="side-detail">
                <strong>{i18n.t("diff.tree.beforeLabel")}:</strong>
                {#if isHashedFileEntry(selectedRow.file.left)}
                  <span title={selectedRow.file.left.hash}>
                    {formatShortHash(selectedRow.file.left.hash)}
                  </span>
                {:else}
                  <span class="err-text">{selectedRow.file.left.error}</span>
                {/if}
                {#if selectedRow.file.left.size != null}
                  · {i18n.formatBytes(selectedRow.file.left.size)}
                {/if}
              </span>
            {/if}
            {#if selectedRow.file.right}
              <span class="side-detail">
                <strong>{i18n.t("diff.tree.afterLabel")}:</strong>
                {#if isHashedFileEntry(selectedRow.file.right)}
                  <span title={selectedRow.file.right.hash}>
                    {formatShortHash(selectedRow.file.right.hash)}
                  </span>
                {:else}
                  <span class="err-text">{selectedRow.file.right.error}</span>
                {/if}
                {#if selectedRow.file.right.size != null}
                  · {i18n.formatBytes(selectedRow.file.right.size)}
                {/if}
              </span>
            {/if}
          </div>
        {:else}
          <div class="selection-head">
            <code class="selection-path selectable" title={selectedRow.subdir.relative_path}>
              {selectedRow.subdir.relative_path}/
            </code>
            <span class="selection-meta">
              {i18n.t("diff.tree.dirSummary", {
                files: i18n.formatNumber(selectedRow.subdir.direct_file_count),
                dirs: i18n.formatNumber(selectedRow.subdir.direct_subdir_count),
              })}
            </span>
          </div>
        {/if}
      </div>
    {/if}
  {/if}
</Card>

<style>
  .header-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-3);
  }

  .color-legend {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    font-size: 0.7rem;
    font-weight: 500;
  }

  .legend-item {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1px 6px;
    border-radius: var(--radius-full);
    background-color: var(--bg-subtle);
  }

  .legend-dot {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-full);
    background-color: currentColor;
  }

  .tree-notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }

  .tree-notice.is-error {
    background-color: var(--tone-danger-bg);
    border: 1px solid var(--tone-danger-border);
    color: var(--tone-danger);
  }

  .tree-status-note {
    padding: var(--space-5);
    text-align: center;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }

  .mini-spinner {
    width: 14px;
    height: 14px;
    border-radius: var(--radius-full);
    border: 2px solid var(--border-strong);
    border-right-color: var(--accent);
    animation: tree-spin 0.7s linear infinite;
    flex-shrink: 0;
  }

  /* ---- Virtualized Tree Viewport ---- */
  .tree-viewport {
    position: relative;
    height: min(56vh, 520px);
    min-height: 240px;
    overflow-y: auto;
    overflow-x: hidden;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background-color: var(--bg-canvas);
  }

  .tree-viewport:focus-visible {
    outline: none;
    border-color: var(--accent);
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

  /* ---- Color-Coded Tree Rows ---- */
  .tree-row {
    width: 100%;
    padding-right: var(--space-3);
    border: none;
    border-left: 3px solid transparent;
    border-bottom: 1px solid color-mix(in srgb, var(--border-subtle) 55%, transparent);
    background: transparent;
    display: flex;
    align-items: center;
    gap: 7px;
    text-align: left;
    font-size: var(--text-sm);
    color: var(--text-primary);
    transition: background-color var(--transition-fast);
  }

  .tree-row.is-dir {
    font-weight: 500;
  }

  /* Green: Added */
  .tree-row.status-added {
    border-left-color: var(--tone-success);
    background-color: color-mix(in srgb, var(--tone-success-bg) 72%, transparent);
  }

  .tree-row.status-added:hover {
    background-color: color-mix(in srgb, var(--tone-success-bg) 100%, var(--bg-hover));
  }

  /* Yellow / Amber: Modified */
  .tree-row.status-modified {
    border-left-color: var(--tone-warning);
    background-color: color-mix(in srgb, var(--tone-warning-bg) 72%, transparent);
  }

  .tree-row.status-modified:hover {
    background-color: color-mix(in srgb, var(--tone-warning-bg) 100%, var(--bg-hover));
  }

  /* Red: Removed */
  .tree-row.status-removed {
    border-left-color: var(--tone-danger);
    background-color: color-mix(in srgb, var(--tone-danger-bg) 72%, transparent);
  }

  .tree-row.status-removed:hover {
    background-color: color-mix(in srgb, var(--tone-danger-bg) 100%, var(--bg-hover));
  }

  /* Blue: Moved / Info */
  .tree-row.status-moved {
    border-left-color: var(--tone-info);
    background-color: color-mix(in srgb, var(--tone-info-bg) 72%, transparent);
  }

  .tree-row.status-moved:hover {
    background-color: color-mix(in srgb, var(--tone-info-bg) 100%, var(--bg-hover));
  }

  /* Gray: Unchanged */
  .tree-row.status-unchanged {
    border-left-color: transparent;
    color: var(--text-secondary);
  }

  .tree-row.status-unchanged:hover {
    background-color: var(--bg-hover);
  }

  /* Error */
  .tree-row.status-error {
    border-left-color: var(--tone-danger);
    background-color: color-mix(in srgb, var(--tone-danger-bg) 90%, transparent);
  }

  .tree-row.status-error:hover {
    background-color: var(--tone-danger-bg);
  }

  /* Active selection highlight */
  .tree-row.is-selected {
    outline: 1px solid var(--accent-border);
    outline-offset: -1px;
    background-color: color-mix(in srgb, var(--accent-soft) 75%, var(--bg-surface));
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

  .chevron {
    transition: transform var(--transition-fast);
  }

  .chevron.is-open {
    transform: rotate(90deg);
  }

  .chevron svg {
    width: 13px;
    height: 13px;
  }

  .tone-added {
    color: var(--tone-success);
  }

  .tone-modified {
    color: var(--tone-warning);
  }

  .tone-removed {
    color: var(--tone-danger);
  }

  .tone-moved {
    color: var(--tone-info);
  }

  .tone-unchanged {
    color: var(--text-muted);
  }

  .tone-error {
    color: var(--tone-danger);
  }

  .row-name {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row-name.is-removed {
    text-decoration: line-through;
    opacity: 0.85;
  }

  .row-meta {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
    margin-left: var(--space-2);
  }

  .dir-deltas {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.72rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .delta-pill {
    padding: 0 5px;
    border-radius: var(--radius-full);
    background-color: color-mix(in srgb, currentColor 12%, transparent);
  }

  .hash-preview {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .error-preview {
    max-width: 220px;
    font-size: var(--text-xs);
    color: var(--tone-danger);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta-size {
    min-width: 68px;
    text-align: right;
    font-size: var(--text-xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .tree-row.is-placeholder {
    cursor: default;
    color: var(--text-muted);
    font-size: var(--text-xs);
  }

  .tree-row.is-load-error {
    color: var(--tone-danger);
  }

  .placeholder-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .retry-link {
    margin-left: auto;
    border: none;
    background: transparent;
    color: var(--accent-text);
    font-size: var(--text-xs);
    font-weight: 600;
    text-decoration: underline;
  }

  /* ---- Bottom Quick-Selection Bar ---- */
  .selection-bar {
    margin-top: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    border-left: 3px solid var(--border-strong);
    background-color: var(--bg-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .selection-bar.status-added {
    border-left-color: var(--tone-success);
  }

  .selection-bar.status-modified {
    border-left-color: var(--tone-warning);
  }

  .selection-bar.status-removed,
  .selection-bar.status-error {
    border-left-color: var(--tone-danger);
  }

  .selection-bar.status-moved {
    border-left-color: var(--tone-info);
  }

  .selection-head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .selection-path {
    flex: 1 1 auto;
    min-width: 0;
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .selection-meta {
    font-size: var(--text-xs);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .selection-details {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-4);
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .side-detail {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .side-detail strong {
    font-weight: 600;
    color: var(--text-muted);
  }

  .err-text {
    color: var(--tone-danger);
  }

  @keyframes tree-spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (max-width: 720px) {
    .color-legend {
      display: none;
    }

    .hash-preview {
      display: none;
    }
  }
</style>
